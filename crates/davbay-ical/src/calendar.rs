use chrono::{DateTime, Duration, Utc};

use crate::datetime::{parse_ical_duration, IcalDateTime};
use crate::error::IcalError;
use crate::lines::{parse_content_lines, ContentLine};
use crate::rrule::{expand_recurrence_set, Occurrence, RRule, RecurrenceOverride};

/// Standard RFC 5545 iCalendar component types.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ComponentKind {
    VEvent,
    VTodo,
    VJournal,
    VFreeBusy,
    VAlarm,
    VTimezone,
    Standard,
    Daylight,
    Other(String),
}

impl ComponentKind {
    /// Parse a component name (case-insensitive).
    pub fn from_name(raw: &str) -> Self {
        match raw.trim().to_ascii_uppercase().as_str() {
            "VEVENT" => Self::VEvent,
            "VTODO" => Self::VTodo,
            "VJOURNAL" => Self::VJournal,
            "VFREEBUSY" => Self::VFreeBusy,
            "VALARM" => Self::VAlarm,
            "VTIMEZONE" => Self::VTimezone,
            "STANDARD" => Self::Standard,
            "DAYLIGHT" => Self::Daylight,
            other => Self::Other(other.to_owned()),
        }
    }

    /// Return the uppercase RFC 5545 component identifier.
    pub fn as_str(&self) -> &str {
        match self {
            Self::VEvent => "VEVENT",
            Self::VTodo => "VTODO",
            Self::VJournal => "VJOURNAL",
            Self::VFreeBusy => "VFREEBUSY",
            Self::VAlarm => "VALARM",
            Self::VTimezone => "VTIMEZONE",
            Self::Standard => "STANDARD",
            Self::Daylight => "DAYLIGHT",
            Self::Other(s) => s.as_str(),
        }
    }
}

/// An RFC 5545 component (e.g. `VEVENT`, `VTODO`, `VTIMEZONE`) with properties and nested subcomponents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IcalComponent {
    pub kind: ComponentKind,
    pub properties: Vec<ContentLine>,
    pub subcomponents: Vec<IcalComponent>,
}

impl IcalComponent {
    /// Return the first property with the given name (case-insensitive).
    pub fn property(&self, name: &str) -> Option<&ContentLine> {
        self.properties
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
    }

    /// Return all properties with the given name (case-insensitive).
    pub fn properties_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a ContentLine> {
        self.properties
            .iter()
            .filter(move |p| p.name.eq_ignore_ascii_case(name))
    }

    /// Return the first property's value, if present.
    pub fn property_value(&self, name: &str) -> Option<&str> {
        self.property(name).map(|p| p.value.as_str())
    }

    /// Return the component's `UID` property value, if present.
    pub fn uid(&self) -> Option<&str> {
        self.property_value("UID")
    }

    /// Return the component's `SUMMARY` property value, if present.
    pub fn summary(&self) -> Option<&str> {
        self.property_value("SUMMARY")
    }

    /// Parse the component's `DTSTART` with timezone awareness.
    pub fn dtstart(&self) -> Option<IcalDateTime> {
        let prop = self.property("DTSTART")?;
        IcalDateTime::parse(&prop.value, prop.param("TZID")).ok()
    }

    /// Parse the component's `DTEND` (or `DUE` for `VTODO`) with timezone awareness.
    pub fn dtend(&self) -> Option<IcalDateTime> {
        let prop = self.property("DTEND").or_else(|| self.property("DUE"))?;
        IcalDateTime::parse(&prop.value, prop.param("TZID")).ok()
    }

    /// Parse the component's `RECURRENCE-ID` if this is an overridden instance.
    pub fn recurrence_id(&self) -> Option<IcalDateTime> {
        let prop = self.property("RECURRENCE-ID")?;
        IcalDateTime::parse(&prop.value, prop.param("TZID")).ok()
    }

    /// Compute the effective duration of this component from `DTEND`, `DURATION`, or RFC 5545 defaults.
    pub fn effective_duration(&self) -> Duration {
        let Some(start) = self.dtstart() else {
            return Duration::zero();
        };
        if let Some(end) = self.dtend() {
            let diff = end.to_utc() - start.to_utc();
            return if diff > Duration::zero() {
                diff
            } else {
                Duration::zero()
            };
        }
        if let Some(dur_str) = self.property_value("DURATION") {
            if let Ok(d) = parse_ical_duration(dur_str) {
                return if d > Duration::zero() {
                    d
                } else {
                    Duration::zero()
                };
            }
        }
        if start.is_all_day() {
            Duration::days(1)
        } else {
            Duration::zero()
        }
    }

