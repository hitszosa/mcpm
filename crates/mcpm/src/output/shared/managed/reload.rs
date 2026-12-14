//! Unified output contract for `mcpm [node] reload` (`Console` and `JSON`).

use std::io::{self, Write};

use kacco::operations::node::reload::{ReloadOutput, ReloadRouteAction, ReloadRouteOutcome};
use unicode_width::UnicodeWidthStr;

use crate::{
    display::{
        console::ConsoleWriter,
        style::{OutputStyle, text},
    },
    output::{ConsoleMode, ModeSpec, StableLabel, ToConsole, ToJson},
    server::RemoteInfo,
};

/// Supported output modes for `mcpm [node] reload` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified non-interactive output model for `mcpm [node] reload` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) result: &'a ReloadOutput,
    pub(crate) remote: Option<&'a RemoteInfo>,
}

/// Stable JSON wire specifications for `mcpm [node] reload --json`.
pub(crate) mod json {
    use crate::output::{
        json::JsonOutput,
        shared::{managed::cluster, workspace},
    };

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `mcpm [node] reload --json`.
        pub(crate) struct Reload {
            server: String,
            cluster_configured: bool,
            proxy_running: bool,
            reloaded_proxy: bool,
            remote: Option<workspace::json::Remote>,
            routes: [Route {
                route: String,
                address: Option<String>,
                action: String,
                target: Option<String>,
                domain: Option<String>,
                port: Option<u16>,
                run_id: Option<String>,
            }],
            issues: [cluster::json::ClusterIssue],
        }
    }

    impl JsonOutput for Reload {}
}

impl StableLabel for ReloadRouteAction {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::External => "external",
            Self::Reused { .. } => "reused",
            Self::Started { .. } => "started",
            Self::Skipped { .. } => "skipped",
            Self::Failed { .. } => "failed",
        }
    }
}

impl ToJson for Output<'_> {
    type Spec = json::Reload;

    fn to_json(&self) -> Self::Spec {
        let routes = self
            .result
            .routes
            .iter()
            .map(|entry| {
                let (target, domain, port, run_id) = match &entry.action {
                    ReloadRouteAction::Started {
                        target,
                        domain,
                        port,
                        run_id,
                    } => (
                        Some(target.to_string_lossy().into_owned()),
                        Some(domain.stable_label().to_owned()),
                        Some(port.get()),
                        Some(run_id.clone()),
                    ),
                    ReloadRouteAction::Reused {
                        target,
                        domain,
                        port,
                    } => (
                        Some(target.to_string_lossy().into_owned()),
                        Some(domain.stable_label().to_owned()),
                        Some(port.get()),
                        None,
                    ),
                    ReloadRouteAction::Skipped { target, domain } => (
                        Some(target.to_string_lossy().into_owned()),
                        Some(domain.stable_label().to_owned()),
                        None,
                        None,
                    ),
                    ReloadRouteAction::External => (None, None, None, None),
                    ReloadRouteAction::Failed { target } => (
                        target.as_ref().map(|path| path.to_string_lossy().into_owned()),
                        None,
                        None,
                        None,
                    ),
                };
                json::reload::Route {
                    route: entry.route.clone(),
                    address: entry.address.clone(),
                    action: entry.action.stable_label().to_owned(),
                    target,
                    domain,
                    port,
                    run_id,
                }
            })
            .collect();

        json::Reload {
            server: self.result.server.to_string_lossy().into_owned(),
            cluster_configured: self.result.cluster_configured,
            proxy_running: self.result.proxy_running,
            reloaded_proxy: self.result.reloaded_proxy,
            remote: self.remote.map(ToJson::to_json),
            routes,
            issues: self.result.issues.iter().map(ToJson::to_json).collect(),
        }
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        match mode {
            ConsoleMode::Interactive => write_interactive(out, self.result, self.remote),
            ConsoleMode::Plain => write_plain(out, self.result, self.remote),
        }
    }
}

fn write_interactive(
    out: &mut impl Write,
    result: &ReloadOutput,
    remote: Option<&RemoteInfo>,
) -> io::Result<()> {
    let style = OutputStyle::new();
    let sep = style.muted("·");
    let mut output = ConsoleWriter::new(out);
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
        .map(|entry| entry.action.stable_label().width())
        .max()
        .unwrap_or(0);

    for entry in &result.routes {
        write_route_interactive(&mut output, entry, route_width, action_width, &style)?;
    }
    Ok(())
}

