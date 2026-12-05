//! Retrieve advisory Minecraft version identifiers from CurseForge's game catalog.

use std::collections::HashSet;

use anyhow::Result;
use serde::Deserialize;

use super::{CurseForgeSource, api};
use crate::source::transport::RequestContext;

impl CurseForgeSource {
    pub(super) async fn fetch_game_versions(&self) -> Result<Vec<String>> {
        let response: api::Response<Vec<GameVersion>> = self
            .get_json(
                "minecraft/version",
                RequestContext {
                    request_failed: "CurseForge game version request failed",
                    http_error: "CurseForge game version HTTP error",
                    invalid_response: "invalid CurseForge game version response",
                },
            )
            .await?;
        let mut seen = HashSet::new();
        let mut result = Vec::new();
        for item in response.data {
            if item.version_string.trim().is_empty() {
                tracing::debug!("Skipping empty CurseForge game version identifier");
                continue;
            }
            if seen.insert(item.version_string.clone()) {
                result.push(item.version_string);
            }
        }
        Ok(result)
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
struct GameVersion {
    version_string: String,
}
