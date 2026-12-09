//! Creates a vanilla server (with optional mod loader) or a standalone server core
//! (Paper / Purpur / Folia / Leaves) through `server.new`; EULA interaction and presentation
//! stay on the frontend.

use std::{
    io::{self, Write},
    path::PathBuf,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use clap::Args;
use kacco::operations::server::new::{
    New, NewEvent, NewInput, NewTarget, Prepared, RconOptions,
};
use kacco_lib::download::eula::EulaPreview;
use kacco_rich::rich;

use super::loader_spec::NewLoaderSpec;
use crate::{
    cli::mirror::MirrorArgs,
    commands::{CommandOutcome, execution::Runtime},
    help::{self, Help},
    output::{
        self, OUTPUT_OPTIONS_HEADING, OutputFormat,
        server::{new as new_output, shared::loader::LoaderProgress},
    },
    ssh::SshArgs,
};

mod eula;

/// Builds creation behavior, supported loader categories, and restrictions in reading order.
fn after_help() -> clap::builder::StyledStr {
    let mut help = Help::new();
    help.section(
        "Supported Loaders",
        &rich!(
            "
            - [Vanilla](primary) (default when `--loader` is omitted): official Mojang server (`server.jar`).
            - [Mod loaders](important): [forge](primary), [neoforge](primary), [fabric](primary) — creates a Vanilla server and runs the loader installer in place; if loader installation fails, the clean Vanilla server is kept and the command exits non-zero.
            - [Plugin cores](important): [paper](primary), [purpur](primary), [folia](primary), [leaves](primary) — downloads the verified core JAR directly as `server.jar` and prefetches any declared Paperclip vanilla cache; no `mods/` directory is created.
            - Version syntax: `--loader <name>:<version>` or `--loader <name> --loader-version <version>` (they cannot be combined).
            "
        ),
    );
    help.section(
        "Creation",
        &rich!(
            "
            - The parent directory must exist; the target must be missing or empty.
            - The selected Minecraft and optional loader or core versions are validated before EULA confirmation.
            - [Failed server creation preserves completed files](warning); inspect them before retrying.
            "
        ),
    );
    help.section(
        "RCON",
        &rich!(
            "
            - Releases at or after `1.9-pre4` get RCON settings in `server.properties`.
            - Earlier releases reject explicit `--rcon-port` and `--rcon-password`.
            "
        ),
    );
    help.section(
        "EULA",
        &rich!(
            "
            - `--eula` requires an interactive terminal and defaults to `no`.
            - Without consent, `eula.txt` contains `eula=false`; review it before launching.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (default on terminals and redirected output): styled server snapshot on TTY or plain untruncated key-value output when redirected; RCON details and EULA reminder go to stderr.
            - [JSON](primary) (`--json`): outputs a single JSON Object (`server`, `git`, `java_major`, `eula_accepted`, `rcon`, `notices`, `loader_error`, `remote`); `stderr` stays empty on success and on partial `loader_error`.
            "
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct NewArgs {
    /// New or empty server directory; defaults to the current directory.
    #[arg(value_name = "DIR_PATH", default_value = ".")]
    path: PathBuf,
    #[arg(
        short = 'v',
        long,
        value_name = "VERSION",
        default_value = "latest",
        help_heading = "Server options",
        help = help::inline(&rich!(
            "Exact Minecraft version, `latest` release, or `latest-snapshot` (Vanilla/mod loaders only)"
        ))
    )]
    version: String,
    #[arg(
        short = 'l',
        long,
        value_name = "LOADER[:VERSION]",
        help_heading = "Server options",
        help = help::inline(&rich!(
            "Target loader — mod: [forge](primary), [neoforge](primary), [fabric](primary); plugin: [paper](primary), [purpur](primary), [folia](primary), [leaves](primary); optional `:<version>`"
        ))
    )]
    loader: Option<NewLoaderSpec>,
    #[arg(
        short = 'L',
        long,
        value_name = "VERSION",
        requires = "loader",
        help_heading = "Server options",
        help = help::inline(&rich!(
            "Exact loader version or core build number; requires `--loader` and conflicts with inline `:<version>`"
        ))
    )]
    loader_version: Option<String>,
    #[arg(
        short = 'e',
        long,
        conflicts_with = "json",
        help_heading = "Server options",
        help = help::inline(&rich!(
            "Fetch the current EULA and ask whether to accept it; only `y`/`yes` accepts (default: `no`)"
        ))
    )]
    eula: bool,
    #[command(flatten)]
    mirror: MirrorArgs,
    #[arg(
        short = 'R',
        long,
        conflicts_with_all = ["rcon_port", "rcon_password"],
        help_heading = "RCON options",
        help = help::inline(&rich!("Do not generate `server.properties` for RCON"))
    )]
    no_rcon: bool,
    #[arg(
        long,
        value_name = "PORT",
        help_heading = "RCON options",
        help = help::inline(&rich!("RCON port for releases since `1.9-pre4` (default: `25575`)"))
    )]
    rcon_port: Option<u16>,
    /// RCON password; omitted passwords are fresh random GUIDs. Shown in the creation result.
    #[arg(long, value_name = "PASSWORD", help_heading = "RCON options")]
    rcon_password: Option<String>,
    /// Skip Git discovery and initialization on the actual server Host.
    #[arg(short = 'G', long, help_heading = "Git options")]
    no_git: bool,
    /// Ensure the actual server directory itself has a Git repository.
    #[arg(short = 'g', long, conflicts_with = "no_git", help_heading = "Git options")]
    git: bool,
    /// Show the complete generated startup command.
    #[arg(long, help_heading = OUTPUT_OPTIONS_HEADING)]
    full_command: bool,
}

