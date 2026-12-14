//! Live terminal progress presentation for mod loader installation (`add-loader` and `new --loader`).
//!
//! Renders the shared main spinner/transfer bar plus a 4-line rolling installer activity window
//! beneath it on interactive terminals:
//! - Lines 1–3: the three most recent file downloads (including direct and fallback-switched entries).
//! - Line 4: the latest installer stdout line rendered in the theme's dimmed (`Role::Muted`) style.

use std::{collections::VecDeque, io};

use indicatif::ProgressBar;
use kacco::operations::server::loader::InstallerActivity;
use kacco_rich::rich;
use unicode_width::UnicodeWidthChar;

use crate::{
    display::{
        console::ConsoleWriter,
        rich::block,
        style::{OutputStyle, text},
    },
    output::{self, shared::workspace::sanitize_single_line},
    progress::Progress,
};

const MAX_RECENT_DOWNLOADS: usize = 3;
const LINE_PREFIX: &str = "  │ ";
const LINE_PREFIX_WIDTH: usize = 4;

/// Coordinates the main progress bar, notices, and 4-line live installer activity panel.
pub(crate) struct LoaderProgress {
    progress: Progress,
    in_bytes: bool,
    previous_bytes: u64,
    activity: ActivityState,
    download_bars: Vec<ProgressBar>,
    stdout_bar: Option<ProgressBar>,
}

impl LoaderProgress {
    pub(crate) fn new(discovery: &str, task: &'static str) -> Self {
        Self {
            progress: Progress::new(discovery, task),
            in_bytes: false,
            previous_bytes: 0,
            activity: ActivityState::default(),
            download_bars: Vec::with_capacity(MAX_RECENT_DOWNLOADS),
            stdout_bar: None,
        }
    }

    /// Switches the main line to a phase message and clears any active installer sub-lines.
    pub(crate) fn phase(&mut self, message: &str) {
        self.clear_activity();
        self.progress.phase(message);
        self.in_bytes = false;
    }

    /// Updates the main line with byte transfer progress and clears any installer sub-lines.
    pub(crate) fn bytes(&mut self, message: &str, received: u64, total: Option<u64>) {
        self.clear_activity();
        if !self.in_bytes || received < self.previous_bytes || received == 0 {
            self.progress.start_bytes(message);
        }
        self.progress.set_message(message);
        self.progress.bytes(received, total);
        self.previous_bytes = received;
        self.in_bytes = true;
    }

    /// Records a live installer download, fallback, or stdout line and redraws the 4-line window.
    pub(crate) fn activity(&mut self, event: &InstallerActivity) {
        if !self.activity.push(event) {
            return;
        }
        if !output::progress_enabled() {
            return;
        }
        self.render_activity();
    }

    /// Prints a formatted warning notice cleanly above the active progress block.
    ///
    /// Suppressed in JSON mode to preserve `stderr` purity (callers record notices in stdout JSON).
    pub(crate) fn notice(&self, notice: &str) {
        if output::is_json_mode() {
            return;
        }
        let escaped = text(notice);
        self.progress.suspend(|| {
            let mut stderr = io::stderr().lock();
            let mut writer = ConsoleWriter::new(&mut stderr);
            let _ = block(
                &mut writer,
                &rich!("[Notice:](warning) {escaped}"),
                &OutputStyle::stderr(),
            );
        });
    }

    /// Removes all installer activity lines without dropping the main progress bar.
    pub(crate) fn clear_activity(&mut self) {
        for bar in self.download_bars.drain(..) {
            self.progress.remove_line(&bar);
        }
        if let Some(bar) = self.stdout_bar.take() {
            self.progress.remove_line(&bar);
        }
        self.activity.clear();
    }

    fn render_activity(&mut self) {
        let width = terminal_width();
        let style = OutputStyle::stderr();

        let needed_downloads = self.activity.downloads.len();
        while self.download_bars.len() < needed_downloads {
            let bar = match &self.stdout_bar {
                Some(stdout) => self.progress.insert_line_before(stdout),
                None => self.progress.add_line(),
            };
            self.download_bars.push(bar);
        }
        while self.download_bars.len() > needed_downloads {
            if let Some(bar) = self.download_bars.pop() {
                self.progress.remove_line(&bar);
            }
        }

        for (bar, record) in self
            .download_bars
            .iter()
            .zip(self.activity.downloads.iter())
        {
            bar.set_message(format_download_line(record, width, &style));
            bar.tick();
        }

        if let Some(stdout_line) = &self.activity.latest_stdout {
            let bar = self
                .stdout_bar
                .get_or_insert_with(|| self.progress.add_line());
            bar.set_message(format_stdout_line(stdout_line, width, &style));
            bar.tick();
        }
    }
}

