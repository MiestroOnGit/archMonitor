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
    /// The worst value that one of `recorded` may become. Below a minimum, lower
    /// is worse.
    pub(crate) fn worst(self, recorded: u64, lower_is_worse: bool) -> u64 {
        let room = match self {
            Self::Percent(percent) => recorded.saturating_mul(percent) / 100,
            Self::Any => u64::MAX,
        };
        if lower_is_worse {
            recorded.saturating_sub(room)
        } else {
            recorded.saturating_add(room)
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
        assert_eq!(growth.worst(100, false), 110);
        assert_eq!(growth.worst(5, false), 5);
        assert_eq!(growth.worst(1, true), 1);
        assert_eq!(growth.worst(20, true), 18);
    }

    #[test]
    fn any_and_huge_numbers_have_no_limit() {
        assert_eq!(Growth::Any.worst(1, false), u64::MAX);
        assert_eq!(Growth::Any.worst(7, true), 0);
        assert_eq!(Growth::Percent(u64::MAX).worst(u64::MAX, false), u64::MAX);
        assert_eq!(Growth::Percent(0).worst(100, false), 100);
    }
}
