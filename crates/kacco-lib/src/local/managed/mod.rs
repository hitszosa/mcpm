//! Domain-neutral managed Java workspace infrastructure shared by Minecraft servers and Velocity nodes.
//!
//! Contains workspace-local authlib-injector management, process execution, TCP listener
//! observation, shared JVM schema types, typed configuration overrides, atomic multi-file
//! publication journaling, conditional auto-restart policies, and incremental console log scanning.

pub mod authlib_injector;
pub mod journal;
pub mod jvm;
pub mod log;
pub mod overrides;
pub mod process;
pub mod restart;