impl Drop for LoaderProgress {
    fn drop(&mut self) {
        self.clear_activity();
    }
}

#[derive(Debug, Default)]
struct ActivityState {
    downloads: VecDeque<DownloadEntry>,
    latest_stdout: Option<String>,
}

impl ActivityState {
    fn push(&mut self, event: &InstallerActivity) -> bool {
        match event {
            InstallerActivity::Download { source, url, .. } => {
                let source = sanitize_single_line(source);
                let label = short_artifact_label(url);
                if self.downloads.len() == MAX_RECENT_DOWNLOADS {
                    self.downloads.pop_front();
                }
                self.downloads.push_back(DownloadEntry {
                    url: url.clone(),
                    label,
                    source,
                    fallback_from: None,
                    fallback_reason: None,
                });
                true
            }
            InstallerActivity::Fallback {
                from,
                to,
                url,
                reason,
                ..
            } => {
                let from = sanitize_single_line(from);
                let to = sanitize_single_line(to);
                let reason = sanitize_single_line(reason);
                if let Some(existing) = self
                    .downloads
                    .iter_mut()
                    .rev()
                    .find(|entry| entry.url == *url)
                {
                    existing.source = to;
                    existing.fallback_from = Some(from);
                    existing.fallback_reason = (!reason.is_empty()).then_some(reason);
                    return true;
                }
                if self.downloads.len() == MAX_RECENT_DOWNLOADS {
                    self.downloads.pop_front();
                }
                self.downloads.push_back(DownloadEntry {
                    url: url.clone(),
                    label: short_artifact_label(url),
                    source: to,
                    fallback_from: Some(from),
                    fallback_reason: (!reason.is_empty()).then_some(reason),
                });
                true
            }
            InstallerActivity::Stdout { line } => {
                let cleaned = sanitize_single_line(line);
                let trimmed = cleaned.trim();
                if trimmed.is_empty() {
                    return false;
                }
                if self.latest_stdout.as_deref() == Some(trimmed) {
                    return false;
                }
                self.latest_stdout = Some(trimmed.to_owned());
                true
            }
        }
    }

