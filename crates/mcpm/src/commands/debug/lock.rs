//! Debug commands for acquiring and holding mcpm OS file locks.

use std::{io, path::PathBuf};

use anyhow::{Context, Result, bail};
use clap::{Args, Subcommand, ValueEnum};
use kacco::operations::debug::lock::{
    LockServer, ServerLockEvent, ServerLockInput, ServerLockMode, ServerLockName,
};
use kacco_rich::rich;

use crate::{
    commands::execution::Runtime,
    help::Help,
    output::{
        self,
        debug::lock::{
            LockEventKind, SERVER_MODE, ServerLockEventOutput, write_server_event,
        },
    },
    ssh::SshArgs,
};

fn server_after_help() -> clap::builder::StyledStr {
    let server = &crate::program::roots().server;
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Acquires the requested OS file lock on the selected host (local by default, or remote with `--ssh`) and holds it until `Ctrl+C`.
            - Fails immediately if the lock cannot be acquired or if a `shared` lock file does not already exist.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            - `{server} debug lock server ./my-server --name server --type exclusive`
            - `{server} debug lock server ./my-server --name running --type shared`
            - `{server} debug lock server ./my-server --name server --type exclusive --json`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (default on terminal and redirected stdout): prints acquisition and release notices and flushes immediately.
            - [JSON](primary) (`--json`): emits a two-stage NDJSON event stream (`acquired`, then `released` after `Ctrl+C`), flushing after each line.
            "
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
pub(super) struct LockArgs {
    #[command(subcommand)]
    command: LockCommand,
}

#[derive(Subcommand, Debug)]
enum LockCommand {
    /// Acquire and hold a server lock until interrupted with Ctrl+C (Console, JSON).
    Server(ServerLockArgs),
}

#[derive(Args, Debug)]
#[command(after_help = server_after_help())]
struct ServerLockArgs {
    /// Server directory on the selected host.
    #[arg(value_name = "SERVER")]
    server: PathBuf,
    /// Which server lock to acquire.
    #[arg(long = "name", value_enum, value_name = "NAME")]
    name: LockNameArg,
    /// Lock mode to acquire.
    #[arg(long = "type", value_enum, value_name = "TYPE")]
    lock_type: LockTypeArg,
}

#[derive(ValueEnum, Clone, Copy, Debug)]
enum LockNameArg {
    /// Server coordination lock (.mcpm/server.lock).
    Server,
    /// Running-instance liveness lock (.mcpm/run/running.lock).
    Running,
}

impl From<LockNameArg> for ServerLockName {
    fn from(value: LockNameArg) -> Self {
        match value {
            LockNameArg::Server => Self::Server,
            LockNameArg::Running => Self::Running,
        }
    }
}

#[derive(ValueEnum, Clone, Copy, Debug)]
enum LockTypeArg {
    /// Shared (read) lock; requires the lock file to already exist.
    Shared,
    /// Exclusive (write) lock; creates the lock file if missing.
    Exclusive,
}

impl From<LockTypeArg> for ServerLockMode {
    fn from(value: LockTypeArg) -> Self {
        match value {
            LockTypeArg::Shared => Self::Shared,
            LockTypeArg::Exclusive => Self::Exclusive,
        }
    }
}

pub(super) fn run(args: LockArgs, ssh: SshArgs) -> Result<()> {
    match args.command {
        LockCommand::Server(args) => run_server(args, ssh),
    }
}

fn run_server(args: ServerLockArgs, ssh: SshArgs) -> Result<()> {
    let format = output::resolve("debug lock server", SERVER_MODE)?;
    let runtime = Runtime::new()?;
    runtime.block_on(async move {
        let (executor, _, _) = ssh.create_executor(None).await?;
        let mut stream = executor
            .call::<LockServer>(ServerLockInput {
                server: args.server,
                name: args.name.into(),
                mode: args.lock_type.into(),
            })
            .await?;
        let ServerLockEvent::Acquired { path, name, mode } = match stream.next().await {
            Some(Ok(event)) => event,
            Some(Err(error)) => return Err(error),
            None => bail!("lock stream ended before acquiring lock"),
        };
        {
            let mut stdout = io::stdout().lock();
            write_server_event(
                &mut stdout,
                &ServerLockEventOutput {
                    event: LockEventKind::Acquired,
                    name,
                    mode,
                    path: &path,
                },
                format,
            )
            .context("failed to write lock acquisition event")?;
        }
        let interrupt = tokio::signal::ctrl_c();
        tokio::pin!(interrupt);
        tokio::select! {
            signal = &mut interrupt => {
                signal.context("failed to listen for Ctrl+C")?;
                drop(stream);
                // Let the local producer drop or the remote session writer flush the abort frame
                // before tearing down the executor and runtime.
                tokio::task::yield_now().await;
                drop(executor);
                {
                    let mut stdout = io::stdout().lock();
                    write_server_event(
                        &mut stdout,
                        &ServerLockEventOutput {
                            event: LockEventKind::Released,
                            name,
                            mode,
                            path: &path,
                        },
                        format,
                    )
                    .context("failed to write lock release event")?;
                }
                Ok(())
            }
            next = stream.next() => match next {
                Some(Ok(_)) => bail!("unexpected extra event from lock stream"),
                Some(Err(error)) => Err(error).context("lock stream failed while holding lock"),
                None => bail!("lock stream closed unexpectedly before Ctrl+C"),
            }
        }
    })
}
