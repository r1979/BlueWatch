//! Wall-clock time as used everywhere outside the UI (plan §2.5).

use core::fmt;

/// Milliseconds since the Unix epoch, UTC.
///
/// The only wall-clock time type in the backend. Local time exists only in the UI.
#[derive(
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Debug,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(transparent)]
pub struct UtcMs(i64);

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

    /// Adds a signed number of milliseconds, or `None` on overflow.
    #[must_use]
    pub const fn checked_add_millis(self, ms: i64) -> Option<Self> {
        match self.0.checked_add(ms) {
            Some(v) => Some(Self(v)),
            None => None,
        }
    }

    /// Signed difference `self - earlier` in milliseconds, or `None` on overflow.
    #[must_use]
    pub const fn checked_millis_since(self, earlier: Self) -> Option<i64> {
        self.0.checked_sub(earlier.0)
    }
}

impl fmt::Display for UtcMs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}ms", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::UtcMs;
    use proptest::prelude::*;

    #[test]
    fn epoch_is_zero() {
        assert_eq!(UtcMs::EPOCH.as_millis(), 0);
        assert_eq!(UtcMs::default(), UtcMs::EPOCH);
    }

    #[test]
    fn displays_as_millis() {
        assert_eq!(UtcMs::from_millis(-5).to_string(), "-5ms");
    }

    #[test]
    fn overflow_is_reported_not_wrapped() {
        assert_eq!(UtcMs::from_millis(i64::MAX).checked_add_millis(1), None);
        assert_eq!(
            UtcMs::from_millis(i64::MIN).checked_millis_since(UtcMs::from_millis(1)),
            None
        );
    }

    proptest! {
        #[test]
        fn add_then_diff_round_trips(base in -1_i64 << 52..1_i64 << 52, delta in -1_i64 << 40..1_i64 << 40) {
            let t = UtcMs::from_millis(base);
            let later = t.checked_add_millis(delta).unwrap();
            prop_assert_eq!(later.checked_millis_since(t), Some(delta));
        }

        #[test]
        fn ordering_matches_millis(a: i64, b: i64) {
            prop_assert_eq!(UtcMs::from_millis(a).cmp(&UtcMs::from_millis(b)), a.cmp(&b));
        }
    }
}