    fn clear(&mut self) {
        self.downloads.clear();
        self.latest_stdout = None;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DownloadEntry {
    url: String,
    label: String,
    source: String,
    fallback_from: Option<String>,
    fallback_reason: Option<String>,
}

fn format_download_line(entry: &DownloadEntry, max_width: usize, style: &OutputStyle) -> String {
    let content_budget = max_width.saturating_sub(LINE_PREFIX_WIDTH);
    if content_budget == 0 {
        return String::new();
    }

    let badge_text = match &entry.fallback_from {
        Some(from) if from != &entry.source => format!("[{from} → {}]", entry.source),
        Some(_) => format!("[{} ↻]", entry.source),
        None => format!("[{}]", entry.source),
    };
    let badge_truncated = truncate_to_width(&badge_text, content_budget);
    let badge_width = display_width(&badge_truncated);
    let styled_badge = if entry.fallback_from.is_some() {
        style.warning(&badge_truncated)
    } else {
        style.secondary(&badge_truncated)
    };

    let prefix = style.muted(LINE_PREFIX);
    let remaining = content_budget.saturating_sub(badge_width);
    if remaining <= 1 {
        return format!("{prefix}{styled_badge}");
    }

    let text_budget = remaining - 1;
    let reason_suffix = entry
        .fallback_reason
        .as_deref()
        .map(|reason| format!(" ({reason})"));

    if let Some(suffix) = reason_suffix {
        let suffix_width = display_width(&suffix);
        // Show the reason suffix when at least 12 columns remain for the artifact name.
        if text_budget > suffix_width + 12 {
            let label = truncate_to_width(&entry.label, text_budget - suffix_width);
            return format!(
                "{prefix}{styled_badge} {}{}",
                style.normal(label),
                style.muted(suffix)
            );
        }
    }

    let label = truncate_to_width(&entry.label, text_budget);
    format!("{prefix}{styled_badge} {}", style.normal(label))
}

fn format_stdout_line(line: &str, max_width: usize, style: &OutputStyle) -> String {
    let content_budget = max_width.saturating_sub(LINE_PREFIX_WIDTH);
    if content_budget == 0 {
        return String::new();
    }
    let truncated = truncate_to_width(line, content_budget);
    style.muted(format!("{LINE_PREFIX}{truncated}"))
}

/// Extracts a concise human-readable artifact name from a redacted HTTP(S) URL.
///
/// Generic filenames (like `maven-metadata.xml` or `server.jar`) include their parent segment
/// so concurrent or sequential downloads remain distinguishable.
fn short_artifact_label(raw_url: &str) -> String {
    let sanitized = sanitize_single_line(raw_url);
    let path = sanitized
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(&sanitized);
    let segments: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    match segments.as_slice() {
        [] => sanitized,
        [only] => (*only).to_owned(),
        [.., parent, file] => {
            if is_generic_filename(file) {
                format!("{parent}/{file}")
            } else {
                (*file).to_owned()
            }
        }
    }
}

fn is_generic_filename(name: &str) -> bool {
    matches!(
        name,
        "maven-metadata.xml"
            | "server.jar"
            | "client.jar"
            | "server.txt"
            | "client.txt"
            | "version.json"
            | "manifest.json"
    )
}

fn terminal_width() -> usize {
    let (_, cols) = console::Term::stderr().size();
    let raw = if cols > 0 {
        cols as usize
    } else {
        textwrap::termwidth()
    };
    raw.saturating_sub(1)
}

fn display_width(text: &str) -> usize {
    text.chars().map(|ch| ch.width().unwrap_or(0)).sum()
}

fn truncate_to_width(text: &str, max_width: usize) -> String {
    if display_width(text) <= max_width {
        return text.to_owned();
    }
    if max_width == 0 {
        return String::new();
    }
    if max_width == 1 {
        return "…".to_owned();
    }
    let target = max_width - 1;
    let mut used = 0;
    let mut out = String::new();
    for ch in text.chars() {
        let w = ch.width().unwrap_or(0);
        if used + w > target {
            break;
        }
        used += w;
        out.push(ch);
    }
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_keeps_three_recent_downloads_updates_fallback_in_place_and_tracks_stdout() {
        let mut state = ActivityState::default();
        for i in 1..=4 {
            assert!(state.push(&InstallerActivity::Download {
                source: "bmclapi".into(),
                url: format!("https://maven.example/org/pkg/lib-{i}.jar"),
                target: format!("https://mirror.example/lib-{i}.jar"),
            }));
        }
        assert_eq!(state.downloads.len(), 3);
        let labels: Vec<&str> = state.downloads.iter().map(|d| d.label.as_str()).collect();
        assert_eq!(labels, vec!["lib-2.jar", "lib-3.jar", "lib-4.jar"]);

        // Fallback for an already-tracked URL updates that slot instead of duplicating it.
        assert!(state.push(&InstallerActivity::Fallback {
            from: "bmclapi".into(),
            to: "official".into(),
            url: "https://maven.example/org/pkg/lib-4.jar".into(),
            target: "https://maven.example/org/pkg/lib-4.jar".into(),
            reason: "HTTP 404".into(),
        }));
        assert_eq!(state.downloads.len(), 3);
        let last = state.downloads.back().unwrap();
        assert_eq!(last.source, "official");
        assert_eq!(last.fallback_from.as_deref(), Some("bmclapi"));
        assert_eq!(last.fallback_reason.as_deref(), Some("HTTP 404"));

        // Generic filenames retain parent context.
        assert_eq!(
            short_artifact_label("https://piston-data.mojang.com/v1/objects/abc123/server.jar"),
            "abc123/server.jar"
        );

        // Latest stdout sanitizes controls and deduplicates repeats.
        assert!(state.push(&InstallerActivity::Stdout {
            line: "\x1b[32mTask: PATCH\x1b[0m".into(),
        }));
        assert_eq!(state.latest_stdout.as_deref(), Some("Task: PATCH"));
        assert!(!state.push(&InstallerActivity::Stdout {
            line: "Task: PATCH".into(),
        }));
        assert!(!state.push(&InstallerActivity::Stdout {
            line: "   ".into(),
        }));
    }

    #[test]
    fn formatting_respects_terminal_width_budget_without_wrapping() {
        let style = OutputStyle::plain();
        let entry = DownloadEntry {
            url: "https://maven.minecraftforge.net/net/minecraftforge/forge/1.20.1-47.3.0/forge-1.20.1-47.3.0-universal.jar".into(),
            label: "forge-1.20.1-47.3.0-universal.jar".into(),
            source: "official".into(),
            fallback_from: Some("bmclapi".into()),
            fallback_reason: Some("HTTP 404".into()),
        };

        let rendered = format_download_line(&entry, 48, &style);
        assert!(display_width(&rendered) <= 48, "got: {rendered:?}");
        assert!(rendered.starts_with(LINE_PREFIX));
        assert!(rendered.contains("[bmclapi → official]"));

        let stdout = format_stdout_line(
            "Extracting very long processor output line that exceeds terminal width",
            36,
            &style,
        );
        assert!(display_width(&stdout) <= 36, "got: {stdout:?}");
        assert!(stdout.ends_with('…'));
    }
}
