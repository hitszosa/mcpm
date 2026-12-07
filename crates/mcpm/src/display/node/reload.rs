//! Console and Raw TSV rendering for Velocity node and cluster reload outcomes.

use std::io::{self, Write};

use kacco::{
    operations::node::reload::{ClusterIssue, ReloadOutput, ReloadRouteAction, ReloadRouteOutcome},
    workspace::HostDomain,
};
use kacco_rich::{Rich, rich};
use unicode_width::UnicodeWidthStr;

use crate::{
    display::{
        console::ConsoleWriter,
        rich::block,
        style::{OutputStyle, text, tsv},
    },
    server::RemoteInfo,
    terminal,
};

/// Formats one non-fatal [`ClusterIssue`] as a styled rich warning line shared by `launch` and `reload`.
pub(crate) fn cluster_issue_rich(issue: &ClusterIssue) -> Rich {
    let route = text(&issue.route);
    let parent = text(&issue.parent.to_string_lossy());
    let message = text(&issue.message);
    if let Some(target) = &issue.target {
        let target = text(&target.to_string_lossy());
        rich!(
            "[cluster warning:](warning) route `{route}` [({target})](muted) in [{parent}](muted): {message}"
        )
    } else {
        rich!("[cluster warning:](warning) route `{route}` in [{parent}](muted): {message}")
    }
}

/// Writes non-fatal cluster reconciliation issues to stderr without polluting stdout.
pub(crate) fn write_issues(issues: &[ClusterIssue]) {
    if issues.is_empty() {
        return;
    }
    let style = OutputStyle::stderr();
    let mut stderr = io::stderr().lock();
    let mut writer = ConsoleWriter::new(&mut stderr);
    for issue in issues {
        let message = cluster_issue_rich(issue);
        let _ = block(&mut writer, &message, &style);
    }
}

/// Writes a [`ReloadOutput`] in Console or deterministic 8-column Raw TSV mode.
pub(crate) fn write(
    output: &mut impl Write,
    result: &ReloadOutput,
    remote: Option<&RemoteInfo>,
) -> io::Result<()> {
    if terminal::stdout_is_tty() {
        write_console(output, result, remote)
    } else {
        write_raw(output, result)
    }
}

fn write_console(
    output: &mut impl Write,
    result: &ReloadOutput,
    remote: Option<&RemoteInfo>,
) -> io::Result<()> {
    let style = OutputStyle::new();
    let sep = style.muted("·");
    let mut output = ConsoleWriter::new(output);
    let velocity = style.loader("velocity", "Velocity");

    let headline = if result.reloaded_proxy {
        style.success("Reloaded")
    } else if !result.proxy_running {
        style.secondary("Cluster synced")
    } else {
        style.warning("Cluster synced")
    };
    write!(output, "{velocity} {sep} {headline}")?;
    if !result.issues.is_empty() {
        let count = result.issues.len();
        let noun = if count == 1 { "issue" } else { "issues" };
        write!(
            output,
            " {sep} {}",
            style.warning(format_args!("{count} {noun}"))
        )?;
    }
    writeln!(output)?;

    write!(
        output,
        "{}{}",
        style.muted("Node:       "),
        style.muted(text(&result.server.to_string_lossy()))
    )?;
    if let Some(remote) = remote {
        let destination = remote.destination.as_deref().unwrap_or("remote");
        write!(
            output,
            " {}",
            style.muted(format_args!("({})", text(destination)))
        )?;
    }
    writeln!(output)?;

    let proxy_status = if result.reloaded_proxy {
        style.success("velocity reload sent")
    } else if !result.proxy_running {
        style.muted("not running (velocity.toml updated)")
    } else {
        style.warning("running, but velocity reload was not accepted")
    };
    writeln!(output, "{}{proxy_status}", style.muted("Proxy:      "))?;

    if !result.cluster_configured {
        return Ok(());
    }

    writeln!(output)?;
    writeln!(output, "{}", style.important("Routes:"))?;
    if result.routes.is_empty() {
        writeln!(output, "  {}", style.muted("(none)"))?;
        return Ok(());
    }

    let route_width = result
        .routes
        .iter()
        .map(|entry| text(&entry.route).width())
        .max()
        .unwrap_or(0);
    let action_width = result
        .routes
        .iter()
        .map(|entry| action_name(&entry.action).width())
        .max()
        .unwrap_or(0);

    for entry in &result.routes {
        write_route_console(&mut output, entry, route_width, action_width, &style)?;
    }
    Ok(())
}

