//! `cargo fuzz run dxf` – see fuzz/README.md and `teamcraft::fuzz_harness::dxf`.
#![no_main]

use libfuzzer_sys::fuzz_target;
use teamcraft::fuzz_harness::{dxf, guarded, quiet_panics};

fuzz_target!(init: quiet_panics(), |data: &[u8]| guarded(dxf, data));
