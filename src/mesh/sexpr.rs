//! A bounded reader of s-expressions as KiCad writes them: lists in
//! parentheses, bare atoms and quoted strings with backslash escapes. The
//! tree is as deep as [`MAX_DEPTH`] and holds at most [`MAX_NODES`] nodes.

use std::borrow::Cow;

use anyhow::{bail, Result};

/// Lists inside lists.
pub(crate) const MAX_DEPTH: usize = 64;
/// Atoms and lists of one file.
pub(crate) const MAX_NODES: usize = 6_000_000;

/// An atom (bare or quoted) or a list.
#[derive(Debug, PartialEq)]
pub(crate) enum Node<'a> {
    Atom(Cow<'a, str>),
    List(Vec<Node<'a>>),
}

impl<'a> Node<'a> {
    pub(crate) fn atom(&self) -> Option<&str> {
        match self {
            Node::Atom(text) => Some(text),
            Node::List(_) => None,
        }
    }

    pub(crate) fn items(&self) -> &[Node<'a>] {
        match self {
            Node::Atom(_) => &[],
            Node::List(items) => items,
        }
    }

    /// The first atom of a list: `(layer "F.Cu")` is a `layer`.
    pub(crate) fn head(&self) -> Option<&str> {
        self.items().first().and_then(Node::atom)
    }

    /// The lists inside this one that start with `head`.
    pub(crate) fn lists<'s>(&'s self, head: &'s str) -> impl Iterator<Item = &'s Node<'a>> + 's {
        self.items().iter().filter(move |n| n.head() == Some(head))
    }

    pub(crate) fn list(&self, head: &str) -> Option<&Node<'a>> {
        self.items().iter().find(|n| n.head() == Some(head))
    }

    /// The atom at position `at` (0 is the head).
    pub(crate) fn at(&self, at: usize) -> Option<&str> {
        self.items().get(at).and_then(Node::atom)
    }

    /// The finite number at position `at`.
    pub(crate) fn number(&self, at: usize) -> Option<f64> {
        self.at(at)?.parse::<f64>().ok().filter(|v| v.is_finite())
    }
}

/// The first expression of `data`, which must be a list.
pub(crate) fn parse(data: &[u8]) -> Result<Node<'_>> {
    let mut open: Vec<Vec<Node<'_>>> = Vec::new();
    let mut nodes = 0usize;
    let mut at = 0usize;
    while let Some(&byte) = data.get(at) {
        match byte {
            b'(' => {
                if open.len() >= MAX_DEPTH {
                    bail!("The file nests its lists too deeply.");
                }
                open.push(Vec::new());
                at += 1;
            }
            b')' => {
                let Some(list) = open.pop() else {
                    bail!("The file closes a list that was never opened.");
                };
                let list = Node::List(list);
                match open.last_mut() {
                    Some(parent) => parent.push(list),
                    None => return Ok(list),
                }
                at += 1;
            }
            b' ' | b'\t' | b'\r' | b'\n' => at += 1,
            _ => {
                let (atom, next) = if byte == b'"' {
                    quoted(data, at + 1)?
                } else {
                    bare(data, at)
                };
                // early KiCad 9 files miss a parenthesis in the teardrops of pads:
                // `(curved_edges no)filter_ratio 0.9)`
                if atom == "filter_ratio" && at > 0 && data.get(at - 1) == Some(&b')') {
                    if open.len() >= MAX_DEPTH {
                        bail!("The file nests its lists too deeply.");
                    }
                    open.push(Vec::new());
                }
                let Some(parent) = open.last_mut() else {
                    bail!("This is no s-expression file.");
                };
                parent.push(Node::Atom(atom));
                at = next;
            }
        }
        if !matches!(byte, b')' | b' ' | b'\t' | b'\r' | b'\n') {
            nodes += 1;
            if nodes > MAX_NODES {
                bail!("The file has too many entries for a preview.");
            }
        }
    }
    bail!("The file ends early: a list is not closed.")
}

/// A bare atom from `from`, and where it ends.
fn bare(data: &[u8], from: usize) -> (Cow<'_, str>, usize) {
    let rest = data.get(from..).unwrap_or_default();
    let length = rest
        .iter()
        .position(|b| matches!(b, b'(' | b')' | b'"' | b' ' | b'\t' | b'\r' | b'\n'))
        .unwrap_or(rest.len());
    let atom = rest.get(..length).unwrap_or_default();
    (String::from_utf8_lossy(atom), from + length)
}

/// A string whose opening quote is just before `from`, and what follows it.
fn quoted(data: &[u8], from: usize) -> Result<(Cow<'_, str>, usize)> {
    let mut at = from;
    let mut escaped = false;
    while let Some(&byte) = data.get(at) {
        match byte {
            b'"' => {
                let raw = data.get(from..at).unwrap_or_default();
                let text = if escaped {
                    Cow::Owned(unescape(&String::from_utf8_lossy(raw)))
                } else {
                    String::from_utf8_lossy(raw)
                };
                return Ok((text, at + 1));
            }
            b'\\' => {
                escaped = true;
                at += 2;
            }
            _ => at += 1,
        }
    }
    bail!("The file ends early: a string is not closed.")
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_atoms_and_strings() {
        let tree = parse(b"(a 1.5 \"two \\\"words\\\"\" (b -2) (b 3))").unwrap();
        assert_eq!(tree.head(), Some("a"));
        assert_eq!(tree.number(1), Some(1.5));
        assert_eq!(tree.at(2), Some("two \"words\""));
        assert_eq!(tree.lists("b").count(), 2);
        assert_eq!(tree.list("b").and_then(|b| b.number(1)), Some(-2.0));
        assert_eq!(tree.number(3), None);
    }

    #[test]
    fn the_missing_parenthesis_of_early_kicad_9_files() {
        let tree = parse(
            b"(pad (teardrops (curved_edges no)filter_ratio 0.9) (enabled yes)) (uuid \"x\"))",
        )
        .unwrap();
        let teardrops = tree.list("teardrops").unwrap();
        let ratio = teardrops.list("filter_ratio");
        assert_eq!(ratio.and_then(|r| r.number(1)), Some(0.9));
        assert!(teardrops.list("enabled").is_some());
        assert_eq!(tree.list("uuid").and_then(|u| u.at(1)), Some("x"));
    }

    #[test]
    fn damaged_input_is_refused() {
        for bad in [&b"(a"[..], b"a", b")", b"(a \"b)", b""] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
        let deep = vec![b'('; MAX_DEPTH + 1];
        assert!(parse(&deep).is_err());
    }
}
