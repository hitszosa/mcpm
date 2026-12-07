//! Console and Raw presentation for Velocity node inspection, creation, initialization, cluster topology, reload, and status.

pub(crate) mod dynamic_status;
pub(crate) mod graph;
pub(crate) mod reload;
pub(crate) mod status;

use std::io::{self, Write};

use kacco::operations::node::{
    info::{NodeClusterServerTarget, NodeClusterSummary, NodeInfo},
    init::{Initialized, Publication},
    new::{Installed, PreparedSummary},
};
use kacco_lib::local::node::{
    NodeIdentity,
    velocity_toml::{ForwardingSecretStatus, VelocityTomlStatus, VelocityTomlSummary},
};
use kacco_rich::rich;
use unicode_width::UnicodeWidthStr;

use crate::{
    display::{
        console::ConsoleWriter,
        rich::{block, line, tip},
        size::size as format_size,
        style::{OutputStyle, text, tsv},
        workspace::{
            full_command, truncate_command, write_git, write_remote_console_header,
            write_remote_tsv_prefix,
        },
    },
    progress::Progress,
    server::RemoteInfo,
    terminal,
};

/// Renders a Velocity [`NodeInfo`] snapshot in Console or Raw TSV mode.
///
/// Raw TSV emits 9 fixed columns (`name`, `path`, `node_type`, `version`, `build`, `bind`,
/// `forwarding_mode`, `secret_status`, `node_toml_configured`), prefixed by 3 remote columns
/// when following a registered Remote workspace.
pub(crate) fn write_snapshot(
    output: &mut impl Write,
    node: &NodeInfo,
    show_full_command: bool,
    remote: Option<&RemoteInfo>,
) -> io::Result<()> {
    let command = node
        .start
        .as_ref()
        .map(full_command)
        .unwrap_or_else(|| "unavailable".into());
    if !terminal::stdout_is_tty() {
        if let Some(remote) = remote {
            write_remote_tsv_prefix(output, remote)?;
        }
        let (version, build) = match &node.identity {
            NodeIdentity::Velocity { version, build } => {
                (version.as_str(), build.as_deref().unwrap_or(""))
            }
            NodeIdentity::Unrecognized => ("", ""),
        };
        let (bind, forwarding_mode, secret_status) = match &node.velocity_toml {
            VelocityTomlStatus::Loaded(summary) => (
                summary.bind.as_deref().unwrap_or(""),
                summary.forwarding_mode.as_deref().unwrap_or(""),
                secret_status_raw(summary.secret_status),
            ),
            VelocityTomlStatus::Missing | VelocityTomlStatus::Invalid { .. } => ("", "", ""),
        };
        return writeln!(
            output,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            tsv(&node.name),
            tsv(&node.path),
            tsv(node.identity.kind_name()),
            tsv(version),
            tsv(build),
            tsv(bind),
            tsv(forwarding_mode),
            tsv(secret_status),
            node.configuration.node_toml,
        );
    }

    let style = OutputStyle::new();
    let mut output = ConsoleWriter::new(output);
    if let Some(remote) = remote {
        write_remote_console_header(&mut output, remote, &style)?;
    }

    let name = text(&node.name);
    let path = text(&node.path);
    writeln!(
        output,
        "{} {} {}",
        style.primary(name),
        style.normal("at"),
        style.muted(path)
    )?;

    match &node.identity {
        NodeIdentity::Velocity { version, build } => {
            write!(
                output,
                "{} {}",
                style.loader("velocity", "Velocity"),
                style.secondary(text(version))
            )?;
            if let Some(build) = build {
                write!(output, " {}", style.muted(format_args!("(build {})", text(build))))?;
            }
            writeln!(output)?;
        }
        NodeIdentity::Unrecognized => {
            writeln!(output, "{}", style.muted("Unrecognized node"))?;
        }
    }

    write_velocity_toml_console(&mut output, &node.velocity_toml, &style)?;
    if let Some(cluster) = &node.cluster {
        writeln!(output)?;
        write_cluster_summary_console(&mut output, cluster, &style)?;
    }

    writeln!(output)?;
    write!(
        output,
        "{}",
        style.muted(format_args!("metadata version {}", node.metadata_version))
    )?;
    let config_status = if node.configuration.node_toml {
        rich!("[node.toml configured](muted)")
    } else {
        rich!("[node.toml missing](warning)")
    };
    writeln!(output, " {} {}", style.muted("·"), line(&config_status, &style))?;

    if node.start.is_some() || show_full_command {
        let rendered = if show_full_command {
            command
        } else {
            truncate_command(&command, textwrap::termwidth().saturating_sub(16))
        };
        writeln!(
            output,
            "{}{}",
            style.muted("Start command: "),
            style.muted(rendered)
        )?;
    }
    Ok(())
}

