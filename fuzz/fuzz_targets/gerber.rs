//! `cargo fuzz run gerber` – see fuzz/README.md and `teamcraft::fuzz_harness::gerber`.
#![no_main]

use libfuzzer_sys::fuzz_target;
use teamcraft::fuzz_harness::{gerber, guarded, quiet_panics};

fuzz_target!(init: quiet_panics(), |data: &[u8]| guarded(gerber, data));
