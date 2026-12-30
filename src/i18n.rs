//! Translated UI (#379): the message catalogs of `shared/i18n/` for the web
//! UI's templates and server code; the desktop app reads the same files
//! (`shared/js/i18n.js`). Background: `docs/src/research/translated-ui.md`.
//!
//! A message is a sentence with named placeholders (`{count}`, `{item}`), or
//! an object of CLDR plural categories chosen by `count`. A message missing
//! in a language falls back to English; an ID missing in English shows the
//! ID (the guard tests below keep that from shipping). Values are inserted
//! in one pass after the lookup, so a value containing `{x}` is never
//! expanded; the templates escape the result like every other value.
//! Error messages are translated at the edge: [`error_message`].

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use serde_json::{Map, Value};

/// The languages TeamCraft ships, English first (the fallback).
pub const LANGUAGES: &[&str] = &["en", "de"];

static CATALOGS: LazyLock<BTreeMap<&'static str, Map<String, Value>>> = LazyLock::new(|| {
    let parse = |text: &str| match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    };
    BTreeMap::from([
        ("en", parse(include_str!("../shared/i18n/en.json"))),
        ("de", parse(include_str!("../shared/i18n/de.json"))),
    ])
});

/// The shipped language for a tag (`de-AT` → `de`), if any.
pub fn supported(tag: &str) -> Option<&'static str> {
    let tag = tag.trim().to_ascii_lowercase();
    let base = tag.split(['-', '_']).next().unwrap_or("");
    LANGUAGES
        .iter()
        .copied()
        .find(|l| *l == tag)
        .or_else(|| LANGUAGES.iter().copied().find(|l| *l == base))
}

/// The language for an `Accept-Language` header: the tags by their `q`
/// weight (RFC 9110), each matched exactly, then by its base language;
/// English when none fits.
pub fn negotiate(accept: &str) -> &'static str {
    let mut tags: Vec<(f32, usize, &str)> = accept
        .split(',')
        .enumerate()
        .filter_map(|(i, part)| {
            let mut pieces = part.split(';');
            let tag = pieces.next()?.trim();
            let q = pieces
                .find_map(|p| p.trim().strip_prefix("q="))
                .map_or(Some(1.0), |q| q.trim().parse::<f32>().ok())?;
            (!tag.is_empty() && tag != "*" && q > 0.0).then_some((q, i, tag))
        })
        .collect();
    tags.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    tags.iter()
        .find_map(|(_, _, tag)| supported(tag))
        .unwrap_or("en")
}

/// The CLDR plural category of `n` in `lang` (English and German: `one`
/// for 1, else `other`).
pub fn plural_category(lang: &str, n: i64) -> &'static str {
    match lang {
        "en" | "de" if n == 1 => "one",
        _ => "other",
    }
}

