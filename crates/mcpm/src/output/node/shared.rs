//! Stable JSON specs and Console (`Interactive` and `Plain`) snapshot renderers for Velocity
//! Node metadata (`node new`, `node init`, `node info`, `info`).

use std::{
    io::{self, Write},
    num::NonZeroU16,
};

use kacco::operations::node::info::{NodeClusterServerTarget, NodeClusterSummary, NodeInfo};
use kacco_lib::local::node::{
    NodeIdentity,
    config::ClusterPortPolicy,
    velocity_toml::{ForwardingSecretStatus, VelocityTomlStatus, VelocityTomlSummary},
};
use kacco_rich::rich;
use unicode_width::UnicodeWidthStr;

use crate::{
    display::{
        console::ConsoleWriter,
        rich::line,
        style::{OutputStyle, text},
    },
    output::{
        ConsoleMode, StableLabel, ToConsole,
        json::ToJson,
        shared::workspace::{full_command, truncate_command},
    },
    server::RemoteInfo,
};

/// Stable JSON wire specifications for Velocity Node metadata snapshots.
pub(crate) mod json {
    use std::collections::BTreeMap;

    use crate::output::{json::JsonOutput, shared::workspace};

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        pub(crate) struct NodeSnapshot {
            name: String,
            path: String,
            metadata_version: u32,
            identity: {
                "type" as node_type: #[serde(rename_all = "snake_case")] enum {
                    Velocity,
                    Unrecognized,
                },
                version: Option<String>,
                build: Option<String>,
            },
            configuration: {
                node_toml: bool,
            },
            velocity_toml: {
                status: #[serde(rename_all = "snake_case")] enum {
                    Missing,
                    Invalid,
                    Loaded,
                },
                reason: Option<String>,
                summary: Option<{
                    bind: Option<String>,
                    bind_port: Option<u16>,
                    forwarding_mode: Option<String>,
                    forwarding_secret_file: String,
                    secret_status: String,
                    servers: [String],
                    server_addresses: BTreeMap<String, String>,
                    try_order: [String],
                }>,
            },
            cluster: Option<{
                port_range: Option<String>,
                auto_start: bool,
                override_auth: bool,
                on_stop: String,
                host: String,
                try_order: Option<[String]>,
                servers: [Server {
                    route: String,
                    target: #[serde(tag = "kind", rename_all = "snake_case")] enum {
                        Managed {
                            path: String,
                            port: #[serde(untagged)] enum {
                                #[json(kind = "string")]
                                Mode(#[serde(rename_all = "snake_case")] enum {
                                    Inherit,
                                    Auto,
                                }),
                                Fixed(u16),
                            },
                            auto_start: bool,
                            override_auth: bool,
                            on_stop: String,
                            host: String,
                            port_range: Option<String>,
                        },
                        External {
                            address: String,
                        },
                    },
                }],
            }>,
            start: Option<workspace::json::StartCommand>,
        }
    }

    impl JsonOutput for NodeSnapshot {}
}

impl StableLabel for ForwardingSecretStatus {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Present => "present",
            Self::Missing => "missing",
            Self::OutsideWorkspace => "outside_workspace",
        }
    }
}

impl ToJson for NodeInfo {
    type Spec = json::NodeSnapshot;

