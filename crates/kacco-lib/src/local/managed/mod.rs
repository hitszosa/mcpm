//! Domain-neutral managed Java workspace infrastructure shared by Minecraft servers and Velocity nodes.
//!
//! Contains workspace-local authlib-injector management, format-agnostic configuration document
//! models (`config_doc`), abstract configuration schema metadata (`schema`), lossless TOML CST
//! editing (`toml_editor`), process execution, TCP listener observation, shared JVM schema types,
//! typed configuration overrides, atomic multi-file publication journaling, conditional
//! auto-restart policies, and incremental console log scanning.

pub mod authlib_injector;
pub mod config_doc;
pub mod journal;
pub mod jvm;
pub mod log;
pub mod overrides;
pub mod process;
pub mod restart;
pub mod schema;
pub mod toml_editor;
