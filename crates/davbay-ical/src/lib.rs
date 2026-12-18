//! RFC 5545 iCalendar parser, serializer, RRULE recurrence engine, and `VFREEBUSY` calculator.

pub mod calendar;
pub mod datetime;
pub mod error;
pub mod freebusy;
pub mod lines;
pub mod rrule;

pub use calendar::{ComponentKind, ICalendar, IcalComponent};
pub use datetime::{
    format_ical_utc, parse_ical_datetime, parse_ical_duration, resolve_tz, IcalDateTime,
};
pub use error::IcalError;
pub use freebusy::{build_free_busy_calendar, compute_busy_intervals, BusyInterval, BusyType};
pub use lines::{fold_line, parse_content_lines, ContentLine};
pub use rrule::{expand_recurrence_set, ByDay, Frequency, Occurrence, RRule, RecurrenceOverride};

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Utc};

    use super::*;

    #[test]
    fn unfolds_and_folds_at_75_octets_with_nested_components() {
        let raw = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Mailox//Test//EN\r\nBEGIN:VTIMEZONE\r\nTZID:America/New_York\r\nBEGIN:STANDARD\r\nDTSTART:19701101T020000\r\nTZOFFSETFROM:-0400\r\nTZOFFSETTO:-0500\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\nBEGIN:VEVENT\r\nUID:nested-1@mailox.local\r\nDTSTART;TZID=America/New_York:20261218T090000\r\nDTEND;TZID=America/New_York:20261218T100000\r\nSUMMARY:Very long summary line that exceeds seventy five octets so we verify folding\r\n  and unfolding cleanly across boundaries\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT15M\r\nDESCRIPTION:Reminder\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

        let cal = ICalendar::parse(raw).expect("valid ical");
        assert_eq!(cal.uid(), Some("nested-1@mailox.local"));
        assert_eq!(cal.components.len(), 2);
        let vevent = cal.primary_component().expect("vevent");
        assert_eq!(vevent.subcomponents.len(), 1);
        assert_eq!(vevent.subcomponents[0].kind, ComponentKind::VAlarm);
        assert!(vevent
            .summary()
            .expect("summary")
            .contains("seventy five octets so we verify folding and unfolding"));

        let serialized = cal.to_ical_string();
        for line in serialized.split("\r\n") {
            assert!(
                line.len() <= 75,
                "folded line exceeded 75 octets ({}): {}",
                line.len(),
                line
            );
        }
        let reparsed = ICalendar::parse(&serialized).expect("round-trip parse");
        assert_eq!(reparsed.summary(), cal.summary());
    }

    #[test]
    fn expands_weekly_rrule_with_byday_count_and_exdate() {
        // 2026-01-05 is a Monday.
        let raw = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Mailox//Test//EN\r\nBEGIN:VEVENT\r\nUID:weekly-1@mailox.local\r\nDTSTART:20260105T100000Z\r\nDTEND:20260105T110000Z\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,WE;COUNT=6\r\nEXDATE:20260112T100000Z\r\nSUMMARY:Standup\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

        let cal = ICalendar::parse(raw).expect("parse");
        let occs = cal.expand_events(
            Some(Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap()),
            Some(Utc.with_ymd_and_hms(2026, 2, 1, 0, 0, 0).unwrap()),
        );
        // 6 occurrences: Jan 5 (Mo), Jan 7 (We), Jan 12 (Mo - excluded!), Jan 14 (We), Jan 19 (Mo), Jan 21 (We)
        assert_eq!(occs.len(), 5);
        let days: Vec<u32> = occs
            .iter()
            .map(|o| chrono::Datelike::day(&o.start))
            .collect();
        assert_eq!(days, vec![5, 7, 14, 19, 21]);

        // Excluded Monday Jan 12 window should NOT match.
        assert!(!cal.matches_time_range(
            Some("VEVENT"),
            Some(Utc.with_ymd_and_hms(2026, 1, 12, 0, 0, 0).unwrap()),
            Some(Utc.with_ymd_and_hms(2026, 1, 13, 0, 0, 0).unwrap()),
        ));
        // Jan 19 window SHOULD match.
        assert!(cal.matches_time_range(
            Some("VEVENT"),
            Some(Utc.with_ymd_and_hms(2026, 1, 19, 0, 0, 0).unwrap()),
            Some(Utc.with_ymd_and_hms(2026, 1, 20, 0, 0, 0).unwrap()),
        ));
    }

    #[test]
    fn expands_monthly_ordinal_byday_and_negative_bymonthday() {
        let dtstart = IcalDateTime::parse("20260101T090000Z", None).unwrap();

        // 2nd Monday of each month, 3 times: Jan 12, Feb 9, Mar 9
        let rule = RRule::parse("FREQ=MONTHLY;BYDAY=2MO;COUNT=3").unwrap();
        let occs = rule.expand(dtstart, None);
        assert_eq!(occs.len(), 3);
        assert_eq!(occs[0], Utc.with_ymd_and_hms(2026, 1, 12, 9, 0, 0).unwrap());
        assert_eq!(occs[1], Utc.with_ymd_and_hms(2026, 2, 9, 9, 0, 0).unwrap());
        assert_eq!(occs[2], Utc.with_ymd_and_hms(2026, 3, 9, 9, 0, 0).unwrap());

        // Last Friday of each month (-1FR), 2 times: Jan 30, Feb 27
        let last_fri = RRule::parse("FREQ=MONTHLY;BYDAY=-1FR;COUNT=2").unwrap();
        let occs2 = last_fri.expand(dtstart, None);
        assert_eq!(occs2.len(), 2);
        assert_eq!(
            occs2[0],
            Utc.with_ymd_and_hms(2026, 1, 30, 9, 0, 0).unwrap()
        );
        assert_eq!(
            occs2[1],
            Utc.with_ymd_and_hms(2026, 2, 27, 9, 0, 0).unwrap()
        );

        // Last day of each month (BYMONTHDAY=-1): Jan 31, Feb 28
        let last_day = RRule::parse("FREQ=MONTHLY;BYMONTHDAY=-1;COUNT=2").unwrap();
        let occs3 = last_day.expand(dtstart, None);
        assert_eq!(
            occs3[0],
            Utc.with_ymd_and_hms(2026, 1, 31, 9, 0, 0).unwrap()
        );
        assert_eq!(
            occs3[1],
            Utc.with_ymd_and_hms(2026, 2, 28, 9, 0, 0).unwrap()
        );
    }

    #[test]
    fn expands_yearly_and_rdate_and_recurrence_id_override() {
        let raw = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Mailox//Test//EN\r\nBEGIN:VEVENT\r\nUID:ov-1@mailox.local\r\nDTSTART:20260301T100000Z\r\nDTEND:20260301T110000Z\r\nRRULE:FREQ=DAILY;COUNT=3\r\nRDATE:20260305T100000Z\r\nSUMMARY:Daily\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:ov-1@mailox.local\r\nRECURRENCE-ID:20260302T100000Z\r\nDTSTART:20260302T150000Z\r\nDTEND:20260302T160000Z\r\nSUMMARY:Daily (moved to afternoon)\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

        let cal = ICalendar::parse(raw).unwrap();
        let occs = cal.expand_events(
            Some(Utc.with_ymd_and_hms(2026, 3, 1, 0, 0, 0).unwrap()),
            Some(Utc.with_ymd_and_hms(2026, 3, 10, 0, 0, 0).unwrap()),
        );
        // Mar 1 10:00, Mar 2 15:00 (overridden), Mar 3 10:00, Mar 5 10:00 (RDATE)
        assert_eq!(occs.len(), 4);
        assert_eq!(
            occs[1].start,
            Utc.with_ymd_and_hms(2026, 3, 2, 15, 0, 0).unwrap()
        );
        assert_eq!(
            occs[3].start,
            Utc.with_ymd_and_hms(2026, 3, 5, 10, 0, 0).unwrap()
        );
    }

    #[test]
    fn timezone_dst_preserves_wall_clock_time() {
        // US DST starts on Sunday 2026-03-08 (EST -05:00 -> EDT -04:00)
        let dtstart = IcalDateTime::parse("20260307T090000", Some("America/New_York")).unwrap();
        let rule = RRule::parse("FREQ=DAILY;COUNT=3").unwrap();
        let occs = rule.expand(dtstart, None);
        assert_eq!(occs.len(), 3);
        // Mar 7 09:00 EST = 14:00 UTC
        assert_eq!(occs[0], Utc.with_ymd_and_hms(2026, 3, 7, 14, 0, 0).unwrap());
        // Mar 8 09:00 EDT = 13:00 UTC
        assert_eq!(occs[1], Utc.with_ymd_and_hms(2026, 3, 8, 13, 0, 0).unwrap());
        // Mar 9 09:00 EDT = 13:00 UTC
        assert_eq!(occs[2], Utc.with_ymd_and_hms(2026, 3, 9, 13, 0, 0).unwrap());
    }

    #[test]
    fn computes_free_busy_merges_overlapping_and_skips_transparent() {
        let cal1 = ICalendar::parse(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:a\r\nDTSTART:20260501T090000Z\r\nDTEND:20260501T103000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        )
        .unwrap();
        let cal2 = ICalendar::parse(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:b\r\nDTSTART:20260501T100000Z\r\nDTEND:20260501T110000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:c\r\nDTSTART:20260501T120000Z\r\nDTEND:20260501T130000Z\r\nTRANSP:TRANSPARENT\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        )
        .unwrap();

        let start = Utc.with_ymd_and_hms(2026, 5, 1, 8, 0, 0).unwrap();
        let end = Utc.with_ymd_and_hms(2026, 5, 1, 18, 0, 0).unwrap();
        let intervals = compute_busy_intervals(&[cal1.clone(), cal2.clone()], start, end);
        assert_eq!(intervals.len(), 1);
        assert_eq!(
            intervals[0].start,
            Utc.with_ymd_and_hms(2026, 5, 1, 9, 0, 0).unwrap()
        );
        assert_eq!(
            intervals[0].end,
            Utc.with_ymd_and_hms(2026, 5, 1, 11, 0, 0).unwrap()
        );

        let fb = build_free_busy_calendar(
            &[cal1, cal2],
            start,
            end,
            Some("mailto:alice@example.com"),
            Some("mailto:bob@example.com"),
            Some("fb-1"),
        );
        let text = fb.to_ical_string();
        assert!(text.contains("BEGIN:VFREEBUSY"));
        assert!(text.contains("FREEBUSY;FBTYPE=BUSY:20260501T090000Z/20260501T110000Z"));
    }
}
