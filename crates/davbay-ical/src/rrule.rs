use std::collections::{BTreeMap, HashSet};
use std::fmt;

use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc, Weekday};

use crate::datetime::{format_ical_utc, IcalDateTime};
use crate::error::IcalError;

/// Maximum number of RRULE expansion steps to protect against pathological rules.
const MAX_EXPANSION_ITERATIONS: usize = 50_000;

/// Recurrence frequency (RFC 5545 §3.3.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Frequency {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

impl Frequency {
    fn as_str(self) -> &'static str {
        match self {
            Self::Daily => "DAILY",
            Self::Weekly => "WEEKLY",
            Self::Monthly => "MONTHLY",
            Self::Yearly => "YEARLY",
        }
    }
}

/// A `BYDAY` entry, optionally qualified with a positive or negative ordinal (e.g. `2MO`, `-1FR`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ByDay {
    /// Optional ordinal offset (`1..=53` or `-53..=-1`).
    pub ordinal: Option<i8>,
    /// Day of the week.
    pub weekday: Weekday,
}

impl ByDay {
    /// Parse a `BYDAY` token such as `MO`, `2TU`, `+3WE`, or `-1FR`.
    pub fn parse(raw: &str) -> Result<Self, IcalError> {
        let s = raw.trim().to_ascii_uppercase();
        if s.len() < 2 {
            return Err(IcalError::InvalidRRule(format!("invalid BYDAY: {raw}")));
        }
        let split = s.len() - 2;
        let ord_str = &s[..split];
        let day_str = &s[split..];
        let weekday = parse_weekday(day_str)?;
        let ordinal = if ord_str.is_empty() {
            None
        } else {
            let n: i8 = ord_str
                .parse()
                .map_err(|_| IcalError::InvalidRRule(format!("invalid BYDAY ordinal: {raw}")))?;
            if n == 0 || !(-53..=53).contains(&n) {
                return Err(IcalError::InvalidRRule(format!(
                    "BYDAY ordinal out of range: {raw}"
                )));
            }
            Some(n)
        };
        Ok(Self { ordinal, weekday })
    }
}

impl fmt::Display for ByDay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(ord) = self.ordinal {
            write!(f, "{ord}")?;
        }
        f.write_str(weekday_to_ical(self.weekday))
    }
}

fn parse_weekday(s: &str) -> Result<Weekday, IcalError> {
    match s {
        "MO" => Ok(Weekday::Mon),
        "TU" => Ok(Weekday::Tue),
        "WE" => Ok(Weekday::Wed),
        "TH" => Ok(Weekday::Thu),
        "FR" => Ok(Weekday::Fri),
        "SA" => Ok(Weekday::Sat),
        "SU" => Ok(Weekday::Sun),
        _ => Err(IcalError::InvalidRRule(format!("unknown weekday: {s}"))),
    }
}

fn weekday_to_ical(w: Weekday) -> &'static str {
    match w {
        Weekday::Mon => "MO",
        Weekday::Tue => "TU",
        Weekday::Wed => "WE",
        Weekday::Thu => "TH",
        Weekday::Fri => "FR",
        Weekday::Sat => "SA",
        Weekday::Sun => "SU",
    }
}

/// Parsed RFC 5545 `RRULE` recurrence rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RRule {
    pub freq: Frequency,
    pub interval: u32,
    pub count: Option<u32>,
    pub until: Option<DateTime<Utc>>,
    pub by_day: Vec<ByDay>,
    pub by_month_day: Vec<i8>,
    pub by_month: Vec<u8>,
    pub wkst: Weekday,
}