    fn to_json(&self) -> Self::Spec {
        use json::node_snapshot::{
            self,
            cluster::{self as cluster_spec, server},
            identity, velocity_toml,
        };

        let identity = match &self.identity {
            NodeIdentity::Velocity { version, build } => node_snapshot::Identity {
                node_type: identity::NodeType::Velocity,
                version: Some(version.clone()),
                build: build.clone(),
            },
            NodeIdentity::Unrecognized => node_snapshot::Identity {
                node_type: identity::NodeType::Unrecognized,
                version: None,
                build: None,
            },
        };
        let velocity_toml = match &self.velocity_toml {
            VelocityTomlStatus::Missing => node_snapshot::VelocityToml {
                status: velocity_toml::Status::Missing,
                reason: None,
                summary: None,
            },
            VelocityTomlStatus::Invalid { reason } => node_snapshot::VelocityToml {
                status: velocity_toml::Status::Invalid,
                reason: Some(reason.clone()),
                summary: None,
            },
            VelocityTomlStatus::Loaded(summary) => node_snapshot::VelocityToml {
                status: velocity_toml::Status::Loaded,
                reason: None,
                summary: Some(velocity_toml::Summary {
                    bind: summary.bind.clone(),
                    bind_port: summary.bind_port.map(NonZeroU16::get),
                    forwarding_mode: summary.forwarding_mode.clone(),
                    forwarding_secret_file: summary.forwarding_secret_file.clone(),
                    secret_status: summary.secret_status.stable_label().to_owned(),
                    servers: summary.servers.clone(),
                    server_addresses: summary.server_addresses.clone(),
                    try_order: summary.try_order.clone(),
                }),
            },
        };

        let cluster = self.cluster.as_ref().map(|summary| {
            let servers = summary
                .servers
                .iter()
                .map(|entry| {
                    let target = match &entry.target {
                        NodeClusterServerTarget::Managed {
                            path,
                            port,
                            auto_start,
                            override_auth,
                            on_stop,
                            host,
                            port_range,
                        } => server::Target::Managed {
                            path: path.clone(),
                            port: match *port {
                                ClusterPortPolicy::Inherit => {
                                    server::target::Port::Mode(server::target::port::Mode::Inherit)
                                }
                                ClusterPortPolicy::Auto => {
                                    server::target::Port::Mode(server::target::port::Mode::Auto)
                                }
                                ClusterPortPolicy::Fixed(fixed) => {
                                    server::target::Port::Fixed(fixed.get())
                                }
                            },
                            auto_start: *auto_start,
                            override_auth: *override_auth,
                            on_stop: on_stop.stable_label().to_owned(),
                            host: host.clone(),
                            port_range: port_range.as_ref().map(ToString::to_string),
                        },
                        NodeClusterServerTarget::External { address } => {
                            server::Target::External {
                                address: address.clone(),
                            }
                        }
                    };
                    cluster_spec::Server {
                        route: entry.route.clone(),
                        target,
                    }
                })
                .collect();
            node_snapshot::Cluster {
                port_range: summary.port_range.as_ref().map(ToString::to_string),
                auto_start: summary.auto_start,
                override_auth: summary.override_auth,
                on_stop: summary.on_stop.stable_label().to_owned(),
                host: summary.host.clone(),
                try_order: summary.try_order.clone(),
                servers,
            }
        });

        json::NodeSnapshot {
            name: self.name.clone(),
            path: self.path.clone(),
            metadata_version: self.metadata_version,
            identity,
            configuration: node_snapshot::Configuration {
                node_toml: self.configuration.node_toml,
            },
            velocity_toml,
            cluster,
            start: self.start.as_ref().map(ToJson::to_json),
        }
    }
}

/// Renders a Velocity Node metadata snapshot in Console mode (`Interactive` or `Plain`).
pub(crate) fn write_console(
    out: &mut impl Write,
    node: &NodeInfo,
    show_full_command: bool,
    remote: Option<&RemoteInfo>,
    mode: ConsoleMode,
) -> io::Result<()> {
    match mode {
        ConsoleMode::Interactive => write_interactive(out, node, show_full_command, remote),
        ConsoleMode::Plain => write_plain(out, node, show_full_command, remote),
    }
}

