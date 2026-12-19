use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt;

use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveTime, Timelike, Utc, Weekday};

use crate::ical::datetime::{format_ical_utc, IcalDateTime, VTimezoneDef};
use crate::ical::error::IcalError;

/// Maximum number of RRULE expansion steps to protect against pathological rules.
const MAX_EXPANSION_ITERATIONS: usize = 50_000;

/// Maximum number of expanded occurrences emitted for a single RRULE.
const MAX_EXPANDED_OCCURRENCES: usize = 10_000;

/// Recurrence frequency (RFC 5545 §3.3.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Frequency {
    Secondly,
    Minutely,
    Hourly,
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

impl Frequency {
    fn as_str(self) -> &'static str {
        match self {
            Self::Secondly => "SECONDLY",
            Self::Minutely => "MINUTELY",
            Self::Hourly => "HOURLY",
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
        if !s.is_ascii() || s.len() < 2 {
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

/// Parsed RFC 5545 `RRULE` recurrence rule supporting all standard RFC 5545 parts
/// (`FREQ`, `INTERVAL`, `COUNT`, `UNTIL`, `BYSECOND`, `BYMINUTE`, `BYHOUR`,
/// `BYDAY`, `BYMONTHDAY`, `BYYEARDAY`, `BYWEEKNO`, `BYMONTH`, `BYSETPOS`, `WKST`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RRule {
    pub freq: Frequency,
    pub interval: u32,
    pub count: Option<u32>,
    pub until: Option<DateTime<Utc>>,
    pub by_second: Vec<u8>,
    pub by_minute: Vec<u8>,
    pub by_hour: Vec<u8>,
    pub by_day: Vec<ByDay>,
    pub by_month_day: Vec<i8>,
    pub by_year_day: Vec<i16>,
    pub by_week_no: Vec<i8>,
    pub by_month: Vec<u8>,
    pub by_set_pos: Vec<i16>,
    pub wkst: Weekday,
}

impl RRule {
    /// Parse an RFC 5545 `RRULE` value string (e.g. `FREQ=WEEKLY;INTERVAL=1;BYDAY=MO,WE;COUNT=6`).
    pub fn parse(raw: &str) -> Result<Self, IcalError> {
        let mut freq: Option<Frequency> = None;
        let mut interval: u32 = 1;
        let mut count: Option<u32> = None;
        let mut until: Option<DateTime<Utc>> = None;
        let mut by_second: Vec<u8> = Vec::new();
        let mut by_minute: Vec<u8> = Vec::new();
        let mut by_hour: Vec<u8> = Vec::new();
        let mut by_day: Vec<ByDay> = Vec::new();
        let mut by_month_day: Vec<i8> = Vec::new();
        let mut by_year_day: Vec<i16> = Vec::new();
        let mut by_week_no: Vec<i8> = Vec::new();
        let mut by_month: Vec<u8> = Vec::new();
        let mut by_set_pos: Vec<i16> = Vec::new();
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
                        "SECONDLY" => Frequency::Secondly,
                        "MINUTELY" => Frequency::Minutely,
                        "HOURLY" => Frequency::Hourly,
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
                "BYSECOND" => {
                    for token in val.split(',').filter(|s| !s.is_empty()) {
                        let s: u8 = token.parse().map_err(|_| {
                            IcalError::InvalidRRule(format!("invalid BYSECOND: {token}"))
                        })?;
                        if s > 60 {
                            return Err(IcalError::InvalidRRule(format!(
                                "BYSECOND out of range: {token}"
                            )));
                        }
                        // Clamp leap second 60 to 59 for chrono NaiveTime compatibility.
                        by_second.push(s.min(59));
                    }
                }
                "BYMINUTE" => {
                    for token in val.split(',').filter(|s| !s.is_empty()) {
                        let m: u8 = token.parse().map_err(|_| {
                            IcalError::InvalidRRule(format!("invalid BYMINUTE: {token}"))
                        })?;
                        if m > 59 {
                            return Err(IcalError::InvalidRRule(format!(
                                "BYMINUTE out of range: {token}"
                            )));
                        }
                        by_minute.push(m);
                    }
                }
                "BYHOUR" => {
                    for token in val.split(',').filter(|s| !s.is_empty()) {
                        let h: u8 = token.parse().map_err(|_| {
                            IcalError::InvalidRRule(format!("invalid BYHOUR: {token}"))
                        })?;
                        if h > 23 {
                            return Err(IcalError::InvalidRRule(format!(
                                "BYHOUR out of range: {token}"
                            )));
                        }
                        by_hour.push(h);
                    }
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
                "BYYEARDAY" => {
                    for token in val.split(',').filter(|s| !s.is_empty()) {
                        let yd: i16 = token.parse().map_err(|_| {
                            IcalError::InvalidRRule(format!("invalid BYYEARDAY: {token}"))
                        })?;
                        if yd == 0 || !(-366..=366).contains(&yd) {
                            return Err(IcalError::InvalidRRule(format!(
                                "BYYEARDAY out of range: {token}"
                            )));
                        }
                        by_year_day.push(yd);
                    }
                }
                "BYWEEKNO" => {
                    for token in val.split(',').filter(|s| !s.is_empty()) {
                        let wn: i8 = token.parse().map_err(|_| {
                            IcalError::InvalidRRule(format!("invalid BYWEEKNO: {token}"))
                        })?;
                        if wn == 0 || !(-53..=53).contains(&wn) {
                            return Err(IcalError::InvalidRRule(format!(
                                "BYWEEKNO out of range: {token}"
                            )));
                        }
                        by_week_no.push(wn);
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
                "BYSETPOS" => {
                    for token in val.split(',').filter(|s| !s.is_empty()) {
                        let p: i16 = token.parse().map_err(|_| {
                            IcalError::InvalidRRule(format!("invalid BYSETPOS: {token}"))
                        })?;
                        if p == 0 || !(-366..=366).contains(&p) {
                            return Err(IcalError::InvalidRRule(format!(
                                "BYSETPOS out of range: {token}"
                            )));
                        }
                        by_set_pos.push(p);
                    }
                }
                "WKST" => {
                    wkst = parse_weekday(&val.to_ascii_uppercase())?;
                }
                _ => {}
            }
        }

        let freq = freq.ok_or_else(|| IcalError::InvalidRRule("missing FREQ".into()))?;
        Ok(Self {
            freq,
            interval,
            count,
            until,
            by_second,
            by_minute,
            by_hour,
            by_day,
            by_month_day,
            by_year_day,
            by_week_no,
            by_month,
            by_set_pos,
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
        self.expand_with_vtz(dtstart, None, limit_end)
    }

    /// Expand this rule starting at `dtstart` using an optional custom `VTIMEZONE` definition
    /// for DST-aware local-to-UTC resolution.
    pub fn expand_with_vtz(
        &self,
        dtstart: IcalDateTime,
        vtz: Option<&VTimezoneDef>,
        limit_end: Option<DateTime<Utc>>,
    ) -> Vec<DateTime<Utc>> {
        let start_utc = dtstart.to_utc_with_vtz(vtz);
        let start_date = dtstart.local_date();
        let start_time = dtstart.local_time();

        let effective_until = match (self.until, limit_end) {
            (Some(u), Some(l)) => Some(u.min(l)),
            (Some(u), None) => Some(u),
            (None, Some(l)) => Some(l),
            (None, None) => None,
        };

        let max_count = usize::try_from(self.count.unwrap_or(10_000))
            .unwrap_or(MAX_EXPANDED_OCCURRENCES)
            .min(MAX_EXPANDED_OCCURRENCES);

        let mut results: Vec<DateTime<Utc>> = Vec::new();
        let mut step: u32 = 0;

        for _ in 0..MAX_EXPANSION_ITERATIONS {
            let period_instants = match self.freq {
                Frequency::Hourly | Frequency::Minutely | Frequency::Secondly => {
                    self.subdaily_candidates_for_step(dtstart, start_utc, step)
                }
                Frequency::Daily | Frequency::Weekly | Frequency::Monthly | Frequency::Yearly => {
                    let dates = self.date_candidates_for_step(start_date, step);
                    self.expand_times_for_dates(dtstart, vtz, start_time, &dates)
                }
            };
            step = step.saturating_add(1);

            let filtered = apply_by_set_pos(period_instants, &self.by_set_pos);

            let mut all_past_until = !filtered.is_empty();
            for occ in filtered {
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
                if all_past_until && self.step_start_past_bound(start_utc, start_date, step, bound)
                {
                    break;
                }
                if self.step_start_past_bound(start_utc, start_date, step, bound) {
                    break;
                }
            }
        }

        results
    }

    fn step_start_past_bound(
        &self,
        start_utc: DateTime<Utc>,
        start_date: NaiveDate,
        step: u32,
        bound: DateTime<Utc>,
    ) -> bool {
        let offset = i64::from(step) * i64::from(self.interval);
        match self.freq {
            Frequency::Secondly => {
                start_utc + Duration::seconds(offset) > bound + Duration::days(1)
            }
            Frequency::Minutely => {
                start_utc + Duration::minutes(offset) > bound + Duration::days(1)
            }
            Frequency::Hourly => start_utc + Duration::hours(offset) > bound + Duration::days(1),
            Frequency::Daily => {
                let bound_date = bound.date_naive() + Duration::days(2);
                start_date + Duration::days(offset) > bound_date
            }
            Frequency::Weekly => {
                let bound_date = bound.date_naive() + Duration::days(2);
                let week_start = align_to_week_start(start_date, self.wkst);
                week_start + Duration::weeks(offset) > bound_date
            }
            Frequency::Monthly => {
                let bound_date = bound.date_naive() + Duration::days(2);
                let (y, m) = add_months(start_date.year(), start_date.month(), offset);
                NaiveDate::from_ymd_opt(y, m, 1).is_none_or(|d| d > bound_date)
            }
            Frequency::Yearly => {
                let bound_date = bound.date_naive() + Duration::days(2);
                let y = start_date
                    .year()
                    .saturating_add(i32::try_from(offset).unwrap_or(10_000));
                NaiveDate::from_ymd_opt(y, 1, 1).is_none_or(|d| d > bound_date)
            }
        }
    }

    fn subdaily_candidates_for_step(
        &self,
        dtstart: IcalDateTime,
        start_utc: DateTime<Utc>,
        step: u32,
    ) -> Vec<DateTime<Utc>> {
        let offset = i64::from(step) * i64::from(self.interval);
        let base_utc = match self.freq {
            Frequency::Hourly => start_utc + Duration::hours(offset),
            Frequency::Minutely => start_utc + Duration::minutes(offset),
            Frequency::Secondly => start_utc + Duration::seconds(offset),
            _ => return Vec::new(),
        };

        let date = base_utc.date_naive();
        if !self.date_matches_filters(date) {
            return Vec::new();
        }

        let base_h = u8::try_from(base_utc.hour()).unwrap_or(0);
        let base_m = u8::try_from(base_utc.minute()).unwrap_or(0);
        let base_s = u8::try_from(base_utc.second()).unwrap_or(0);

        if !self.by_hour.is_empty() && !self.by_hour.contains(&base_h) {
            return Vec::new();
        }

        let mut out = BTreeSet::new();
        match self.freq {
            Frequency::Hourly => {
                let minutes = if self.by_minute.is_empty() {
                    vec![base_m]
                } else {
                    self.by_minute.clone()
                };
                let seconds = if self.by_second.is_empty() {
                    vec![base_s]
                } else {
                    self.by_second.clone()
                };
                for m in &minutes {
                    for s in &seconds {
                        if let Some(t) =
                            NaiveTime::from_hms_opt(u32::from(base_h), u32::from(*m), u32::from(*s))
                        {
                            out.insert(dtstart.with_local_date_time(date, t).to_utc());
                        }
                    }
                }
            }
            Frequency::Minutely => {
                if !self.by_minute.is_empty() && !self.by_minute.contains(&base_m) {
                    return Vec::new();
                }
                let seconds = if self.by_second.is_empty() {
                    vec![base_s]
                } else {
                    self.by_second.clone()
                };
                for s in &seconds {
                    if let Some(t) =
                        NaiveTime::from_hms_opt(u32::from(base_h), u32::from(base_m), u32::from(*s))
                    {
                        out.insert(dtstart.with_local_date_time(date, t).to_utc());
                    }
                }
            }
            Frequency::Secondly => {
                if !self.by_minute.is_empty() && !self.by_minute.contains(&base_m) {
                    return Vec::new();
                }
                if !self.by_second.is_empty() && !self.by_second.contains(&base_s) {
                    return Vec::new();
                }
                out.insert(base_utc);
            }
            _ => {}
        }
        out.into_iter().collect()
    }

    fn expand_times_for_dates(
        &self,
        dtstart: IcalDateTime,
        vtz: Option<&VTimezoneDef>,
        start_time: NaiveTime,
        dates: &[NaiveDate],
    ) -> Vec<DateTime<Utc>> {
        if dates.is_empty() {
            return Vec::new();
        }
        if self.by_hour.is_empty() && self.by_minute.is_empty() && self.by_second.is_empty() {
            return dates
                .iter()
                .map(|&d| dtstart.with_local_date(d).to_utc_with_vtz(vtz))
                .collect();
        }

        let mut hours: Vec<u8> = if self.by_hour.is_empty() {
            vec![u8::try_from(start_time.hour()).unwrap_or(0)]
        } else {
            self.by_hour.clone()
        };
        let mut minutes: Vec<u8> = if self.by_minute.is_empty() {
            vec![u8::try_from(start_time.minute()).unwrap_or(0)]
        } else {
            self.by_minute.clone()
        };
        let mut seconds: Vec<u8> = if self.by_second.is_empty() {
            vec![u8::try_from(start_time.second()).unwrap_or(0)]
        } else {
            self.by_second.clone()
        };
        hours.sort_unstable();
        hours.dedup();
        minutes.sort_unstable();
        minutes.dedup();
        seconds.sort_unstable();
        seconds.dedup();

        let mut set = BTreeSet::new();
        for &d in dates {
            for &h in &hours {
                for &m in &minutes {
                    for &s in &seconds {
                        if let Some(t) =
                            NaiveTime::from_hms_opt(u32::from(h), u32::from(m), u32::from(s))
                        {
                            set.insert(dtstart.with_local_date_time(d, t).to_utc_with_vtz(vtz));
                        }
                    }
                }
            }
        }
        set.into_iter().collect()
    }

    fn date_matches_filters(&self, date: NaiveDate) -> bool {
        if !self.by_month.is_empty()
            && !self
                .by_month
                .contains(&u8::try_from(date.month()).unwrap_or(0))
        {
            return false;
        }
        if !self.by_year_day.is_empty() && !matches_year_day(date, &self.by_year_day) {
            return false;
        }
        if !self.by_month_day.is_empty() && !matches_month_day(date, &self.by_month_day) {
            return false;
        }
        if !self.by_day.is_empty() && !self.by_day.iter().any(|b| b.weekday == date.weekday()) {
            return false;
        }
        true
    }

    fn date_candidates_for_step(&self, start_date: NaiveDate, step: u32) -> Vec<NaiveDate> {
        let offset = i64::from(step) * i64::from(self.interval);
        match self.freq {
            Frequency::Daily => {
                let d = start_date + Duration::days(offset);
                if !self.date_matches_filters(d) {
                    return Vec::new();
                }
                vec![d]
            }
            Frequency::Weekly => {
                let week_start =
                    align_to_week_start(start_date, self.wkst) + Duration::weeks(offset);
                let mut out = Vec::new();
                for delta in 0..7 {
                    let d = week_start + Duration::days(delta);
                    if !self.by_month.is_empty()
                        && !self
                            .by_month
                            .contains(&u8::try_from(d.month()).unwrap_or(0))
                    {
                        continue;
                    }
                    if !self.by_year_day.is_empty() && !matches_year_day(d, &self.by_year_day) {
                        continue;
                    }
                    if !self.by_month_day.is_empty() && !matches_month_day(d, &self.by_month_day) {
                        continue;
                    }
                    let weekday_ok = if self.by_day.is_empty() {
                        d.weekday() == start_date.weekday()
                    } else {
                        self.by_day.iter().any(|b| b.weekday == d.weekday())
                    };
                    if weekday_ok {
                        out.push(d);
                    }
                }
                out.sort_unstable();
                out.dedup();
                out
            }
            Frequency::Monthly => {
                let (year, month) = add_months(start_date.year(), start_date.month(), offset);
                if !self.by_month.is_empty()
                    && !self.by_month.contains(&u8::try_from(month).unwrap_or(0))
                {
                    return Vec::new();
                }
                let mut out = self.month_candidates(year, month, start_date.day());
                if !self.by_year_day.is_empty() {
                    out.retain(|d| matches_year_day(*d, &self.by_year_day));
                }
                out
            }
            Frequency::Yearly => {
                let year = start_date
                    .year()
                    .saturating_add(i32::try_from(offset).unwrap_or(10_000));
                self.year_candidates(year, start_date)
            }
            Frequency::Hourly | Frequency::Minutely | Frequency::Secondly => Vec::new(),
        }
    }

    fn month_candidates(&self, year: i32, month: u32, default_day: u32) -> Vec<NaiveDate> {
        let mut out = Vec::new();
        let dim = days_in_month(year, month);

        if !self.by_day.is_empty() {
            for rule in &self.by_day {
                let matching: Vec<NaiveDate> = (1..=dim)
                    .filter_map(|day| NaiveDate::from_ymd_opt(year, month, day))
                    .filter(|d| d.weekday() == rule.weekday)
                    .collect();
                match rule.ordinal {
                    None => out.extend(matching),
                    Some(ord) if ord > 0 => {
                        let idx = usize::try_from(ord - 1).unwrap_or(usize::MAX);
                        if let Some(&d) = matching.get(idx) {
                            out.push(d);
                        }
                    }
                    Some(ord) => {
                        let from_end = usize::try_from(-ord).unwrap_or(usize::MAX);
                        if from_end > 0 && from_end <= matching.len() {
                            out.push(matching[matching.len() - from_end]);
                        }
                    }
                }
            }
            if !self.by_month_day.is_empty() {
                out.retain(|d| matches_month_day(*d, &self.by_month_day));
            }
        } else if !self.by_month_day.is_empty() {
            for &md in &self.by_month_day {
                if let Some(d) = resolve_month_day(year, month, md) {
                    out.push(d);
                }
            }
        } else if let Some(d) = NaiveDate::from_ymd_opt(year, month, default_day) {
            out.push(d);
        }

        out.sort_unstable();
        out.dedup();
        out
    }

    fn year_candidates(&self, year: i32, start_date: NaiveDate) -> Vec<NaiveDate> {
        // Handle BYWEEKNO (RFC 5545 §3.3.10): expand week numbers for YEARLY.
        if !self.by_week_no.is_empty() {
            let mut out = Vec::new();
            for &wn in &self.by_week_no {
                for d in dates_for_week_no(year, wn, self.wkst) {
                    if !self.by_month.is_empty()
                        && !self
                            .by_month
                            .contains(&u8::try_from(d.month()).unwrap_or(0))
                    {
                        continue;
                    }
                    if !self.by_year_day.is_empty() && !matches_year_day(d, &self.by_year_day) {
                        continue;
                    }
                    if !self.by_month_day.is_empty() && !matches_month_day(d, &self.by_month_day) {
                        continue;
                    }
                    if !self.by_day.is_empty() {
                        if !self.by_day.iter().any(|b| b.weekday == d.weekday()) {
                            continue;
                        }
                    } else if self.by_month_day.is_empty()
                        && self.by_year_day.is_empty()
                        && d.weekday() != start_date.weekday()
                    {
                        continue;
                    }
                    out.push(d);
                }
            }
            out.sort_unstable();
            out.dedup();
            return out;
        }

        // Handle BYYEARDAY for YEARLY.
        if !self.by_year_day.is_empty() {
            let mut out = Vec::new();
            for &yd in &self.by_year_day {
                if let Some(d) = resolve_year_day(year, yd) {
                    if !self.by_month.is_empty()
                        && !self
                            .by_month
                            .contains(&u8::try_from(d.month()).unwrap_or(0))
                    {
                        continue;
                    }
                    if !self.by_month_day.is_empty() && !matches_month_day(d, &self.by_month_day) {
                        continue;
                    }
                    if !self.by_day.is_empty()
                        && !self.by_day.iter().any(|b| b.weekday == d.weekday())
                    {
                        continue;
                    }
                    out.push(d);
                }
            }
            out.sort_unstable();
            out.dedup();
            return out;
        }

        // Standard YEARLY expansion with BYMONTH / BYMONTHDAY / BYDAY.
        let months: Vec<u32> = if self.by_month.is_empty() {
            if !self.by_day.is_empty() && self.by_month_day.is_empty() {
                // e.g. FREQ=YEARLY;BYDAY=1MO (first Monday of the year) or BYDAY=MO (every Monday of the year)
                let mut out = Vec::new();
                for rule in &self.by_day {
                    let all_in_year: Vec<NaiveDate> = (1..=days_in_year(year))
                        .filter_map(|ord| NaiveDate::from_yo_opt(year, ord))
                        .filter(|d| d.weekday() == rule.weekday)
                        .collect();
                    match rule.ordinal {
                        None => out.extend(all_in_year),
                        Some(ord) if ord > 0 => {
                            let idx = usize::try_from(ord - 1).unwrap_or(usize::MAX);
                            if let Some(&d) = all_in_year.get(idx) {
                                out.push(d);
                            }
                        }
                        Some(ord) => {
                            let from_end = usize::try_from(-ord).unwrap_or(usize::MAX);
                            if from_end > 0 && from_end <= all_in_year.len() {
                                out.push(all_in_year[all_in_year.len() - from_end]);
                            }
                        }
                    }
                }
                out.sort_unstable();
                out.dedup();
                return out;
            }
            vec![start_date.month()]
        } else {
            self.by_month.iter().map(|&m| u32::from(m)).collect()
        };

        let mut out = Vec::new();
        for month in months {
            out.extend(self.month_candidates(year, month, start_date.day()));
        }
        out.sort_unstable();
        out.dedup();
        out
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
        if !self.by_second.is_empty() {
            write!(f, ";BYSECOND=")?;
            for (i, v) in self.by_second.iter().enumerate() {
                if i > 0 {
                    f.write_str(",")?;
                }
                write!(f, "{v}")?;
            }
        }
        if !self.by_minute.is_empty() {
            write!(f, ";BYMINUTE=")?;
            for (i, v) in self.by_minute.iter().enumerate() {
                if i > 0 {
                    f.write_str(",")?;
                }
                write!(f, "{v}")?;
            }
        }
        if !self.by_hour.is_empty() {
            write!(f, ";BYHOUR=")?;
            for (i, v) in self.by_hour.iter().enumerate() {
                if i > 0 {
                    f.write_str(",")?;
                }
                write!(f, "{v}")?;
            }
        }
        if !self.by_day.is_empty() {
            write!(f, ";BYDAY=")?;
            for (i, b) in self.by_day.iter().enumerate() {
                if i > 0 {
                    f.write_str(",")?;
                }
                write!(f, "{b}")?;
            }
        }
        if !self.by_month_day.is_empty() {
            write!(f, ";BYMONTHDAY=")?;
            for (i, d) in self.by_month_day.iter().enumerate() {
                if i > 0 {
                    f.write_str(",")?;
                }
                write!(f, "{d}")?;
            }
        }
        if !self.by_year_day.is_empty() {
            write!(f, ";BYYEARDAY=")?;
            for (i, d) in self.by_year_day.iter().enumerate() {
                if i > 0 {
                    f.write_str(",")?;
                }
                write!(f, "{d}")?;
            }
        }
        if !self.by_week_no.is_empty() {
            write!(f, ";BYWEEKNO=")?;
            for (i, w) in self.by_week_no.iter().enumerate() {
                if i > 0 {
                    f.write_str(",")?;
                }
                write!(f, "{w}")?;
            }
        }
        if !self.by_month.is_empty() {
            write!(f, ";BYMONTH=")?;
            for (i, m) in self.by_month.iter().enumerate() {
                if i > 0 {
                    f.write_str(",")?;
                }
                write!(f, "{m}")?;
            }
        }
        if !self.by_set_pos.is_empty() {
            write!(f, ";BYSETPOS=")?;
            for (i, p) in self.by_set_pos.iter().enumerate() {
                if i > 0 {
                    f.write_str(",")?;
                }
                write!(f, "{p}")?;
            }
        }
        if self.wkst != Weekday::Mon {
            write!(f, ";WKST={}", weekday_to_ical(self.wkst))?;
        }
        Ok(())
    }
}

fn apply_by_set_pos(mut instants: Vec<DateTime<Utc>>, by_set_pos: &[i16]) -> Vec<DateTime<Utc>> {
    instants.sort_unstable();
    instants.dedup();
    if by_set_pos.is_empty() || instants.is_empty() {
        return instants;
    }
    let len = instants.len();
    let mut selected = BTreeSet::new();
    for &pos in by_set_pos {
        let idx = if pos > 0 {
            usize::try_from(pos - 1).ok()
        } else {
            let from_end = usize::try_from(-pos).ok();
            from_end.and_then(|fe| len.checked_sub(fe))
        };
        if let Some(i) = idx {
            if let Some(&dt) = instants.get(i) {
                selected.insert(dt);
            }
        }
    }
    selected.into_iter().collect()
}

fn align_to_week_start(date: NaiveDate, wkst: Weekday) -> NaiveDate {
    let cur = i64::from(date.weekday().num_days_from_monday());
    let target = i64::from(wkst.num_days_from_monday());
    let diff = (cur - target).rem_euclid(7);
    date - Duration::days(diff)
}

fn add_months(year: i32, month: u32, delta: i64) -> (i32, u32) {
    let total = i64::from(year) * 12 + i64::from(month - 1) + delta;
    let new_year = i32::try_from(total.div_euclid(12)).unwrap_or(9999);
    let new_month = u32::try_from(total.rem_euclid(12) + 1).unwrap_or(1);
    (new_year, new_month)
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

fn days_in_year(year: i32) -> u32 {
    if is_leap_year(year) {
        366
    } else {
        365
    }
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

fn resolve_month_day(year: i32, month: u32, md: i8) -> Option<NaiveDate> {
    let dim = i32::try_from(days_in_month(year, month)).ok()?;
    let day = if md > 0 {
        i32::from(md)
    } else {
        dim + 1 + i32::from(md)
    };
    if day < 1 || day > dim {
        return None;
    }
    NaiveDate::from_ymd_opt(year, month, u32::try_from(day).ok()?)
}

fn matches_month_day(date: NaiveDate, rules: &[i8]) -> bool {
    let dim = i32::try_from(days_in_month(date.year(), date.month())).unwrap_or(31);
    let d = i32::try_from(date.day()).unwrap_or(1);
    rules.iter().any(|&md| {
        if md > 0 {
            d == i32::from(md)
        } else {
            d == dim + 1 + i32::from(md)
        }
    })
}

fn resolve_year_day(year: i32, yd: i16) -> Option<NaiveDate> {
    let diy = i32::try_from(days_in_year(year)).ok()?;
    let ord = if yd > 0 {
        i32::from(yd)
    } else {
        diy + 1 + i32::from(yd)
    };
    if ord < 1 || ord > diy {
        return None;
    }
    NaiveDate::from_yo_opt(year, u32::try_from(ord).ok()?)
}

fn matches_year_day(date: NaiveDate, rules: &[i16]) -> bool {
    let diy = i32::try_from(days_in_year(date.year())).unwrap_or(365);
    let ord = i32::try_from(date.ordinal()).unwrap_or(1);
    rules.iter().any(|&yd| {
        if yd > 0 {
            ord == i32::from(yd)
        } else {
            ord == diy + 1 + i32::from(yd)
        }
    })
}

/// Find the start date of RFC 5545 week 1 for `year` given `wkst`:
/// the first week (starting on `wkst`) that contains at least 4 days in `year`.
fn week1_start(year: i32, wkst: Weekday) -> Option<NaiveDate> {
    let jan1 = NaiveDate::from_ymd_opt(year, 1, 1)?;
    let w_start = align_to_week_start(jan1, wkst);
    let days_in_prev_year = (jan1 - w_start).num_days();
    let days_in_cur_year = 7 - days_in_prev_year;
    if days_in_cur_year >= 4 {
        Some(w_start)
    } else {
        Some(w_start + Duration::days(7))
    }
}

fn dates_for_week_no(year: i32, wn: i8, wkst: Weekday) -> Vec<NaiveDate> {
    let Some(w1) = week1_start(year, wkst) else {
        return Vec::new();
    };
    let Some(next_w1) = week1_start(year + 1, wkst) else {
        return Vec::new();
    };
    let total_weeks = (next_w1 - w1).num_days() / 7;
    let target_week = if wn > 0 {
        i64::from(wn)
    } else {
        total_weeks + 1 + i64::from(wn)
    };
    if target_week < 1 || target_week > total_weeks {
        return Vec::new();
    }
    let start = w1 + Duration::weeks(target_week - 1);
    (0..7)
        .map(|delta| start + Duration::days(delta))
        .filter(|d| d.year() == year)
        .collect()
}

/// A single expanded occurrence of a recurring or standalone component.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Occurrence {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub recurrence_id: Option<DateTime<Utc>>,
    pub cancelled: bool,
    pub transparent: bool,
    pub tentative: bool,
}

/// An override component identified by `RECURRENCE-ID` inside the same `VCALENDAR`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecurrenceOverride {
    pub recurrence_id: DateTime<Utc>,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub cancelled: bool,
    pub transparent: bool,
    pub tentative: bool,
}

/// Expand a master component's recurrence set (`RRULE` + `RDATE` - `EXDATE` + `RECURRENCE-ID`
/// overrides) into concrete UTC `Occurrence` intervals intersecting `[window_start, window_end)`.
#[allow(clippy::too_many_arguments)]
pub fn expand_recurrence_set(
    dtstart: IcalDateTime,
    duration: Duration,
    rrules: &[RRule],
    rdates: &[DateTime<Utc>],
    exdates: &[DateTime<Utc>],
    overrides: &[RecurrenceOverride],
    cancelled: bool,
    transparent: bool,
    tentative: bool,
    window_start: Option<DateTime<Utc>>,
    window_end: Option<DateTime<Utc>>,
) -> Vec<Occurrence> {
    expand_recurrence_set_with_vtz(
        dtstart,
        None,
        duration,
        rrules,
        rdates,
        exdates,
        &HashSet::new(),
        overrides,
        cancelled,
        transparent,
        tentative,
        window_start,
        window_end,
    )
}

/// Expand a master component's recurrence set with optional custom `VTIMEZONE` DST resolution
/// and date-only `EXDATE;VALUE=DATE` exclusions.
#[allow(clippy::too_many_arguments)]
pub fn expand_recurrence_set_with_vtz<S: std::hash::BuildHasher>(
    dtstart: IcalDateTime,
    vtz: Option<&VTimezoneDef>,
    duration: Duration,
    rrules: &[RRule],
    rdates: &[DateTime<Utc>],
    exdates: &[DateTime<Utc>],
    exdate_dates: &HashSet<NaiveDate, S>,
    overrides: &[RecurrenceOverride],
    cancelled: bool,
    transparent: bool,
    tentative: bool,
    window_start: Option<DateTime<Utc>>,
    window_end: Option<DateTime<Utc>>,
) -> Vec<Occurrence> {
    let mut starts: Vec<DateTime<Utc>> = Vec::new();
    let base_start = dtstart.to_utc_with_vtz(vtz);

    if rrules.is_empty() {
        starts.push(base_start);
    } else {
        let limit_end = window_end.map(|we| we + Duration::days(1));
        for rule in rrules {
            starts.extend(rule.expand_with_vtz(dtstart, vtz, limit_end));
        }
        if !starts.contains(&base_start) {
            starts.push(base_start);
        }
    }

    starts.extend(rdates.iter().copied());
    starts.sort_unstable();
    starts.dedup();

    let ex_set: HashSet<DateTime<Utc>> = exdates.iter().copied().collect();
    let override_map: BTreeMap<DateTime<Utc>, &RecurrenceOverride> =
        overrides.iter().map(|o| (o.recurrence_id, o)).collect();

    let mut used_overrides: HashSet<DateTime<Utc>> = HashSet::new();
    let mut out = Vec::new();

    for occ_start in starts {
        if ex_set.contains(&occ_start) || exdate_dates.contains(&occ_start.date_naive()) {
            continue;
        }
        if let Some(ov) = override_map.get(&occ_start) {
            used_overrides.insert(occ_start);
            if !ov.cancelled && intersects_window(ov.start, ov.end, window_start, window_end) {
                out.push(Occurrence {
                    start: ov.start,
                    end: ov.end,
                    recurrence_id: Some(ov.recurrence_id),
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
                recurrence_id: Some(occ_start),
                cancelled,
                transparent,
                tentative,
            });
        }
    }

    // Include any override whose original recurrence_id was outside the master window
    // (or excluded by EXDATE) but whose rescheduled time lands inside the query window.
    for (rec_id, ov) in override_map {
        if used_overrides.contains(&rec_id) || ov.cancelled {
            continue;
        }
        if intersects_window(ov.start, ov.end, window_start, window_end) {
            out.push(Occurrence {
                start: ov.start,
                end: ov.end,
                recurrence_id: Some(ov.recurrence_id),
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
