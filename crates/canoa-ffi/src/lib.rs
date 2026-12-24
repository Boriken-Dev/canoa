//! The Canoa host as a library inside an application: `canoa` commands run in this process, each on a thread of its own,
//! behind a small C ABI. An application loads the library, starts `serve`, reads what it prints and logs, and stops it. See
//! `AGENTS.md`.
#![deny(unsafe_code)]

extern crate alloc;

// Linked for what each exports and this crate calls of neither: a `cdylib` carries the `extern "C"` functions of the crates it links,
// which the app's guatiao packages find in this file (see `AGENTS.md`, "guatiao's functions").
use guatiao as _;
use guatiao_intake as _;

#[allow(
    unsafe_code,
    reason = "the C ABI: every pointer a foreign caller hands in"
)]
pub mod exports;
pub mod jobs;
mod links;
mod log;
mod peer;
#[allow(
    unsafe_code,
    reason = "the system calls std has no safe form of, and a load-time entry on macOS"
)]
mod platform;

// A panic has to unwind to the `catch_unwind` at the boundary; with `abort` the application would end with it.
#[cfg(panic = "abort")]
compile_error!("canoa-ffi needs panic = \"unwind\"");
