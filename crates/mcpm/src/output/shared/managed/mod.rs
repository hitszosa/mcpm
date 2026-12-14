//! Shared output contracts for managed workspace runtime, status, and lifecycle control commands
//! across Minecraft Server and Velocity Node domains.

pub(crate) mod attach;
pub(crate) mod cluster;
pub(crate) mod dynamic_status;
pub(crate) mod exec;
pub(crate) mod graph;
pub(crate) mod kill;
pub(crate) mod launch;
pub(crate) mod log_format;
pub(crate) mod logs;
pub(crate) mod reload;
pub(crate) mod runtime;
pub(crate) mod status;
pub(crate) mod status_views;
pub(crate) mod stop;
pub(crate) mod wait;
