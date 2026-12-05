//! Retrieve advisory Minecraft version identifiers from Modrinth's tag catalog.

use std::collections::HashSet;

use anyhow::Result;
use serde::Deserialize;

use super::ModrinthSource;
use crate::source::transport::RequestContext;

impl ModrinthSource {
    pub(super) async fn fetch_game_versions(&self) -> Result<Vec<String>> {
        let url = self.url_join("tag/game_version")?;
        let versions: Vec<GameVersion> = self
            .get_json(
                &url,
                RequestContext {
                    request_failed: "Modrinth game version request failed",
                    http_error: "Modrinth game version HTTP error",
                    invalid_response: "invalid Modrinth game version response",
                },
            )
            .await?;
        let mut seen = HashSet::new();
        let mut result = Vec::new();
        for item in versions {
            if item.version.trim().is_empty() {
                tracing::debug!("Skipping empty Modrinth game version identifier");
                continue;
            }
            if seen.insert(item.version.clone()) {
                result.push(item.version);
            }
        }
        Ok(result)
    }
}

#[derive(Deserialize, Debug)]
struct GameVersion {
    version: String,
}
