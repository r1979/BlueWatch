//! Wall-clock time as used everywhere outside the UI (plan §2.5).

use core::fmt;

use serde::{Deserialize, Serialize};

/// Milliseconds since the Unix epoch, UTC.
///
/// The only wall-clock time type in the backend. Local time exists only in the UI.
/// Always within [`UtcMs::MIN`] ..= [`UtcMs::MAX`] (ADR-028). Serializes as a bare integer of
/// milliseconds; deserializing an integer outside that range fails. There is deliberately no
/// `Default`: an instant must come from a clock or from input, never from a forgotten field.
/// There is no `Display` either: logs record the integer (`as_millis()`) or the `Debug` form
/// (`UtcMs(5)`), and a readable date is produced at the edges with jiff (ADR-007).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
#[serde(try_from = "i64", into = "i64")]
pub struct UtcMs(i64);

/// A millisecond count outside the range a [`UtcMs`] may hold.
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
#[error("{0} ms is outside 1970-01-01T00:00:00Z ..= 9999-12-31T23:59:59.999Z")]
pub struct OutOfRange(i64);

impl OutOfRange {
    /// The rejected millisecond count.
    #[must_use]
    pub const fn millis(self) -> i64 {
        self.0
    }
}

/// A signed span of time in milliseconds.
///
/// Any `i64` is valid, unlike [`UtcMs`] (ADR-028 limits instants, not spans); the checked
/// operations report overflow, including negating `i64::MIN`. Serializes as a bare integer of
/// milliseconds. There is deliberately no `Default`: a forgotten timeout must not silently
/// become zero; write [`DurationMs::ZERO`] when meant.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DurationMs(i64);

impl DurationMs {
    /// A zero-length span.
    pub const ZERO: Self = Self(0);

    /// Wraps a signed number of milliseconds.
    #[must_use]
    pub const fn from_millis(ms: i64) -> Self {
        Self(ms)
    }

    /// The span in milliseconds.
    #[must_use]
    pub const fn as_millis(self) -> i64 {
        self.0
    }

    /// `self + other`, or `None` on overflow.
    #[must_use]
    pub const fn checked_add(self, other: Self) -> Option<Self> {
        match self.0.checked_add(other.0) {
            Some(v) => Some(Self(v)),
            None => None,
        }
    }

    /// `self - other`, or `None` on overflow.
    #[must_use]
    pub const fn checked_sub(self, other: Self) -> Option<Self> {
        match self.0.checked_sub(other.0) {
            Some(v) => Some(Self(v)),
            None => None,
        }
    }

    /// `-self`, or `None` for the most negative span, which has no positive counterpart.
    #[must_use]
    pub const fn checked_neg(self) -> Option<Self> {
        match self.0.checked_neg() {
            Some(v) => Some(Self(v)),
            None => None,
        }
    }
}

impl UtcMs {
    /// The smallest valid instant, the Unix epoch `1970-01-01T00:00:00.000Z`.
    pub const MIN: Self = Self(0);

    /// The largest valid instant, `9999-12-31T23:59:59.999Z`.
    pub const MAX: Self = Self(253_402_300_799_999);

    /// Wraps a millisecond count since the Unix epoch, or `None` if it is outside
    /// [`UtcMs::MIN`] ..= [`UtcMs::MAX`].
    #[must_use]
    pub const fn from_millis(ms: i64) -> Option<Self> {
        if ms >= Self::MIN.0 && ms <= Self::MAX.0 {
            Some(Self(ms))
        } else {
            None
        }
    }

    /// Milliseconds since the Unix epoch.
    #[must_use]
    pub const fn as_millis(self) -> i64 {
        self.0
    }

    /// Adds a signed span, or `None` if the result leaves the valid range.
    #[must_use]
    pub const fn checked_add(self, d: DurationMs) -> Option<Self> {
        match self.0.checked_add(d.0) {
            Some(v) => Self::from_millis(v),
            None => None,
        }
    }

    /// Signed span `self - earlier`; negative if `earlier` is later.
    ///
    /// Cannot overflow: both instants lie in `0 ..= MAX` (ADR-028), so the difference is within
    /// `-MAX ..= MAX`, far inside `i64`.
    #[must_use]
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "both operands are in 0..=MAX (ADR-028), so the difference cannot overflow"
    )]
    pub const fn duration_since(self, earlier: Self) -> DurationMs {
        // The invariant, checked here so the safety argument does not rest on code elsewhere.
        debug_assert!(self.0 >= Self::MIN.0 && self.0 <= Self::MAX.0);
        debug_assert!(earlier.0 >= Self::MIN.0 && earlier.0 <= Self::MAX.0);
        DurationMs(self.0 - earlier.0)
    }
}

impl TryFrom<i64> for UtcMs {
    type Error = OutOfRange;

    fn try_from(ms: i64) -> Result<Self, OutOfRange> {
        Self::from_millis(ms).ok_or(OutOfRange(ms))
    }
}

impl From<UtcMs> for i64 {
    fn from(t: UtcMs) -> Self {
        t.0
    }
}

