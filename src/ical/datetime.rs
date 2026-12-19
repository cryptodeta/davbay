use chrono::{DateTime, Duration, LocalResult, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;

use crate::ical::error::IcalError;

/// A parsed RFC 5545 date or date-time value preserving timezone semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IcalDateTime {
    /// All-day date (`VALUE=DATE`, e.g. `20261218`).
    Date(NaiveDate),
    /// Floating local date-time without a timezone (`20261218T090000`).
    Floating(NaiveDateTime),
    /// UTC date-time (`20261218T090000Z`).
    Utc(DateTime<Utc>),
    /// Timezone-aware local date-time (`TZID=America/New_York:20261218T090000`).
    Zoned(NaiveDateTime, Tz),
}

impl IcalDateTime {
    /// Parse an RFC 5545 date or date-time string with an optional `TZID` parameter.
    pub fn parse(raw: &str, tzid: Option<&str>) -> Result<Self, IcalError> {
        let s = raw.trim();
        if s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit()) {
            let date = NaiveDate::parse_from_str(s, "%Y%m%d")
                .map_err(|_| IcalError::InvalidDateTime(s.to_owned()))?;
            return Ok(Self::Date(date));
        }

        if let Some(stripped) = s.strip_suffix('Z') {
            let ndt = NaiveDateTime::parse_from_str(stripped, "%Y%m%dT%H%M%S")
                .map_err(|_| IcalError::InvalidDateTime(s.to_owned()))?;
            return Ok(Self::Utc(Utc.from_utc_datetime(&ndt)));
        }

        if let Ok(ndt) = NaiveDateTime::parse_from_str(s, "%Y%m%dT%H%M%S") {
            if let Some(tz_name) = tzid {
                if let Some(tz) = resolve_tz(tz_name) {
                    return Ok(Self::Zoned(ndt, tz));
                }
            }
            return Ok(Self::Floating(ndt));
        }

        Err(IcalError::InvalidDateTime(s.to_owned()))
    }

    /// Convert this value into a UTC `DateTime<Utc>` instant.
    pub fn to_utc(self) -> DateTime<Utc> {
        match self {
            Self::Date(d) => Utc.from_utc_datetime(&d.and_time(NaiveTime::MIN)),
            Self::Floating(ndt) => Utc.from_utc_datetime(&ndt),
            Self::Utc(dt) => dt,
            Self::Zoned(ndt, tz) => local_to_utc(ndt, tz),
        }
    }

    /// Convert this value into a UTC `DateTime<Utc>` instant, applying a custom
    /// `VTIMEZONE` definition when this value is `Floating` (custom non-IANA `TZID`).
    pub fn to_utc_with_vtz(self, vtz: Option<&VTimezoneDef>) -> DateTime<Utc> {
        match (self, vtz) {
            (Self::Floating(ndt), Some(def)) => def.local_to_utc(ndt),
            _ => self.to_utc(),
        }
    }

    /// Return the local `NaiveDate` of this value (in its timezone if zoned).
    pub fn local_date(self) -> NaiveDate {
        match self {
            Self::Date(d) => d,
            Self::Floating(ndt) | Self::Zoned(ndt, _) => ndt.date(),
            Self::Utc(dt) => dt.date_naive(),
        }
    }

    /// Return the local `NaiveTime` of this value (`00:00:00` for all-day dates).
    pub fn local_time(self) -> NaiveTime {
        match self {
            Self::Date(_) => NaiveTime::MIN,
            Self::Floating(ndt) | Self::Zoned(ndt, _) => ndt.time(),
            Self::Utc(dt) => dt.time(),
        }
    }

    /// True if this is an all-day `DATE` value.
    pub fn is_all_day(self) -> bool {
        matches!(self, Self::Date(_))
    }

    /// Construct an occurrence instant on `date` at local wall-clock `time`, preserving timezone semantics.
    #[must_use]
    pub fn with_local_date_time(self, date: NaiveDate, time: NaiveTime) -> Self {
        match self {
            Self::Date(_) => Self::Date(date),
            Self::Floating(_) => Self::Floating(date.and_time(time)),
            Self::Utc(_) => Self::Utc(Utc.from_utc_datetime(&date.and_time(time))),
            Self::Zoned(_, tz) => Self::Zoned(date.and_time(time), tz),
        }
    }

    /// Construct an occurrence instant on `date` preserving this value's wall-clock time and timezone.
    #[must_use]
    pub fn with_local_date(self, date: NaiveDate) -> Self {
        match self {
            Self::Date(_) => Self::Date(date),
            Self::Floating(ndt) => Self::Floating(date.and_time(ndt.time())),
            Self::Utc(dt) => Self::Utc(Utc.from_utc_datetime(&date.and_time(dt.time()))),
            Self::Zoned(ndt, tz) => Self::Zoned(date.and_time(ndt.time()), tz),
        }
    }
}

