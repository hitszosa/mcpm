//! Execution layer shared by kacco clients and kaccod: messaging over byte streams and remote
//! operations on top of it.

pub mod broadcast;
pub mod daemon;
pub mod endpoint;
pub mod error;
pub mod messaging;
pub mod operation;
pub mod service;
