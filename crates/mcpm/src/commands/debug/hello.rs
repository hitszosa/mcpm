//! Render the welcome message and common server-management commands.

use std::io::{self, Write};

use anyhow::Result;

use crate::output::{self, debug::hello};

pub(super) fn run() -> Result<()> {
    let format = output::resolve("debug hello", hello::MODE)?;
    let model = hello::Output::current();
    let mut stdout = io::stdout().lock();
    output::render_console_json(&mut stdout, &model, format)?;
    stdout.flush()?;
    Ok(())
}
