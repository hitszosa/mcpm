//! SHA-1 local file identification preserving the actual matched Modrinth asset.

use anyhow::Result;

use super::{ModrinthSource, api};
use crate::source::{
    FileHash, FileId, FileMatch, FileRef, FileSummary, MatchedFileRole, ProjectId, ProjectRef,
    transport::RequestContext,
};

impl ModrinthSource {
    pub(super) async fn identify_summary_file(
        &self,
        summary: &FileSummary,
    ) -> Result<Option<FileMatch>> {
        summary.validate()?;
        let started = std::time::Instant::now();
        tracing::debug!(
            size = summary.size,
            "Sending Modrinth identification request using file summary"
        );
        let size = summary.size;
        let hash = &summary.sha1;
        let url = self.url_join(&format!("version_file/{hash}"))?;
        let Some(version) = self
            .get_json_or_not_found::<api::Version, _>(
                &url,
                &[("algorithm", "sha1")],
                RequestContext {
                    request_failed: "Modrinth file identification failed",
                    http_error: "Modrinth file identification HTTP error",
                    invalid_response: "invalid Modrinth file identification response",
                },
            )
            .await?
        else {
            tracing::debug!(
                elapsed_ms = started.elapsed().as_millis(),
                "Modrinth identification returned no match"
            );
            return Ok(None);
        };
        tracing::debug!(
            elapsed_ms = started.elapsed().as_millis(),
            "Received Modrinth identification response"
        );
        let mut matches = version.files.into_iter().filter(|file| {
            file.size == size
                && file
                    .hashes
                    .sha1
                    .as_ref()
                    .is_some_and(|h| h.eq_ignore_ascii_case(&hash))
        });
        let Some(file) = matches.next() else {
            anyhow::bail!("Modrinth hash response contains no matching file");
        };
        if matches.next().is_some() {
            return Ok(None);
        }
        let mut hashes = vec![FileHash::Sha1(hash.clone())];
        if let Some(hash) = file.hashes.sha512 {
            hashes.push(FileHash::Sha512(hash));
        }
        Ok(Some(FileMatch {
            reference: FileRef {
                project: ProjectRef {
                    source: self.id.clone(),
                    id: ProjectId(version.project_id),
                },
                id: FileId(version.id),
            },
            filename: file.filename,
            size,
            hashes,
            role: if file.primary {
                MatchedFileRole::Primary
            } else {
                MatchedFileRole::Additional
            },
        }))
    }
}
