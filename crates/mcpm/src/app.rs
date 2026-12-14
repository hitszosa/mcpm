//! Shared process startup, output mode initialization, logging, and command execution.

use std::{process::ExitCode, time::SystemTime};

use kacco_rich::rich;

use crate::{
    broadcast, build_info, cli, commands, config, diagnostics,
    display::{console::ConsoleWriter, rich::block, style::OutputStyle},
    logging, output,
    program::{CommandRoots, Program},
    theme,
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
    let early_requested = output::pre_scan_early(&args);
    output::init_early(early_requested);
    theme::preload();
    let clap_color = output::early_clap_color();
    let cli = match cli::parse(program, args, clap_color) {
        cli::ParseOutcome::Parsed(invocation) => invocation,
        cli::ParseOutcome::Exit(code) => return code,
    };
    let result = (|| {
        output::init_requested(cli.common.format.requested())?;
        let frontend = config::init()?;
        output::set_non_tty_preference(frontend.cli.output.non_tty_format);
        let explicit_console_logs = cli.common.log_level.is_some() || cli.remote_logs;
        let console_level = cli
            .common
            .log_level
            .unwrap_or(frontend.cli.logging.console_level);
        let file_level = frontend.cli.logging.file_level;
        let logs_dir = frontend.cli.resolved_logs_dir()?;
        let remote_logs = cli.remote_logs || frontend.cli.logging.remote_logs;
        logging::init(
            console_level,
            file_level,
            &logs_dir,
            started,
            remote_logs,
            explicit_console_logs,
        )?;
        theme::init()?;
        broadcast::init();
        if build_info::is_unofficial_release() {
            output::arm_startup_notices(emit_unofficial_warning);
        }
        let outcome = commands::run(cli.command, cli.ssh, program);
        output::emit_startup_notices();
        outcome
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
            if error
                .chain()
                .any(|cause| cause.is::<output::UsageError>())
            {
                ExitCode::from(2)
            } else if error
                .chain()
                .any(|cause| cause.is::<output::InterruptedError>())
            {
                ExitCode::from(130)
            } else {
                ExitCode::FAILURE
            }
        }
    }
}

fn emit_unofficial_warning() {
    let mut stderr = std::io::stderr().lock();
    let warning = rich!(
        "[warning:](warning) This is not an official mcpm release build; it may be a third-party
         build or contain changes that have not been officially released."
    );
    let _ = block(
        &mut ConsoleWriter::new(&mut stderr),
        &warning,
        &OutputStyle::stderr(),
    );
}
