//! Error reporting policy, unified diagnostic capture, frontend recovery tips, and JSON/Console dispatch.

use std::io;

pub(crate) use kacco_exec::error::{ErrorReport, RemoteError};
use kacco_rich::{Block, Rich, Role, Span};

use crate::{
    display::{
        console::ConsoleWriter,
        error as display,
        style::{OutputStyle, text},
    },
    output::{
        ToJson,
        shared::{backup_verification, error as json_error},
    },
};

/// Unified captured diagnostic shared between Console/TUI renderers and JSON error envelopes.
#[derive(Debug)]
pub(crate) struct CapturedDiagnostic {
    pub(crate) report: ErrorReport,
    pub(crate) remote: bool,
    pub(crate) tips: Vec<Rich>,
}

impl CapturedDiagnostic {
    /// Renders backend local tips + frontend tips into ANSI-free plain strings for JSON.
    pub(crate) fn plain_tips(&self) -> Vec<String> {
        self.tips.iter().map(plain_rich_line).collect()
    }
}

impl ToJson for CapturedDiagnostic {
    type Spec = json_error::json::Error;

    fn to_json(&self) -> Self::Spec {
        json_error::json::Error::from_report(&self.report, self.remote, self.plain_tips())
    }
}

pub(crate) fn error(error: &anyhow::Error) {
    crate::logging::record_error(error);
    display_error(error);
}

/// Render an already-recorded error while a caller suspends its progress display.
pub(crate) fn display_error(error: &anyhow::Error) {
    let captured = capture_diagnostic(error);
    let mut stderr = io::stderr().lock();
    if crate::output::is_json_mode() {
        let _ = json_error::write_envelope(&mut stderr, captured.to_json());
    } else {
        let style = OutputStyle::stderr();
        let mut writer = ConsoleWriter::new(&mut stderr);
        if display::write_report(&mut writer, &captured.report, captured.remote, &style).is_ok()
            && display::write_tips(&mut writer, &captured.tips, &style).is_ok()
        {
            let _ = backup_verification::write_verification(&mut writer, error, &style);
        }
    }
}

/// Captures `ErrorReport`, remote identity, and aggregated local + frontend recovery tips once.
pub(crate) fn capture_diagnostic(error: &anyhow::Error) -> CapturedDiagnostic {
    let remote = kacco_exec::error::contains::<RemoteError>(error.as_ref());
    let report = capture_report(error);
    let tips = collect_tips(&report);
    CapturedDiagnostic {
        report,
        remote,
        tips,
    }
}

/// Captures `error` directly into the stable [`json_error::json::Error`] spec for batch reports.
pub(crate) fn to_error_json(error: &anyhow::Error) -> json_error::json::Error {
    capture_diagnostic(error).to_json()
}

/// Captures remote identity separately while retaining the complete diagnostic tree.
pub(crate) fn capture(error: &anyhow::Error) -> (ErrorReport, bool) {
    let remote = kacco_exec::error::contains::<RemoteError>(error.as_ref());
    let report = ErrorReport::capture_with(error.as_ref(), |cause| {
        (!cause.is::<RemoteError>()).then(|| cause.to_string())
    });
    (report, remote)
}

/// Collects all backend local tips and derived frontend recovery tips across the entire report tree.
pub(crate) fn collect_tips(report: &ErrorReport) -> Vec<Rich> {
    let mut tips = Vec::new();
    collect_tips_into(report, &mut tips);
    tips
}

fn capture_report(error: &anyhow::Error) -> ErrorReport {
    let has_branches =
        kacco_exec::error::contains::<kacco_exec::error::CombinedError>(error.as_ref());
    ErrorReport::capture_with(error.as_ref(), |cause| {
        if cause.is::<RemoteError>() {
            return None;
        }
        Some(if has_branches {
            cause.to_string()
        } else {
            backup_verification::verification_message(cause).unwrap_or_else(|| cause.to_string())
        })
    })
}

fn collect_tips_into(report: &ErrorReport, out: &mut Vec<Rich>) {
    for tip in report.tips.iter().filter_map(|tip| tip.local.as_ref()) {
        out.push(tip.clone());
    }
    out.extend(frontend_tips(report));
    for branch in &report.branches {
        collect_tips_into(branch, out);
    }
}