/// Convert a local `NaiveDateTime` in `tz` into UTC, handling DST gaps and folds gracefully.
pub fn local_to_utc(ndt: NaiveDateTime, tz: Tz) -> DateTime<Utc> {
    match tz.from_local_datetime(&ndt) {
        LocalResult::Single(dt) => dt.with_timezone(&Utc),
        LocalResult::Ambiguous(earliest, _) => earliest.with_timezone(&Utc),
        LocalResult::None => {
            // Spring-forward DST gap: advance by 1 hour to the first valid local instant.
            let shifted = ndt + Duration::hours(1);
            match tz.from_local_datetime(&shifted) {
                LocalResult::Single(dt) => dt.with_timezone(&Utc),
                LocalResult::Ambiguous(earliest, _) => earliest.with_timezone(&Utc),
                LocalResult::None => Utc.from_utc_datetime(&ndt),
            }
        }
    }
}

/// Resolve an IANA or common Windows/alias timezone identifier into a `chrono_tz::Tz`.
pub fn resolve_tz(tzid: &str) -> Option<Tz> {
    let mut clean = tzid.trim().trim_matches('"');
    for prefix in [
        "/freeassociation.sourceforge.net/",
        "/citadel.org/",
        "/tzurl.org/zoneinfo/",
        "/mozilla.org/20070129_1/",
    ] {
        if let Some(rest) = clean.strip_prefix(prefix) {
            clean = rest.trim_start_matches("Tzfile/");
            break;
        }
    }
    if let Ok(tz) = clean.parse::<Tz>() {
        return Some(tz);
    }
    // Common Windows / Outlook TZID mappings.
    let mapped = match clean {
        "Eastern Standard Time" | "US/Eastern" | "EST5EDT" => "America/New_York",
        "Central Standard Time" | "US/Central" | "CST6CDT" => "America/Chicago",
        "Mountain Standard Time" | "US/Mountain" | "MST7MDT" => "America/Denver",
        "Pacific Standard Time" | "US/Pacific" | "PST8PDT" => "America/Los_Angeles",
        "GMT Standard Time" | "UTC" | "Etc/UTC" | "GMT" | "Z" => "UTC",
        "W. Europe Standard Time" | "Central European Standard Time" => "Europe/Berlin",
        "Romance Standard Time" => "Europe/Paris",
        "Bangladesh Standard Time" => "Asia/Dhaka",
        "India Standard Time" => "Asia/Kolkata",
        "Singapore Standard Time" => "Asia/Singapore",
        "Tokyo Standard Time" => "Asia/Tokyo",
        "AUS Eastern Standard Time" => "Australia/Sydney",
        _ => return None,
    };
    mapped.parse::<Tz>().ok()
}

/// Convenience helper: parse an RFC 5545 date or date-time into UTC.
pub fn parse_ical_datetime(raw: &str) -> Option<DateTime<Utc>> {
    IcalDateTime::parse(raw, None)
        .ok()
        .map(IcalDateTime::to_utc)
}

/// Format a UTC `DateTime<Utc>` in RFC 5545 UTC format (`YYYYMMDDTHHMMSSZ`).
pub fn format_ical_utc(dt: DateTime<Utc>) -> String {
    dt.format("%Y%m%dT%H%M%SZ").to_string()
}

/// Parse an RFC 5545 `DURATION` value (e.g. `PT1H30M`, `P1D`, `P2W`, `-PT15M`).
pub fn parse_ical_duration(raw: &str) -> Result<Duration, IcalError> {
    let s = raw.trim();
    let (neg, rest) = if let Some(r) = s.strip_prefix('-') {
        (true, r)
    } else if let Some(r) = s.strip_prefix('+') {
        (false, r)
    } else {
        (false, s)
    };

    let rest = rest
        .strip_prefix('P')
        .ok_or_else(|| IcalError::InvalidDateTime(s.to_owned()))?;
    if rest.is_empty() {
        return Err(IcalError::InvalidDateTime(s.to_owned()));
    }

    let mut total_secs: i64 = 0;
    let mut in_time = false;
    let mut num_buf = String::new();
    let mut saw_any = false;

    for ch in rest.chars() {
        if ch == 'T' {
            in_time = true;
            continue;
        }
        if ch.is_ascii_digit() {
            num_buf.push(ch);
            continue;
        }
        if num_buf.is_empty() {
            return Err(IcalError::InvalidDateTime(s.to_owned()));
        }
        let n: i64 = num_buf
            .parse()
            .map_err(|_| IcalError::InvalidDateTime(s.to_owned()))?;
        num_buf.clear();
        saw_any = true;
        match (in_time, ch) {
            (false, 'W') => total_secs += n * 7 * 86_400,
            (false, 'D') => total_secs += n * 86_400,
            (true, 'H') => total_secs += n * 3_600,
            (true, 'M') => total_secs += n * 60,
            (true, 'S') => total_secs += n,
            _ => return Err(IcalError::InvalidDateTime(s.to_owned())),
        }
    }

    if !saw_any || !num_buf.is_empty() {
        return Err(IcalError::InvalidDateTime(s.to_owned()));
    }

    let dur = Duration::seconds(total_secs);
    Ok(if neg { -dur } else { dur })
}

