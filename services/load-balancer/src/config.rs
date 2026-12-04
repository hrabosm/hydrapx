pub struct Config {
    pub listen_addr: String,
    pub backends: Vec<String>,
}

impl Config {
    pub fn from_env() -> Config {
        let listen_addr = std::env::var("LISTEN_ADDR").expect("LISTEN_ADDR must be set");
        let backends = std::env::var("BACKENDS").expect("BACKENDS must be set");

        Config {
            listen_addr,
            backends: parse_backends(&backends),
        }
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
