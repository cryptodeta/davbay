use std::collections::{BTreeMap, HashSet};

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, Utc};

use crate::ical::datetime::{
    parse_ical_duration, parse_utc_offset_secs, IcalDateTime, VTimezoneDef, VTimezoneMap,
    VTimezoneRule,
};
use crate::ical::error::IcalError;
use crate::ical::lines::{parse_content_lines, ContentLine};
use crate::ical::rrule::{expand_recurrence_set_with_vtz, Occurrence, RRule, RecurrenceOverride};

/// Maximum allowed nesting depth for `BEGIN:...` iCalendar components.
pub const MAX_COMPONENT_DEPTH: usize = 32;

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

    /// Parse a named date/date-time property with timezone awareness.
    pub fn datetime_prop(&self, name: &str) -> Option<IcalDateTime> {
        let prop = self.property(name)?;
        IcalDateTime::parse(&prop.value, prop.param("TZID")).ok()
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

    /// Resolve a named date/date-time property to UTC using `vtz_map` for custom `VTIMEZONE` `TZID`s.
    pub fn datetime_prop_utc(&self, name: &str, vtz_map: &VTimezoneMap) -> Option<DateTime<Utc>> {
        let prop = self.property(name)?;
        let tzid = prop.param("TZID");
        let dt = IcalDateTime::parse(&prop.value, tzid).ok()?;
        let vtz = tzid.and_then(|id| vtz_map.get(id.trim().trim_matches('"')));
        Some(dt.to_utc_with_vtz(vtz))
    }

    /// Resolve `DTSTART` with its optional custom `VTIMEZONE` reference.
    pub fn dtstart_with_vtz<'a>(
        &self,
        vtz_map: &'a VTimezoneMap,
    ) -> Option<(IcalDateTime, Option<&'a VTimezoneDef>)> {
        let prop = self.property("DTSTART")?;
        let tzid = prop.param("TZID");
        let dt = IcalDateTime::parse(&prop.value, tzid).ok()?;
        let vtz = tzid.and_then(|id| vtz_map.get(id.trim().trim_matches('"')));
        Some((dt, vtz))
    }

    /// Compute effective duration using `vtz_map` for `VTIMEZONE`-aware `DTSTART`/`DTEND`.
    pub fn effective_duration_with_vtz(&self, vtz_map: &VTimezoneMap) -> Duration {
        let Some((start, vtz)) = self.dtstart_with_vtz(vtz_map) else {
            return Duration::zero();
        };
        let start_utc = start.to_utc_with_vtz(vtz);
        if let Some(end_utc) = self
            .datetime_prop_utc("DTEND", vtz_map)
            .or_else(|| self.datetime_prop_utc("DUE", vtz_map))
        {
            let diff = end_utc - start_utc;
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

    /// Parse all `RDATE` values using `vtz_map` for custom `VTIMEZONE` `TZID`s.
    pub fn rdates_with_vtz(&self, vtz_map: &VTimezoneMap) -> Vec<DateTime<Utc>> {
        let mut out = Vec::new();
        for prop in self.properties_named("RDATE") {
            let tzid = prop.param("TZID");
            let vtz = tzid.and_then(|id| vtz_map.get(id.trim().trim_matches('"')));
            for item in prop.value.split(',').filter(|s| !s.trim().is_empty()) {
                let start_part = item.split('/').next().unwrap_or(item);
                if let Ok(dt) = IcalDateTime::parse(start_part, tzid) {
                    out.push(dt.to_utc_with_vtz(vtz));
                }
            }
        }
        out
    }

    /// Parse all `EXDATE` values into exact UTC instants and date-only exclusions (`VALUE=DATE`),
    /// applying `vtz_map` for custom `VTIMEZONE` `TZID`s.
    pub fn exdates_with_vtz(
        &self,
        vtz_map: &VTimezoneMap,
    ) -> (Vec<DateTime<Utc>>, HashSet<NaiveDate>) {
        let mut instants = Vec::new();
        let mut dates = HashSet::new();
        for prop in self.properties_named("EXDATE") {
            let tzid = prop.param("TZID");
            let vtz = tzid.and_then(|id| vtz_map.get(id.trim().trim_matches('"')));
            for item in prop.value.split(',').filter(|s| !s.trim().is_empty()) {
                if let Ok(dt) = IcalDateTime::parse(item, tzid) {
                    if let IcalDateTime::Date(d) = dt {
                        dates.insert(d);
                    }
                    instants.push(dt.to_utc_with_vtz(vtz));
                }
            }
        }
        (instants, dates)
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
                if stack.len() >= MAX_COMPONENT_DEPTH {
                    return Err(IcalError::UnclosedComponent(format!(
                        "component nesting depth exceeds maximum ({MAX_COMPONENT_DEPTH})"
                    )));
                }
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

    /// Extract all `VTIMEZONE` definitions declared in this `VCALENDAR` for DST-aware `TZID` resolution.
    pub fn vtimezone_map(&self) -> VTimezoneMap {
        let mut map = VTimezoneMap::new();
        for comp in &self.components {
            if comp.kind != ComponentKind::VTimezone {
                continue;
            }
            let Some(tzid) = comp.property_value("TZID") else {
                continue;
            };
            let tzid_clean = tzid.trim().trim_matches('"').to_owned();
            let mut rules = Vec::new();
            for sub in &comp.subcomponents {
                let is_daylight = match sub.kind {
                    ComponentKind::Standard => false,
                    ComponentKind::Daylight => true,
                    _ => continue,
                };
                let Some(dtstart_raw) = sub.property_value("DTSTART") else {
                    continue;
                };
                let Ok(dtstart) = NaiveDateTime::parse_from_str(
                    dtstart_raw.trim().trim_end_matches('Z'),
                    "%Y%m%dT%H%M%S",
                ) else {
                    continue;
                };
                let Some(offset_to_secs) = sub
                    .property_value("TZOFFSETTO")
                    .and_then(parse_utc_offset_secs)
                else {
                    continue;
                };
                let offset_from_secs = sub
                    .property_value("TZOFFSETFROM")
                    .and_then(parse_utc_offset_secs)
                    .unwrap_or(offset_to_secs);
                let rrule = sub.property_value("RRULE").map(ToOwned::to_owned);
                let mut rdates = Vec::new();
                for prop in sub.properties_named("RDATE") {
                    for item in prop.value.split(',').filter(|s| !s.trim().is_empty()) {
                        if let Ok(rd) = NaiveDateTime::parse_from_str(
                            item.trim().trim_end_matches('Z'),
                            "%Y%m%dT%H%M%S",
                        ) {
                            rdates.push(rd);
                        }
                    }
                }
                rules.push(VTimezoneRule {
                    is_daylight,
                    dtstart,
                    offset_from_secs,
                    offset_to_secs,
                    rrule,
                    rdates,
                });
            }
            map.insert(
                tzid_clean.clone(),
                VTimezoneDef {
                    tzid: tzid_clean,
                    rules,
                },
            );
        }
        map
    }

    /// Return the UTC `DTSTART` of the primary component.
    pub fn dtstart_utc(&self) -> Option<DateTime<Utc>> {
        let vtz_map = self.vtimezone_map();
        self.primary_component()
            .and_then(|c| c.datetime_prop_utc("DTSTART", &vtz_map))
    }

    /// Return the UTC `DTEND` (or `DTSTART + duration`) of the primary component.
    pub fn dtend_utc(&self) -> Option<DateTime<Utc>> {
        let vtz_map = self.vtimezone_map();
        let comp = self.primary_component()?;
        let start = comp.datetime_prop_utc("DTSTART", &vtz_map)?;
        Some(start + comp.effective_duration_with_vtz(&vtz_map))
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
        let vtz_map = self.vtimezone_map();
        let matching: Vec<&IcalComponent> = self
            .components
            .iter()
            .filter(|c| &c.kind == target_kind)
            .collect();

        // Collect RECURRENCE-ID overrides keyed by UID.
        let mut overrides: Vec<(&str, RecurrenceOverride)> = Vec::new();
        for comp in &matching {
            if let (Some(uid), Some(rec_utc), Some(start_utc)) = (
                comp.uid(),
                comp.datetime_prop_utc("RECURRENCE-ID", &vtz_map),
                comp.datetime_prop_utc("DTSTART", &vtz_map),
            ) {
                let end_utc = start_utc + comp.effective_duration_with_vtz(&vtz_map);
                overrides.push((
                    uid,
                    RecurrenceOverride {
                        recurrence_id: rec_utc,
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
            let anchor = comp.dtstart_with_vtz(&vtz_map).or_else(|| {
                if comp.kind == ComponentKind::VTodo {
                    for name in ["DUE", "COMPLETED", "CREATED"] {
                        if let Some(prop) = comp.property(name) {
                            let tzid = prop.param("TZID");
                            if let Ok(dt) = IcalDateTime::parse(&prop.value, tzid) {
                                let vtz =
                                    tzid.and_then(|id| vtz_map.get(id.trim().trim_matches('"')));
                                return Some((dt, vtz));
                            }
                        }
                    }
                    None
                } else {
                    None
                }
            });
            let Some((dtstart, vtz)) = anchor else {
                continue;
            };
            let duration = comp.effective_duration_with_vtz(&vtz_map);
            let rule = comp.rrule().ok().flatten();
            let rdates = comp.rdates_with_vtz(&vtz_map);
            let (exdates, exdate_dates) = comp.exdates_with_vtz(&vtz_map);
            let comp_uid = comp.uid().unwrap_or("");
            let comp_overrides: Vec<RecurrenceOverride> = overrides
                .iter()
                .filter(|(u, _)| *u == comp_uid)
                .map(|(_, ov)| ov.clone())
                .collect();

            let rules: Vec<RRule> = rule.into_iter().collect();
            all_occurrences.extend(expand_recurrence_set_with_vtz(
                dtstart,
                vtz,
                duration,
                &rules,
                &rdates,
                &exdates,
                &exdate_dates,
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
                            recurrence_id: Some(ov.recurrence_id),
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

    /// Expand recurring components into standalone UTC instances intersecting `[start, end)`
    /// per RFC 4791 §9.6.5 (`<C:expand start="..." end="..."/>`).
    ///
    /// Strips `VTIMEZONE`, `RRULE`, `RDATE`, and `EXDATE`, resolves custom `VTIMEZONE` DST offsets,
    /// applies `EXDATE`, `RDATE`, and `RECURRENCE-ID` overrides (including standalone overrides),
    /// and emits each occurrence with UTC `DTSTART` / `DTEND` and `RECURRENCE-ID`.
    #[must_use]
    pub fn expand_for_range(&self, start: DateTime<Utc>, end: DateTime<Utc>) -> Self {
        let vtz_map = self.vtimezone_map();
        let mut out_components = Vec::new();

        for kind in [
            ComponentKind::VEvent,
            ComponentKind::VTodo,
            ComponentKind::VJournal,
        ] {
            let matching: Vec<&IcalComponent> =
                self.components.iter().filter(|c| c.kind == kind).collect();
            if matching.is_empty() {
                continue;
            }

            let mut override_by_rec_id: BTreeMap<DateTime<Utc>, &IcalComponent> = BTreeMap::new();
            for comp in &matching {
                if let Some(rec_utc) = comp.datetime_prop_utc("RECURRENCE-ID", &vtz_map) {
                    override_by_rec_id.insert(rec_utc, comp);
                }
            }

            let masters: Vec<&IcalComponent> = matching
                .iter()
                .copied()
                .filter(|c| c.recurrence_id().is_none())
                .collect();

            let occs = self.expand_components(&kind, Some(start), Some(end));

            if masters.is_empty() {
                // Standalone RECURRENCE-ID override(s) with no master component.
                for occ in occs {
                    if occ.cancelled {
                        continue;
                    }
                    let Some(rec_id) = occ.recurrence_id else {
                        continue;
                    };
                    let Some(base) = override_by_rec_id.get(&rec_id).copied() else {
                        continue;
                    };
                    out_components.push(build_expanded_component(&kind, base, &occ, true));
                }
                continue;
            }

            let default_master = masters[0];
            let is_recurring = default_master.property("RRULE").is_some()
                || default_master.property("RDATE").is_some()
                || !override_by_rec_id.is_empty();

            for occ in occs {
                if occ.cancelled {
                    continue;
                }
                let base = occ
                    .recurrence_id
                    .and_then(|rid| override_by_rec_id.get(&rid).copied())
                    .unwrap_or(default_master);
                out_components.push(build_expanded_component(&kind, base, &occ, is_recurring));
            }
        }

        Self {
            properties: self.properties.clone(),
            components: out_components,
        }
    }

    /// Limit overridden recurrence instances to those intersecting `[start, end)`
    /// per RFC 4791 §9.6.6 (`<C:limit-recurrence-set start="..." end="..."/>`).
    #[must_use]
    pub fn limit_recurrence_set(&self, start: DateTime<Utc>, end: DateTime<Utc>) -> Self {
        let vtz_map = self.vtimezone_map();
        let components = self
            .components
            .iter()
            .filter(|comp| {
                let Some(rec_utc) = comp.datetime_prop_utc("RECURRENCE-ID", &vtz_map) else {
                    return true;
                };
                let occ_start = comp
                    .datetime_prop_utc("DTSTART", &vtz_map)
                    .unwrap_or(rec_utc);
                let occ_end = occ_start + comp.effective_duration_with_vtz(&vtz_map);
                let intersects_occ = occ_start < end
                    && (occ_end > start || (occ_start == occ_end && occ_start >= start));
                let intersects_rec = rec_utc >= start && rec_utc < end;
                intersects_occ || intersects_rec
            })
            .cloned()
            .collect();

        Self {
            properties: self.properties.clone(),
            components,
        }
    }

    /// Clone this calendar with a specific top-level iTIP `METHOD` property (e.g. `REQUEST`, `REPLY`, `CANCEL`).
    #[must_use]
    pub fn with_method(&self, method: &str) -> Self {
        let mut props: Vec<ContentLine> = self
            .properties
            .iter()
            .filter(|p| !p.name.eq_ignore_ascii_case("METHOD"))
            .cloned()
            .collect();
        props.push(ContentLine {
            name: "METHOD".into(),
            params: Vec::new(),
            value: method.to_ascii_uppercase(),
        });
        Self {
            properties: props,
            components: self.components.clone(),
        }
    }

    /// Extract an attendee's `PARTSTAT` parameter (e.g. `ACCEPTED`, `DECLINED`, `TENTATIVE`)
    /// from the primary component for the given email (case-insensitive, with or without `mailto:`).
    pub fn attendee_partstat(&self, email: &str) -> Option<String> {
        let target = email
            .trim()
            .trim_start_matches("mailto:")
            .trim_start_matches("MAILTO:");
        let comp = self.primary_component()?;
        for prop in comp.properties_named("ATTENDEE") {
            let addr = prop
                .value
                .trim()
                .trim_start_matches("mailto:")
                .trim_start_matches("MAILTO:");
            if addr.eq_ignore_ascii_case(target) {
                if let Some(ps) = prop.param("PARTSTAT") {
                    return Some(ps.to_ascii_uppercase());
                }
            }
        }
        None
    }

    /// Update an attendee's `PARTSTAT` parameter in-place across all matching `ATTENDEE` lines
    /// in primary components. Returns `true` if at least one attendee entry was updated.
    pub fn update_attendee_partstat(&mut self, email: &str, partstat: &str) -> bool {
        let target = email
            .trim()
            .trim_start_matches("mailto:")
            .trim_start_matches("MAILTO:");
        let mut updated = false;
        for comp in &mut self.components {
            if !matches!(
                comp.kind,
                ComponentKind::VEvent | ComponentKind::VTodo | ComponentKind::VJournal
            ) {
                continue;
            }
            for prop in &mut comp.properties {
                if !prop.name.eq_ignore_ascii_case("ATTENDEE") {
                    continue;
                }
                let addr = prop
                    .value
                    .trim()
                    .trim_start_matches("mailto:")
                    .trim_start_matches("MAILTO:");
                if addr.eq_ignore_ascii_case(target) {
                    if let Some((_, val)) = prop
                        .params
                        .iter_mut()
                        .find(|(k, _)| k.eq_ignore_ascii_case("PARTSTAT"))
                    {
                        *val = partstat.to_ascii_uppercase();
                    } else {
                        prop.params
                            .push(("PARTSTAT".into(), partstat.to_ascii_uppercase()));
                    }
                    updated = true;
                }
            }
        }
        updated
    }
}

fn build_expanded_component(
    kind: &ComponentKind,
    base: &IcalComponent,
    occ: &Occurrence,
    is_recurring: bool,
) -> IcalComponent {
    let mut props: Vec<ContentLine> = base
        .properties
        .iter()
        .filter(|p| {
            !matches!(
                p.name.as_str(),
                "RRULE" | "RDATE" | "EXDATE" | "DTSTART" | "DTEND" | "DURATION" | "RECURRENCE-ID"
            )
        })
        .cloned()
        .collect();

    props.push(ContentLine {
        name: "DTSTART".into(),
        params: Vec::new(),
        value: crate::ical::datetime::format_ical_utc(occ.start),
    });
    if *kind == ComponentKind::VEvent {
        props.push(ContentLine {
            name: "DTEND".into(),
            params: Vec::new(),
            value: crate::ical::datetime::format_ical_utc(occ.end),
        });
    } else if *kind == ComponentKind::VTodo && occ.end > occ.start {
        props.push(ContentLine {
            name: "DUE".into(),
            params: Vec::new(),
            value: crate::ical::datetime::format_ical_utc(occ.end),
        });
    }
    if is_recurring {
        let rec_val = occ.recurrence_id.unwrap_or(occ.start);
        props.push(ContentLine {
            name: "RECURRENCE-ID".into(),
            params: Vec::new(),
            value: crate::ical::datetime::format_ical_utc(rec_val),
        });
    }

    IcalComponent {
        kind: kind.clone(),
        properties: props,
        subcomponents: base.subcomponents.clone(),
    }
}
