//! The appearance (colour) of an Autodesk Inventor part, from
//! solidcraft-autodesk-import (see `vendor/README.md`).
//!
//! `appearance.rs`, `iprops.rs` and `layouts.rs` are unchanged copies. This
//! file is TeamCraft's own: it names them and holds the few items they use
//! from modules that are left out (the container reader: TeamCraft reads the
//! segments itself).

// much of the copied files serves the modules left out
#![allow(dead_code, unused_imports)]

pub mod appearance;
pub mod iprops;
pub mod layouts;

/// Why something of a file cannot be read.
#[derive(Debug)]
pub struct Error(String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

pub mod container {
    use super::Error;

    /// One node of a segment as it lies in the file.
    pub struct RawNode {
        /// 1-based position in the stream.
        pub number: u32,
        /// First eight hex digits of the type identifier.
        pub type_id: String,
        pub data: Vec<u8>,
    }

    /// Bounds-checked little-endian reader over a byte slice.
    pub struct Cursor<'a> {
        data: &'a [u8],
        pos: usize,
    }

    impl<'a> Cursor<'a> {
        pub fn new(data: &'a [u8]) -> Self {
            Cursor { data, pos: 0 }
        }

        pub fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
            let found = self
                .pos
                .checked_add(n)
                .and_then(|end| self.data.get(self.pos..end));
            let bytes = found.ok_or_else(|| Error("a read passes the end".into()))?;
            self.pos += n;
            Ok(bytes)
        }

        pub fn skip(&mut self, n: usize) -> Result<(), Error> {
            self.take(n).map(|_| ())
        }

        /// Text with a length in characters, two bytes per character.
        pub fn text16(&mut self) -> Result<String, Error> {
            let n: [u8; 4] = self.take(4)?.try_into().unwrap_or_default();
            let n = u32::from_le_bytes(n) as usize;
            if n > 0x10000 {
                return Err(Error(format!("implausible text length {n}")));
            }
            let units: Vec<u16> = self
                .take(2 * n)?
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect();
            Ok(String::from_utf16_lossy(&units))
        }
    }
}

pub mod model {
    /// Something that is not carried over exactly (made by the copied files,
    /// not looked at by TeamCraft).
    #[derive(Debug, Clone, PartialEq)]
    pub struct Loss {
        pub severity: &'static str,
        pub subject: String,
        pub message: String,
        pub code: &'static str,
    }
}