fn write_interactive(
    out: &mut impl Write,
    node: &NodeInfo,
    show_full_command: bool,
    remote: Option<&RemoteInfo>,
) -> io::Result<()> {
    if let Some(remote) = remote {
        remote.to_console(out, ConsoleMode::Interactive)?;
    }
    let command = node
        .start
        .as_ref()
        .map(full_command)
        .unwrap_or_else(|| "unavailable".into());
    let style = OutputStyle::new();
    let mut output = ConsoleWriter::new(out);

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

fn write_plain(
    out: &mut impl Write,
    node: &NodeInfo,
    show_full_command: bool,
    remote: Option<&RemoteInfo>,
) -> io::Result<()> {
    let mut output = ConsoleWriter::new(out);
    writeln!(output, "Domain: node")?;
    writeln!(output, "Name: {}", text(&node.name))?;
    writeln!(output, "Path: {}", text(&node.path))?;
    writeln!(output, "Metadata version: {}", node.metadata_version)?;
    match &node.identity {
        NodeIdentity::Velocity {
            version,
            build: Some(build),
        } => writeln!(
            output,
            "Identity: velocity {} (build {})",
            text(version),
            text(build)
        )?,
        NodeIdentity::Velocity {
            version,
            build: None,
        } => writeln!(output, "Identity: velocity {}", text(version))?,
        NodeIdentity::Unrecognized => writeln!(output, "Identity: unrecognized")?,
    }
    let node_toml = if node.configuration.node_toml {
        "configured"
    } else {
        "missing"
    };
    writeln!(output, "Configuration: node.toml={node_toml}")?;
    match &node.velocity_toml {
        VelocityTomlStatus::Missing => writeln!(output, "Velocity TOML: missing")?,
        VelocityTomlStatus::Invalid { reason } => {
            writeln!(output, "Velocity TOML: invalid ({})", text(reason))?
        }
        VelocityTomlStatus::Loaded(summary) => {
            writeln!(output, "Velocity TOML: loaded")?;
            let bind = summary
                .bind
                .as_deref()
                .map(text)
                .unwrap_or_else(|| "unset".into());
            writeln!(output, "  Bind: {bind}")?;
            let forwarding = summary
                .forwarding_mode
                .as_deref()
                .map(text)
                .unwrap_or_else(|| "unset".into());
            writeln!(output, "  Forwarding mode: {forwarding}")?;
            writeln!(
                output,
                "  Forwarding secret: {} ({})",
                text(&summary.forwarding_secret_file),
                summary.secret_status.stable_label()
            )?;
            if !summary.servers.is_empty() {
                let servers: Vec<String> = summary
                    .servers
                    .iter()
                    .map(|name| match summary.server_addresses.get(name) {
                        Some(addr) => format!("{}={}", text(name), text(addr)),
                        None => text(name),
                    })
                    .collect();
                writeln!(output, "  Servers: {}", servers.join(", "))?;
            }
            if !summary.try_order.is_empty() {
                let order: Vec<String> = summary.try_order.iter().map(|s| text(s)).collect();
                writeln!(output, "  Try order: {}", order.join(", "))?;
            }
        }
    }
    if let Some(cluster) = &node.cluster {
        writeln!(output, "Cluster:")?;
        write!(
            output,
            "  Defaults: auto_start={}, override_auth={}, on_stop={}, host={}",
            cluster.auto_start,
            cluster.override_auth,
            cluster.on_stop.stable_label(),
            text(&cluster.host)
        )?;
        if let Some(range) = &cluster.port_range {
            write!(output, ", port_range={range}")?;
        }
        writeln!(output)?;
        if let Some(try_order) = &cluster.try_order
            && !try_order.is_empty()
        {
            let order: Vec<String> = try_order.iter().map(|s| text(s)).collect();
            writeln!(output, "  Try order: {}", order.join(", "))?;
        }
        if !cluster.servers.is_empty() {
            writeln!(output, "  Servers:")?;
            for entry in &cluster.servers {
                let route = text(&entry.route);
                match &entry.target {
                    NodeClusterServerTarget::Managed {
                        path,
                        port,
                        auto_start,
                        override_auth,
                        on_stop,
                        host,
                        port_range,
                    } => {
                        write!(
                            output,
                            "    {route}: managed path={} port={port} auto_start={auto_start} override_auth={override_auth} on_stop={} host={}",
                            text(path),
                            on_stop.stable_label(),
                            text(host)
                        )?;
                        if let Some(range) = port_range {
                            write!(output, " port_range={range}")?;
                        }
                        writeln!(output)?;
                    }
                    NodeClusterServerTarget::External { address } => {
                        writeln!(output, "    {route}: external address={}", text(address))?;
                    }
                }
            }
        }
    }
    if node.start.is_some() || show_full_command {
        let command = node
            .start
            .as_ref()
            .map(full_command)
            .unwrap_or_else(|| "unavailable".into());
        writeln!(output, "Start command: {command}")?;
    }
    drop(output);
    if let Some(remote) = remote {
        remote.to_console(out, ConsoleMode::Plain)?;
    }
    Ok(())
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
            "autoStart={} · overrideAuth={} · onStop={} · host={}",
            cluster.auto_start,
            cluster.override_auth,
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
                    override_auth,
                    on_stop,
                    host,
                    port_range,
                } => {
                    let mut attrs = vec![format!("port={port}"), format!("onStop={on_stop}")];
                    if !*auto_start {
                        attrs.push("autoStart=false".to_owned());
                    }
                    if *override_auth != cluster.override_auth {
                        attrs.push(format!("overrideAuth={override_auth}"));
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
