//! Independent Java-owning process; all runtime semantics belong to backend and lib.

pub async fn run() -> anyhow::Result<()> {
    kacco::shim::serve().await
}