impl RRule {
    /// Parse an RFC 5545 `RRULE` value string (e.g. `FREQ=WEEKLY;INTERVAL=1;BYDAY=MO,WE;COUNT=6`).
    pub fn parse(raw: &str) -> Result<Self, IcalError> {
        let mut freq: Option<Frequency> = None;
        let mut interval: u32 = 1;
        let mut count: Option<u32> = None;
        let mut until: Option<DateTime<Utc>> = None;
        let mut by_day: Vec<ByDay> = Vec::new();
        let mut by_month_day: Vec<i8> = Vec::new();
        let mut by_month: Vec<u8> = Vec::new();
        let mut wkst = Weekday::Mon;

        for part in raw.trim().split(';').filter(|p| !p.is_empty()) {
            let (k, v) = part
                .split_once('=')
                .ok_or_else(|| IcalError::InvalidRRule(format!("missing '=' in {part}")))?;
            let key = k.trim().to_ascii_uppercase();
            let val = v.trim();

            match key.as_str() {
                "FREQ" => {
                    freq = Some(match val.to_ascii_uppercase().as_str() {
                        "DAILY" => Frequency::Daily,
                        "WEEKLY" => Frequency::Weekly,
                        "MONTHLY" => Frequency::Monthly,
                        "YEARLY" => Frequency::Yearly,
                        other => {
                            return Err(IcalError::InvalidRRule(format!(
                                "unsupported FREQ: {other}"
                            )));
                        }
                    });
                }
                "INTERVAL" => {
                    interval = val
                        .parse()
                        .map_err(|_| IcalError::InvalidRRule(format!("invalid INTERVAL: {val}")))?;
                    if interval == 0 {
                        return Err(IcalError::InvalidRRule("INTERVAL must be >= 1".into()));
                    }
                }
                "COUNT" => {
                    let c: u32 = val
                        .parse()
                        .map_err(|_| IcalError::InvalidRRule(format!("invalid COUNT: {val}")))?;
                    count = Some(c);
                }
                "UNTIL" => {
                    let dt = IcalDateTime::parse(val, None)?;
                    // Per RFC 5545, if UNTIL is a DATE value, treat it as inclusive through end of day.
                    let utc = if dt.is_all_day() {
                        dt.to_utc()
                            + Duration::hours(23)
                            + Duration::minutes(59)
                            + Duration::seconds(59)
                    } else {
                        dt.to_utc()
                    };
                    until = Some(utc);
                }
                "BYDAY" => {
                    for token in val.split(',').filter(|s| !s.is_empty()) {
                        by_day.push(ByDay::parse(token)?);
                    }
                }
                "BYMONTHDAY" => {
                    for token in val.split(',').filter(|s| !s.is_empty()) {
                        let d: i8 = token.parse().map_err(|_| {
                            IcalError::InvalidRRule(format!("invalid BYMONTHDAY: {token}"))
                        })?;
                        if d == 0 || !(-31..=31).contains(&d) {
                            return Err(IcalError::InvalidRRule(format!(
                                "BYMONTHDAY out of range: {token}"
                            )));
                        }
                        by_month_day.push(d);
                    }
                }
                "BYMONTH" => {
                    for token in val.split(',').filter(|s| !s.is_empty()) {
                        let m: u8 = token.parse().map_err(|_| {
                            IcalError::InvalidRRule(format!("invalid BYMONTH: {token}"))
                        })?;
                        if !(1..=12).contains(&m) {
                            return Err(IcalError::InvalidRRule(format!(
                                "BYMONTH out of range: {token}"
                            )));
                        }
                        by_month.push(m);
                    }
                }
                "WKST" => {
                    wkst = parse_weekday(&val.to_ascii_uppercase())?;
                }
                // Unknown or secondary RFC 5545 parts (e.g. BYSETPOS) are ignored gracefully.
                _ => {}
            }
        }

        let freq = freq.ok_or_else(|| IcalError::InvalidRRule("missing FREQ".into()))?;
        Ok(Self {
            freq,
            interval,
            count,
            until,
            by_day,
            by_month_day,
            by_month,
            wkst,
        })
    }