/// Renders the resolved Velocity artifact summary in Console mode before user confirmation.
pub(crate) fn write_new_preview(
    output: &mut impl Write,
    summary: &PreparedSummary,
) -> io::Result<()> {
    let style = OutputStyle::stderr();
    let mut output = ConsoleWriter::new(output);
    let version = text(&summary.velocity_version);
    let build = text(&summary.build);
    write!(
        output,
        "{} {}",
        style.loader("velocity", "Velocity"),
        style.secondary(&version)
    )?;
    if let Some(channel) = &summary.channel {
        write!(
            output,
            " {}",
            style.muted(format_args!("(build {build}, {})", text(channel)))
        )?;
    } else {
        write!(output, " {}", style.muted(format_args!("(build {build})")))?;
    }
    writeln!(output)?;
    writeln!(
        output,
        "{}{} {} {}",
        style.muted("Artifact: "),
        style.normal(text(&summary.filename)),
        style.muted("→"),
        style.code(text(&summary.target_jar))
    )?;
    if let Some(bytes) = summary.size {
        writeln!(
            output,
            "{}{}",
            style.muted("Size:     "),
            format_size(u128::from(bytes), &style)
        )?;
    }
    writeln!(
        output,
        "{}{}",
        style.muted("SHA-256:  "),
        style.muted(text(&summary.sha256))
    )?;
    writeln!(
        output,
        "{}{}",
        style.muted("Target:   "),
        style.muted(text(&summary.path))
    )?;
    writeln!(output)?;
    Ok(())
}

/// Renders `node new` completion output in Console or Raw mode.
pub(crate) fn write_new_installed(
    installed: &Installed,
    full_command: bool,
    remote: Option<&RemoteInfo>,
) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    write_git(&mut stdout, installed.git.as_ref())?;
    write_snapshot(&mut stdout, &installed.node, full_command, remote)?;
    if terminal::stdout_is_tty() {
        let mut output = ConsoleWriter::new(&mut stdout);
        let style = OutputStyle::new();
        writeln!(output)?;
        block(
            &mut output,
            &rich!("[Velocity node created successfully.](success)"),
            &style,
        )?;
        let launch_cmd = crate::program::roots().node.command("launch");
        tip(
            &mut output,
            &rich!(
                "`velocity.toml` and `forwarding.secret` are generated by Velocity on first boot. Run `{launch_cmd}` to start the proxy."
            ),
            &style,
        )?;
    }
    stdout.flush()
}

/// Renders `node init` publication diagnostics (stderr) and workspace summary (stdout).
pub(crate) fn write_init_result(
    info: &Initialized,
    full_command: bool,
    remote: Option<&RemoteInfo>,
) -> io::Result<()> {
    if let Some(publication) = &info.publication {
        write_publication(&mut io::stderr().lock(), publication)?;
    }
    let mut stdout = io::stdout().lock();
    write_git(&mut stdout, info.git.as_ref())?;
    write_snapshot(&mut stdout, &info.node, full_command, remote)?;
    if terminal::stdout_is_tty() {
        let mut output = ConsoleWriter::new(&mut stdout);
        let style = OutputStyle::new();
        writeln!(output)?;
        block(
            &mut output,
            &rich!("[Initialized successfully.](success)"),
            &style,
        )?;
        if !info.node.configuration.node_toml {
            let init_cmd = crate::program::roots().node.command("init");
            let launch_cmd = crate::program::roots().node.command("launch");
            tip(
                &mut output,
                &rich!(
                    "`node.toml` is missing. Before running `{launch_cmd}`, configure an entry by rerunning `{init_cmd} --force` with the node identity and `--entry jar@velocity.jar`."
                ),
                &style,
            )?;
        }
    }
    stdout.flush()
}

/// Stderr phase and byte-transfer progress indicator for `node new`.
pub(crate) struct NodeDownloadProgress {
    progress: Progress,
    in_bytes: bool,
    previous_bytes: u64,
}

impl NodeDownloadProgress {
    pub(crate) fn new(discovery: &str, task: &'static str) -> Self {
        Self {
            progress: Progress::new(discovery, task),
            in_bytes: false,
            previous_bytes: 0,
        }
    }

    pub(crate) fn phase(&mut self, message: &str) {
        self.progress.phase(&text(message));
        self.in_bytes = false;
    }