/// Derives mcpm CLI recovery tips from backend error messages so backend crates stay CLI-agnostic.
pub(crate) fn frontend_tips(error: &ErrorReport) -> Vec<Rich> {
    let mut tips = Vec::new();
    let messages =
        std::iter::once(error.message.as_str()).chain(error.causes.iter().map(String::as_str));
    let mut has_upgrade = false;
    let mut has_artifact = false;
    let mut has_jar_entry = false;
    let mut has_domain_mismatch = false;
    let mut has_cross_type = false;
    let (server_root, node_root) = match crate::program::try_roots() {
        Some(roots) => (roots.server.to_string(), roots.node.to_string()),
        None => ("mcpm".to_owned(), "mcpm node".to_owned()),
    };
    for message in messages {
        if !has_upgrade
            && message.contains("requires an upgrade")
            && message.contains("server metadata version")
        {
            has_upgrade = true;
            tips.push(kacco_rich::rich!(
                "Deprecated server metadata version; run `{server_root} info --upgrade` in Console mode to upgrade the metadata version."
            ));
        }
        if !has_artifact && message.contains("bundled mcloader-injector-agent.jar") {
            has_artifact = true;
            tips.push(kacco_rich::rich!(
                "Reinstall mcpm or run `mcpm-tools debug validate` to verify bundled installation files."
            ));
        }
        if !has_jar_entry && message.contains("add-loader requires a -jar entry in launch.toml") {
            has_jar_entry = true;
            tips.push(kacco_rich::rich!(
                "Run `{server_root} init --entry` first to configure a `-jar` launch entry."
            ));
        }
        if !has_domain_mismatch
            && error.tips.is_empty()
            && message.contains(
                "is a Velocity Node workspace; this operation requires a Minecraft Server workspace",
            )
        {
            has_domain_mismatch = true;
            tips.push(kacco_rich::rich!(
                "This directory is a Velocity Node workspace; use `{node_root}` commands (or top-level `{server_root}` lifecycle commands)."
            ));
        }
        if !has_domain_mismatch
            && error.tips.is_empty()
            && message.contains(
                "is a Minecraft Server workspace; this operation requires a Velocity Node workspace",
            )
        {
            has_domain_mismatch = true;
            tips.push(kacco_rich::rich!(
                "This directory is a Minecraft Server workspace; use top-level `{server_root}` commands instead of `{node_root}`."
            ));
        }
        if !has_cross_type
            && message.contains("cannot convert existing Velocity Node workspace")
            && message.contains("into a Minecraft Server workspace")
        {
            has_cross_type = true;
            tips.push(kacco_rich::rich!(
                "Use `{node_root} init` to re-initialize this Velocity Node workspace, or initialize a Minecraft Server in a separate directory."
            ));
        }
        if !has_cross_type
            && message.contains("cannot convert existing Minecraft Server workspace")
            && message.contains("into a Velocity Node workspace")
        {
            has_cross_type = true;
            tips.push(kacco_rich::rich!(
                "Use `{server_root} init` to re-initialize this Minecraft Server workspace, or initialize a Velocity Node in a separate directory."
            ));
        }
    }
    tips
}

fn plain_rich_line(value: &Rich) -> String {
    let mut parts = Vec::new();
    for block in value.blocks() {
        match block {
            Block::Paragraph(content) => parts.push(plain_spans(content)),
            Block::List(items) => parts.extend(items.iter().map(|item| plain_spans(item))),
        }
    }
    parts.join(" ")
}

fn plain_spans(content: &[Span]) -> String {
    let mut rendered = String::new();
    for span in content {
        let escaped = text(&span.text);
        if span.role == Role::Code {
            rendered.push('`');
            rendered.push_str(&escaped);
            rendered.push('`');
        } else {
            rendered.push_str(&escaped);
        }
    }
    rendered
}

#[cfg(test)]
mod tests {
    use super::*;
    use kacco_exec::error::{CombinedError, TippedError};
    use kacco_rich::rich;

    #[test]
    fn to_error_json_preserves_remote_causes_nested_branches_and_plain_tips() {
        let tipped_leaf = anyhow::Error::new(TippedError::new(
            anyhow::anyhow!("invalid g1 regionSize"),
            Some(rich!(
                "Local hint: set `jvm.gc.collector=g1` together with [G1 options](secondary)."
            )),
            Some(rich!(
                "Set `jvm.gc.collector=g1` together with [G1 options](secondary)."
            )),
        ));
        let branch_a = tipped_leaf.context("invalid conf.toml");
        let branch_b = anyhow::anyhow!("missing jar").context("launch preflight failed");
        let combined = CombinedError::new(branch_a, branch_b);
        let root = RemoteError::wrap(anyhow::Error::new(combined).context("failed to update host"));

        let mut buf = Vec::new();
        json_error::write_envelope(&mut buf, to_error_json(&root)).unwrap();
        let line = String::from_utf8(buf).unwrap();
        assert_eq!(line.matches('\n').count(), 1);

        let value: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
        let err = &value["error"];
        assert_eq!(err["remote"], true);
        assert_eq!(err["message"], "failed to update host");
        assert_eq!(err["causes"], serde_json::json!([]));
        assert_eq!(err["branches"].as_array().unwrap().len(), 2);
        assert_eq!(err["branches"][0]["message"], "invalid conf.toml");
        assert_eq!(
            err["branches"][0]["causes"],
            serde_json::json!(["invalid g1 regionSize"])
        );
        assert!(err["branches"][0].get("remote").is_none());
        assert!(err["branches"][0].get("tips").is_none());
        assert_eq!(err["branches"][1]["message"], "launch preflight failed");
        assert_eq!(
            err["branches"][1]["causes"],
            serde_json::json!(["missing jar"])
        );
        let tips = err["tips"].as_array().unwrap();
        assert_eq!(tips.len(), 1);
        let tip = tips[0].as_str().unwrap();
        assert!(tip.contains("`jvm.gc.collector=g1`"));
        assert!(tip.contains("G1 options"));
        assert!(!tip.contains("\x1b["));
    }
}
