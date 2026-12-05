//! Java executable, version checks and native extraction options.

use std::path::PathBuf;

use clap::{Args, ValueEnum};
use kacco_lib::local::mc::client::launch::{JavaVersionCheck, LaunchOptions};
use kacco_rich::rich;

use crate::help;

#[derive(Clone, Copy, ValueEnum, Debug)]
enum VersionCheck {
    Minimum,
    Exact,
    Skip,
}

#[derive(Args, Debug)]
#[command(next_help_heading = "Java")]
pub(super) struct RuntimeArgs {
    #[arg(
        long,
        help = help::inline(&rich!(
            "Java executable path or program name on `PATH` (default: [java](primary) from `client.toml`)"
        ))
    )]
    pub(super) java: Option<PathBuf>,
    #[arg(
        long,
        value_enum,
        help = help::inline(&rich!(
            "Compare `java -version` with the manifest's major version (default: [minimum](primary) from `client.toml`)"
        ))
    )]
    java_version_check: Option<VersionCheck>,
    /// Override the host architecture when using a different-architecture JVM.
    #[arg(long)]
    java_arch: Option<String>,
    /// Override JVM bitness for native classifier selection.
    #[arg(long, value_parser = ["32", "64"])]
    java_bits: Option<String>,
    /// Initial heap size in MiB.
    #[arg(long)]
    min_memory: Option<u64>,
    /// Maximum heap size in MiB.
    #[arg(long)]
    max_memory: Option<u64>,
    /// Thread stack size in KiB.
    #[arg(long)]
    stack_size: Option<u64>,
    #[arg(
        long,
        allow_hyphen_values = true,
        help = help::inline(&rich!(
            "Append one JVM argument; use `--jvm-arg=-X...` for flags"
        ))
    )]
    jvm_arg: Vec<std::ffi::OsString>,
    /// Append one game argument, preserving spaces within the value.
    #[arg(long, allow_hyphen_values = true)]
    game_arg: Vec<std::ffi::OsString>,
    /// Override the resolved main class.
    #[arg(long)]
    main_class: Option<String>,
}

impl RuntimeArgs {
    pub(super) fn apply(&self, options: &mut LaunchOptions) {
        options.java.version_check = match self.java_version_check {
            Some(VersionCheck::Minimum) => JavaVersionCheck::AtLeastManifest,
            Some(VersionCheck::Exact) => JavaVersionCheck::ExactManifest,
            Some(VersionCheck::Skip) => JavaVersionCheck::Skip,
            None => crate::config::get().client.java.version_check.into(),
        };
        if let Some(arch) = &self.java_arch {
            let arch = crate::commands::client::platform::normalize_architecture(arch);
            if let Some(bits) = crate::commands::client::platform::architecture_bits(&arch) {
                options.rules.platform.bits = bits;
            }
            options.rules.platform.arch = arch;
        }
        if let Some(bits) = &self.java_bits {
            options.rules.platform.bits = if bits == "32" { 32 } else { 64 };
        }
        options.memory.minimum_mib = self.min_memory;
        options.memory.maximum_mib = self.max_memory;
        options.memory.stack_kib = self.stack_size;
        options.arguments.jvm.append = self.jvm_arg.clone();
        options.arguments.game.append = self.game_arg.clone();
        options.arguments.main_class = self.main_class.clone();
    }
}
