//! The model and the logic: snapshots, layers, resolution, parsers, diff, masking.
//!
//! Pure by design (spec §4): this crate never touches the filesystem, the network or
//! other processes. Callers hand it strings and readers, which keeps it fully
//! unit-testable and buildable for `wasm32` later.

pub mod diff;
pub mod environ;
pub mod how_to;
pub mod lists;
pub mod masking;
pub mod model;
pub mod parts;
pub mod path_folders;
pub mod problems;
mod raw_text;
pub mod server;
pub mod startup;
pub mod system;

pub use raw_text::RawText;
