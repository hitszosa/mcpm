//! kacco: Business operations, workspace codecs, and Host-side managed Java shim runtime.
//!
//! Responsibilities: operation Input/Output/errors and run; registry() assembles all operations;
//! workspace codecs and Host-side shim lifecycle/IPC services.
//! Execution-location selection and SSH transport remain outside this crate.

pub mod artifacts;
pub(crate) mod cluster;
pub mod config;
pub mod operations;
pub mod shim;
pub mod workspace;