/// Inserts `params` into `text` in one pass: `{name}` with a known name is
/// replaced, everything else (also inside inserted values) stays as it is.
pub fn fill(text: &str, params: &[(String, String)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let value = after.find('}').and_then(|close| {
            let name = &after[..close];
            params
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| (v, close))
        });
        match value {
            Some((v, close)) => {
                out.push_str(v);
                rest = &after[close + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The text of a message in a language, plural chosen by `count`.
fn text_of(lang: &str, id: &str, count: Option<i64>) -> Option<String> {
    let message = CATALOGS.get(lang)?.get(id)?;
    match message {
        Value::String(s) => Some(s.clone()),
        Value::Object(forms) => {
            let category = plural_category(lang, count.unwrap_or(0));
            forms
                .get(category)
                .or_else(|| forms.get("other"))
                .and_then(Value::as_str)
                .map(str::to_string)
        }
        _ => None,
    }
}

/// Message `id` in `lang` with `params` filled in; English when the
/// language lacks it, the ID when English lacks it too.
pub fn t(lang: &str, id: &str, params: &[(String, String)]) -> String {
    fill(&message(lang, id, params), params)
}

/// The message before its values go in: plural chosen by `count`, English
/// when the language lacks it, the ID when English lacks it too.
fn message(lang: &str, id: &str, params: &[(String, String)]) -> String {
    let count = params
        .iter()
        .find(|(k, _)| k == "count")
        .and_then(|(_, v)| v.trim().parse::<i64>().ok());
    text_of(lang, id, count)
        .or_else(|| text_of("en", id, count))
        .unwrap_or_else(|| id.to_string())
}

/// [`t`] for a page: the message's own `&`, `<`, `>` and `"` escaped, then
/// the values put in as given – the caller escapes them.
pub fn t_escaped(lang: &str, id: &str, params: &[(String, String)]) -> String {
    let text = message(lang, id, params)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");
    fill(&text, params)
}

// Numbers and dates per language (#477), for pages only: the API, exports
// and form fields keep the point and ISO dates. Twin: shared/js/locale.js.

/// `text` – a number, or a size with its unit, written with a point – with
/// the decimal separator of `lang`.
pub fn decimal(lang: &str, text: &str) -> String {
    if lang == "de" {
        text.replace('.', ",")
    } else {
        text.to_string()
    }
}

/// Between the numbers of a list: ", " would read as a decimal comma.
pub fn list_separator(lang: &str) -> &'static str {
    if lang == "de" {
        "; "
    } else {
        ", "
    }
}

/// The `chrono` format of a calendar date.
pub fn date_format(lang: &str) -> &'static str {
    if lang == "de" {
        "%d.%m.%Y"
    } else {
        "%Y-%m-%d"
    }
}

/// The placeholder names of a text (`{count}` → `count`).
pub fn placeholders(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        match after.find('}') {
            Some(close)
                if !after[..close].is_empty()
                    && after[..close]
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_') =>
            {
                out.insert(after[..close].to_string());
                rest = &after[close + 1..];
            }
            _ => rest = after,
        }
    }
    out
}

// Error messages (#476, #477). The services word them in English (`AppError`,
// also for logs, the audit log, the command line and MCP); the pages and the
// API translate the sentence at the edge: it is matched against the English
// templates of the catalog IDs `msg.*`, its values are taken out and put
// into the sentence of the reader's language. A sentence without a template
// stays English. The guard tests below fail when a template no longer is a
// message of the source.

/// One English `msg.*` template, cut at its placeholders.
struct Pattern {
    id: &'static str,
    /// The text before the first value.
    head: String,
    /// Each value's name with the text after it.
    slots: Vec<(String, String)>,
}

impl Pattern {
    fn new(id: &'static str, template: &str) -> Self {
        let mut head = String::new();
        let mut slots: Vec<(String, String)> = Vec::new();
        let mut rest = template;
        while let Some(c) = rest.chars().next() {
            let name = rest
                .strip_prefix('{')
                .and_then(|after| after.split_once('}'))
                .filter(|(name, _)| {
                    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                });
            if let Some((name, after)) = name {
                slots.push((name.to_string(), String::new()));
                rest = after;
            } else {
                match slots.last_mut() {
                    Some((_, text)) => text.push(c),
                    None => head.push(c),
                }
                rest = &rest[c.len_utf8()..];
            }
        }
        Pattern { id, head, slots }
    }

    /// How much of a sentence the template itself words.
    fn literal_len(&self) -> usize {
        self.head.len() + self.slots.iter().map(|(_, t)| t.len()).sum::<usize>()
    }

    /// The values of `text`, if it is a sentence of this template.
    fn capture<'a, 't>(&'a self, text: &'t str) -> Option<Vec<(&'a str, &'t str)>> {
        let mut rest = text.strip_prefix(self.head.as_str())?;
        let mut values = Vec::new();
        for (i, (name, after)) in self.slots.iter().enumerate() {
            let value = if i + 1 == self.slots.len() {
                let value = rest.strip_suffix(after.as_str())?;
                rest = "";
                value
            } else {
                let (value, tail) = rest.split_once(after.as_str())?;
                rest = tail;
                value
            };
            if value.is_empty() {
                return None;
            }
            values.push((name.as_str(), value));
        }
        rest.is_empty().then_some(values)
    }
}

/// The templates, the most specific first (a fixed sentence before a
/// template with values that would also match it).
static PATTERNS: LazyLock<Vec<Pattern>> = LazyLock::new(|| {
    let mut patterns: Vec<Pattern> = CATALOGS
        .get("en")
        .into_iter()
        .flatten()
        .filter(|(id, _)| id.starts_with("msg."))
        .filter_map(|(id, v)| v.as_str().map(|text| Pattern::new(id, text)))
        .collect();
    patterns.sort_by(|a, b| b.literal_len().cmp(&a.literal_len()).then(a.id.cmp(b.id)));
    patterns
});

/// A word a message carries as a value (a state, a field name): the catalog
/// ID `term.*` whose English it is, in `lang`; anything else as it is.
fn term(lang: &str, value: &str) -> String {
    CATALOGS
        .get("en")
        .into_iter()
        .flatten()
        .find(|(id, v)| id.starts_with("term.") && v.as_str() == Some(value))
        .map_or_else(|| value.to_string(), |(id, _)| t(lang, id, &[]))
}

/// An English error message in `lang`; unchanged for English and for a
/// sentence the catalog does not know. Values named `t_…` are looked up as
/// terms, values named `r_…` are messages of their own (a reason).
pub fn error_message(lang: &str, english: &str) -> String {
    translate(lang, english, true)
}

fn translate(lang: &str, english: &str, reasons: bool) -> String {
    if lang == "en" || !LANGUAGES.contains(&lang) {
        return english.to_string();
    }
    for pattern in PATTERNS.iter() {
        let Some(values) = pattern.capture(english) else {
            continue;
        };
        let params: Vec<(String, String)> = values
            .into_iter()
            .map(|(name, value)| {
                let value = if name.starts_with("t_") {
                    term(lang, value)
                } else if name.starts_with("r_") && reasons {
                    translate(lang, value, false)
                } else {
                    value.to_string()
                };
                (name.to_string(), value)
            })
            .collect();
        return t(lang, pattern.id, &params);
    }
    english.to_string()
}

/// The language of a request's `Accept-Language`, English without one.
pub fn accept_language(headers: &axum::http::HeaderMap) -> &'static str {
    headers
        .get(axum::http::header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
        .map_or("en", negotiate)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn languages_are_negotiated_exactly_then_by_base_then_english() {
        assert_eq!(negotiate("de-DE,de;q=0.9,en;q=0.8"), "de");
        assert_eq!(negotiate("de-AT"), "de");
        assert_eq!(negotiate("fr-FR,fr;q=0.9,de;q=0.5"), "de");
        assert_eq!(negotiate("en;q=0.4,de;q=0.6"), "de", "by weight");
        assert_eq!(negotiate("fr"), "en");
        assert_eq!(negotiate(""), "en");
        assert_eq!(negotiate("de;q=0,en"), "en", "q=0 means not wanted");
        assert_eq!(negotiate("*"), "en");
    }

    #[test]
    fn messages_fall_back_to_english_then_to_the_id() {
        assert_eq!(t("de", "nav.items", &[]), "Artikel");
        assert_eq!(t("en", "nav.items", &[]), "Items");
        assert_eq!(t("fr", "nav.items", &[]), "Items");
        assert_eq!(t("de", "no.such.message", &[]), "no.such.message");
    }

    #[test]
    fn plurals_and_placeholders() {
        let one = t("de", "nav.notifications.unread", &p(&[("count", "1")]));
        assert_eq!(one, "1 ungelesene Benachrichtigung");
        let many = t("en", "nav.notifications.unread", &p(&[("count", "3")]));
        assert_eq!(many, "3 unread notifications");
        assert_eq!(plural_category("en", 0), "other");
    }

    #[test]
    fn inserted_values_are_never_expanded() {
        let params = p(&[("a", "{b}"), ("b", "B")]);
        assert_eq!(fill("x {a} {b} {c} {", &params), "x {b} B {c} {");
        assert_eq!(fill("{}", &params), "{}");
    }

    /// Every catalog has only IDs of the English one, with the same
    /// placeholders and the plural categories of its language.
    #[test]
    fn catalogs_match_english() {
        let en = &CATALOGS["en"];
        assert!(!en.is_empty(), "shared/i18n/en.json is read");
        let texts = |v: &Value| -> Vec<String> {
            match v {
                Value::String(s) => vec![s.clone()],
                Value::Object(forms) => forms
                    .values()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect(),
                _ => panic!("a message is text or plural forms: {v}"),
            }
        };
        let names = |v: &Value| -> BTreeSet<String> {
            texts(v).iter().flat_map(|t| placeholders(t)).collect()
        };
        for lang in LANGUAGES {
            let catalog = &CATALOGS[lang];
            for (id, message) in catalog {
                let english = en
                    .get(id)
                    .unwrap_or_else(|| panic!("{lang}: {id} is not in en.json"));
                assert_eq!(names(message), names(english), "{lang}: {id} placeholders");
                if let Value::Object(forms) = message {
                    assert!(forms.contains_key("other"), "{lang}: {id} has no `other`");
                    for category in forms.keys() {
                        assert!(
                            ["one", "other"].contains(&category.as_str()),
                            "{lang}: {id}: {category} is not a plural category of {lang}"
                        );
                    }
                }
            }
        }
    }

    /// The IDs `t("…")` in the templates and the shared scripts.
    fn used_ids(text: &str) -> Vec<String> {
        let mut out = Vec::new();
        let bytes = text.as_bytes();
        let mut at = 0;
        while let Some(found) = text[at..].find("t(\"") {
            let start = at + found;
            let before = start.checked_sub(1).map(|i| bytes[i]);
            let ident = before
                .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b == b'$');
            let id_start = start + 3;
            if let Some(len) = text[id_start..].find('"') {
                let id = &text[id_start..id_start + len];
                let looks_like_id = !id.is_empty()
                    && id.contains('.')
                    && id
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_');
                if !ident && looks_like_id {
                    out.push(id.to_string());
                }
            }
            at = id_start;
        }
        out
    }

    #[test]
    fn every_id_used_exists_in_english() {
        let root = env!("CARGO_MANIFEST_DIR");
        let mut files = Vec::new();
        // the desktop scripts are checked by scripts/shared-i18n.test.mjs
        for dir in ["templates", "shared/js"] {
            let mut stack = vec![std::path::PathBuf::from(root).join(dir)];
            while let Some(d) = stack.pop() {
                for entry in std::fs::read_dir(&d).unwrap().flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        stack.push(path);
                    } else if path.extension().is_some_and(|e| e == "html" || e == "js") {
                        files.push(path);
                    }
                }
            }
        }
        let en = &CATALOGS["en"];
        let mut used = 0;
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            for id in used_ids(&text) {
                used += 1;
                assert!(
                    en.contains_key(&id),
                    "{}: {id} is not in shared/i18n/en.json",
                    file.display()
                );
            }
        }
        assert!(used > 0, "the templates use t(\"…\")");
        assert_eq!(
            used_ids(r#"alert("x.y") t("a.b") format("c.d")"#),
            vec!["a.b"]
        );
    }

    #[test]
    fn error_messages_are_translated_with_their_values() {
        assert_eq!(
            error_message("de", "Item not found."),
            "Artikel nicht gefunden."
        );
        assert_eq!(
            error_message("de", "Item 'PRT-1' not found."),
            "Artikel 'PRT-1' nicht gefunden."
        );
        assert_eq!(
            error_message("de", "Description must not be empty."),
            "Beschreibung darf nicht leer sein.",
            "a field name is a term"
        );
        assert_eq!(
            error_message(
                "de",
                "Folder 'a.': '..' is not allowed – folders are relative to the project group."
            ),
            "Ordner 'a.': '..' ist nicht erlaubt – Ordner sind relativ zur Projektgruppe.",
            "a reason is translated too"
        );
        assert_eq!(
            error_message("de", "Item '{number}' not found."),
            "Artikel '{number}' nicht gefunden.",
            "values are never expanded"
        );
        assert_eq!(error_message("en", "Item not found."), "Item not found.");
        assert_eq!(error_message("de", "Something new."), "Something new.");
    }

    /// Every English template is the one its own sentences are read by, so
    /// no other template shadows it, and German has all of them.
    #[test]
    fn every_message_template_matches_itself_and_is_german() {
        let de = &CATALOGS["de"];
        for (id, message) in &CATALOGS["en"] {
            if !(id.starts_with("msg.") || id.starts_with("term.")) {
                continue;
            }
            assert!(de.contains_key(id), "de: {id} is missing");
            let english = message.as_str().expect("one sentence, no plural forms");
            if id.starts_with("term.") {
                continue;
            }
            let pattern = Pattern::new(id, english);
            assert!(pattern.literal_len() >= 5, "{id}: too little text to match");
            let inner = pattern.slots.len().saturating_sub(1);
            assert!(
                pattern.slots[..inner].iter().all(|(_, t)| !t.is_empty()),
                "{id}: two values without text between them"
            );
            let samples: Vec<(String, String)> = pattern
                .slots
                .iter()
                .map(|(name, _)| (name.clone(), "7".to_string()))
                .collect();
            let sentence = fill(english, &samples);
            let first = PATTERNS
                .iter()
                .find(|p| p.capture(&sentence).is_some())
                .expect("matches itself");
            assert_eq!(first.id, id, "{sentence}");
        }
    }

    /// Sentences the source puts together from more than one literal, with
    /// the literal they come from.
    const COMPOSED: &[(&str, &str)] = &[
        (
            "msg.archive.still_used_one",
            "{} is still used by {} item{} that {} not archived ({}). Archive it anyway only if those uses are going away (confirm_used).",
        ),
        (
            "msg.archive.still_used_many",
            "{} is still used by {} item{} that {} not archived ({}). Archive it anyway only if those uses are going away (confirm_used).",
        ),
        (
            "msg.users.locked_one",
            "Too many failed attempts. Try again in {} minute{}.",
        ),
        (
            "msg.users.locked_many",
            "Too many failed attempts. Try again in {} minute{}.",
        ),
        (
            "msg.auth.locked_one",
            "Too many failed sign-ins. Try again in {} minute{}.",
        ),
        (
            "msg.auth.locked_many",
            "Too many failed sign-ins. Try again in {} minute{}.",
        ),
        ("msg.moves.cannot", "{} cannot move: {}{} Nothing was moved."),
        ("msg.moves.cannot_more", "{} cannot move: {}{} Nothing was moved."),
        ("msg.moves.cannot_more", " ({} more cannot move either.)"),
        ("msg.moves.own_checkout", "is checked out by you – move the file in your working folder (the file manager); TeamCraft Desktop notices it and the check-in moves it on the server too."),
    ];

    /// A Rust source with the continued lines of its literals joined, their
    /// quotes unescaped and every placeholder written as `{}`. The text between
    /// these marks is copied in one piece: all of src/ goes through here within
    /// the second a unit test has.
    fn normalised(source: &str) -> String {
        let mut joined = String::with_capacity(source.len());
        let mut rest = source;
        while let Some((before, after)) = rest.split_once('\\') {
            joined.push_str(before);
            let mut chars = after.chars();
            rest = match chars.next() {
                Some('\n' | '\r') => chars.as_str().trim_start(),
                Some(c @ ('"' | '\\')) => {
                    joined.push(c);
                    chars.as_str()
                }
                Some('u') => {
                    let code = chars.as_str().trim_start_matches('{');
                    let (code, after) = code.split_once('}').unwrap_or((code, ""));
                    joined.extend(u32::from_str_radix(code, 16).ok().and_then(char::from_u32));
                    after
                }
                _ => {
                    joined.push('\\');
                    after
                }
            };
        }
        joined.push_str(rest);

        let mut out = String::with_capacity(joined.len());
        let mut rest = joined.as_str();
        while let Some((before, after)) = rest.split_once('{') {
            out.push_str(&before.replace("}}", "}"));
            if let Some(after) = after.strip_prefix('{') {
                out.push('{');
                rest = after;
                continue;
            }
            let placeholder = after.split_once('}').filter(|(inner, _)| {
                let name = inner.split(':').next().unwrap_or("");
                name.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
                    && !inner.contains(['{', '"', '\n'])
            });
            if let Some((_, after)) = placeholder {
                out.push_str("{}");
                rest = after;
            } else {
                out.push('{');
                rest = after;
            }
        }
        out.push_str(&rest.replace("}}", "}"));
        out
    }

    /// A `msg.*` template that no source file words any more would leave
    /// the changed message in English without anyone noticing.
    #[test]
    fn every_message_template_is_a_message_of_the_source() {
        let mut source = String::new();
        let mut stack = vec![std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("i18n.rs")
                {
                    source.push_str(&normalised(&std::fs::read_to_string(&path).unwrap()));
                }
            }
        }
        // the messages not found yet, by their text
        let mut missing = std::collections::BTreeMap::new();
        for (id, message) in &CATALOGS["en"] {
            if !id.starts_with("msg.") {
                continue;
            }
            let literals: Vec<&str> = COMPOSED
                .iter()
                .filter(|(composed, _)| composed == id)
                .map(|(_, literal)| *literal)
                .collect();
            if literals.is_empty() {
                missing.insert(normalised(message.as_str().unwrap_or_default()), id);
            }
            for literal in literals {
                assert!(source.contains(literal), "{id}: {literal:?} is gone");
            }
        }
        // one walk over the texts between two quotes; a search of all of src/
        // for each message takes many seconds
        let longest = missing.keys().map(String::len).max().unwrap_or(0);
        for text in source.split('"').filter(|text| text.len() <= longest) {
            missing.remove(text);
        }
        // a message with a quote in it is not one text between two quotes
        missing
            .retain(|shape, _| !(shape.contains('"') && source.contains(&format!("\"{shape}\""))));
        assert!(missing.is_empty(), "no message of src/ reads {missing:?}");
    }
}