    /// Expand this rule starting at `dtstart` into UTC occurrence start timestamps,
    /// stopping once occurrences exceed `limit_end` (or `COUNT` / `UNTIL` is reached).
    pub fn expand(
        &self,
        dtstart: IcalDateTime,
        limit_end: Option<DateTime<Utc>>,
    ) -> Vec<DateTime<Utc>> {
        let start_utc = dtstart.to_utc();
        let start_date = dtstart.local_date();

        // Effective upper bound in UTC.
        let effective_until = match (self.until, limit_end) {
            (Some(u), Some(l)) => Some(u.min(l)),
            (Some(u), None) => Some(u),
            (None, Some(l)) => Some(l),
            (None, None) => None,
        };

        // Guard against unbounded expansion when neither COUNT, UNTIL, nor limit_end is provided.
        let max_count = usize::try_from(self.count.unwrap_or(10_000))
            .unwrap_or(10_000)
            .min(10_000);

        let mut results: Vec<DateTime<Utc>> = Vec::new();
        let mut step: u32 = 0;

        for _ in 0..MAX_EXPANSION_ITERATIONS {
            let candidates = self.candidates_for_step(start_date, step);
            step = step.saturating_add(1);

            let mut all_past_until = !candidates.is_empty();
            for date in candidates {
                if date < start_date {
                    all_past_until = false;
                    continue;
                }
                let occ = dtstart.with_local_date(date).to_utc();
                if occ < start_utc {
                    all_past_until = false;
                    continue;
                }
                if let Some(until) = self.until {
                    if occ > until {
                        continue;
                    }
                }
                if let Some(limit) = limit_end {
                    if occ > limit {
                        continue;
                    }
                }
                all_past_until = false;
                results.push(occ);
                if results.len() >= max_count {
                    return results;
                }
            }

            if let Some(bound) = effective_until {
                // Check if the earliest possible date of the next period is already past bound.
                if all_past_until && self.step_start_past_bound(start_date, step, bound) {
                    break;
                }
                if self.step_start_past_bound(start_date, step, bound) {
                    break;
                }
            }
        }

        results
    }

    fn step_start_past_bound(
        &self,
        start_date: NaiveDate,
        step: u32,
        bound: DateTime<Utc>,
    ) -> bool {
        let bound_date = bound.date_naive() + Duration::days(2);
        let offset = i64::from(step) * i64::from(self.interval);
        match self.freq {
            Frequency::Daily => start_date + Duration::days(offset) > bound_date,
            Frequency::Weekly => {
                let week_start = align_to_week_start(start_date, self.wkst);
                week_start + Duration::weeks(offset) > bound_date
            }
            Frequency::Monthly => {
                let (y, m) = add_months(start_date.year(), start_date.month(), offset);
                NaiveDate::from_ymd_opt(y, m, 1).is_none_or(|d| d > bound_date)
            }
            Frequency::Yearly => {
                let y = start_date
                    .year()
                    .saturating_add(i32::try_from(offset).unwrap_or(10_000));
                NaiveDate::from_ymd_opt(y, 1, 1).is_none_or(|d| d > bound_date)
            }
        }
    }

