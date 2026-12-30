//! `cargo fuzz run mesh_iges` – see fuzz/README.md and `teamcraft::fuzz_harness::mesh_iges`.
#![no_main]

use libfuzzer_sys::fuzz_target;
use teamcraft::fuzz_harness::{guarded, mesh_iges, quiet_panics};

fuzz_target!(init: quiet_panics(), |data: &[u8]| guarded(mesh_iges, data));
