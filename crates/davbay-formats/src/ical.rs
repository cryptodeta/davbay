use chrono::{DateTime, NaiveDate, NaiveDateTime, TimeZone, Utc};

use crate::error::FormatError;
use crate::lines::{parse_content_lines, ContentLine};

/// Supported iCalendar component kinds (RFC 5545 §3.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ICalComponentKind {
    VEvent,
    VTodo,
    VJournal,
    VFreeBusy,
    VTimezone,
    Other(String),
}

impl ICalComponentKind {
    /// Parse a component name string into an `ICalComponentKind`.
    pub fn from_name(name: &str) -> Self {
        match name.to_ascii_uppercase().as_str() {
            "VEVENT" => Self::VEvent,
            "VTODO" => Self::VTodo,
            "VJOURNAL" => Self::VJournal,
            "VFREEBUSY" => Self::VFreeBusy,
            "VTIMEZONE" => Self::VTimezone,
            other => Self::Other(other.to_owned()),
        }
    }

    /// Return the canonical uppercase component name.
    pub fn as_str(&self) -> &str {
        match self {
            Self::VEvent => "VEVENT",
            Self::VTodo => "VTODO",
            Self::VJournal => "VJOURNAL",
            Self::VFreeBusy => "VFREEBUSY",
            Self::VTimezone => "VTIMEZONE",
            Self::Other(s) => s.as_str(),
        }
    }
}

/// Extracted metadata for a single iCalendar component (`VEVENT`, `VTODO`, etc.).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ICalComponent {
    pub kind: ICalComponentKind,
    pub uid: Option<String>,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub location: Option<String>,
    pub dtstart: Option<DateTime<Utc>>,
    pub dtend: Option<DateTime<Utc>>,
    pub status: Option<String>,
    pub rrule: Option<String>,
    pub properties: Vec<ContentLine>,
}

/// A parsed and validated iCalendar (`VCALENDAR`) object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ICalendar {
    pub version: String,
    pub prodid: String,
    pub components: Vec<ICalComponent>,
}

impl ICalendar {
    /// Parse and validate an RFC 5545 `VCALENDAR` string.
    pub fn parse(input: &str) -> Result<Self, FormatError> {
        let lines = parse_content_lines(input)?;
        if lines.is_empty() {
            return Err(FormatError::InvalidWrapper(
                "empty iCalendar payload".into(),
            ));
        }

        let first = &lines[0];
        if first.name != "BEGIN" || !first.value.eq_ignore_ascii_case("VCALENDAR") {
            return Err(FormatError::InvalidWrapper(
                "expected BEGIN:VCALENDAR".into(),
            ));
        }
        let last = lines.last().expect("non-empty checked");
        if last.name != "END" || !last.value.eq_ignore_ascii_case("VCALENDAR") {
            return Err(FormatError::InvalidWrapper("expected END:VCALENDAR".into()));
        }

        let mut version: Option<String> = None;
        let mut prodid: Option<String> = None;
        let mut components = Vec::new();

        // Stack of active sub-component names; depth 1 is a direct child of VCALENDAR.
        let mut stack: Vec<String> = Vec::new();
        let mut current: Option<ICalComponent> = None;

        for line in &lines[1..lines.len() - 1] {
            if line.name == "BEGIN" {
                let comp_name = line.value.to_ascii_uppercase();
                stack.push(comp_name.clone());
                if stack.len() == 1 {
                    current = Some(ICalComponent {
                        kind: ICalComponentKind::from_name(&comp_name),
                        uid: None,
                        summary: None,
                        description: None,
                        location: None,
                        dtstart: None,
                        dtend: None,
                        status: None,
                        rrule: None,
                        properties: Vec::new(),
                    });
                }
                continue;
            }

            if line.name == "END" {
                let comp_name = line.value.to_ascii_uppercase();
                let popped = stack.pop().ok_or_else(|| {
                    FormatError::UnbalancedComponent(format!("unexpected END:{comp_name}"))
                })?;
                if popped != comp_name {
                    return Err(FormatError::UnbalancedComponent(format!(
                        "expected END:{popped}, found END:{comp_name}"
                    )));
                }
                if stack.is_empty() {
                    if let Some(comp) = current.take() {
                        components.push(comp);
                    }
                }
                continue;
            }

            if stack.is_empty() {
                match line.name.as_str() {
                    "VERSION" => version = Some(line.value.clone()),
                    "PRODID" => prodid = Some(line.value.clone()),
                    _ => {}
                }
            } else if stack.len() == 1 {
                if let Some(ref mut comp) = current {
                    match line.name.as_str() {
                        "UID" => comp.uid = Some(line.value.clone()),
                        "SUMMARY" => comp.summary = Some(line.value.clone()),
                        "DESCRIPTION" => comp.description = Some(line.value.clone()),
                        "LOCATION" => comp.location = Some(line.value.clone()),
                        "DTSTART" => comp.dtstart = Some(parse_ical_datetime(&line.value)?),
                        "DTEND" | "DUE" => comp.dtend = Some(parse_ical_datetime(&line.value)?),
                        "STATUS" => comp.status = Some(line.value.clone()),
                        "RRULE" => comp.rrule = Some(line.value.clone()),
                        _ => {}
                    }
                    comp.properties.push(line.clone());
                }
            }
        }

        if !stack.is_empty() {
            return Err(FormatError::UnbalancedComponent(format!(
                "unclosed component(s): {}",
                stack.join(", ")
            )));
        }

        let version = version.ok_or(FormatError::MissingProperty("VERSION"))?;
        if version.trim() != "2.0" {
            return Err(FormatError::UnsupportedVersion(version));
        }
        let prodid = prodid.ok_or(FormatError::MissingProperty("PRODID"))?;

        // Validate that at least one primary component (non-VTIMEZONE) exists and has a UID.
        let primary = components
            .iter()
            .find(|c| c.kind != ICalComponentKind::VTimezone);
        if let Some(comp) = primary {
            if comp.uid.as_deref().unwrap_or("").is_empty() {
                return Err(FormatError::MissingProperty("UID"));
            }
        }

        Ok(Self {
            version,
            prodid,
            components,
        })
    }