    fn candidates_for_step(&self, start_date: NaiveDate, step: u32) -> Vec<NaiveDate> {
        let offset = i64::from(step) * i64::from(self.interval);
        match self.freq {
            Frequency::Daily => {
                let date = start_date + Duration::days(offset);
                if self.matches_month_filters(date) && self.matches_by_day_simple(date) {
                    vec![date]
                } else {
                    Vec::new()
                }
            }
            Frequency::Weekly => {
                let week_start =
                    align_to_week_start(start_date, self.wkst) + Duration::weeks(offset);
                let mut dates = Vec::new();
                for d in 0..7 {
                    let cand = week_start + Duration::days(d);
                    let day_ok = if self.by_day.is_empty() {
                        cand.weekday() == start_date.weekday()
                    } else {
                        self.by_day.iter().any(|bd| bd.weekday == cand.weekday())
                    };
                    if day_ok && self.matches_month_filters(cand) {
                        dates.push(cand);
                    }
                }
                dates
            }
            Frequency::Monthly => {
                let (year, month) = add_months(start_date.year(), start_date.month(), offset);
                if !self.by_month.is_empty()
                    && !self.by_month.contains(&u8::try_from(month).unwrap_or(0))
                {
                    return Vec::new();
                }
                self.dates_in_month(year, month, start_date.day())
            }
            Frequency::Yearly => {
                let year = start_date
                    .year()
                    .saturating_add(i32::try_from(offset).unwrap_or(10_000));
                if self.by_month.is_empty()
                    && !self.by_day.is_empty()
                    && self.by_month_day.is_empty()
                {
                    return dates_by_day_in_year(year, &self.by_day);
                }
                let months: Vec<u32> = if self.by_month.is_empty() {
                    vec![start_date.month()]
                } else {
                    let mut m: Vec<u32> = self.by_month.iter().map(|&x| u32::from(x)).collect();
                    m.sort_unstable();
                    m.dedup();
                    m
                };
                let mut out = Vec::new();
                for m in months {
                    out.extend(self.dates_in_month(year, m, start_date.day()));
                }
                out.sort_unstable();
                out.dedup();
                out
            }
        }
    }

    fn matches_month_filters(&self, date: NaiveDate) -> bool {
        if !self.by_month.is_empty() {
            let m = u8::try_from(date.month()).unwrap_or(0);
            if !self.by_month.contains(&m) {
                return false;
            }
        }
        if !self.by_month_day.is_empty() {
            let dim = i8::try_from(days_in_month(date.year(), date.month())).unwrap_or(31);
            let day = i8::try_from(date.day()).unwrap_or(1);
            let neg_day = day - dim - 1;
            if !self.by_month_day.contains(&day) && !self.by_month_day.contains(&neg_day) {
                return false;
            }
        }
        true
    }

    fn matches_by_day_simple(&self, date: NaiveDate) -> bool {
        if self.by_day.is_empty() {
            return true;
        }
        self.by_day.iter().any(|bd| bd.weekday == date.weekday())
    }

    fn dates_in_month(&self, year: i32, month: u32, default_day: u32) -> Vec<NaiveDate> {
        let dim = days_in_month(year, month);
        let mut dates = Vec::new();

        if !self.by_day.is_empty() {
            for bd in &self.by_day {
                let matching: Vec<NaiveDate> = (1..=dim)
                    .filter_map(|d| NaiveDate::from_ymd_opt(year, month, d))
                    .filter(|date| date.weekday() == bd.weekday)
                    .collect();
                match bd.ordinal {
                    None => dates.extend(matching),
                    Some(ord) if ord > 0 => {
                        let idx = usize::try_from(ord - 1).unwrap_or(usize::MAX);
                        if let Some(&date) = matching.get(idx) {
                            dates.push(date);
                        }
                    }
                    Some(ord) => {
                        let from_end = usize::from(ord.unsigned_abs());
                        if from_end <= matching.len() {
                            dates.push(matching[matching.len() - from_end]);
                        }
                    }
                }
            }
            if !self.by_month_day.is_empty() {
                dates.retain(|d| self.matches_month_filters(*d));
            }
        } else if !self.by_month_day.is_empty() {
            let dim_i32 = i32::try_from(dim).unwrap_or(31);
            for &md in &self.by_month_day {
                let target = if md > 0 {
                    i32::from(md)
                } else {
                    dim_i32 + 1 + i32::from(md)
                };
                if let Ok(day_u32) = u32::try_from(target) {
                    if let Some(date) = NaiveDate::from_ymd_opt(year, month, day_u32) {
                        dates.push(date);
                    }
                }
            }
        } else if let Some(date) = NaiveDate::from_ymd_opt(year, month, default_day) {
            dates.push(date);
        }

        dates.sort_unstable();
        dates.dedup();
        dates
    }
}