    /// Parse the component's `RRULE`, if present.
    pub fn rrule(&self) -> Result<Option<RRule>, IcalError> {
        match self.property_value("RRULE") {
            Some(raw) => RRule::parse(raw).map(Some),
            None => Ok(None),
        }
    }

    /// Parse all `EXDATE` values on this component (handling comma-separated lists).
    pub fn exdates(&self) -> Vec<IcalDateTime> {
        let mut out = Vec::new();
        for prop in self.properties_named("EXDATE") {
            let tzid = prop.param("TZID");
            for item in prop.value.split(',').filter(|s| !s.trim().is_empty()) {
                if let Ok(dt) = IcalDateTime::parse(item, tzid) {
                    out.push(dt);
                }
            }
        }
        out
    }

    /// Parse all `RDATE` values on this component (handling comma-separated lists).
    pub fn rdates(&self) -> Vec<DateTime<Utc>> {
        let mut out = Vec::new();
        for prop in self.properties_named("RDATE") {
            let tzid = prop.param("TZID");
            for item in prop.value.split(',').filter(|s| !s.trim().is_empty()) {
                // Ignore PERIOD values after '/' for RDATE start extraction.
                let start_part = item.split('/').next().unwrap_or(item);
                if let Ok(dt) = IcalDateTime::parse(start_part, tzid) {
                    out.push(dt.to_utc());
                }
            }
        }
        out
    }

    /// True if `STATUS` is `CANCELLED`.
    pub fn is_cancelled(&self) -> bool {
        self.property_value("STATUS")
            .is_some_and(|s| s.eq_ignore_ascii_case("CANCELLED"))
    }

    /// True if `TRANSP` is `TRANSPARENT`.
    pub fn is_transparent(&self) -> bool {
        self.property_value("TRANSP")
            .is_some_and(|s| s.eq_ignore_ascii_case("TRANSPARENT"))
    }

    /// True if `STATUS` is `TENTATIVE`.
    pub fn is_tentative(&self) -> bool {
        self.property_value("STATUS")
            .is_some_and(|s| s.eq_ignore_ascii_case("TENTATIVE"))
    }

    fn write_to(&self, out: &mut String) {
        out.push_str("BEGIN:");
        out.push_str(self.kind.as_str());
        out.push_str("\r\n");
        for prop in &self.properties {
            out.push_str(&prop.to_folded_string());
            out.push_str("\r\n");
        }
        for sub in &self.subcomponents {
            sub.write_to(out);
        }
        out.push_str("END:");
        out.push_str(self.kind.as_str());
        out.push_str("\r\n");
    }
}

/// Parsed RFC 5545 `VCALENDAR` object containing top-level properties and components.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ICalendar {
    pub properties: Vec<ContentLine>,
    pub components: Vec<IcalComponent>,
}

impl ICalendar {
    /// Parse an RFC 5545 iCalendar payload.
    pub fn parse(input: &str) -> Result<Self, IcalError> {
        let lines = parse_content_lines(input)?;
        let mut iter = lines.into_iter().peekable();

        // Expect BEGIN:VCALENDAR
        let first = iter.next().ok_or(IcalError::MissingEnvelope)?;
        if first.name != "BEGIN" || !first.value.eq_ignore_ascii_case("VCALENDAR") {
            return Err(IcalError::MissingEnvelope);
        }

        let mut properties = Vec::new();
        let mut components = Vec::new();
        let mut stack: Vec<IcalComponent> = Vec::new();
        let mut closed_root = false;

        for line in iter {
            if line.name == "BEGIN" {
                let kind = ComponentKind::from_name(&line.value);
                stack.push(IcalComponent {
                    kind,
                    properties: Vec::new(),
                    subcomponents: Vec::new(),
                });
            } else if line.name == "END" {
                if stack.is_empty() {
                    if line.value.eq_ignore_ascii_case("VCALENDAR") {
                        closed_root = true;
                        break;
                    }
                    return Err(IcalError::UnclosedComponent(line.value));
                }
                let finished = stack
                    .pop()
                    .ok_or_else(|| IcalError::UnclosedComponent(line.value.clone()))?;
                if !finished.kind.as_str().eq_ignore_ascii_case(&line.value) {
                    return Err(IcalError::UnclosedComponent(format!(
                        "expected END:{}, got END:{}",
                        finished.kind.as_str(),
                        line.value
                    )));
                }
                if let Some(parent) = stack.last_mut() {
                    parent.subcomponents.push(finished);
                } else {
                    components.push(finished);
                }
            } else if let Some(top) = stack.last_mut() {
                top.properties.push(line);
            } else {
                properties.push(line);
            }
        }

        if !stack.is_empty() {
            return Err(IcalError::UnclosedComponent(
                stack
                    .last()
                    .map_or_else(String::new, |c| c.kind.as_str().to_owned()),
            ));
        }
        if !closed_root {
            return Err(IcalError::MissingEnvelope);
        }

        Ok(Self {
            properties,
            components,
        })
    }

