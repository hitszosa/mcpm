//! Verify the running mcpm installation against its release manifest.

use std::{
    collections::HashSet,
    env,
    fs::{self, File},
    io::{self, Write},
    path::Path,
};

use anyhow::{Context, Result, bail, ensure};
use clap::Args;
use kacco_lib::download::{Checksum, ChecksumAlgorithm};
use kacco_rich::rich;
use serde::Deserialize;

use crate::{
    help::Help,
    output::{
        self, TsvArgs,
        debug::validate::{self, FileStatus, ValidateColumn, ValidatedFile},
    },
};

const NONSTANDARD: &str =
    "not a standard mcpm installation directory; this may be a debug or modified environment";

fn after_help() -> clap::builder::StyledStr {
    let server = &crate::program::roots().server;
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Expects a standard release layout (`<installation>/bin/<executable>` with `<installation>/manifest.json`).
            - Verifies that the running executable is listed in `manifest.json` and that every listed entry is a regular file matching its SHA-256 digest.
            - `--exact` also fails if `<installation>/bin/` contains any entry not listed in `manifest.json`.
            - On verification failure, writes the full report to stdout (with empty stderr) and exits with code `1`.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            - `{server} debug validate`
            - `{server} debug validate --exact`
            - `{server} debug validate --tsv -H`
            - `{server} debug validate --json`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): per-file validation results and summary.
            - [TSV](primary) (redirected stdout default, or `--tsv`): tab-separated `file`, `status`, `sha256`, `error` rows; supports `-H`/`--headers` and `--columns`/`--column`.
            - [JSON](primary) (`--json`): structured validation report object on stdout.
            "
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct ValidateArgs {
    /// Also reject any bin entry not listed in the release manifest.
    #[arg(long)]
    exact: bool,
    #[command(flatten)]
    tsv: TsvArgs<ValidateColumn>,
}

pub(super) fn run(args: ValidateArgs) -> Result<crate::commands::CommandOutcome> {
    let format = output::resolve("debug validate", validate::MODE)?;
    let executable = env::current_exe().context("could not locate the running mcpm executable")?;
    let executable = executable
        .canonicalize()
        .context("could not resolve the running mcpm executable")?;
    let bin = executable
        .parent()
        .filter(|dir| dir.file_name().is_some_and(|name| name == "bin"))
        .with_context(|| {
            format!(
                "{NONSTANDARD}: expected <installation>/bin, found {}",
                executable.display()
            )
        })?;
    let root = bin.parent().context(NONSTANDARD)?;
    let path = root.join("manifest.json");
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => bail!("{NONSTANDARD}: {} is not a regular file", path.display()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            bail!("{NONSTANDARD}: missing {}", path.display());
        }
        Err(error) => {
            return Err(error).with_context(|| format!("could not inspect {}", path.display()));
        }
    }

    let bytes = fs::read(&path).with_context(|| format!("could not read {}", path.display()))?;
    let manifest: Manifest =
        serde_json::from_slice(&bytes).with_context(|| format!("invalid {}", path.display()))?;
    let columns = args.tsv.selected(ValidateColumn::DEFAULTS);
    let headers = args.tsv.headers();
    let outcome = manifest.verify(bin, &executable, args.exact)?;

    let report = validate::Output {
        root,
        exact: args.exact,
        files: &outcome.files,
        extra: &outcome.extra,
    };
    let is_valid = report.is_valid();
    {
        let mut stdout = io::stdout().lock();
        output::render_table(&mut stdout, &report, format, &columns, headers)?;
        stdout.flush()?;
    }

    if !is_valid {
        return Ok(crate::commands::CommandOutcome::Exited(1));
    }
    Ok(crate::commands::CommandOutcome::Completed)
}

struct VerifyOutcome {
    files: Vec<ValidatedFile>,
    extra: Vec<String>,
}

#[derive(Deserialize)]
struct Manifest {
    format: u64,
    files: Vec<Entry>,
}

impl Manifest {
    fn verify(&self, bin: &Path, executable: &Path, exact: bool) -> Result<VerifyOutcome> {
        ensure!(
            self.format == 1,
            "unsupported manifest.json format: {}",
            self.format
        );
        let mut names = HashSet::with_capacity(self.files.len());
        let mut entries = Vec::with_capacity(self.files.len());
        for entry in &self.files {
            let name = entry.name()?;
            ensure!(
                names.insert(name),
                "duplicate manifest path: {:?}",
                entry.path
            );
            let checksum = Checksum::new(ChecksumAlgorithm::Sha256, &entry.sha256)
                .with_context(|| format!("invalid SHA-256 in manifest for {:?}", entry.path))?;
            entries.push((entry.path.as_str(), entry.sha256.as_str(), name, checksum));
        }
        ensure!(
            executable
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| names.contains(name)),
            "manifest.json does not list the running executable: {}",
            executable.display()
        );

        let mut extra = Vec::new();
        if exact {
            for entry in fs::read_dir(bin).context("could not list installation bin directory")? {
                let name = entry?.file_name();
                if !name.to_str().is_some_and(|name| names.contains(name)) {
                    let display = name.to_string_lossy().into_owned();
                    extra.push(format!("bin/{display}"));
                }
            }
            extra.sort();
        }

        let mut files = Vec::with_capacity(entries.len());
        for (manifest_path, expected_sha256, name, checksum) in entries {
            let path = bin.join(name);
            match verify_file(&path, &checksum)
                .with_context(|| format!("could not validate {}", path.display()))
            {
                Ok(()) => files.push(ValidatedFile {
                    path: manifest_path.to_owned(),
                    sha256: expected_sha256.to_owned(),
                    status: FileStatus::Ok,
                    error: None,
                }),
                Err(error) => files.push(ValidatedFile {
                    path: manifest_path.to_owned(),
                    sha256: expected_sha256.to_owned(),
                    status: FileStatus::Failed,
                    error: Some(format!("{error:#}")),
                }),
            }
        }
        Ok(VerifyOutcome { files, extra })
    }
}

#[derive(Deserialize)]
struct Entry {
    path: String,
    sha256: String,
}

impl Entry {
    fn name(&self) -> Result<&str> {
        let name = self.path.strip_prefix("bin/").unwrap_or("");
        ensure!(
            name.as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
                && !name.ends_with('.')
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte)),
            "invalid manifest path {:?}: expected bin/<filename>",
            self.path
        );
        Ok(name)
    }
}

fn verify_file(path: &Path, checksum: &Checksum) -> Result<()> {
    let metadata = fs::symlink_metadata(path).context("missing or inaccessible file")?;
    ensure!(
        metadata.is_file(),
        "expected a regular file, not a symlink or directory"
    );
    checksum.verify_reader(&mut File::open(path)?)
}