pub(super) fn run(args: NewArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let format = output::resolve("new", new_output::MODE)?;
    if args.eula && format == OutputFormat::Json {
        return Err(output::UsageError::InvalidArgument(
            "--eula cannot be used with JSON output mode".into(),
        )
        .into());
    }
    let runtime = Runtime::new()?;
    let result = runtime.block_on(run_async(args, format, ssh));
    // Allow local blocking loader cancellation cleanup to terminate any installer process tree
    // and remove `.mcpm/loader-install/<id>/` before exiting.
    runtime.shutdown_timeout(Duration::from_secs(5));
    result
}

async fn run_async(
    args: NewArgs,
    format: OutputFormat,
    ssh: SshArgs,
) -> Result<CommandOutcome> {
    let target = match args.loader {
        Some(spec) => spec.into_target(args.loader_version)?,
        None => NewTarget::Vanilla { loader: None },
    };
    let requested_installer = match &target {
        NewTarget::Vanilla { loader } => loader.as_ref(),
        NewTarget::Core(_) => None,
    };
    let initial_progress = match &target {
        NewTarget::Vanilla { loader: None } => "Creating vanilla server...".to_owned(),
        NewTarget::Vanilla { loader: Some(_) } => {
            "Creating server and installing loader...".to_owned()
        }
        NewTarget::Core(request) => format!("Creating {} server...", request.core.name()),
    };
    let mirror_overrides = args.mirror.mirror_overrides()?;
    if args.eula {
        eula::ensure_interactive()?;
    }
    let (executor, path, remote) = ssh.create_executor(Some(args.path)).await?;
    let path = path.context("server creation requires a path")?;
    let mut notices = Vec::new();
    let (prepared, eula_preview) = prepare(
        &executor,
        NewInput::Prepare {
            path: path.clone(),
            version: args.version,
            mirror_overrides,
            fetch_eula: args.eula,
            rcon_requested: args.rcon_port.is_some() || args.rcon_password.is_some(),
            target: target.clone(),
        },
        &mut notices,
    )
    .await?;
    let accepted = if args.eula {
        let preview =
            eula_preview.context("server preparation completed without an EULA preview")?;
        if !eula::confirm(&preview)? {
            return Ok(CommandOutcome::Completed);
        }
        true
    } else {
        false
    };
    let rcon = if args.no_rcon {
        None
    } else {
        Some(RconOptions {
            port: args.rcon_port,
            password: args.rcon_password,
        })
    };
    let mut stream = executor
        .call::<New>(NewInput::Install {
            prepared,
            accept_eula: accepted,
            no_git: args.no_git,
            git: args.git,
            rcon,
        })
        .await?;
    let mut progress = LoaderProgress::new(&initial_progress, "Creating server");
    let mut result = None;
    let mut publishing = false;
    let mut publishing_interrupt_notified = false;
    let mut ctrl_c = Box::pin(tokio::signal::ctrl_c());

    loop {
        tokio::select! {
            signal = &mut ctrl_c => {
                signal.context("failed to listen for Ctrl+C")?;
                if publishing {
                    if !publishing_interrupt_notified {
                        publishing_interrupt_notified = true;
                        progress.notice(
                            "Publication is already in progress; waiting for atomic commit to finish...",
                        );
                    }
                    ctrl_c.set(tokio::signal::ctrl_c());
                    continue;
                }
                drop(progress);
                drop(stream);
                tokio::task::yield_now().await;
                drop(executor);
                return Err(output::InterruptedError("server creation cancelled").into());
            }
            next = stream.next() => {
                let Some(event) = next else {
                    break;
                };
                match event? {
                    NewEvent::Progress { message, bytes } => match bytes {
                        Some((received, total)) => {
                            progress.bytes(&message, received, total);
                        }
                        None => {
                            progress.phase(&message);
                        }
                    },
                    NewEvent::InstallerActivity(activity) => {
                        progress.activity(&activity);
                    }
                    NewEvent::Notice(notice) => {
                        progress.notice(&notice);
                        notices.push(notice);
                    }
                    NewEvent::Publishing { message } => {
                        publishing = true;
                        progress.phase(&message);
                    }
                    NewEvent::Installed(installed) => result = Some(*installed),
                    NewEvent::Prepared { .. } => {
                        bail!("server installation returned an unexpected preparation result")
                    }
                }
            }
        }
    }
    drop(progress);

    let mut installed = result.context("server creation stream ended without its result")?;
    let loader_error = installed.loader_error.take();
    let loader_error_json = loader_error.as_ref().map(|err| {
        let mut json_err = crate::diagnostics::to_error_json(err.as_inner());
        if let Some(loader) = requested_installer {
            let retry = new_output::retry_add_loader_command(loader);
            json_err.tips.push(format!(
                "The Vanilla server is intact. Retry loader installation with `{retry}`."
            ));
        }
        json_err
    });
    let out = new_output::Output {
        installed: &installed,
        full_command: args.full_command,
        eula_accepted: accepted,
        notices: &notices,
        loader_error: loader_error_json.as_ref(),
        remote: remote.as_ref(),
    };
    {
        let mut stdout = io::stdout().lock();
        output::render_console_json(&mut stdout, &out, format)
            .context("failed to write created server information")?;
        stdout
            .flush()
            .context("failed to flush created server information")?;
    }
    if format == OutputFormat::Console {
        new_output::write_stderr_notices(
            &installed,
            accepted,
            loader_error.as_ref(),
            requested_installer,
        )?;
    }
    Ok(if loader_error.is_some() {
        CommandOutcome::Exited(1)
    } else {
        CommandOutcome::Completed
    })
}

/// Resolve and freeze exact Minecraft (and optional loader) artifacts before EULA consent.
async fn prepare(
    executor: &kacco_exec::service::Executor,
    input: NewInput,
    notices: &mut Vec<String>,
) -> Result<(Prepared, Option<EulaPreview>)> {
    let mut progress = LoaderProgress::new(
        "Checking Minecraft version...",
        "Resolving server version",
    );
    let mut stream = executor.call::<New>(input).await?;
    let mut prepared = None;
    while let Some(event) = stream.next().await {
        match event? {
            NewEvent::Progress { message, .. } | NewEvent::Publishing { message } => {
                progress.phase(&message);
            }
            NewEvent::InstallerActivity(_) => {}
            NewEvent::Notice(notice) => {
                progress.notice(&notice);
                notices.push(notice);
            }
            NewEvent::Prepared {
                prepared: value,
                eula,
            } => prepared = Some((*value, eula)),
            NewEvent::Installed(_) => bail!("server preparation unexpectedly installed a server"),
        }
    }
    prepared.context("server preparation stream ended without a resolved version")
}
