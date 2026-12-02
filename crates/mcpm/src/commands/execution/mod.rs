//! Shared command execution policy, independent of individual command implementations.

mod runtime;
pub(super) use runtime::Runtime;
