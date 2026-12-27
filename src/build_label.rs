//! The label of a testing build, shown beside the version number.
//!
//! A build made with `TEAMCRAFT_BUILD_LABEL` set (a short text for people,
//! e.g. `Testing build, 24 Dec 2026, 15:10`) says so wherever it shows its
//! version. Without it the build is an official one and looks as ever. The
//! version number itself never changes: update checks, compatibility, user
//! agents and usage reports see plain semver.
//!
//! Server and desktop app compile this one file (the app by `#[path]`), each
//! with its own version number; their `build.rs` rebuild when the variable
//! changes.

use std::sync::LazyLock;

/// The longest label shown.
pub const MAX_CHARS: usize = 60;

/// Between the version number and the label.
pub const SEPARATOR: &str = " · ";

/// A label as it may be shown: one line of letters, digits, spaces and simple
/// punctuation, at most [`MAX_CHARS`] characters; `None` when nothing is left.
/// Also used on what a server says about itself.
pub fn clean(raw: &str) -> Option<String> {
    let kept: String = raw
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| c.is_alphanumeric() || " .,:;-–—·()[]/+_#'".contains(*c))
        .collect();
    let one_line = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = one_line.chars().take(MAX_CHARS).collect();
    let cut = cut.trim_end();
    (!cut.is_empty()).then(|| cut.to_string())
}

/// `0.3.1`, or `0.3.1 · Testing build, …` with a label.
pub fn display(version: &str, label: Option<&str>) -> String {
    match label {
        Some(label) => format!("{version}{SEPARATOR}{label}"),
        None => version.to_string(),
    }
}

/// The label of this build; `None` for an official one.
pub fn build_label() -> Option<&'static str> {
    static LABEL: LazyLock<Option<String>> =
        LazyLock::new(|| option_env!("TEAMCRAFT_BUILD_LABEL").and_then(clean));
    LABEL.as_deref()
}

/// The version of this build as it is shown.
pub fn version_text() -> &'static str {
    static TEXT: LazyLock<String> =
        LazyLock::new(|| display(env!("CARGO_PKG_VERSION"), build_label()));
    &TEXT
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_is_one_short_clean_line() {
        assert_eq!(
            clean("  Testing build,\t24 Dec 2026, 15:10\n").as_deref(),
            Some("Testing build, 24 Dec 2026, 15:10")
        );
        assert_eq!(
            clean("<b>Test\u{202e}</b> \"x\" {{y}}").as_deref(),
            Some("bTest/b x y")
        );
        assert_eq!(clean(""), None);
        assert_eq!(clean(" \n<> "), None);
        assert_eq!(clean(&"ü".repeat(200)).unwrap().chars().count(), MAX_CHARS);
    }

    #[test]
    fn an_official_build_shows_the_plain_version() {
        assert_eq!(display("0.3.1", None), "0.3.1");
        assert_eq!(
            display("0.3.1", Some("Testing build")),
            "0.3.1 · Testing build"
        );
        assert!(version_text().starts_with(env!("CARGO_PKG_VERSION")));
    }
}