    /// Serialize this `VCALENDAR` back to RFC 5545 wire format with CRLF endings and 75-octet folding.
    pub fn to_ical_string(&self) -> String {
        let mut out = String::from("BEGIN:VCALENDAR\r\n");
        for prop in &self.properties {
            out.push_str(&prop.to_folded_string());
            out.push_str("\r\n");
        }
        for comp in &self.components {
            comp.write_to(&mut out);
        }
        out.push_str("END:VCALENDAR\r\n");
        out
    }

    /// Return a top-level `VCALENDAR` property value (e.g. `METHOD`, `PRODID`, `VERSION`).
    pub fn property_value(&self, name: &str) -> Option<&str> {
        self.properties
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .map(|p| p.value.as_str())
    }

    /// Return the iTIP `METHOD` property if present (e.g. `REQUEST`, `REPLY`, `CANCEL`).
    pub fn method(&self) -> Option<&str> {
        self.property_value("METHOD")
    }

    /// Return the primary calendar component (`VEVENT`, `VTODO`, `VJOURNAL`, or `VFREEBUSY`),
    /// preferring a master component without `RECURRENCE-ID`.
    pub fn primary_component(&self) -> Option<&IcalComponent> {
        let is_primary = |c: &&IcalComponent| {
            matches!(
                c.kind,
                ComponentKind::VEvent
                    | ComponentKind::VTodo
                    | ComponentKind::VJournal
                    | ComponentKind::VFreeBusy
            )
        };
        self.components
            .iter()
            .find(|c| is_primary(c) && c.recurrence_id().is_none())
            .or_else(|| self.components.iter().find(is_primary))
    }

    /// Return the `UID` of the primary component.
    pub fn uid(&self) -> Option<&str> {
        self.primary_component().and_then(IcalComponent::uid)
    }

    /// Return the `SUMMARY` of the primary component.
    pub fn summary(&self) -> Option<&str> {
        self.primary_component().and_then(IcalComponent::summary)
    }

    /// Return the uppercase kind name of the primary component (e.g. `VEVENT`).
    pub fn primary_component_kind(&self) -> Option<&str> {
        self.primary_component().map(|c| c.kind.as_str())
    }

    /// Return the UTC `DTSTART` of the primary component.
    pub fn dtstart_utc(&self) -> Option<DateTime<Utc>> {
        self.primary_component()
            .and_then(IcalComponent::dtstart)
            .map(IcalDateTime::to_utc)
    }

    /// Return the UTC `DTEND` (or `DTSTART + duration`) of the primary component.
    pub fn dtend_utc(&self) -> Option<DateTime<Utc>> {
        let comp = self.primary_component()?;
        let start = comp.dtstart()?.to_utc();
        Some(start + comp.effective_duration())
    }

    /// Expand all `VEVENT` components in this `VCALENDAR` (applying `RRULE`, `RDATE`, `EXDATE`,
    /// and `RECURRENCE-ID` overrides) within `[window_start, window_end)`.
    pub fn expand_events(
        &self,
        window_start: Option<DateTime<Utc>>,
        window_end: Option<DateTime<Utc>>,
    ) -> Vec<Occurrence> {
        self.expand_components(&ComponentKind::VEvent, window_start, window_end)
    }

