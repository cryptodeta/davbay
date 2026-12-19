use chrono::{DateTime, Utc};

use crate::ical::calendar::{ComponentKind, ICalendar, IcalComponent};
use crate::ical::datetime::format_ical_utc;
use crate::ical::lines::ContentLine;

/// Free-busy classification per RFC 5545 §3.2.9.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusyType {
    Busy,
    BusyTentative,
}

impl BusyType {
    fn as_param(self) -> &'static str {
        match self {
            Self::Busy => "BUSY",
            Self::BusyTentative => "BUSY-TENTATIVE",
        }
    }
}

/// A merged busy interval within a requested free-busy window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusyInterval {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub kind: BusyType,
}

/// Compute merged busy intervals across one or more `ICalendar` objects for `[start, end)`.
///
/// Transparent (`TRANSP:TRANSPARENT`) and cancelled (`STATUS:CANCELLED`) events are excluded.
pub fn compute_busy_intervals(
    calendars: &[ICalendar],
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Vec<BusyInterval> {
    if end <= start {
        return Vec::new();
    }

    let mut raw: Vec<BusyInterval> = Vec::new();
    for cal in calendars {
        for occ in cal.expand_events(Some(start), Some(end)) {
            if occ.cancelled || occ.transparent {
                continue;
            }
            let clamped_start = occ.start.max(start);
            let clamped_end = occ.end.min(end);
            if clamped_end <= clamped_start {
                continue;
            }
            let kind = if occ.tentative {
                BusyType::BusyTentative
            } else {
                BusyType::Busy
            };
            raw.push(BusyInterval {
                start: clamped_start,
                end: clamped_end,
                kind,
            });
        }
    }

    raw.sort_by_key(|b| (b.start, b.end));

    // Merge overlapping or adjacent intervals of the same BusyType.
    let mut merged: Vec<BusyInterval> = Vec::new();
    for interval in raw {
        if let Some(last) = merged.last_mut() {
            if last.kind == interval.kind && interval.start <= last.end {
                if interval.end > last.end {
                    last.end = interval.end;
                }
                continue;
            }
        }
        merged.push(interval);
    }

    merged
}

/// Build an RFC 5545 `VCALENDAR` containing a `VFREEBUSY` component for `[start, end)`.
pub fn build_free_busy_calendar(
    calendars: &[ICalendar],
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    organizer: Option<&str>,
    attendee: Option<&str>,
    uid: Option<&str>,
) -> ICalendar {
    let intervals = compute_busy_intervals(calendars, start, end);
    let now = Utc::now();

    let mut fb_props = vec![
        ContentLine::new("DTSTAMP", format_ical_utc(now)),
        ContentLine::new("DTSTART", format_ical_utc(start)),
        ContentLine::new("DTEND", format_ical_utc(end)),
    ];
    if let Some(u) = uid {
        fb_props.push(ContentLine::new("UID", u));
    }
    if let Some(org) = organizer {
        fb_props.push(ContentLine::new("ORGANIZER", org));
    }
    if let Some(att) = attendee {
        fb_props.push(ContentLine::new("ATTENDEE", att));
    }

    for iv in intervals {
        let mut line = ContentLine::new(
            "FREEBUSY",
            format!("{}/{}", format_ical_utc(iv.start), format_ical_utc(iv.end)),
        );
        line.params
            .push(("FBTYPE".into(), iv.kind.as_param().into()));
        fb_props.push(line);
    }

    let vfreebusy = IcalComponent {
        kind: ComponentKind::VFreeBusy,
        properties: fb_props,
        subcomponents: Vec::new(),
    };

    ICalendar {
        properties: vec![
            ContentLine::new("VERSION", "2.0"),
            ContentLine::new("PRODID", "-//Mailox//davbay CalDAV//EN"),
        ],
        components: vec![vfreebusy],
    }
}