/// Human-readable form for debugging and logs, e.g. `5ms`. Not a wire format.
impl fmt::Display for DurationMs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}ms", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::{DurationMs, OutOfRange, UtcMs};
    use proptest::prelude::*;

    const MAX_MS: i64 = UtcMs::MAX.as_millis();

    fn t(ms: i64) -> UtcMs {
        UtcMs::from_millis(ms).unwrap()
    }

    #[test]
    fn min_is_the_epoch() {
        assert_eq!(UtcMs::MIN.as_millis(), 0);
        assert_eq!(DurationMs::ZERO.as_millis(), 0);
    }

    #[test]
    fn range_bounds_are_inclusive() {
        assert_eq!(UtcMs::from_millis(0), Some(UtcMs::MIN));
        assert_eq!(UtcMs::from_millis(MAX_MS), Some(UtcMs::MAX));
        assert_eq!(UtcMs::from_millis(-1), None);
        assert_eq!(UtcMs::from_millis(MAX_MS + 1), None);
        assert_eq!(UtcMs::try_from(-1), Err(OutOfRange(-1)));
        assert_eq!(
            UtcMs::try_from(i64::MAX).map_err(OutOfRange::millis),
            Err(i64::MAX)
        );
    }

    #[test]
    fn instant_and_span_are_distinct_in_logs() {
        assert_eq!(format!("{:?}", t(5)), "UtcMs(5)");
        assert_eq!(DurationMs::from_millis(-5).to_string(), "-5ms");
    }

    #[test]
    fn serializes_as_bare_integer() {
        assert_eq!(serde_json::to_string(&t(42)).unwrap(), "42");
        assert_eq!(
            serde_json::to_string(&DurationMs::from_millis(-7)).unwrap(),
            "-7"
        );
        assert_eq!(serde_json::from_str::<UtcMs>("42").unwrap(), t(42));
        assert!(serde_json::from_str::<UtcMs>("\"42\"").is_err());
    }

    #[test]
    fn out_of_range_message_names_value_and_bounds() {
        assert_eq!(
            OutOfRange(-1).to_string(),
            "-1 ms is outside 1970-01-01T00:00:00Z ..= 9999-12-31T23:59:59.999Z"
        );
    }

    #[test]
    fn deserialization_rejects_out_of_range() {
        assert!(serde_json::from_str::<UtcMs>("-1").is_err());
        assert!(serde_json::from_str::<UtcMs>("253402300800000").is_err());
        assert_eq!(
            serde_json::from_str::<UtcMs>("253402300799999").unwrap(),
            UtcMs::MAX
        );
    }

    #[test]
    fn duration_since_spans_the_whole_range_both_ways() {
        assert_eq!(
            UtcMs::MAX.duration_since(UtcMs::MIN),
            DurationMs::from_millis(MAX_MS)
        );
        assert_eq!(
            UtcMs::MIN.duration_since(UtcMs::MAX),
            DurationMs::from_millis(-MAX_MS)
        );
        assert_eq!(t(7).duration_since(t(7)), DurationMs::ZERO);
    }

    #[test]
    fn duration_arithmetic_reports_overflow() {
        let max = DurationMs::from_millis(i64::MAX);
        let min = DurationMs::from_millis(i64::MIN);
        let one = DurationMs::from_millis(1);
        assert_eq!(max.checked_add(one), None);
        assert_eq!(min.checked_sub(one), None);
        assert_eq!(min.checked_neg(), None);
        assert_eq!(one.checked_neg(), Some(DurationMs::from_millis(-1)));
        assert_eq!(one.checked_add(one), Some(DurationMs::from_millis(2)));
        assert_eq!(one.checked_sub(one), Some(DurationMs::ZERO));
    }

    #[test]
    fn leaving_the_range_is_reported_not_wrapped() {
        assert_eq!(UtcMs::MAX.checked_add(DurationMs::from_millis(1)), None);
        assert_eq!(UtcMs::MIN.checked_add(DurationMs::from_millis(-1)), None);
        assert_eq!(
            UtcMs::MAX.checked_add(DurationMs::from_millis(i64::MAX)),
            None
        );
    }

    proptest! {
        #[test]
        fn add_then_diff_round_trips(
            base in 1_i64 << 41..1_i64 << 47,
            delta in -1_i64 << 40..1_i64 << 40,
        ) {
            let start = t(base);
            let d = DurationMs::from_millis(delta);
            let later = start.checked_add(d);
            prop_assert!(later.is_some());
            if let Some(later) = later {
                prop_assert_eq!(later.duration_since(start), d);
            }
        }

        #[test]
        fn only_in_range_values_construct(ms: i64) {
            prop_assert_eq!(UtcMs::from_millis(ms).is_some(), (0..=MAX_MS).contains(&ms));
        }

        #[test]
        fn ordering_matches_millis(a in 0..=MAX_MS, b in 0..=MAX_MS) {
            prop_assert_eq!(t(a).cmp(&t(b)), a.cmp(&b));
        }

        #[test]
        fn duration_add_sub_round_trips(
            a in -1_i64 << 62..1_i64 << 62,
            b in -1_i64 << 62..1_i64 << 62,
        ) {
            let (a, b) = (DurationMs::from_millis(a), DurationMs::from_millis(b));
            prop_assert_eq!(a.checked_add(b).and_then(|s| s.checked_sub(b)), Some(a));
        }

        #[test]
        fn json_round_trips(ms in 0..=MAX_MS) {
            let json = serde_json::to_string(&t(ms)).unwrap();
            prop_assert_eq!(serde_json::from_str::<UtcMs>(&json).unwrap(), t(ms));
        }
    }
}
