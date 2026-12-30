//! The fixed 80-column ASCII form of an IGES file: the Start, Global,
//! Directory Entry, Parameter Data and Terminate sections.

use std::cell::Cell;

use anyhow::{anyhow, bail, Result};

/// Most directory entries of one file.
const MAX_ENTRIES: usize = 2_000_000;
/// Parameter bytes read on top of four times the file size: entities that
/// share parameter lines cannot make the reader work without end.
const PARSE_BUDGET: usize = 64 * 1024 * 1024;

/// What the reader uses of one directory entry (two lines of nine fields).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Entry {
    pub kind: i64,
    /// First parameter line (1-based) and the number of lines.
    pub first_line: usize,
    pub lines: usize,
    /// Directory pointer of the transformation matrix (124), 0 = none.
    pub matrix: i64,
    pub form: i64,
    /// Colour number; negative: pointer to a colour definition (314).
    pub color: i64,
    pub blanked: bool,
    /// Physically part of another entity.
    pub dependent: bool,
}

pub(super) struct File<'a> {
    pub entries: Vec<Entry>,
    /// Columns 1–64 of every parameter line.
    params: Vec<&'a [u8]>,
    delimiter: u8,
    terminator: u8,
    budget: Cell<usize>,
    /// Millimetres per length unit.
    pub unit_mm: f64,
}

/// One parameter: a number (0 when left empty) or a string.
enum Value<'a> {
    Number(&'a [u8]),
    Text(&'a [u8]),
}

/// The lines of the file; files without line breaks are cut into records.
fn lines(data: &[u8]) -> Vec<&[u8]> {
    if data.iter().take(200).any(|&b| b == b'\n') {
        data.split(|&b| b == b'\n')
            .map(|l| l.strip_suffix(b"\r").unwrap_or(l))
            .collect()
    } else {
        data.chunks(80).collect()
    }
}

fn field(line: &[u8], n: usize) -> &[u8] {
    line.get(n * 8..n * 8 + 8).unwrap_or_default().trim_ascii()
}

/// An integer field of a directory line; an empty field is 0.
fn integer(line: &[u8], n: usize) -> Result<i64> {
    let text = field(line, n);
    if text.is_empty() {
        return Ok(0);
    }
    std::str::from_utf8(text)
        .ok()
        .and_then(|t| t.parse().ok())
        .ok_or_else(|| anyhow!("The IGES directory section is damaged."))
}

/// The parameters of a record: `1H,` strings may hold the delimiters.
fn split(data: &[u8], delimiter: u8, terminator: u8) -> Vec<Value<'_>> {
    let mut out = Vec::new();
    let mut rest = data;
    loop {
        rest = rest.trim_ascii_start();
        let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
        let mut value = None;
        if digits > 0 && rest.get(digits) == Some(&b'H') {
            let length = rest
                .get(..digits)
                .and_then(|d| std::str::from_utf8(d).ok())
                .and_then(|d| d.parse::<usize>().ok())
                .unwrap_or(usize::MAX);
            let start = digits + 1;
            let end = start.saturating_add(length).min(rest.len());
            value = Some(Value::Text(rest.get(start..end).unwrap_or_default()));
            rest = rest.get(end..).unwrap_or_default();
        }
        let stop = rest.iter().position(|&b| b == delimiter || b == terminator);
        let head = rest.get(..stop.unwrap_or(rest.len())).unwrap_or_default();
        out.push(value.unwrap_or(Value::Number(head.trim_ascii())));
        match stop {
            Some(at) if rest.get(at) == Some(&delimiter) => {
                rest = rest.get(at + 1..).unwrap_or_default();
            }
            _ => return out,
        }
    }
}