fn write_route_interactive(
    output: &mut ConsoleWriter<'_>,
    entry: &ReloadRouteOutcome,
    route_width: usize,
    action_width: usize,
    style: &OutputStyle,
) -> io::Result<()> {
    let route_text = text(&entry.route);
    let action_str = entry.action.stable_label();
    let action_styled = match &entry.action {
        ReloadRouteAction::Started { .. } => style.success(action_str),
        ReloadRouteAction::Reused { .. } => style.secondary(action_str),
        ReloadRouteAction::Skipped { .. } | ReloadRouteAction::External => style.muted(action_str),
        ReloadRouteAction::Failed { .. } => style.danger(action_str),
    };

    write!(output, "  {}", style.important(&route_text))?;
    write_pad(output, route_width.saturating_sub(route_text.width()) + 2)?;
    write!(output, "{action_styled}")?;

    let detail = route_detail_interactive(entry, style);
    if !detail.is_empty() {
        write_pad(output, action_width.saturating_sub(action_str.width()) + 2)?;
        write!(output, "{detail}")?;
    }
    writeln!(output)
}

fn route_detail_interactive(entry: &ReloadRouteOutcome, style: &OutputStyle) -> String {
    let mut parts = Vec::new();
    if let Some(address) = entry.address.as_deref() {
        parts.push(style.normal(text(address)));
    }
    match &entry.action {
        ReloadRouteAction::Started { domain, run_id, .. } => {
            parts.push(style.muted(format!(
                "({}, run {})",
                domain.stable_label(),
                text(run_id)
            )));
        }
        ReloadRouteAction::Reused { domain, .. } | ReloadRouteAction::Skipped { domain, .. } => {
            parts.push(style.muted(format!("({})", domain.stable_label())));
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

fn write_plain(
    out: &mut impl Write,
    result: &ReloadOutput,
    remote: Option<&RemoteInfo>,
) -> io::Result<()> {
    let mut output = ConsoleWriter::new(out);
    let status = if result.reloaded_proxy {
        "reloaded"
    } else {
        "cluster_synced"
    };
    writeln!(output, "status: {status}")?;
    writeln!(output, "node: {}", text(&result.server.to_string_lossy()))?;
    let proxy = if result.reloaded_proxy {
        "reloaded (running=true)"
    } else if !result.proxy_running {
        "not_running (running=false)"
    } else {
        "not_accepted (running=true)"
    };
    writeln!(output, "proxy: {proxy}")?;
    if !result.issues.is_empty() {
        writeln!(output, "issues: {}", result.issues.len())?;
    }
    if result.cluster_configured {
        writeln!(output, "routes:")?;
        if result.routes.is_empty() {
            writeln!(output, "  (none)")?;
        } else {
            for entry in &result.routes {
                write!(
                    output,
                    "  - {}: {}",
                    text(&entry.route),
                    entry.action.stable_label()
                )?;
                if let Some(address) = entry.address.as_deref() {
                    write!(output, " address={}", text(address))?;
                }
                match &entry.action {
                    ReloadRouteAction::Started {
                        target,
                        domain,
                        port,
                        run_id,
                    } => {
                        write!(
                            output,
                            " port={} domain={} target={} run_id={}",
                            port.get(),
                            domain.stable_label(),
                            text(&target.to_string_lossy()),
                            text(run_id)
                        )?;
                    }
                    ReloadRouteAction::Reused {
                        target,
                        domain,
                        port,
                    } => {
                        write!(
                            output,
                            " port={} domain={} target={}",
                            port.get(),
                            domain.stable_label(),
                            text(&target.to_string_lossy())
                        )?;
                    }
                    ReloadRouteAction::Skipped { target, domain } => {
                        write!(
                            output,
                            " domain={} target={}",
                            domain.stable_label(),
                            text(&target.to_string_lossy())
                        )?;
                    }
                    ReloadRouteAction::External => {}
                    ReloadRouteAction::Failed { target } => {
                        if let Some(target) = target {
                            write!(output, " target={}", text(&target.to_string_lossy()))?;
                        }
                    }
                }
                writeln!(output)?;
            }
        }
    }
    drop(output);
    if let Some(remote) = remote {
        remote.to_console(out, ConsoleMode::Plain)?;
    }
    Ok(())
}

fn write_pad(output: &mut ConsoleWriter<'_>, count: usize) -> io::Result<()> {
    for _ in 0..count {
        write!(output, " ")?;
    }
    Ok(())
}
