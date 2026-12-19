//! botd-mem's own settings, in `$XDG_CONFIG_HOME/botd-mem/config.toml`.

use std::path::Path;
use std::time::Duration;

use serde::Deserialize;

use crate::Settings;

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;
const LONGEST: u64 = 3650 * DAY;

/// The file as written. A key botd-mem does not know is an error.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct File {
    priming: Priming,
}

/// `[priming]`: how botd-mem fills a priming.
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Priming {
    citation_weight: u16,
    citation_half_life: String,
    recent_window: String,
    due_window: String,
    search_chars: u16,
}

impl Default for Priming {
    fn default() -> Self {
        Self {
            citation_weight: 50,
            citation_half_life: "30d".to_owned(),
            recent_window: "14d".to_owned(),
            due_window: "7d".to_owned(),
            search_chars: 1000,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        parse("").expect("the defaults are valid")
    }
}

/// The settings in the file at `path`, or the defaults when there is none.
pub fn load(path: &Path) -> Result<Settings, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => parse(&text).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => parse(""),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

pub fn parse(text: &str) -> Result<Settings, String> {
    let file: File = toml::from_str(text).map_err(|e| e.to_string())?;
    let p = file.priming;
    if p.citation_weight > 100 {
        return Err(format!(
            "priming.citation_weight: {} is more than 100",
            p.citation_weight
        ));
    }
    let duration = |key: &str, s: &str, min: u64| {
        duration(s, min, LONGEST).map_err(|e| format!("priming.{key}: {e}"))
    };
    Ok(Settings {
        citation_weight: p.citation_weight,
        citation_half_life: duration("citation_half_life", &p.citation_half_life, DAY)?,
        recent_window: duration("recent_window", &p.recent_window, HOUR)?,
        due_window: duration("due_window", &p.due_window, HOUR)?,
        search_chars: usize::from(p.search_chars),
    })
}

const UNITS: [(&str, u64); 4] = [("d", DAY), ("h", HOUR), ("m", MINUTE), ("s", 1)];

/// A duration such as `14d` of `min` to `max` seconds.
fn duration(s: &str, min: u64, max: u64) -> Result<Duration, String> {
    let shape = || format!("`{s}` is not a duration such as `30s`, `5m`, `2h` or `14d`");
    let unit_at = s.find(|c: char| !c.is_ascii_digit()).ok_or_else(shape)?;
    let (_, unit) = UNITS
        .iter()
        .find(|(name, _)| *name == &s[unit_at..])
        .filter(|_| unit_at > 0)
        .ok_or_else(shape)?;
    match s[..unit_at]
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(*unit))
    {
        Some(secs) if (min..=max).contains(&secs) => Ok(Duration::from_secs(secs)),
        _ => Err(format!("`{s}` is outside {min}s to {max}s")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_file_is_the_defaults() {
        let settings = parse("").unwrap();
        assert_eq!(settings.citation_weight, 50);
        assert_eq!(settings.citation_half_life, Duration::from_secs(30 * DAY));
        assert_eq!(settings.recent_window, Duration::from_secs(14 * DAY));
        assert_eq!(settings.due_window, Duration::from_secs(7 * DAY));
        assert_eq!(settings.search_chars, 1000);
    }

    #[test]
    fn a_table_overrides_the_defaults() {
        let settings = parse("[priming]\ncitation_weight = 0\nrecent_window = \"2h\"").unwrap();
        assert_eq!(settings.citation_weight, 0);
        assert_eq!(settings.recent_window, Duration::from_secs(2 * HOUR));
    }

    #[test]
    fn bad_values_and_unknown_keys_are_errors() {
        assert!(parse("[priming]\ncitation_weight = 101").is_err());
        assert!(parse("[priming]\ncitation_half_life = \"2h\"").is_err());
        assert!(parse("[priming]\nrecent_window = \"two weeks\"").is_err());
        assert!(parse("[priming]\nweight = 1").is_err());
        assert!(parse("[botmemd]").is_err());
    }
}