/// A real number; IGES also writes the exponent of double precision as `D`.
fn number(text: &[u8]) -> Result<f64> {
    if text.is_empty() {
        return Ok(0.0);
    }
    std::str::from_utf8(text)
        .ok()
        .and_then(|t| t.replace(['D', 'd'], "E").parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .ok_or_else(|| anyhow!("The IGES parameter data holds an invalid number."))
}

/// The two delimiters and the unit, from the global section.
fn global(data: &[u8]) -> Result<(u8, u8, f64)> {
    let mut rest = data.trim_ascii_start();
    // parameters 1 and 2 name the delimiters; empty means `,` and `;`
    let delimiter = match rest {
        [b'1', b'H', d, tail @ ..] => {
            rest = tail;
            *d
        }
        _ => b',',
    };
    rest = rest.strip_prefix(&[delimiter]).unwrap_or(rest);
    let terminator = match rest {
        [b'1', b'H', d, tail @ ..] => {
            rest = tail;
            *d
        }
        _ => b';',
    };
    rest = rest.strip_prefix(&[delimiter]).unwrap_or(rest);
    // `values` starts with parameter 3
    let values = split(rest, delimiter, terminator);
    let flag = match values.get(11) {
        Some(Value::Number(n)) if !n.is_empty() => number(n)?,
        _ => 1.0,
    };
    let name = match values.get(12) {
        Some(Value::Text(t)) => t.trim_ascii().to_ascii_uppercase(),
        _ => Vec::new(),
    };
    let unit = match flag as i64 {
        1 => 25.4,
        2 => 1.0,
        3 => match name.as_slice() {
            b"IN" | b"INCH" => 25.4,
            b"MM" => 1.0,
            b"FT" => 304.8,
            b"MI" => 1_609_344.0,
            b"M" => 1000.0,
            b"KM" => 1e6,
            b"MIL" => 0.0254,
            b"UM" => 1e-3,
            b"CM" => 10.0,
            b"UIN" => 2.54e-5,
            _ => bail!("The IGES file names a length unit that is not known."),
        },
        4 => 304.8,
        5 => 1_609_344.0,
        6 => 1000.0,
        7 => 1e6,
        8 => 0.0254,
        9 => 1e-3,
        10 => 10.0,
        11 => 2.54e-5,
        _ => bail!("The IGES file names a length unit that is not known."),
    };
    Ok((delimiter, terminator, unit))
}

impl<'a> File<'a> {
    pub fn parse(data: &'a [u8]) -> Result<File<'a>> {
        let mut global_text = Vec::new();
        let mut directory: Vec<&[u8]> = Vec::new();
        let mut params = Vec::new();
        for (n, line) in lines(data).into_iter().enumerate() {
            let Some(&section) = line.get(72) else {
                continue;
            };
            match section {
                b'S' => {}
                b'G' => global_text.extend_from_slice(line.get(..72).unwrap_or_default()),
                b'D' => {
                    if directory.len() >= 2 * MAX_ENTRIES {
                        bail!("The IGES file has too many entities.");
                    }
                    directory.push(line);
                }
                b'P' => params.push(line.get(..64).unwrap_or_default()),
                b'T' => break,
                b'C' if n == 0 => bail!("Compressed IGES files are not previewed."),
                _ => bail!("Not an IGES file in the fixed ASCII format."),
            }
        }
        if directory.is_empty() || global_text.is_empty() {
            bail!("Not an IGES file in the fixed ASCII format.");
        }
        let (delimiter, terminator, unit_mm) = global(&global_text)?;
        let mut entries = Vec::with_capacity(directory.len() / 2);
        for pair in directory.chunks_exact(2) {
            let [first, second] = pair else { continue };
            // status number: blank and subordinate switches, two digits each
            let status = first.get(64..72).unwrap_or_default();
            let digit = |at: usize| match status.get(at) {
                Some(b) if b.is_ascii_digit() => *b - b'0',
                _ => 0,
            };
            entries.push(Entry {
                kind: integer(first, 0)?,
                first_line: usize::try_from(integer(first, 1)?).unwrap_or(0),
                lines: usize::try_from(integer(second, 3)?).unwrap_or(0),
                matrix: integer(first, 6)?,
                form: integer(second, 4)?,
                color: integer(second, 2)?,
                blanked: digit(1) == 1,
                dependent: digit(3) % 2 == 1,
            });
        }
        Ok(File {
            entries,
            params,
            delimiter,
            terminator,
            budget: Cell::new(data.len().saturating_mul(4).saturating_add(PARSE_BUDGET)),
            unit_mm,
        })
    }

    /// The index of the entry a directory pointer names (the sequence
    /// number of its first line).
    pub fn index(&self, pointer: i64) -> Result<usize> {
        usize::try_from(pointer)
            .ok()
            .filter(|p| p % 2 == 1)
            .map(|p| p / 2)
            .filter(|&i| i < self.entries.len())
            .ok_or_else(|| anyhow!("An IGES pointer leads nowhere."))
    }

    pub fn entry(&self, index: usize) -> Entry {
        self.entries.get(index).copied().unwrap_or_default()
    }

    /// The parameters of an entity without its type number: parameter 1 of
    /// the specification is element 0. Strings are 0.
    pub fn params(&self, index: usize) -> Result<Params> {
        let entry = self.entry(index);
        let from = entry.first_line.checked_sub(1);
        let lines = from
            .and_then(|a| Some(a..a.checked_add(entry.lines)?))
            .and_then(|r| self.params.get(r))
            .ok_or_else(|| anyhow!("The IGES parameter data ends early."))?;
        let size = lines.len().saturating_mul(64);
        let left = self
            .budget
            .get()
            .checked_sub(size)
            .ok_or_else(|| anyhow!("The IGES file is too complex to preview."))?;
        self.budget.set(left);
        let data = lines.concat();
        let values = split(&data, self.delimiter, self.terminator)
            .into_iter()
            .skip(1)
            .map(|v| match v {
                Value::Number(n) => number(n),
                Value::Text(_) => Ok(0.0),
            })
            .collect::<Result<Vec<f64>>>()?;
        Ok(Params(values))
    }
}

/// The numbers of one entity.
pub(super) struct Params(pub Vec<f64>);

impl Params {
    pub fn real(&self, i: usize) -> Result<f64> {
        self.0
            .get(i)
            .copied()
            .ok_or_else(|| anyhow!("An IGES entity has too few parameters."))
    }

    pub fn int(&self, i: usize) -> Result<i64> {
        let v = self.real(i)?;
        if v.fract() != 0.0 || v.abs() > 1e12 {
            bail!("An IGES entity holds an invalid integer.");
        }
        Ok(v as i64)
    }

    /// A count of items of `width` parameters each that the entity really
    /// holds.
    pub fn count(&self, i: usize, width: usize) -> Result<usize> {
        usize::try_from(self.int(i)?)
            .ok()
            .filter(|&n| {
                n.checked_mul(width.max(1))
                    .is_some_and(|total| total <= self.0.len())
            })
            .ok_or_else(|| anyhow!("An IGES entity counts more items than it holds."))
    }

    pub fn point(&self, i: usize) -> Result<[f64; 3]> {
        Ok([self.real(i)?, self.real(i + 1)?, self.real(i + 2)?])
    }

    pub fn reals(&self, from: usize, count: usize) -> Result<&[f64]> {
        from.checked_add(count)
            .and_then(|to| self.0.get(from..to))
            .ok_or_else(|| anyhow!("An IGES entity has too few parameters."))
    }
}
