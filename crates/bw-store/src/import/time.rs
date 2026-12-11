//! 2.1 time stamps: naive local wall-clock times (`datetime.now().isoformat()`, hour keys
//! `YYYY-MM-DDTHH`) and SQLite `CURRENT_TIMESTAMP` values, which are UTC.

use bw_model::UtcMs;

/// A naive wall-clock time as 2.1 stored it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalTime {
    /// Year.
    pub year: i16,
    /// Month, 1–12.
    pub month: i8,
    /// Day, 1–31.
    pub day: i8,
    /// Hour, 0–23.
    pub hour: i8,
    /// Minute, 0–59.
    pub minute: i8,
    /// Second, 0–59.
    pub second: i8,
    /// Microseconds, 0–999 999.
    pub micros: i32,
}

/// Turns 2.1's local wall-clock times into UTC instants. `None` for a time the zone does
/// not know how to place; ambiguous and skipped times are the implementation's to resolve.
pub trait LocalClock {
    /// The instants `t` names in the source's time zone, first pass then second pass.
    /// Both are the same unless `t` falls in an hour repeated when the clocks go back.
    fn passes(&self, t: &LocalTime) -> Option<(UtcMs, UtcMs)>;

    /// The instant `t` names, reading a repeated hour as its first pass.
    fn to_utc(&self, t: &LocalTime) -> Option<UtcMs> {
        self.passes(t).map(|(first, _)| first)
    }
}

fn num<T: std::str::FromStr>(s: &str, len: usize) -> Option<T> {
    (s.len() == len && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse().ok())
        .flatten()
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

impl LocalTime {
    /// Parses `YYYY-MM-DD[T| ]HH[:MM[:SS[.f{1,6}]]]`; anything else (time zone suffixes
    /// included, which 2.1 never wrote) is `None`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        let (date, time) = s.split_at_checked(10)?;
        let mut d = date.split('-');
        let (year, month, day) = (
            num::<i16>(d.next()?, 4)?,
            num::<i8>(d.next()?, 2)?,
            num::<i8>(d.next()?, 2)?,
        );
        if d.next().is_some() {
            return None;
        }
        let time = time.strip_prefix(['T', ' '])?;
        let (time, frac) = time
            .split_once('.')
            .map_or((time, None), |(a, b)| (a, Some(b)));
        let mut t = time.split(':');
        let hour = num::<i8>(t.next()?, 2)?;
        let minute = t.next().map_or(Some(0), |m| num::<i8>(m, 2))?;
        let second = t.next().map_or(Some(0), |m| num::<i8>(m, 2))?;
        if t.next().is_some() || (frac.is_some() && time.len() != 8) {
            return None;
        }
        let micros = match frac {
            None => 0,
            Some(f) if (1..=6).contains(&f.len()) && f.bytes().all(|b| b.is_ascii_digit()) => {
                format!("{f:0<6}").parse().ok()?
            }
            Some(_) => return None,
        };
        let v = Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
            micros,
        };
        v.is_valid().then_some(v)
    }

    fn is_valid(&self) -> bool {
        (1..=12).contains(&self.month)
            && self.day >= 1
            && i64::from(self.day) <= days_in_month(i64::from(self.year), i64::from(self.month))
            && (0..24).contains(&self.hour)
            && (0..60).contains(&self.minute)
            && (0..60).contains(&self.second)
    }

    /// The instant this names when read as UTC (for `CURRENT_TIMESTAMP` columns), or `None`
    /// before 1970 (outside [`UtcMs`], ADR-028).
    #[must_use]
    pub fn as_utc(&self) -> Option<UtcMs> {
        // Howard Hinnant's days_from_civil.
        let (m, d) = (i64::from(self.month), i64::from(self.day));
        let y = i64::from(self.year) - i64::from(m <= 2);
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146_097 + doe - 719_468;
        let secs = days * 86_400
            + i64::from(self.hour) * 3600
            + i64::from(self.minute) * 60
            + i64::from(self.second);
        UtcMs::from_millis(secs * 1000 + i64::from(self.micros) / 1000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_2_1_shapes() {
        let t = LocalTime::parse("2026-10-25T02:30:05.25")
            .and_then(|t| t.as_utc())
            .map(UtcMs::as_millis);
        assert_eq!(t, Some(1_792_895_405_250));
        assert_eq!(
            LocalTime::parse("2026-10-25 02:30:05")
                .and_then(|t| t.as_utc())
                .map(UtcMs::as_millis),
            Some(1_792_895_405_000)
        );
        assert_eq!(
            LocalTime::parse("2026-10-25T02")
                .and_then(|t| t.as_utc())
                .map(UtcMs::as_millis),
            Some(1_792_893_600_000)
        );
        assert_eq!(
            LocalTime::parse("1970-01-01T00:00:00")
                .and_then(|t| t.as_utc())
                .map(UtcMs::as_millis),
            Some(0)
        );
        assert_eq!(
            LocalTime::parse("2024-02-29T23:59:59.999999").map(|t| t.micros),
            Some(999_999)
        );
    }

    #[test]
    fn refuses_other_shapes() {
        for s in [
            "",
            "2026-10-25",
            "2026-10-25T2",
            "2026-13-01T00",
            "2025-02-29T00",
            "2026-10-25T24:00",
            "2026-10-25T10:00:00+02:00",
            "2026-10-25T10:00.5",
            "2026-10-25T10:00:00.1234567",
            "2026-10-25T10:00:00.",
            "2026-10-25X10",
            "2026-10-25T10:00:00:00",
            "20x6-10-25T10",
        ] {
            assert_eq!(LocalTime::parse(s), None, "{s}");
        }
    }
}
