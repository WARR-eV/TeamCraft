//! The group code / value pairs of a DXF file, ASCII and binary. The binary
//! layout (sentinel, 1- or 2-byte codes, value type by code range) follows
//! `ezdxf/lldxf/tagger.py` and `types.py` (MIT), see
//! `docs/src/research/dxf-preview.md`.

use anyhow::{anyhow, bail, Result};

/// Group codes of a file at most.
const MAX_TAGS: usize = 8_000_000;

const SENTINEL: &[u8] = b"AutoCAD Binary DXF\r\n\x1a\x00";

#[derive(Clone, Copy, Debug)]
pub(super) enum Val<'a> {
    /// A string, and every value of an ASCII file.
    Text(&'a [u8]),
    Float(f64),
    Int(i64),
    /// A binary chunk, not used.
    Chunk,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Tag<'a> {
    pub code: i32,
    pub val: Val<'a>,
}

impl<'a> Tag<'a> {
    /// The value as a finite number.
    pub fn number(&self) -> Option<f64> {
        let v = match self.val {
            Val::Float(v) => v,
            Val::Int(v) => v as f64,
            Val::Text(t) => std::str::from_utf8(t).ok()?.trim().parse().ok()?,
            Val::Chunk => return None,
        };
        v.is_finite().then_some(v)
    }

    pub fn int(&self) -> Option<i64> {
        match self.val {
            Val::Int(v) => Some(v),
            _ => self.number().map(|v| v as i64),
        }
    }

    pub fn bytes(&self) -> &'a [u8] {
        match self.val {
            Val::Text(t) => t,
            _ => &[],
        }
    }

    /// The string: UTF-8, else Windows-1252 (files before AutoCAD 2007).
    pub fn string(&self) -> String {
        match std::str::from_utf8(self.bytes()) {
            Ok(s) => s.to_string(),
            Err(_) => encoding_rs::WINDOWS_1252
                .decode(self.bytes())
                .0
                .into_owned(),
        }
    }
}

/// All pairs of a DXF file up to `EOF`.
pub(super) fn read(data: &[u8]) -> Result<Vec<Tag<'_>>> {
    match data.strip_prefix(SENTINEL) {
        Some(body) => binary(body),
        None => ascii(data),
    }
}

fn push<'a>(out: &mut Vec<Tag<'a>>, code: i32, val: Val<'a>) -> Result<()> {
    if out.len() >= MAX_TAGS {
        bail!("The drawing is too large to preview.");
    }
    out.push(Tag { code, val });
    Ok(())
}

fn ascii(data: &[u8]) -> Result<Vec<Tag<'_>>> {
    let data = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    let mut lines = data
        .split(|&b| b == b'\n')
        .map(|l| l.strip_suffix(b"\r").unwrap_or(l));
    let mut out = Vec::new();
    while let Some(code_line) = lines.next() {
        let code_text = code_line.trim_ascii();
        if code_text.is_empty() {
            // trailing newline; anything after it must be blank too
            if lines.all(|l| l.trim_ascii().is_empty()) {
                break;
            }
            bail!("This is not a DXF file, or it is damaged (empty group code).");
        }
        let code: i32 = std::str::from_utf8(code_text)
            .ok()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| anyhow!("This is not a DXF file, or it is damaged (bad group code)."))?;
        let Some(value) = lines.next() else {
            bail!("The DXF file ends early.");
        };
        if code == 0 && value.trim_ascii() == b"EOF" {
            return Ok(out);
        }
        if code != 999 {
            push(&mut out, code, Val::Text(value))?;
        }
    }
    bail!("The DXF file ends early (no EOF).")
}

fn take<'a>(data: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    if data.len() < n {
        bail!("The binary DXF file ends early.");
    }
    let (head, tail) = data.split_at(n);
    *data = tail;
    Ok(head)
}

fn array<const N: usize>(data: &mut &[u8]) -> Result<[u8; N]> {
    <[u8; N]>::try_from(take(data, N)?).map_err(|_| anyhow!("The binary DXF file ends early."))
}

fn cstring<'a>(data: &mut &'a [u8]) -> Result<&'a [u8]> {
    let end = data
        .iter()
        .position(|&b| b == 0)
        .ok_or_else(|| anyhow!("The binary DXF file ends early."))?;
    let s = take(data, end)?;
    take(data, 1)?;
    Ok(s)
}

fn binary(mut data: &[u8]) -> Result<Vec<Tag<'_>>> {
    // R12 files write 1-byte group codes: after the first code 0 the string
    // "SECTION" then starts at once, else a second zero byte does.
    let short = data.get(1) != Some(&0);
    let mut out = Vec::new();
    while !data.is_empty() {
        let code = if short {
            let [c] = array::<1>(&mut data)?;
            if c == 255 {
                i32::from(u16::from_le_bytes(array(&mut data)?))
            } else {
                i32::from(c)
            }
        } else {
            i32::from(u16::from_le_bytes(array(&mut data)?))
        };
        let val = match code {
            310..=319 | 1004 => {
                let [len] = array::<1>(&mut data)?;
                take(&mut data, usize::from(len))?;
                Val::Chunk
            }
            60..=79 | 170..=179 | 270..=289 | 370..=389 | 400..=409 | 1060..=1070 => {
                Val::Int(i64::from(i16::from_le_bytes(array(&mut data)?)))
            }
            10..=59 | 110..=149 | 210..=239 | 460..=469 | 1010..=1059 => {
                Val::Float(f64::from_le_bytes(array(&mut data)?))
            }
            90..=99 | 420..=429 | 440..=459 | 1071 => {
                Val::Int(i64::from(i32::from_le_bytes(array(&mut data)?)))
            }
            160..=169 => Val::Int(i64::from_le_bytes(array(&mut data)?)),
            290..=299 => {
                let [b] = array::<1>(&mut data)?;
                Val::Int(i64::from(b))
            }
            _ => Val::Text(cstring(&mut data)?),
        };
        if code == 0 && matches!(val, Val::Text(t) if t == b"EOF") {
            return Ok(out);
        }
        if code != 999 {
            push(&mut out, code, val)?;
        }
    }
    bail!("The DXF file ends early (no EOF).")
}
