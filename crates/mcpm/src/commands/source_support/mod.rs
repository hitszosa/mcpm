//! Shared remote source requests and presentation for command entry points.

mod args;
use args::Channel;
pub(super) use args::SourcesArgs;
pub(in crate::commands) mod config;
pub(in crate::commands) mod download;
pub(super) mod files;
pub(super) mod identify;
mod progress;
mod request;
pub(super) mod search;
