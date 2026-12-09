//! Wall-clock time as used everywhere outside the UI (plan §2.5).

use core::fmt;

use serde::{Deserialize, Serialize};

/// Milliseconds since the Unix epoch, UTC.
///
/// The only wall-clock time type in the backend. Local time exists only in the UI.
/// Serializes as a bare integer of milliseconds.
#[derive(
    Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct UtcMs(i64);

/// A signed span of time in milliseconds.
///
/// Serializes as a bare integer of milliseconds.
#[derive(
    Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default, Serialize, Deserialize,
)]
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
}

impl UtcMs {
    /// The Unix epoch.
    pub const EPOCH: Self = Self(0);

    /// Wraps a millisecond count since the Unix epoch.
    #[must_use]
    pub const fn from_millis(ms: i64) -> Self {
        Self(ms)
    }

    /// Milliseconds since the Unix epoch.
    #[must_use]
    pub const fn as_millis(self) -> i64 {
        self.0
    }

    /// Adds a signed span, or `None` on overflow.
    #[must_use]
    pub const fn checked_add(self, d: DurationMs) -> Option<Self> {
        match self.0.checked_add(d.0) {
            Some(v) => Some(Self(v)),
            None => None,
        }
    }

    /// Signed span `self - earlier`, or `None` on overflow.
    #[must_use]
    pub const fn checked_duration_since(self, earlier: Self) -> Option<DurationMs> {
        match self.0.checked_sub(earlier.0) {
            Some(v) => Some(DurationMs(v)),
            None => None,
        }
    }
}

/// Human-readable form for debugging and logs, e.g. `-5ms`. Not a wire format: the wire
/// form is the serde integer.
impl fmt::Display for UtcMs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}ms", self.0)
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
    use super::{DurationMs, UtcMs};
    use proptest::prelude::*;

    #[test]
    fn epoch_is_zero() {
        assert_eq!(UtcMs::EPOCH.as_millis(), 0);
        assert_eq!(UtcMs::default(), UtcMs::EPOCH);
        assert_eq!(DurationMs::default(), DurationMs::ZERO);
    }

    #[test]
    fn displays_as_millis() {
        assert_eq!(UtcMs::from_millis(-5).to_string(), "-5ms");
        assert_eq!(DurationMs::from_millis(5).to_string(), "5ms");
    }

    #[test]
    fn serializes_as_bare_integer() {
        assert_eq!(
            serde_json::to_string(&UtcMs::from_millis(42)).unwrap(),
            "42"
        );
        assert_eq!(
            serde_json::to_string(&DurationMs::from_millis(-7)).unwrap(),
            "-7"
        );
        assert_eq!(
            serde_json::from_str::<UtcMs>("42").unwrap(),
            UtcMs::from_millis(42)
        );
        assert!(serde_json::from_str::<UtcMs>("\"42\"").is_err());
    }

    #[test]
    fn overflow_is_reported_not_wrapped() {
        assert_eq!(
            UtcMs::from_millis(i64::MAX).checked_add(DurationMs::from_millis(1)),
            None
        );
        assert_eq!(
            UtcMs::from_millis(i64::MIN).checked_duration_since(UtcMs::from_millis(1)),
            None
        );
    }

    proptest! {
        #[test]
        fn add_then_diff_round_trips(base in -1_i64 << 52..1_i64 << 52, delta in -1_i64 << 40..1_i64 << 40) {
            let t = UtcMs::from_millis(base);
            let d = DurationMs::from_millis(delta);
            let later = t.checked_add(d);
            prop_assert!(later.is_some());
            if let Some(later) = later {
                prop_assert_eq!(later.checked_duration_since(t), Some(d));
            }
        }

        #[test]
        fn ordering_matches_millis(a: i64, b: i64) {
            prop_assert_eq!(UtcMs::from_millis(a).cmp(&UtcMs::from_millis(b)), a.cmp(&b));
        }
    }
}
