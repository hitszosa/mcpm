//! Host source operations, safe configurations, and lazy configured-provider construction.

use std::collections::HashSet;

use anyhow::{Result, anyhow, bail, ensure};
use configuration::Kind;
use kacco_exec::error::CombinedError;
use kacco_lib::{
    download::Downloader,
    source::{Source, SourceId, curseforge::CurseForgeSource, modrinth::ModrinthSource},
};

pub mod download;
pub mod files;
pub mod identify;
pub mod search;
pub mod server;

pub use configuration::{Configuration, Description};
pub use credential::Credential;
pub use target::{ProjectTarget, TargetSpecError};

mod configuration;
mod credential;
mod target;
#[cfg(test)]
pub(super) mod test_source;

/// Validates that at least one source is selected, every entry names a known provider,
/// and each canonical provider appears only once.
pub fn validate_unique_sources(configurations: &[Configuration]) -> Result<Vec<Description>> {
    ensure!(!configurations.is_empty(), "select at least one source");
    let mut seen = HashSet::new();
    configurations
        .iter()
        .map(|configuration| {
            let description = configuration.describe()?;
            ensure!(
                seen.insert(description.id.0.clone()),
                "duplicate source {:?}; select each source only once",
                description.id.0
            );
            Ok(description)
        })
        .collect()
}

/// Rejects targets whose explicit `<source>:` prefix is absent from the active source selection.
pub fn ensure_selected_source<'a>(
    selected_ids: impl IntoIterator<Item = &'a str>,
    explicit: Option<&str>,
    raw: &str,
) -> Result<()> {
    if let Some(explicit) = explicit {
        ensure!(
            selected_ids.into_iter().any(|id| id == explicit),
            "target {raw:?} specifies source {explicit:?}, which is not in the selected sources",
        );
    }
    Ok(())
}

/// Constructs a request client sharing the endpoints, HTTP dispatcher, mirror chain, and
/// copyright observer of `downloader`.
pub(crate) fn build_source_from_downloader(
    configuration: &Configuration,
    downloader: &Downloader,
) -> Result<Box<dyn Source>> {
    let kind = configuration
        .kind()
        .ok_or_else(|| anyhow::anyhow!("source must be modrinth, curseforge, or curseforge@KEY"))?;
    if let Kind::CurseForge { key: Some(key) } = &kind
        && key.is_empty()
    {
        bail!("curseforge@ requires a non-empty API key");
    }
    match kind {
        Kind::Modrinth => Ok(Box::new(ModrinthSource::from_downloader(
            SourceId("modrinth".into()),
            downloader,
        )?)),
        Kind::CurseForge { key } => Ok(Box::new(CurseForgeSource::from_downloader(
            SourceId("curseforge".into()),
            downloader,
            key.as_deref(),
        )?)),
    }
}

/// Constructs a single request client using the active Host [`BackendConfig`](crate::config::BackendConfig)
/// and per-request [`MirrorOverrides`](crate::config::MirrorOverrides).
pub(crate) fn build_source_with_overrides(
    configuration: &Configuration,
    mirror_overrides: &crate::config::MirrorOverrides,
) -> Result<Box<dyn Source>> {
    let downloader = crate::config::current().build_downloader(mirror_overrides)?;
    build_source_from_downloader(configuration, &downloader)
}

pub(crate) fn combine_source_errors(
    context: impl std::fmt::Display,
    errors: Vec<anyhow::Error>,
) -> anyhow::Error {
    let mut errors = errors.into_iter();
    let Some(first) = errors.next() else {
        return anyhow!("no candidate source available").context(context.to_string());
    };
    let combined = if let Some(second) = errors.next() {
        let mut combined = CombinedError::new(first, second);
        for error in errors {
            combined.push(error);
        }
        anyhow::Error::new(combined)
    } else {
        first
    };
    combined.context(context.to_string())
}

/// Polls borrowed provider requests together in the caller's task (including its Host
/// configuration scope), retaining their input order regardless of completion order.
pub(super) async fn join_ordered<F: Future>(
    requests: impl IntoIterator<Item = F>,
) -> Vec<F::Output> {
    let mut pending: Vec<_> = requests.into_iter().map(Box::pin).enumerate().collect();
    let mut outputs: Vec<_> = (0..pending.len()).map(|_| None).collect();
    std::future::poll_fn(|cx| {
        pending.retain_mut(|(index, request)| match request.as_mut().poll(cx) {
            std::task::Poll::Ready(output) => {
                outputs[*index] = Some(output);
                false
            }
            std::task::Poll::Pending => true,
        });
        if pending.is_empty() {
            std::task::Poll::Ready(())
        } else {
            std::task::Poll::Pending
        }
    })
    .await;
    outputs
        .into_iter()
        .map(|output| output.expect("all requests completed"))
        .collect()
}
