//! The exact solid stored in Autodesk Inventor parts: its reader and a STEP
//! writer, from solidcraft-autodesk-import (see `vendor/README.md`).
//!
//! This file is TeamCraft's own and only names the modules. The modules are
//! unchanged copies; the other modules of the original crate are left out,
//! and with them its only dependency.

// some helpers are used only by the modules left out
#![allow(dead_code)]

pub mod brep;
pub mod budget;
pub mod curve;
pub mod geom;
pub mod helix;
pub mod intersect;
pub mod layouts;
pub mod step;
pub mod winding;
