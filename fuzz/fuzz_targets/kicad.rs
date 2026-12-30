#![no_main]
use libfuzzer_sys::fuzz_target;
use teamcraft::fuzz_harness::{guarded, kicad, quiet_panics};

fuzz_target!(init: quiet_panics(), |data: &[u8]| guarded(kicad, data));
