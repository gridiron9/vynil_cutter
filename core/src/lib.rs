//! `plotview_core` — Rust core engine for parsing HPGL vinyl-cutter jobs and
//! streaming them in paced, command-aligned chunks over a C-compatible FFI boundary.
//!
//! # Architecture Overview
//! - [`parser`]: Converts raw HPGL ASCII bytes (`IN;SP1;PU...;PD...;`) into structured
//!   millimeter geometry (`PlotJob`) with exact per-token byte error offsets.
//! - [`sender`]: Normalizes a `PlotJob` into atomic single-point HPGL commands (`PUx,y;`,
//!   `PDx,y;`) and packs them into `<= 256`-byte chunks ending cleanly on `;` command
//!   boundaries, using plain named callback functions for progress and cancellation.
//! - [`ffi`]: Exposes `#[no_mangle] extern "C"` functions and `#[repr(C)]` structs so
//!   the Qt 6 / C++17 frontend can parse files, read geometry without copying, and
//!   stream jobs on a background thread.

pub mod ffi;
pub mod parser;
pub mod sender;
