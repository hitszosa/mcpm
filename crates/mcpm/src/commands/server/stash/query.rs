//! Shared read observations for stash inventory/info queries; error folding stays with the leaf.

use kacco_exec::error::PortableError;

pub(super) fn observed_head(
    head: Result<Option<uuid::Uuid>, PortableError>,
    errors: &mut Vec<anyhow::Error>,
) -> Option<Option<uuid::Uuid>> {
    match head {
        Ok(head) => Some(head),
        Err(error) => {
            errors.push(error.into_inner());
            None
        }
    }
}
