//! Shared CLI implementation for the server, client and tools executables.

mod app;
mod broadcast;
mod build_info;
mod cli;
mod commands;
mod config;
mod diagnostics;
mod display;
mod help;
mod logging;
mod output;
mod program;
mod progress;
mod server;
mod ssh;
mod terminal;
mod theme;
mod widgets;

pub use app::{init_layout, run};
pub use program::Program;
