//! Explicit rebuilding of the generic derived content lookup index.

use anyhow::Result;
use mcpm_backend::operations::cache::RebuildIndex;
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
            - Scans cached content and rebuilds the derived imohash lookup index on the selected host.
            - Refused on server stash caches unless `--no-protect-stash` is passed.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!("- `{tools} cache rebuild-index`"),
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
    let indexed = context
        .executor()
        .await?
        .call::<RebuildIndex>(context.cache.clone())
        .await?;
    crate::display::cache::operations::rebuilt_index(out, indexed, context.headers)
}