impl fmt::Display for RRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FREQ={}", self.freq.as_str())?;
        if self.interval != 1 {
            write!(f, ";INTERVAL={}", self.interval)?;
        }
        if let Some(c) = self.count {
            write!(f, ";COUNT={c}")?;
        }
        if let Some(u) = self.until {
            write!(f, ";UNTIL={}", format_ical_utc(u))?;
        }
        if !self.by_month.is_empty() {
            let joined = self
                .by_month
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(",");
            write!(f, ";BYMONTH={joined}")?;
        }
        if !self.by_month_day.is_empty() {
            let joined = self
                .by_month_day
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(",");
            write!(f, ";BYMONTHDAY={joined}")?;
        }
        if !self.by_day.is_empty() {
            let joined = self
                .by_day
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(",");
            write!(f, ";BYDAY={joined}")?;
        }
        if self.wkst != Weekday::Mon {
            write!(f, ";WKST={}", weekday_to_ical(self.wkst))?;
        }
        Ok(())
    }
}

fn align_to_week_start(date: NaiveDate, wkst: Weekday) -> NaiveDate {
    let cur = i64::from(date.weekday().num_days_from_monday());
    let target = i64::from(wkst.num_days_from_monday());
    let diff = (cur - target).rem_euclid(7);
    date - Duration::days(diff)
}

fn add_months(year: i32, month: u32, add: i64) -> (i32, u32) {
    let total = i64::from(year) * 12 + i64::from(month - 1) + add;
    let new_year = i32::try_from(total.div_euclid(12)).unwrap_or(year);
    let new_month = u32::try_from(total.rem_euclid(12) + 1).unwrap_or(1);
    (new_year, new_month)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let (next_y, next_m) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    let Some(first) = NaiveDate::from_ymd_opt(year, month, 1) else {
        return 30;
    };
    let Some(next) = NaiveDate::from_ymd_opt(next_y, next_m, 1) else {
        return 30;
    };
    u32::try_from((next - first).num_days()).unwrap_or(30)
}

fn dates_by_day_in_year(year: i32, by_day: &[ByDay]) -> Vec<NaiveDate> {
    let mut dates = Vec::new();
    let Some(start) = NaiveDate::from_ymd_opt(year, 1, 1) else {
        return dates;
    };
    let Some(end) = NaiveDate::from_ymd_opt(year, 12, 31) else {
        return dates;
    };

    for bd in by_day {
        let mut matching = Vec::new();
        let mut cur = start;
        while cur <= end {
            if cur.weekday() == bd.weekday {
                matching.push(cur);
            }
            cur += Duration::days(1);
        }
        match bd.ordinal {
            None => dates.extend(matching),
            Some(ord) if ord > 0 => {
                let idx = usize::try_from(ord - 1).unwrap_or(usize::MAX);
                if let Some(&d) = matching.get(idx) {
                    dates.push(d);
                }
            }
            Some(ord) => {
                let from_end = usize::from(ord.unsigned_abs());
                if from_end <= matching.len() {
                    dates.push(matching[matching.len() - from_end]);
                }
            }
        }
    }

    dates.sort_unstable();
    dates.dedup();
    dates
}

/// An expanded event occurrence in UTC with metadata needed for queries and free-busy calculation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Occurrence {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub cancelled: bool,
    pub transparent: bool,
    pub tentative: bool,
}

/// A `RECURRENCE-ID` override component for a recurring master event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecurrenceOverride {
    /// The original occurrence start time being overridden (from `RECURRENCE-ID`).
    pub recurrence_id: DateTime<Utc>,
    /// Replacement start time (from override `DTSTART`).
    pub start: DateTime<Utc>,
    /// Replacement end time (from override `DTEND` or duration).
    pub end: DateTime<Utc>,
    /// Whether the override marks this instance as `STATUS:CANCELLED`.
    pub cancelled: bool,
    /// Whether the override marks this instance as `TRANSP:TRANSPARENT`.
    pub transparent: bool,
    /// Whether the override marks this instance as `STATUS:TENTATIVE`.
    pub tentative: bool,
}

