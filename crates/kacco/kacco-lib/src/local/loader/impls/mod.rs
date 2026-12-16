//! Built-in host loader implementations and shared coordinate/archive detection helpers.

pub mod fabric;
pub mod fml;
pub mod paperclip;

pub use coordinate::ClientLibraryError;
pub use fml::{forge, neoforge};

mod coordinate;
