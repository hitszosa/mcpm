//! Explicit cache initialization on the selected execution host.

use anyhow::Result;
use mcpm_backend::operations::cache::Init;
use mcpm_rich::rich;
use std::io::Write;

use crate::help::Help;

pub(super) fn after_help() -> clap::builder::StyledStr {
    let tools = &crate::program::roots().tools;
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Initializes the selected cache directory (`~/.mcpm/cache/mods` by default, or `--directory PATH`) on the target host.
            - The directory must be missing or empty; fails if already populated.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            - `{tools} cache init`
            - `{tools} cache --directory /srv/mcpm-cache init`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default) and [Raw](primary) (TSV; `--raw` or redirected stdout; `--headers` adds a Raw header).
            "
        ),
    );
    help.finish()
}

pub(super) async fn run(context: &super::Context, out: &mut impl Write) -> Result<()> {
    let result = context
        .executor()
        .await?
        .call::<Init>(context.cache.clone())
        .await?;
    crate::display::cache::operations::initialized(
        out,
        &result.directory,
        result.version,
        context.headers,
    )
}
