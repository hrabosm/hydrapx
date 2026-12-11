use std::str::FromStr;
use std::time::Duration;

use crate::health::checker::HealthCheckConfig;

pub struct Config {
    pub listen_addr: String,
    pub backends: Vec<String>,
    pub health_check: HealthCheckConfig,
    pub passive_failure_threshold: u32,
}

impl Config {
    pub fn from_env() -> Config {
        let listen_addr = required("LISTEN_ADDR");
        let backends = required("BACKENDS");

        let health_check = HealthCheckConfig {
            path: required("HEALTH_CHECK_PATH"),
            interval: Duration::from_millis(required_positive("HEALTH_CHECK_INTERVAL_MS")),
            timeout: Duration::from_millis(required_positive("HEALTH_CHECK_TIMEOUT_MS")),
            unhealthy_threshold: required_positive("UNHEALTHY_THRESHOLD"),
            healthy_threshold: required_positive("HEALTHY_THRESHOLD"),
        };

        Config {
            listen_addr,
            backends: parse_backends(&backends),
            health_check,
            passive_failure_threshold: required_positive("PASSIVE_FAILURE_THRESHOLD"),
        }
    }
}

fn required(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} must be set"))
}

fn required_positive<T>(name: &str) -> T
where
    T: FromStr + PartialEq + Default,
{
    let raw = required(name);
    match raw.trim().parse::<T>() {
        Ok(value) if value != T::default() => value,
        _ => panic!("{name} must be a whole number greater than 0, got {raw:?}"),
    }
}

fn parse_backends(backends_str: &str) -> Vec<String> {
    backends_str
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_comma_separated_backends_in_order() {
        assert_eq!(
            parse_backends("http://posts-1:4000,http://posts-2:4000,http://posts-3:4000"),
            vec![
                "http://posts-1:4000",
                "http://posts-2:4000",
                "http://posts-3:4000"
            ],
        );
    }

    #[test]
    fn parses_single_backend() {
        assert_eq!(
            parse_backends("http://posts-1:4000"),
            vec!["http://posts-1:4000"]
        );
    }

    #[test]
    fn trims_whitespace_around_backends() {
        assert_eq!(
            parse_backends("  http://posts-1:4000 ,\thttp://posts-2:4000\n"),
            vec!["http://posts-1:4000", "http://posts-2:4000"],
        );
    }

    #[test]
    fn ignores_trailing_comma() {
        assert_eq!(
            parse_backends("http://posts-1:4000,http://posts-2:4000,"),
            vec!["http://posts-1:4000", "http://posts-2:4000"],
        );
    }

    #[test]
    fn ignores_empty_entries_between_commas() {
        assert_eq!(
            parse_backends("http://posts-1:4000,, ,http://posts-2:4000"),
            vec!["http://posts-1:4000", "http://posts-2:4000"],
        );
    }

    // "".split(',') yields one empty piece, not zero: this must still mean "no backends".
    #[test]
    fn empty_string_gives_no_backends() {
        assert!(parse_backends("").is_empty());
    }

    #[test]
    fn only_separators_and_whitespace_gives_no_backends() {
        assert!(parse_backends(" , ,, ").is_empty());
    }
}
