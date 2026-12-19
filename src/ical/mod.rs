//! RFC 5545 iCalendar parser, serializer, RRULE recurrence engine, and `VFREEBUSY` calculator.

pub mod calendar;
pub mod datetime;
pub mod error;
pub mod freebusy;
pub mod lines;
pub mod rrule;

pub use calendar::{ComponentKind, ICalendar, IcalComponent, MAX_COMPONENT_DEPTH};
pub use datetime::{
    format_ical_utc, parse_ical_datetime, parse_ical_duration, parse_utc_offset_secs, resolve_tz,
    IcalDateTime, VTimezoneDef, VTimezoneMap, VTimezoneRule,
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

    #[test]
    fn expands_byhour_byminute_bysecond_byyearday_byweekno_and_bysetpos() {
        // BYHOUR + BYMINUTE + BYSECOND on DAILY
        let dt = IcalDateTime::parse("20260101T080000Z", None).unwrap();
        let rule_hms =
            RRule::parse("FREQ=DAILY;BYHOUR=9,14;BYMINUTE=30;BYSECOND=15;COUNT=4").unwrap();
        let occs_hms = rule_hms.expand(dt, None);
        assert_eq!(occs_hms.len(), 4);
        assert_eq!(
            occs_hms[0],
            Utc.with_ymd_and_hms(2026, 1, 1, 9, 30, 15).unwrap()
        );
        assert_eq!(
            occs_hms[1],
            Utc.with_ymd_and_hms(2026, 1, 1, 14, 30, 15).unwrap()
        );
        assert_eq!(
            occs_hms[2],
            Utc.with_ymd_and_hms(2026, 1, 2, 9, 30, 15).unwrap()
        );
        assert_eq!(
            occs_hms[3],
            Utc.with_ymd_and_hms(2026, 1, 2, 14, 30, 15).unwrap()
        );

        // BYYEARDAY positive (1 = Jan 1) and negative (-1 = Dec 31)
        let rule_yd = RRule::parse("FREQ=YEARLY;BYYEARDAY=1,-1;COUNT=4").unwrap();
        let occs_yd = rule_yd.expand(dt, None);
        assert_eq!(occs_yd.len(), 4);
        assert_eq!(
            occs_yd[0],
            Utc.with_ymd_and_hms(2026, 1, 1, 8, 0, 0).unwrap()
        );
        assert_eq!(
            occs_yd[1],
            Utc.with_ymd_and_hms(2026, 12, 31, 8, 0, 0).unwrap()
        );
        assert_eq!(
            occs_yd[2],
            Utc.with_ymd_and_hms(2027, 1, 1, 8, 0, 0).unwrap()
        );
        assert_eq!(
            occs_yd[3],
            Utc.with_ymd_and_hms(2027, 12, 31, 8, 0, 0).unwrap()
        );

        // BYWEEKNO (week 1 and week 20 Mondays)
        let dt_wk = IcalDateTime::parse("20260101T100000Z", None).unwrap();
        let rule_wn = RRule::parse("FREQ=YEARLY;BYWEEKNO=1,20;BYDAY=MO;COUNT=3").unwrap();
        let occs_wn = rule_wn.expand(dt_wk, None);
        assert_eq!(occs_wn.len(), 3);
        // 2026 ISO week 1 starts Mon 2025-12-29 (< dtstart), so first match is week 20 Mon 2026-05-11
        assert_eq!(
            occs_wn[0],
            Utc.with_ymd_and_hms(2026, 5, 11, 10, 0, 0).unwrap()
        );
        // 2027 ISO week 1 starts Mon 2027-01-04
        assert_eq!(
            occs_wn[1],
            Utc.with_ymd_and_hms(2027, 1, 4, 10, 0, 0).unwrap()
        );

        // BYSETPOS: last weekday of each month
        let rule_pos =
            RRule::parse("FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;COUNT=2").unwrap();
        let occs_pos = rule_pos.expand(dt, None);
        assert_eq!(occs_pos.len(), 2);
        // Jan 2026 last weekday is Fri Jan 30; Feb 2026 last weekday is Fri Feb 27
        assert_eq!(
            occs_pos[0],
            Utc.with_ymd_and_hms(2026, 1, 30, 8, 0, 0).unwrap()
        );
        assert_eq!(
            occs_pos[1],
            Utc.with_ymd_and_hms(2026, 2, 27, 8, 0, 0).unwrap()
        );

        // HOURLY with INTERVAL=3
        let rule_hr = RRule::parse("FREQ=HOURLY;INTERVAL=3;COUNT=3").unwrap();
        let occs_hr = rule_hr.expand(dt, None);
        assert_eq!(occs_hr.len(), 3);
        assert_eq!(
            occs_hr[1],
            Utc.with_ymd_and_hms(2026, 1, 1, 11, 0, 0).unwrap()
        );
        assert_eq!(
            occs_hr[2],
            Utc.with_ymd_and_hms(2026, 1, 1, 14, 0, 0).unwrap()
        );
    }

    #[test]
    fn expands_calendar_data_for_range_and_filters_vtodo_vjournal() {
        let raw = "BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//Mailox//Test//EN
BEGIN:VEVENT
UID:exp-1@mailox.local
DTSTART:20260302T100000Z
DTEND:20260302T110000Z
RRULE:FREQ=DAILY;COUNT=5
SUMMARY:Daily Sync
END:VEVENT
END:VCALENDAR
";
        let cal = ICalendar::parse(raw).unwrap();
        let expanded = cal.expand_for_range(
            Utc.with_ymd_and_hms(2026, 3, 3, 0, 0, 0).unwrap(),
            Utc.with_ymd_and_hms(2026, 3, 6, 0, 0, 0).unwrap(),
        );
        // Should contain 3 concrete VEVENT instances (Mar 3, Mar 4, Mar 5), no RRULE, each with RECURRENCE-ID.
        assert_eq!(expanded.components.len(), 3);
        for c in &expanded.components {
            assert!(c.property("RRULE").is_none());
            assert!(c.property("RECURRENCE-ID").is_some());
        }

        // VTODO with DUE only (no DTSTART)
        let todo_raw = "BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//Mailox//Test//EN
BEGIN:VTODO
UID:todo-1@mailox.local
DUE:20260410T170000Z
SUMMARY:Ship davbay
END:VTODO
END:VCALENDAR
";
        let todo_cal = ICalendar::parse(todo_raw).unwrap();
        assert!(todo_cal.matches_time_range(
            Some("VTODO"),
            Some(Utc.with_ymd_and_hms(2026, 4, 10, 0, 0, 0).unwrap()),
            Some(Utc.with_ymd_and_hms(2026, 4, 11, 0, 0, 0).unwrap()),
        ));
        assert!(!todo_cal.matches_time_range(
            Some("VTODO"),
            Some(Utc.with_ymd_and_hms(2026, 4, 12, 0, 0, 0).unwrap()),
            Some(Utc.with_ymd_and_hms(2026, 4, 13, 0, 0, 0).unwrap()),
        ));

        // VJOURNAL with DTSTART
        let journal_raw = "BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//Mailox//Test//EN
BEGIN:VJOURNAL
UID:j-1@mailox.local
DTSTART:20260501T090000Z
SUMMARY:Release Notes
END:VJOURNAL
END:VCALENDAR
";
        let journal_cal = ICalendar::parse(journal_raw).unwrap();
        assert!(journal_cal.matches_time_range(
            Some("VJOURNAL"),
            Some(Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap()),
            Some(Utc.with_ymd_and_hms(2026, 5, 2, 0, 0, 0).unwrap()),
        ));
    }

    #[test]
    fn custom_vtimezone_dst_and_exdate_rdate_recurrence_id_expand_and_limit() {
        // Custom non-IANA VTIMEZONE with DST rules:
        // STANDARD: -0500 (1st Sunday of Nov at 02:00)
        // DAYLIGHT: -0400 (2nd Sunday of Mar at 02:00 -> in 2026, Mar 8)
        let raw = concat!(
            "BEGIN:VCALENDAR\r\n",
            "VERSION:2.0\r\n",
            "PRODID:-//Mailox//Phase5//EN\r\n",
            "BEGIN:VTIMEZONE\r\n",
            "TZID:X-Mailox-Custom-East\r\n",
            "BEGIN:STANDARD\r\n",
            "DTSTART:19701101T020000\r\n",
            "RRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU\r\n",
            "TZOFFSETFROM:-0400\r\n",
            "TZOFFSETTO:-0500\r\n",
            "END:STANDARD\r\n",
            "BEGIN:DAYLIGHT\r\n",
            "DTSTART:19700308T020000\r\n",
            "RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU\r\n",
            "TZOFFSETFROM:-0500\r\n",
            "TZOFFSETTO:-0400\r\n",
            "END:DAYLIGHT\r\n",
            "END:VTIMEZONE\r\n",
            "BEGIN:VEVENT\r\n",
            "UID:dst-custom@mailox.local\r\n",
            "DTSTART;TZID=X-Mailox-Custom-East:20260301T090000\r\n",
            "DTEND;TZID=X-Mailox-Custom-East:20260301T100000\r\n",
            "RRULE:FREQ=WEEKLY;COUNT=4\r\n",
            "EXDATE;TZID=X-Mailox-Custom-East:20260315T090000\r\n",
            "RDATE;TZID=X-Mailox-Custom-East:20260325T090000\r\n",
            "SUMMARY:Weekly Sync\r\n",
            "END:VEVENT\r\n",
            "BEGIN:VEVENT\r\n",
            "UID:dst-custom@mailox.local\r\n",
            "RECURRENCE-ID;TZID=X-Mailox-Custom-East:20260322T090000\r\n",
            "DTSTART;TZID=X-Mailox-Custom-East:20260322T110000\r\n",
            "DTEND;TZID=X-Mailox-Custom-East:20260322T120000\r\n",
            "SUMMARY:Weekly Sync (Moved to 11am)\r\n",
            "END:VEVENT\r\n",
            "END:VCALENDAR\r\n"
        );

        let cal = ICalendar::parse(raw).expect("parse custom VTIMEZONE calendar");
        let start = Utc.with_ymd_and_hms(2026, 3, 1, 0, 0, 0).unwrap();
        let end = Utc.with_ymd_and_hms(2026, 4, 1, 0, 0, 0).unwrap();

        let expanded = cal.expand_for_range(start, end);
        // Expected 4 occurrences:
        // 1) Mar 1 09:00 EST (-0500) -> 14:00Z
        // 2) Mar 8 09:00 EDT (-0400) -> 13:00Z (DST transition at 02:00!)
        // (Mar 15 excluded by EXDATE)
        // 3) Mar 22 moved to 11:00 EDT (-0400) -> 15:00Z, RECURRENCE-ID 20260322T130000Z, updated summary
        // 4) Mar 25 09:00 EDT (-0400) -> 13:00Z (added by RDATE)
        assert_eq!(expanded.components.len(), 4);
        assert_eq!(
            expanded.components[0].property_value("DTSTART"),
            Some("20260301T140000Z")
        );
        assert_eq!(
            expanded.components[1].property_value("DTSTART"),
            Some("20260308T130000Z")
        );
        assert_eq!(
            expanded.components[2].property_value("DTSTART"),
            Some("20260322T150000Z")
        );
        assert_eq!(
            expanded.components[2].property_value("RECURRENCE-ID"),
            Some("20260322T130000Z")
        );
        assert_eq!(
            expanded.components[2].summary(),
            Some("Weekly Sync (Moved to 11am)")
        );
        assert_eq!(
            expanded.components[3].property_value("DTSTART"),
            Some("20260325T130000Z")
        );

        // limit_recurrence_set for [Mar 1, Mar 20) keeps VTIMEZONE + master, drops Mar 22 override
        let limited = cal.limit_recurrence_set(
            Utc.with_ymd_and_hms(2026, 3, 1, 0, 0, 0).unwrap(),
            Utc.with_ymd_and_hms(2026, 3, 20, 0, 0, 0).unwrap(),
        );
        assert_eq!(limited.components.len(), 2); // VTIMEZONE + master VEVENT
    }

    #[test]
    fn adversarial_malformed_ical_corpus_never_panics() {
        let mut deep_nesting = String::from("BEGIN:VCALENDAR\r\n");
        for _ in 0..=MAX_COMPONENT_DEPTH + 5 {
            deep_nesting.push_str("BEGIN:VEVENT\r\n");
        }
        for _ in 0..=MAX_COMPONENT_DEPTH + 5 {
            deep_nesting.push_str("END:VEVENT\r\n");
        }
        deep_nesting.push_str("END:VCALENDAR\r\n");
        assert!(ICalendar::parse(&deep_nesting).is_err());

        // Non-ASCII BYDAY must return Err without panicking on UTF-8 slice boundary
        assert!(RRule::parse("FREQ=WEEKLY;BYDAY=🎉").is_err());
        assert!(RRule::parse("FREQ=WEEKLY;BYDAY=é").is_err());
        assert!(RRule::parse("FREQ=DAILY;INTERVAL=0").is_err());
        assert!(RRule::parse("FREQ=DAILY;COUNT=99999999999999999999").is_err());

        let corpus = [
            "",
            "\r\n\r\n",
            "BEGIN:VCALENDAR\r\n",
            "BEGIN:VCALENDAR\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
            "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:not-a-date\r\nRRULE:FREQ=DAILY;BYDAY=🔥\r\nEXDATE;VALUE=DATE:bad\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
            "BEGIN:VCALENDAR\r\nBEGIN:VTIMEZONE\r\nTZID:Bad\r\nBEGIN:STANDARD\r\nDTSTART:bad\r\nTZOFFSETTO:+9999\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\nEND:VCALENDAR\r\n",
            "BEGIN:VCALENDAR\0\r\nSUMMARY;PARAM=\"unterminated:val\r\nEND:VCALENDAR\r\n",
        ];
        for sample in corpus {
            if let Ok(cal) = ICalendar::parse(sample) {
                let _ = cal.expand_events(None, None);
                let _ = cal.expand_for_range(
                    Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap(),
                    Utc.with_ymd_and_hms(2026, 12, 31, 0, 0, 0).unwrap(),
                );
                let _ = cal.to_ical_string();
            }
        }
    }
}
