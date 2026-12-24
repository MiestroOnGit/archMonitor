//! How long a plugin may take to answer.

use anyhow::{bail, Result};
use std::ffi::OsStr;
use std::time::Duration;

/// Whole seconds for both limits. `0` turns them off.
pub const TIMEOUT_VARIABLE: &str = "ARCHMONITOR_PLUGIN_TIMEOUT";

const STARTUP: Duration = Duration::from_secs(10);
const EXTRACTION: Duration = Duration::from_secs(300);

/// The time limits of the two requests. `None` is no limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// For the request without files that every run starts with.
    pub startup: Option<Duration>,
    /// For a request with the files of a project.
    pub extraction: Option<Duration>,
}

impl Limits {
    pub fn from_env() -> Result<Self> {
        Self::parse(std::env::var_os(TIMEOUT_VARIABLE).as_deref())
    }

    /// An empty value counts as unset, which is what a CI variable without a
    /// value turns into.
    fn parse(value: Option<&OsStr>) -> Result<Self> {
        let text = value.map(|value| value.to_string_lossy());
        let text = text.as_deref().map(str::trim).unwrap_or_default();
        if text.is_empty() {
            return Ok(Self {
                startup: Some(STARTUP),
                extraction: Some(EXTRACTION),
            });
        }
        let Ok(seconds) = text.parse::<u64>() else {
            bail!(
                "{TIMEOUT_VARIABLE} must be a whole number of seconds, or 0 for no limit, \
                 but it is '{text}'"
            );
        };
        let limit = (seconds > 0).then(|| Duration::from_secs(seconds));
        Ok(Self {
            startup: limit,
            extraction: limit,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(value: &str) -> Result<Limits> {
        Limits::parse(Some(OsStr::new(value)))
    }

    fn both(seconds: u64) -> Limits {
        Limits {
            startup: Some(Duration::from_secs(seconds)),
            extraction: Some(Duration::from_secs(seconds)),
        }
    }

    #[test]
    fn the_defaults_are_ten_seconds_and_five_minutes() {
        let defaults = Limits {
            startup: Some(Duration::from_secs(10)),
            extraction: Some(Duration::from_secs(300)),
        };
        assert_eq!(Limits::parse(None).unwrap(), defaults);
        assert_eq!(parse("").unwrap(), defaults);
        assert_eq!(parse(" ").unwrap(), defaults);
    }

    #[test]
    fn a_number_of_seconds_sets_both_limits() {
        assert_eq!(parse("1").unwrap(), both(1));
        assert_eq!(parse(" 45 ").unwrap(), both(45));
    }

    #[test]
    fn zero_turns_both_limits_off() {
        let off = Limits {
            startup: None,
            extraction: None,
        };
        assert_eq!(parse("0").unwrap(), off);
    }

    #[test]
    fn other_values_are_errors_that_name_the_variable_and_the_value() {
        for value in ["abc", "1.5", "-1", "10s", "1 000"] {
            let message = parse(value).unwrap_err().to_string();
            assert!(message.contains(TIMEOUT_VARIABLE), "{message}");
            assert!(message.contains(&format!("'{value}'")), "{message}");
        }
    }
}