    pub(crate) fn bytes(&mut self, message: &str, received: u64, total: Option<u64>) {
        let message = text(message);
        if !self.in_bytes || received < self.previous_bytes || received == 0 {
            self.progress.start_bytes(&message);
        }
        self.progress.set_message(&message);
        self.progress.bytes(received, total);
        self.previous_bytes = received;
        self.in_bytes = true;
    }

    pub(crate) fn notice(&self, notice: &str) {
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
}

fn write_velocity_toml_console(
    output: &mut ConsoleWriter<'_>,
    status: &VelocityTomlStatus,
    style: &OutputStyle,
) -> io::Result<()> {
    match status {
        VelocityTomlStatus::Missing => writeln!(
            output,
            "{}",
            line(
                &rich!("`velocity.toml`: [not generated yet (created on first boot)](muted)"),
                style
            )
        ),
        VelocityTomlStatus::Invalid { reason } => {
            let reason = text(reason);
            writeln!(
                output,
                "{}",
                line(
                    &rich!("`velocity.toml`: [invalid](warning) [({reason})](muted)"),
                    style
                )
            )
        }
        VelocityTomlStatus::Loaded(summary) => write_velocity_summary_console(output, summary, style),
    }
}

fn write_velocity_summary_console(
    output: &mut ConsoleWriter<'_>,
    summary: &VelocityTomlSummary,
    style: &OutputStyle,
) -> io::Result<()> {
    let bind = summary
        .bind
        .as_deref()
        .map_or_else(|| style.muted("unset"), |value| style.secondary(text(value)));
    writeln!(output, "{}{bind}", style.muted("Bind:       "))?;

    let mode = summary
        .forwarding_mode
        .as_deref()
        .map_or_else(|| style.muted("unset"), |value| style.normal(text(value)));
    let secret_file = text(&summary.forwarding_secret_file);
    let secret_badge = match summary.secret_status {
        ForwardingSecretStatus::Present => style.success("present"),
        ForwardingSecretStatus::Missing => style.warning("missing"),
        ForwardingSecretStatus::OutsideWorkspace => style.warning("outside workspace"),
    };
    writeln!(
        output,
        "{}{mode} {} {} {secret_badge}",
        style.muted("Forwarding: "),
        style.muted("·"),
        style.muted(format_args!("secret ({secret_file}):"))
    )?;

    if !summary.servers.is_empty() {
        let joined: Vec<String> = summary.servers.iter().map(|name| text(name)).collect();
        writeln!(
            output,
            "{}{}",
            style.muted("Servers:    "),
            style.normal(joined.join(", "))
        )?;
    }
    if !summary.try_order.is_empty() {
        let joined: Vec<String> = summary.try_order.iter().map(|name| text(name)).collect();
        writeln!(
            output,
            "{}{}",
            style.muted("Try order:  "),
            style.muted(joined.join(" → "))
        )?;
    }
    Ok(())
}

fn write_cluster_summary_console(
    output: &mut ConsoleWriter<'_>,
    cluster: &NodeClusterSummary,
    style: &OutputStyle,
) -> io::Result<()> {
    let sep = style.muted("·");
    let count = cluster.servers.len();
    let noun = if count == 1 { "server" } else { "servers" };
    writeln!(
        output,
        "{}{} {sep} {}",
        style.muted("Cluster:    "),
        style.normal(format_args!("{count} {noun}")),
        style.muted(format_args!(
            "autoStart={} · onStop={} · host={}",
            cluster.auto_start,
            cluster.on_stop,
            text(&cluster.host)
        )),
    )?;
    if let Some(range) = &cluster.port_range {
        writeln!(
            output,
            "{}{}",
            style.muted("Port range: "),
            style.normal(range)
        )?;
    }
    if let Some(try_order) = &cluster.try_order
        && !try_order.is_empty()
    {
        let joined: Vec<String> = try_order.iter().map(|name| text(name)).collect();
        writeln!(
            output,
            "{}{}",
            style.muted("Try:        "),
            style.muted(joined.join(" → "))
        )?;
    }
    if !cluster.servers.is_empty() {
        let route_width = cluster
            .servers
            .iter()
            .map(|entry| text(&entry.route).width())
            .max()
            .unwrap_or(0);
        for entry in &cluster.servers {
            let route = text(&entry.route);
            write!(output, "  {}", style.important(&route))?;
            for _ in 0..(route_width.saturating_sub(route.width()) + 2) {
                write!(output, " ")?;
            }
            match &entry.target {
                NodeClusterServerTarget::Managed {
                    path,
                    port,
                    auto_start,
                    on_stop,
                    host,
                    port_range,
                } => {
                    let mut attrs = vec![format!("port={port}"), format!("onStop={on_stop}")];
                    if !*auto_start {
                        attrs.push("autoStart=false".to_owned());
                    }
                    if host != &cluster.host {
                        attrs.push(format!("host={}", text(host)));
                    }
                    if let Some(range) = port_range
                        && cluster.port_range.as_ref() != Some(range)
                    {
                        attrs.push(format!("portRange={range}"));
                    }
                    writeln!(
                        output,
                        "{} {}",
                        style.normal(text(path)),
                        style.muted(format_args!("({})", attrs.join(", ")))
                    )?;
                }
                NodeClusterServerTarget::External { address } => {
                    writeln!(
                        output,
                        "{} {}",
                        style.muted("external"),
                        style.normal(text(address))
                    )?;
                }
            }
        }
    }
    Ok(())
}

fn write_publication(output: &mut impl Write, publication: &Publication) -> io::Result<()> {
    let style = OutputStyle::stderr();
    let mut output = ConsoleWriter::new(output);
    for (action, paths) in [
        ("Created", &publication.created),
        ("Replaced", &publication.replaced),
        ("Preserved", &publication.preserved),
        ("Removed", &publication.removed),
    ] {
        for path in paths {
            writeln!(
                output,
                "{} {}",
                style.muted(action),
                style.muted(text(&path.display().to_string()))
            )?;
        }
    }
    Ok(())
}

const fn secret_status_raw(status: ForwardingSecretStatus) -> &'static str {
    match status {
        ForwardingSecretStatus::Present => "present",
        ForwardingSecretStatus::Missing => "missing",
        ForwardingSecretStatus::OutsideWorkspace => "outside_workspace",
    }
}

