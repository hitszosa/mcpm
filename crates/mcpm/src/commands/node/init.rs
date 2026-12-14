//! Manual Velocity node registration (`node.init`) and Remote stub setup (`node.init.prepare_remote`).

use std::{
    cell::RefCell,
    io::{self, Write},
    path::PathBuf,
};

use anyhow::{Context, Result, bail};
use clap::{ArgGroup, Args};
use kacco::operations::{
    node::init::{
        Init, InitEvent, Initialize, Initialized, NodeConfigInit, Phase, PrepareRemote,
        PrepareRemoteInput,
    },
    workspace::{RegisterRemote, RegisterRemoteInput},
};
use kacco_lib::local::node::{
    NodeIdentity, NodeMetadata,
    config::{JavaEntry, NodeOverrides},
};
use kacco_rich::rich;

use crate::{
    commands::{CommandOutcome, execution::Runtime, supports::manual_entry},
    help::{self, Help},
    output::{self, OUTPUT_OPTIONS_HEADING, OutputFormat, node::init::write_publication},
    progress::Progress,
    server::RemoteInfo,
    ssh::SshArgs,
};

fn after_help() -> clap::builder::StyledStr {
    let node = &crate::program::roots().node;
    let mut help = Help::new();
    help.section(
        "Initialization Modes",
        &rich!(
            "
            - [Local manual registration](primary): pass `-v`/`--velocity-version` (with optional `-b`/`--build`) or `--unrecognized`. Add `-e`/`--entry` to write `node.toml` (plus optional `--launch-cwd`, `--launch-env`, `--java-arg*`, `--app-arg*`, and `-c`/`--conf` overrides). Omitting `-e` writes `.mcpm/node.json` only and leaves any existing `node.toml` untouched.
            - [Remote workspace stub](primary): pass `-r`/`--remote` with global `--ssh`; `PATH` is the local workspace directory and `REMOTE_PATH` names an already registered Velocity Node on the SSH host.
            - Existing Server or Remote workspaces cannot be converted in place, even with `--force`.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            `{node} init ./proxy -v 4.3.1 -b 45 -e jar@velocity.jar`

            `{node} init ./proxy -v 4.3.1 -e jar@velocity.jar -c jvm.maximumHeap=1G -c port=25577`

            `{node} init ./proxy --unrecognized -e jar@proxy.jar`

            `{node} --ssh 'ssh user@host' init ./workspace --remote /srv/velocity-proxy`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (default on terminals and redirected output): styled node summary on TTY or plain untruncated key-value output when redirected; publication notices go to stderr.
            - [JSON](primary) (`--json`): outputs a single JSON Object (`node`, `git`, `publication`, `remote`); `stderr` stays empty on success.
            "
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(
    after_help = after_help(),
    group(
        ArgGroup::new("identity")
            .args(["velocity_version", "unrecognized", "remote"])
            .required(true)
    )
)]
pub(super) struct InitArgs {
    /// Existing node or local Remote workspace directory.
    #[arg(value_name = "PATH", default_value = ".")]
    path: PathBuf,
    #[arg(
        long,
        help_heading = OUTPUT_OPTIONS_HEADING,
        help = help::inline(&rich!(
            "Show the complete startup command generated from `node.toml`"
        ))
    )]
    full_command: bool,
    #[arg(
        short = 'r',
        long,
        value_name = "REMOTE_PATH",
        help_heading = "Identity options",
        conflicts_with_all = [
            "velocity_version",
            "build",
            "unrecognized",
            "entry",
            "conf",
            "force_all",
            "foverride_node",
            "preserve_node",
        ],
        help = help::inline(&rich!(
            "Register a local Remote workspace pointing to an existing remote Velocity node; requires `--ssh`"
        ))
    )]
    remote: Option<String>,
    /// Velocity version for manual registration.
    #[arg(
        short = 'v',
        long,
        alias = "version",
        value_name = "VERSION",
        help_heading = "Identity options"
    )]
    velocity_version: Option<String>,
    /// Optional Velocity build number for manual registration.
    #[arg(
        short = 'b',
        long,
        value_name = "BUILD",
        requires = "velocity_version",
        help_heading = "Identity options"
    )]
    build: Option<String>,
    /// Register an unrecognized proxy node without version or build metadata.
    #[arg(
        long,
        help_heading = "Identity options",
        conflicts_with_all = ["velocity_version", "build", "remote"]
    )]
    unrecognized: bool,
    #[arg(
        short = 'e',
        long,
        value_parser = manual_entry::parse_entry,
        conflicts_with = "remote",
        help_heading = "Manual launch options",
        help = manual_entry::entry_help()
    )]
    entry: Option<JavaEntry>,
    #[command(flatten)]
    process: manual_entry::ManualProcessArgs,
    #[arg(
        short = 'c',
        long,
        value_name = "KEY=VALUE",
        requires = "entry",
        conflicts_with = "remote",
        help_heading = "Manual launch options",
        help = help::inline(&rich!(
            "Set a `node.toml` field by full path or shortcut name (lists: `=`/`+`/`+=` appends, `:=` replaces)"
        ))
    )]
    conf: Vec<String>,
    /// Replace the existing node or Remote workspace registration.
    #[arg(short = 'f', long, help_heading = "Write & Git options")]
    force: bool,
    #[arg(
        short = 'F',
        requires = "entry",
        conflicts_with = "remote",
        help_heading = "Write & Git options",
        help = help::inline(&rich!(
            "Replace registration and regenerate `node.toml` (same as `--force --foverride-node`)"
        ))
    )]
    force_all: bool,
    #[arg(
        long,
        requires = "entry",
        conflicts_with = "remote",
        help_heading = "Write & Git options",
        help = help::inline(&rich!(
            "Replace an existing `node.toml`, including comments and settings"
        ))
    )]
    foverride_node: bool,
    #[arg(
        long,
        requires = "entry",
        conflicts_with_all = ["foverride_node", "force_all", "remote"],
        help_heading = "Write & Git options",
        help = help::inline(&rich!(
            "Keep an existing `node.toml` untouched when `--entry` is provided"
        ))
    )]
    preserve_node: bool,
    /// Skip Git discovery and initialization on the owning Host.
    #[arg(short = 'G', long, help_heading = "Write & Git options")]
    no_git: bool,
    /// Ensure the node directory itself has a Git repository.
    #[arg(
        short = 'g',
        long,
        conflicts_with = "no_git",
        help_heading = "Write & Git options"
    )]
    git: bool,
}