    /// Expand all components of a specific kind (e.g. `VEvent`, `VTodo`, `VJournal`)
    /// within `[window_start, window_end)`.
    pub fn expand_components(
        &self,
        target_kind: &ComponentKind,
        window_start: Option<DateTime<Utc>>,
        window_end: Option<DateTime<Utc>>,
    ) -> Vec<Occurrence> {
        let matching: Vec<&IcalComponent> = self
            .components
            .iter()
            .filter(|c| &c.kind == target_kind)
            .collect();

        // Collect RECURRENCE-ID overrides keyed by UID.
        let mut overrides: Vec<(&str, RecurrenceOverride)> = Vec::new();
        for comp in &matching {
            if let (Some(uid), Some(rec_id), Some(start)) =
                (comp.uid(), comp.recurrence_id(), comp.dtstart())
            {
                let start_utc = start.to_utc();
                let end_utc = start_utc + comp.effective_duration();
                overrides.push((
                    uid,
                    RecurrenceOverride {
                        recurrence_id: rec_id.to_utc(),
                        start: start_utc,
                        end: end_utc,
                        cancelled: comp.is_cancelled(),
                        transparent: comp.is_transparent(),
                        tentative: comp.is_tentative(),
                    },
                ));
            }
        }

        let mut all_occurrences = Vec::new();
        let mut saw_master = false;

        for comp in &matching {
            if comp.recurrence_id().is_some() {
                continue;
            }
            saw_master = true;
            let Some(dtstart) = comp.dtstart() else {
                continue;
            };
            let duration = comp.effective_duration();
            let rule = comp.rrule().ok().flatten();
            let rdates = comp.rdates();
            let exdates = comp.exdates();
            let comp_uid = comp.uid().unwrap_or("");
            let comp_overrides: Vec<RecurrenceOverride> = overrides
                .iter()
                .filter(|(u, _)| *u == comp_uid)
                .map(|(_, ov)| ov.clone())
                .collect();

            all_occurrences.extend(expand_recurrence_set(
                dtstart,
                duration,
                rule.as_ref(),
                &rdates,
                &exdates,
                &comp_overrides,
                comp.is_cancelled(),
                comp.is_transparent(),
                comp.is_tentative(),
                window_start,
                window_end,
            ));
        }

        // Handle orphan override components (when a VCALENDAR only contains a RECURRENCE-ID instance).
        if !saw_master {
            for (_, ov) in overrides {
                if !ov.cancelled {
                    let in_start = window_start
                        .is_none_or(|ws| ov.end > ws || (ov.start == ov.end && ov.start >= ws));
                    let in_end = window_end.is_none_or(|we| ov.start < we);
                    if in_start && in_end {
                        all_occurrences.push(Occurrence {
                            start: ov.start,
                            end: ov.end,
                            cancelled: ov.cancelled,
                            transparent: ov.transparent,
                            tentative: ov.tentative,
                        });
                    }
                }
            }
        }

        all_occurrences.sort_by_key(|o| o.start);
        all_occurrences
    }

    /// Evaluate whether this `VCALENDAR` matches a CalDAV `calendar-query` component and
    /// RRULE-expanded time-range filter (RFC 4791 §9.9).
    pub fn matches_time_range(
        &self,
        component_filter: Option<&str>,
        start: Option<DateTime<Utc>>,
        end: Option<DateTime<Utc>>,
    ) -> bool {
        let target_kinds: Vec<ComponentKind> = match component_filter {
            Some(name) => vec![ComponentKind::from_name(name)],
            None => vec![
                ComponentKind::VEvent,
                ComponentKind::VTodo,
                ComponentKind::VJournal,
            ],
        };

        let matching_components: Vec<&IcalComponent> = self
            .components
            .iter()
            .filter(|c| target_kinds.contains(&c.kind))
            .collect();

        if matching_components.is_empty() {
            return false;
        }

        if start.is_none() && end.is_none() {
            return true;
        }

        for kind in target_kinds {
            if !self.expand_components(&kind, start, end).is_empty() {
                return true;
            }
        }
        false
    }

    /// Return all `ATTENDEE` values across the primary component (stripping any `mailto:` prefix
    /// is left to callers; raw values are returned).
    pub fn attendees(&self) -> Vec<&str> {
        self.primary_component()
            .map(|c| {
                c.properties_named("ATTENDEE")
                    .map(|p| p.value.as_str())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Return the `ORGANIZER` value on the primary component, if any.
    pub fn organizer(&self) -> Option<&str> {
        self.primary_component()
            .and_then(|c| c.property_value("ORGANIZER"))
    }
}
