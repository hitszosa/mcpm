//! Typed launch preparation notifications; terminal text belongs to the frontend.

use crate::local::mc::server::authlib_injector;

pub use crate::local::managed::process::Stage;

/// Synchronous observation of preparation, including nested authentication work.
/// Observer errors abort preparation; returning a plan never implies Minecraft readiness.
#[derive(Debug, Clone, Copy)]
pub enum Event<'a> {
    Stage(Stage),
    Authentication(authlib_injector::Event<'a>),
}