/// Expand a master event (with optional `RRULE`, `RDATE`s, `EXDATE`s, and `RECURRENCE-ID`
/// overrides) into concrete UTC occurrences intersecting or within `[window_start, window_end)`.
#[allow(clippy::too_many_arguments)]
pub fn expand_recurrence_set(
    dtstart: IcalDateTime,
    duration: Duration,
    rrule: Option<&RRule>,
    rdates: &[DateTime<Utc>],
    exdates: &[IcalDateTime],
    overrides: &[RecurrenceOverride],
    cancelled: bool,
    transparent: bool,
    tentative: bool,
    window_start: Option<DateTime<Utc>>,
    window_end: Option<DateTime<Utc>>,
) -> Vec<Occurrence> {
    let mut starts: Vec<DateTime<Utc>> = if let Some(rule) = rrule {
        rule.expand(dtstart, window_end)
    } else {
        vec![dtstart.to_utc()]
    };

    for &rd in rdates {
        starts.push(rd);
    }

    // Deduplicate and sort.
    starts.sort_unstable();
    starts.dedup();

    // Build exclusion sets (both exact UTC instant and local date for all-day EXDATEs).
    let ex_instants: HashSet<DateTime<Utc>> = exdates.iter().map(|d| d.to_utc()).collect();
    let excluded_days: HashSet<NaiveDate> = exdates
        .iter()
        .filter(|d| d.is_all_day())
        .map(|d| d.local_date())
        .collect();

    // Index overrides by recurrence_id UTC instant.
    let mut override_map: BTreeMap<DateTime<Utc>, &RecurrenceOverride> = BTreeMap::new();
    for ov in overrides {
        override_map.insert(ov.recurrence_id, ov);
    }

    let mut out = Vec::new();
    let mut used_overrides: HashSet<DateTime<Utc>> = HashSet::new();

    for occ_start in starts {
        if ex_instants.contains(&occ_start)
            || (dtstart.is_all_day() && excluded_days.contains(&occ_start.date_naive()))
        {
            continue;
        }

        if let Some(ov) = override_map.get(&occ_start) {
            used_overrides.insert(occ_start);
            if !ov.cancelled && intersects_window(ov.start, ov.end, window_start, window_end) {
                out.push(Occurrence {
                    start: ov.start,
                    end: ov.end,
                    cancelled: ov.cancelled,
                    transparent: ov.transparent,
                    tentative: ov.tentative,
                });
            }
            continue;
        }

        let occ_end = occ_start + duration;
        if intersects_window(occ_start, occ_end, window_start, window_end) {
            out.push(Occurrence {
                start: occ_start,
                end: occ_end,
                cancelled,
                transparent,
                tentative,
            });
        }
    }

    // Include any override whose original recurrence_id was outside the master window
    // but whose rescheduled time lands inside the query window.
    for (rec_id, ov) in override_map {
        if used_overrides.contains(&rec_id) || ov.cancelled {
            continue;
        }
        if intersects_window(ov.start, ov.end, window_start, window_end) {
            out.push(Occurrence {
                start: ov.start,
                end: ov.end,
                cancelled: ov.cancelled,
                transparent: ov.transparent,
                tentative: ov.tentative,
            });
        }
    }

    out.sort_by_key(|o| o.start);
    out
}

fn intersects_window(
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    window_start: Option<DateTime<Utc>>,
    window_end: Option<DateTime<Utc>>,
) -> bool {
    // Per RFC 4791 §9.9: an event with start == end intersects [ws, we) iff ws <= start < we;
    // otherwise intersects iff start < we && end > ws.
    if start == end {
        if let Some(ws) = window_start {
            if start < ws {
                return false;
            }
        }
        if let Some(we) = window_end {
            if start >= we {
                return false;
            }
        }
        return true;
    }

    if let Some(ws) = window_start {
        if end <= ws {
            return false;
        }
    }
    if let Some(we) = window_end {
        if start >= we {
            return false;
        }
    }
    true
}