    /// Return the primary (non-VTIMEZONE) component if present.
    pub fn primary_component(&self) -> Option<&ICalComponent> {
        self.components
            .iter()
            .find(|c| c.kind != ICalComponentKind::VTimezone)
    }

    /// Return the UID of the primary component.
    pub fn primary_uid(&self) -> Option<&str> {
        self.primary_component().and_then(|c| c.uid.as_deref())
    }

    /// Return true if this calendar contains a component matching `kind` (when specified)
    /// and overlapping `[start, end)` (when specified) per RFC 4791 §9.9.
    pub fn matches_filter(
        &self,
        component: Option<&str>,
        start: Option<DateTime<Utc>>,
        end: Option<DateTime<Utc>>,
    ) -> bool {
        self.components.iter().any(|comp| {
            if comp.kind == ICalComponentKind::VTimezone {
                return false;
            }
            if let Some(target) = component {
                if !comp.kind.as_str().eq_ignore_ascii_case(target) {
                    return false;
                }
            }
            if start.is_none() && end.is_none() {
                return true;
            }
            let Some(ev_start) = comp.dtstart else {
                return true;
            };
            let ev_end = comp.dtend.unwrap_or(ev_start);
            let after_start = start.is_none_or(|s| ev_end >= s);
            let before_end = end.is_none_or(|e| ev_start < e);
            after_start && before_end
        })
    }
}

/// Parse an RFC 5545 date or date-time string into `DateTime<Utc>`.
///
/// Supports:
/// - UTC date-time: `20261218T143000Z`
/// - Floating/local date-time: `20261218T143000` (interpreted as UTC for range indexing)
/// - All-day date: `20261218` (midnight UTC)
pub fn parse_ical_datetime(raw: &str) -> Result<DateTime<Utc>, FormatError> {
    let s = raw.trim();
    if let Ok(naive) = NaiveDateTime::parse_from_str(s, "%Y%m%dT%H%M%SZ") {
        return Ok(Utc.from_utc_datetime(&naive));
    }
    if let Ok(naive) = NaiveDateTime::parse_from_str(s, "%Y%m%dT%H%M%S") {
        return Ok(Utc.from_utc_datetime(&naive));
    }
    if let Ok(date) = NaiveDate::parse_from_str(s, "%Y%m%d") {
        let naive = date
            .and_hms_opt(0, 0, 0)
            .ok_or_else(|| FormatError::InvalidDateTime(s.to_owned()))?;
        return Ok(Utc.from_utc_datetime(&naive));
    }
    Err(FormatError::InvalidDateTime(s.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_EVENT: &str = "BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//davbay//Test//EN
BEGIN:VEVENT
UID:evt-1001@example.com
DTSTAMP:20261218T120000Z
DTSTART:20261220T090000Z
DTEND:20261220T103000Z
SUMMARY:Quarterly Architecture
  Review
LOCATION:Dhaka HQ
BEGIN:VALARM
ACTION:DISPLAY
DESCRIPTION:Reminder
TRIGGER:-PT15M
END:VALARM
END:VEVENT
END:VCALENDAR
";

    #[test]
    fn parses_valid_vevent_with_folded_summary_and_valarm() {
        let cal = ICalendar::parse(SAMPLE_EVENT).expect("valid ics should parse");
        assert_eq!(cal.version, "2.0");
        assert_eq!(cal.primary_uid(), Some("evt-1001@example.com"));
        let ev = cal.primary_component().expect("event present");
        assert_eq!(ev.kind, ICalComponentKind::VEvent);
        assert_eq!(ev.summary.as_deref(), Some("Quarterly Architecture Review"));
        assert_eq!(ev.location.as_deref(), Some("Dhaka HQ"));
        assert!(ev.dtstart.is_some());
        assert!(ev.dtend.is_some());
    }

    #[test]
    fn matches_time_range_overlap() {
        let cal = ICalendar::parse(SAMPLE_EVENT).unwrap();
        let start = parse_ical_datetime("20261220T000000Z").unwrap();
        let end = parse_ical_datetime("20261221T000000Z").unwrap();
        assert!(cal.matches_filter(Some("VEVENT"), Some(start), Some(end)));
        assert!(!cal.matches_filter(Some("VTODO"), Some(start), Some(end)));

        let outside_start = parse_ical_datetime("20261225T000000Z").unwrap();
        assert!(!cal.matches_filter(Some("VEVENT"), Some(outside_start), None));
    }

    #[test]
    fn rejects_missing_uid_or_bad_version() {
        let missing_uid = "BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//Test//EN
BEGIN:VEVENT
SUMMARY:No UID
END:VEVENT
END:VCALENDAR";
        assert_eq!(
            ICalendar::parse(missing_uid).unwrap_err(),
            FormatError::MissingProperty("UID")
        );

        let bad_ver = "BEGIN:VCALENDAR
VERSION:1.0
PRODID:-//Test//EN
END:VCALENDAR";
        assert_eq!(
            ICalendar::parse(bad_ver).unwrap_err(),
            FormatError::UnsupportedVersion("1.0".into())
        );
    }

    #[test]
    fn parses_all_day_date() {
        let dt = parse_ical_datetime("20261218").unwrap();
        assert_eq!(dt.to_rfc3339(), "2026-12-18T00:00:00+00:00");
    }
}