fn write_route_console(
    output: &mut ConsoleWriter<'_>,
    entry: &ReloadRouteOutcome,
    route_width: usize,
    action_width: usize,
    style: &OutputStyle,
) -> io::Result<()> {
    let route_text = text(&entry.route);
    let action_str = action_name(&entry.action);
    let action_styled = match &entry.action {
        ReloadRouteAction::Started { .. } => style.success(action_str),
        ReloadRouteAction::Reused { .. } => style.secondary(action_str),
        ReloadRouteAction::Skipped { .. } | ReloadRouteAction::External => style.muted(action_str),
        ReloadRouteAction::Failed { .. } => style.danger(action_str),
    };

    write!(output, "  {}", style.important(&route_text))?;
    write_pad(output, route_width.saturating_sub(route_text.width()) + 2)?;
    write!(output, "{action_styled}")?;

    let detail = route_detail_console(entry, style);
    if !detail.is_empty() {
        write_pad(output, action_width.saturating_sub(action_str.width()) + 2)?;
        write!(output, "{detail}")?;
    }
    writeln!(output)
}

fn route_detail_console(entry: &ReloadRouteOutcome, style: &OutputStyle) -> String {
    let mut parts = Vec::new();
    if let Some(address) = entry.address.as_deref() {
        parts.push(style.normal(text(address)));
    }
    match &entry.action {
        ReloadRouteAction::Started { domain, run_id, .. } => {
            parts.push(style.muted(format!(
                "({}, run {})",
                domain_name(*domain),
                text(run_id)
            )));
        }
        ReloadRouteAction::Reused { domain, .. } | ReloadRouteAction::Skipped { domain, .. } => {
            parts.push(style.muted(format!("({})", domain_name(*domain))));
        }
        ReloadRouteAction::External => {}
        ReloadRouteAction::Failed { target } => {
            if let Some(target) = target {
                parts.push(style.muted(format!("({})", text(&target.to_string_lossy()))));
            }
        }
    }
    parts.join(" ")
}

fn write_pad(output: &mut ConsoleWriter<'_>, count: usize) -> io::Result<()> {
    for _ in 0..count {
        write!(output, " ")?;
    }
    Ok(())
}

fn write_raw(output: &mut impl Write, result: &ReloadOutput) -> io::Result<()> {
    let mode = if result.cluster_configured {
        "cluster"
    } else {
        "single"
    };
    let reloaded = if result.reloaded_proxy {
        "true"
    } else {
        "false"
    };
    if !result.cluster_configured {
        return writeln!(
            output,
            "{mode}\t{reloaded}\t\treloaded\t\t{}\tnode\t",
            tsv(&result.server.to_string_lossy())
        );
    }
    if result.routes.is_empty() {
        return writeln!(
            output,
            "{mode}\t{reloaded}\t\tsynced\t\t{}\tnode\t",
            tsv(&result.server.to_string_lossy())
        );
    }
    for entry in &result.routes {
        let action = action_name(&entry.action);
        let address = entry.address.as_deref().unwrap_or("");
        let (target, domain, run_id) = match &entry.action {
            ReloadRouteAction::Started {
                target,
                domain,
                run_id,
                ..
            } => (
                target.to_string_lossy(),
                domain_name(*domain),
                run_id.as_str(),
            ),
            ReloadRouteAction::Reused { target, domain, .. }
            | ReloadRouteAction::Skipped { target, domain } => {
                (target.to_string_lossy(), domain_name(*domain), "")
            }
            ReloadRouteAction::External => (address.into(), "", ""),
            ReloadRouteAction::Failed { target } => (
                target
                    .as_ref()
                    .map(|path| path.to_string_lossy())
                    .unwrap_or_default(),
                "",
                "",
            ),
        };
        writeln!(
            output,
            "{mode}\t{reloaded}\t{}\t{action}\t{}\t{}\t{domain}\t{}",
            tsv(&entry.route),
            tsv(address),
            tsv(&target),
            tsv(run_id),
        )?;
    }
    Ok(())
}

const fn action_name(action: &ReloadRouteAction) -> &'static str {
    match action {
        ReloadRouteAction::External => "external",
        ReloadRouteAction::Reused { .. } => "reused",
        ReloadRouteAction::Started { .. } => "started",
        ReloadRouteAction::Skipped { .. } => "skipped",
        ReloadRouteAction::Failed { .. } => "failed",
    }
}

const fn domain_name(domain: HostDomain) -> &'static str {
    match domain {
        HostDomain::Server => "server",
        HostDomain::Node => "node",
    }
}
