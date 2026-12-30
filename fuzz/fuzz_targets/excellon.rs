//! `cargo fuzz run excellon` – see fuzz/README.md and `teamcraft::fuzz_harness::excellon`.
#![no_main]

use libfuzzer_sys::fuzz_target;
use teamcraft::fuzz_harness::{excellon, guarded, quiet_panics};

fuzz_target!(init: quiet_panics(), |data: &[u8]| guarded(excellon, data));
