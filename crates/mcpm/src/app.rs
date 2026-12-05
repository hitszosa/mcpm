//! Shared process startup, terminal policy, initialization and command execution.

use std::{process::ExitCode, time::SystemTime};

use clap::ColorChoice;

use crate::{
    broadcast, build_info, cli, commands, config, diagnostics, display, logging,
    program::{CommandRoots, Program},
    terminal, theme,
};

/// Installs `mcpm`'s application directory layout (`.mcpm`, `mcpm.json`) once per process.
pub fn init_layout() {
    let _ = kacco_lib::config::layout::init(
        kacco_lib::config::AppLayout::from_app_name("mcpm").expect("mcpm is a valid app name"),
    );
}

/// Starts one executable using its explicit identity and the shared command implementation.
pub fn run(program: Program) -> ExitCode {
    let started = SystemTime::now();
    init_layout();
    CommandRoots::init(program);
    let args: Vec<_> = std::env::args_os().collect();
    let raw = args
        .iter()
        .take_while(|arg| *arg != "--")
        .any(|arg| arg == "--raw");
    terminal::init(raw);
    theme::preload();
    let cli = cli::parse(
        program,
        args,
        if !raw && std::env::var_os("NO_COLOR").is_none() {
            ColorChoice::Auto
        } else {
            ColorChoice::Never
        },
    );
    let result = (|| {
        let frontend = config::init()?;
        let console_level = cli
            .common
            .log_level
            .unwrap_or(frontend.cli.logging.console_level);
        let file_level = frontend.cli.logging.file_level;
        let logs_dir = frontend.cli.resolved_logs_dir()?;
        let remote_logs = cli.remote_logs || frontend.cli.logging.remote_logs;
        logging::init(console_level, file_level, &logs_dir, started, remote_logs)?;
        theme::init()?;
        broadcast::init();
        if build_info::is_unofficial_release() {
            let mut stderr = std::io::stderr().lock();
            let _ = display::build_info::unofficial_warning(
                &mut display::console::ConsoleWriter::new(&mut stderr),
            );
        }
        commands::run(cli.command, cli.ssh, program)
    })();
    match result {
        Ok(commands::CommandOutcome::Completed) => ExitCode::SUCCESS,
        Ok(commands::CommandOutcome::Exited(code)) => {
            #[cfg(windows)]
            std::process::exit(code as i32);
            #[cfg(not(windows))]
            {
                ExitCode::from(code as u8)
            }
        }
        Err(error) => {
            diagnostics::error(&error);
            ExitCode::FAILURE
        }
    }
}
