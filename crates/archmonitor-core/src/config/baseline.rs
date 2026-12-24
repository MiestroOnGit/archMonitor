use serde::de::{Error as DeError, Unexpected, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

/// How the findings that the baseline accepts are held to it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BaselineConfig {
    #[serde(default)]
    pub growth: Option<Growth>,
}

/// How much worse than its recorded value an accepted finding may get.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Growth {
    /// A share of the recorded value, rounded down.
    Percent(u64),
    Any,
}

impl Default for Growth {
    fn default() -> Self {
        Self::Percent(10)
    }
}

impl Growth {
    /// Whether a value of `recorded` may have become `value`. Below a minimum,
    /// lower is worse.
    pub(crate) fn allows(self, recorded: u64, value: u64, lower_is_worse: bool) -> bool {
        let Self::Percent(percent) = self else {
            return true;
        };
        let room = recorded.saturating_mul(percent) / 100;
        if lower_is_worse {
            value >= recorded.saturating_sub(room)
        } else {
            value <= recorded.saturating_add(room)
        }
    }
}

impl Serialize for Growth {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Percent(percent) => serializer.serialize_u64(*percent),
            Self::Any => serializer.serialize_str("any"),
        }
    }
}

impl<'de> Deserialize<'de> for Growth {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(GrowthVisitor)
    }
}

struct GrowthVisitor;

impl Visitor<'_> for GrowthVisitor {
    type Value = Growth;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a percentage as a whole number, such as 10, or `any`")
    }

    fn visit_u64<E: DeError>(self, value: u64) -> Result<Growth, E> {
        Ok(Growth::Percent(value))
    }

    fn visit_i64<E: DeError>(self, value: i64) -> Result<Growth, E> {
        let percent = u64::try_from(value).map(Growth::Percent);
        percent.map_err(|_| E::invalid_value(Unexpected::Signed(value), &self))
    }

    fn visit_str<E: DeError>(self, value: &str) -> Result<Growth, E> {
        match value {
            "any" => Ok(Growth::Any),
            _ => Err(E::invalid_value(Unexpected::Str(value), &self)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Growth;

    #[test]
    fn the_allowance_is_rounded_down() {
        let growth = Growth::default();
        assert!(growth.allows(100, 110, false));
        assert!(!growth.allows(100, 111, false));
        assert!(growth.allows(5, 5, false));
        assert!(!growth.allows(5, 6, false));
        assert!(growth.allows(100, 3, false), "an improvement");
    }

    #[test]
    fn below_a_minimum_lower_is_worse() {
        let growth = Growth::default();
        assert!(growth.allows(1, 2, true));
        assert!(!growth.allows(1, 0, true));
        assert!(growth.allows(20, 18, true));
        assert!(!growth.allows(20, 17, true));
    }

    #[test]
    fn any_and_huge_numbers_have_no_limit() {
        assert!(Growth::Any.allows(1, u64::MAX, false));
        assert!(Growth::Percent(u64::MAX).allows(u64::MAX, u64::MAX, false));
        assert!(!Growth::Percent(0).allows(100, 101, false));
    }
}
