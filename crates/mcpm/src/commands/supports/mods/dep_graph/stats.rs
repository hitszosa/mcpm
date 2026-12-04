//! Summarizes a saved dependency graph JSON file or stdin stream.

use std::{
    io::{self, IsTerminal, Read},
    path::PathBuf,
};

use anyhow::{Context, Result};
use clap::{Args, builder::StyledStr};
use mcpm_backend::operations::mods::dep_graph::{
    GraphInput, Inspect, InspectAction, InspectInput, InspectOutput,
};
use mcpm_exec::service::{Executor, Target};
use mcpm_rich::rich;
use thiserror::Error;

use crate::{display::dep_graph::stats as display_stats, help::Help, ssh::SshArgs};

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(in crate::commands) struct StatsArgs {
    /// Saved dependency graph JSON file; omit or pass - to read from stdin.
    #[arg(value_name = "FILE")]
    file: Option<PathBuf>,
    /// Include column names in Raw TSV output; ignored in Console.
    #[arg(short = 'H', long)]
    headers: bool,
}

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Input",
        &rich!(
            "Reads a locally saved dependency graph JSON file. When `FILE` is omitted or `-`, reads JSON from redirected stdin. Runs locally and does not accept `--ssh`."
        ),
    )
    .section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): multi-line summary of nodes, candidates, edges, empty nodes, and identification failures.
            - [Raw](primary) (`--raw` or redirected stdout): single-row 7-column TSV (`nodes`, `primary`, `nested`, `external`, `edges`, `empty_nodes`, `identification_failures`); `-H`/`--headers` prints column names.
            "
        ),
    );
    help.finish()
}

pub(in crate::commands) async fn run(args: StatsArgs, ssh: SshArgs) -> Result<()> {
    if ssh.is_requested() {
        return Err(StatsWithSsh.into());
    }
    let stdin = io::stdin();
    let is_terminal = stdin.is_terminal();
    let graph = read_graph_input(args.file, stdin.lock(), is_terminal)?;
    let executor = Executor::open(Target::Local).await?;
    let InspectOutput::Stats(result) = executor
        .call::<Inspect>(InspectInput {
            graph,
            action: InspectAction::Stats,
        })
        .await?
    else {
        anyhow::bail!("unexpected dependency graph inspection result");
    };
    display_stats::write_output(&result, args.headers, &mut io::stdout().lock())
}

pub(crate) fn read_graph_input(
    file: Option<PathBuf>,
    mut stdin: impl Read,
    stdin_is_terminal: bool,
) -> Result<GraphInput> {
    if let Some(path) = file.filter(|path| path.as_os_str() != "-") {
        return Ok(GraphInput::File(path));
    }
    if stdin_is_terminal {
        return Err(MissingStatsInput.into());
    }
    let mut bytes = Vec::new();
    stdin
        .read_to_end(&mut bytes)
        .context("failed to read dependency graph from stdin")?;
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Err(EmptyStatsInput.into());
    }
    Ok(GraphInput::Bytes(bytes))
}

#[derive(Debug, Error)]
#[error("dep-graph stats runs locally and does not accept --ssh")]
struct StatsWithSsh;

#[derive(Debug, Error)]
#[error("no graph input: specify FILE or pipe graph JSON on stdin")]
struct MissingStatsInput;

#[derive(Debug, Error)]
#[error("stdin did not contain dependency graph JSON")]
struct EmptyStatsInput;

#[cfg(test)]
mod tests {
    use super::read_graph_input;
    use mcpm_backend::operations::mods::dep_graph::GraphInput;
    use std::path::PathBuf;

    #[test]
    fn reads_file_stdin_or_rejects_empty_and_terminal_stdin() {
        assert!(matches!(
            read_graph_input(Some(PathBuf::from("g.json")), &b""[..], true).unwrap(),
            GraphInput::File(path) if path == PathBuf::from("g.json")
        ));
        assert!(read_graph_input(None, &b""[..], true).is_err());
        assert!(read_graph_input(Some(PathBuf::from("-")), &b""[..], true).is_err());
        assert!(read_graph_input(None, &b"   \n"[..], false).is_err());
        assert!(matches!(
            read_graph_input(None, &b"{}"[..], false).unwrap(),
            GraphInput::Bytes(bytes) if bytes == b"{}"
        ));
        assert!(matches!(
            read_graph_input(Some(PathBuf::from("-")), &b"{}"[..], false).unwrap(),
            GraphInput::Bytes(bytes) if bytes == b"{}"
        ));
    }
}
