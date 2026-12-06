//! The single registration list of all kacco business operations.

use anyhow::Result;
use kacco_exec::operation::Registry;

pub mod cache;
pub mod crashreport;
pub mod debug;
pub mod git;
pub mod info;
pub mod mods;
pub mod node;
pub mod server;
pub mod shim;
pub mod workspace;

pub(crate) mod stream;

pub fn registry() -> Result<Registry> {
    let mut registry = Registry::new();
    registry.register::<workspace::Inspect>()?;
    registry.register::<workspace::RegisterRemote>()?;
    registry.register::<info::Info>()?;
    registry.register::<shim::Launch>()?;
    registry.register::<shim::Inspect>()?;
    registry.register::<shim::FullStatus>()?;
    registry.register::<shim::SubscribeStatus>()?;
    registry.register::<shim::Command>()?;
    registry.register::<shim::SubscribeLogs>()?;
    registry.register::<shim::SubscribeCommands>()?;
    registry.register::<shim::Kill>()?;
    registry.register::<server::info::Info>()?;
    registry.register::<server::upgrade::PrepareUpgrade>()?;
    registry.register::<server::upgrade::ApplyUpgrade>()?;
    registry.register::<server::init::RecognizeServer>()?;
    registry.register::<server::init::ProbeInitRcon>()?;
    registry.register::<server::init::Init>()?;
    registry.register::<server::loader::AddLoader>()?;
    registry.register::<server::new::New>()?;
    registry.register::<server::init::prepare_remote::PrepareRemote>()?;
    registry.register::<server::stash::Create>()?;
    registry.register::<server::stash::Switch>()?;
    registry.register::<server::stash::Status>()?;
    registry.register::<server::stash::List>()?;
    registry.register::<server::stash::Info>()?;
    registry.register::<server::stash::Rename>()?;
    registry.register::<server::stash::Delete>()?;
    registry.register::<server::stash::Verify>()?;
    registry.register::<node::info::Info>()?;
    registry.register::<node::new::New>()?;
    registry.register::<node::init::Init>()?;
    registry.register::<node::init::PrepareRemote>()?;
    registry.register::<cache::Init>()?;
    registry.register::<cache::List>()?;
    registry.register::<cache::Info>()?;
    registry.register::<cache::Import>()?;
    registry.register::<cache::Export>()?;
    registry.register::<cache::Remove>()?;
    registry.register::<cache::Verify>()?;
    registry.register::<cache::RebuildIndex>()?;
    registry.register::<mods::digest::Digest>()?;
    registry.register::<mods::list::List>()?;
    registry.register::<mods::info::Info>()?;
    registry.register::<mods::deps::Deps>()?;
    registry.register::<mods::lifecycle::SetEnabled>()?;
    registry.register::<mods::lifecycle::Remove>()?;
    registry.register::<mods::source::search::Search>()?;
    registry.register::<mods::source::files::Files>()?;
    registry.register::<mods::source::download::Download>()?;
    registry.register::<mods::source::identify::Identify>()?;
    registry.register::<mods::cache::Cache>()?;
    registry.register::<cache::refresh::Meta>()?;
    registry.register::<cache::refresh::Ident>()?;
    registry.register::<mods::dep_graph::Build>()?;
    registry.register::<mods::dep_graph::Inspect>()?;
    registry.register::<mods::backup::Create>()?;
    registry.register::<mods::backup::Apply>()?;
    registry.register::<mods::backup::Verify>()?;
    registry.register::<mods::backup::Checksum>()?;
    registry.register::<mods::backup::VerifyWith>()?;
    registry.register::<mods::backup::Delete>()?;
    registry.register::<debug::lock::LockServer>()?;
    registry.register::<crashreport::Analyse>()?;
    Ok(registry)
}