// region: Shared Console/TUI styled lines

/// Semantic styling tone for shared Velocity status/topology lines rendered to both
/// Console (`OutputStyle`) and inline TUI (`ratatui::text::Line`).
pub(super) enum NodeTone {
    Plain,
    Role(kacco_rich::Role),
    Loader(String),
}

pub(super) struct StyledSegment {
    pub(super) text: String,
    pub(super) tone: NodeTone,
}

impl StyledSegment {
    pub(super) fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: NodeTone::Plain,
        }
    }

    pub(super) fn role(role: kacco_rich::Role, text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: NodeTone::Role(role),
        }
    }

    pub(super) fn loader(id: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: NodeTone::Loader(id.into()),
        }
    }
}

pub(super) type StyledLine = Vec<StyledSegment>;

pub(super) fn write_styled_lines(
    output: &mut ConsoleWriter<'_>,
    style: &OutputStyle,
    lines: &[StyledLine],
) -> io::Result<()> {
    use kacco_rich::Role;

    for line in lines {
        for seg in line {
            match &seg.tone {
                NodeTone::Plain => write!(output, "{}", seg.text)?,
                NodeTone::Role(role) => {
                    let rendered = match role {
                        Role::Normal => style.normal(&seg.text),
                        Role::Primary => style.primary(&seg.text),
                        Role::Secondary => style.secondary(&seg.text),
                        Role::Muted => style.muted(&seg.text),
                        Role::Important => style.important(&seg.text),
                        Role::Success => style.success(&seg.text),
                        Role::Warning => style.warning(&seg.text),
                        Role::Danger => style.danger(&seg.text),
                        Role::Code => style.code(&seg.text),
                    };
                    write!(output, "{rendered}")?;
                }
                NodeTone::Loader(id) => write!(output, "{}", style.loader(id, &seg.text))?,
            }
        }
        writeln!(output)?;
    }
    Ok(())
}

pub(super) fn to_tui_lines(lines: Vec<StyledLine>) -> Vec<ratatui::text::Line<'static>> {
    use ratatui::text::{Line, Span};

    use crate::theme::widgets::{loader as tui_loader, style as tui_style};

    lines
        .into_iter()
        .map(|line| {
            let spans: Vec<Span<'static>> = line
                .into_iter()
                .map(|seg| match seg.tone {
                    NodeTone::Plain => Span::raw(seg.text),
                    NodeTone::Role(role) => Span::styled(seg.text, tui_style(role)),
                    NodeTone::Loader(id) => Span::styled(seg.text, tui_loader(&id)),
                })
                .collect();
            Line::from(spans)
        })
        .collect()
}

// endregion