pub(super) fn run(args: InitArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let format = output::resolve("node init", output::node::init::MODE)?;
    Runtime::new()?.block_on(run_async(args, format, ssh))?;
    Ok(CommandOutcome::Completed)
}

async fn run_async(args: InitArgs, format: OutputFormat, ssh: SshArgs) -> Result<()> {
    let force = args.force || args.force_all;
    let replace_node_toml = args.foverride_node || args.force_all;

    if let Some(remote_path) = args.remote {
        let info = create_remote_stub(
            args.path,
            remote_path,
            ssh,
            force,
            args.no_git,
            args.git,
            args.full_command,
        )
        .await?;
        write_output(&info, args.full_command, None, format)
            .context("failed to write initialized node information")?;
        return Ok(());
    }

    let metadata = build_metadata(args.velocity_version, args.build, args.unrecognized)?;
    let config = build_config(
        args.entry,
        args.process,
        args.conf,
        replace_node_toml,
        args.preserve_node,
    )?;

    let (executor, path, remote) = ssh.create_executor(Some(args.path)).await?;
    let path = path.context("node initialization requires a directory path")?;

    let progress = RefCell::new(None);
    let set_phase = |phase: Phase| {
        let description = match phase {
            Phase::Validating => "Validating Velocity node initialization...",
            Phase::Writing => "Writing Velocity node configuration...",
        };
        progress.borrow_mut().take();
        *progress.borrow_mut() = Some(Progress::new(description, "Initializing node"));
    };

    let mut stream = executor
        .call::<Init>(Initialize {
            path,
            metadata,
            force,
            no_git: args.no_git,
            git: args.git,
            full_command: args.full_command,
            config,
        })
        .await?;

    let mut result = None;
    while let Some(event) = stream.next().await {
        match event? {
            InitEvent::Stage(phase) => set_phase(phase),
            InitEvent::Initialized(info) => result = Some(*info),
        }
    }
    progress.borrow_mut().take();

    let info = result.context("node initialization stream ended without its result")?;
    write_output(&info, args.full_command, remote.as_ref(), format)
        .context("failed to write initialized node information")
}

fn write_output(
    info: &Initialized,
    full_command: bool,
    remote: Option<&RemoteInfo>,
    format: OutputFormat,
) -> io::Result<()> {
    if format == OutputFormat::Console
        && let Some(publication) = &info.publication
    {
        write_publication(&mut io::stderr().lock(), publication)?;
    }
    let out = output::node::init::Output {
        initialized: info,
        full_command,
        remote,
    };
    let mut stdout = io::stdout().lock();
    output::render_console_json(&mut stdout, &out, format)?;
    stdout.flush()
}

async fn create_remote_stub(
    path: PathBuf,
    remote_path: String,
    ssh: SshArgs,
    force: bool,
    no_git: bool,
    git: bool,
    full_command: bool,
) -> Result<Initialized> {
    let connection = ssh
        .explicit_connection()?
        .context("--remote requires global --ssh")?;
    let (executor, host_path, _) = ssh
        .create_executor(Some(PathBuf::from(&remote_path)))
        .await?;
    let host_path = host_path.context("remote node requires a path")?;
    let initialized = executor
        .call::<PrepareRemote>(PrepareRemoteInput {
            path: host_path,
            no_git,
            git,
            full_command,
        })
        .await?;
    executor
        .call::<RegisterRemote>(RegisterRemoteInput {
            path,
            connection,
            remote_path,
            force,
        })
        .await?;
    Ok(initialized)
}

fn build_metadata(
    velocity_version: Option<String>,
    build: Option<String>,
    unrecognized: bool,
) -> Result<NodeMetadata> {
    if unrecognized {
        return Ok(NodeMetadata::new(NodeIdentity::Unrecognized));
    }
    let Some(version) = velocity_version else {
        bail!("manual node initialization requires --velocity-version or --unrecognized");
    };
    let metadata = NodeMetadata::new(NodeIdentity::Velocity { version, build });
    metadata
        .validate()
        .map_err(kacco_lib::local::node::NodeWorkspaceError::into_diagnostic)?;
    Ok(metadata)
}

fn build_config(
    entry: Option<JavaEntry>,
    process: manual_entry::ManualProcessArgs,
    conf: Vec<String>,
    replace_node_toml: bool,
    preserve_node_toml: bool,
) -> Result<Option<NodeConfigInit>> {
    let Some(entry) = entry else {
        return Ok(None);
    };
    let mut overrides = NodeOverrides::default();
    for setting in conf {
        overrides.parse_with_aliases(&setting)?;
    }
    let spec = process.build(entry, None)?;
    Ok(Some(NodeConfigInit {
        entry: spec.entry,
        process: spec.process,
        jvm_args: spec.jvm_args,
        proxy_args: spec.app_args,
        overrides,
        replace_node_toml,
        preserve_node_toml,
    }))
}