/// Parse an RFC 5545 UTC offset string (`+HHMM`, `-HHMM`, `+HHMMSS`, or `-HHMMSS`) into seconds.
pub fn parse_utc_offset_secs(raw: &str) -> Option<i32> {
    let s = raw.trim();
    let (sign, digits) = if let Some(r) = s.strip_prefix('+') {
        (1i32, r)
    } else {
        let r = s.strip_prefix('-')?;
        (-1i32, r)
    };
    if !digits.is_ascii() || (digits.len() != 4 && digits.len() != 6) {
        return None;
    }
    let hours: i32 = digits[0..2].parse().ok()?;
    let mins: i32 = digits[2..4].parse().ok()?;
    let secs: i32 = if digits.len() == 6 {
        digits[4..6].parse().ok()?
    } else {
        0
    };
    if hours > 23 || mins > 59 || secs > 59 {
        return None;
    }
    Some(sign * (hours * 3600 + mins * 60 + secs))
}

/// A single `STANDARD` or `DAYLIGHT` observance rule inside a `VTIMEZONE` component.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VTimezoneRule {
    /// True for `DAYLIGHT`, false for `STANDARD`.
    pub is_daylight: bool,
    /// Local wall-clock `DTSTART` where this observance begins.
    pub dtstart: NaiveDateTime,
    /// Offset in seconds before the transition (`TZOFFSETFROM`).
    pub offset_from_secs: i32,
    /// Offset in seconds after the transition (`TZOFFSETTO`).
    pub offset_to_secs: i32,
    /// Optional recurrence rule (`RRULE`) for annual DST transitions.
    pub rrule: Option<String>,
    /// Optional explicit transition dates (`RDATE`).
    pub rdates: Vec<NaiveDateTime>,
}

/// Parsed `VTIMEZONE` component providing DST-aware local-to-UTC conversion for custom `TZID`s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VTimezoneDef {
    /// The `TZID` identifier declared by the `VTIMEZONE`.
    pub tzid: String,
    /// Parsed `STANDARD` and `DAYLIGHT` transition rules.
    pub rules: Vec<VTimezoneRule>,
}

impl VTimezoneDef {
    /// Convert a local wall-clock `NaiveDateTime` in this `VTIMEZONE` into UTC,
    /// selecting the active `STANDARD` or `DAYLIGHT` offset at `ndt`.
    pub fn local_to_utc(&self, ndt: NaiveDateTime) -> DateTime<Utc> {
        if self.rules.is_empty() {
            if let Some(tz) = resolve_tz(&self.tzid) {
                return local_to_utc(ndt, tz);
            }
            return Utc.from_utc_datetime(&ndt);
        }

        let mut best_transition: Option<(NaiveDateTime, i32)> = None;
        let window_end = Utc.from_utc_datetime(&ndt) + Duration::days(2);

        for rule in &self.rules {
            let mut candidates: Vec<NaiveDateTime> = Vec::new();
            if rule.dtstart <= ndt {
                candidates.push(rule.dtstart);
            }
            for &rd in &rule.rdates {
                if rd <= ndt {
                    candidates.push(rd);
                }
            }
            if let Some(ref rrule_raw) = rule.rrule {
                if let Ok(parsed) = crate::ical::rrule::RRule::parse(rrule_raw) {
                    // For unbounded yearly DST rules, fast-forward dtstart to ndt.year() - 1
                    // to avoid expanding decades of transitions unnecessarily.
                    let anchor_dt = if parsed.count.is_none()
                        && parsed.freq == crate::ical::rrule::Frequency::Yearly
                        && parsed.interval == 1
                        && chrono::Datelike::year(&ndt) > chrono::Datelike::year(&rule.dtstart) + 1
                    {
                        let target_year = chrono::Datelike::year(&ndt) - 1;
                        NaiveDate::from_ymd_opt(
                            target_year,
                            chrono::Datelike::month(&rule.dtstart),
                            chrono::Datelike::day(&rule.dtstart).min(28),
                        )
                        .map_or(rule.dtstart, |d| d.and_time(rule.dtstart.time()))
                    } else {
                        rule.dtstart
                    };
                    let occs = parsed.expand(IcalDateTime::Floating(anchor_dt), Some(window_end));
                    for occ in occs {
                        let local_occ = occ.naive_utc();
                        if local_occ <= ndt {
                            candidates.push(local_occ);
                        }
                    }
                }
            }

            if let Some(latest) = candidates.into_iter().max() {
                let is_newer = best_transition.is_none_or(|(prev, _)| latest > prev);
                if is_newer {
                    best_transition = Some((latest, rule.offset_to_secs));
                }
            }
        }

        let offset_secs = best_transition.map_or_else(
            || {
                self.rules
                    .iter()
                    .find(|r| !r.is_daylight)
                    .or_else(|| self.rules.first())
                    .map_or(0, |r| r.offset_from_secs)
            },
            |(_, off)| off,
        );

        Utc.from_utc_datetime(&ndt) - Duration::seconds(i64::from(offset_secs))
    }
}

/// Map of `TZID` -> `VTimezoneDef` extracted from a `VCALENDAR`'s `VTIMEZONE` components.
pub type VTimezoneMap = std::collections::BTreeMap<String, VTimezoneDef>;
