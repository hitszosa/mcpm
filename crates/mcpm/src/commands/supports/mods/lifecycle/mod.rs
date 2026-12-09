//! Shared CLI options, confirmation handshakes, and rich help builders for mod lifecycle commands
//! (`enable`, `disable`, `remove`).

use clap::builder::StyledStr;
use kacco_rich::{Rich, rich};

use crate::help::Help;

pub(in crate::commands) mod remove;
pub(in crate::commands) mod set_enabled;

/// Shared rich CLI help body for `mods enable` and `mods disable`.
pub(in crate::commands) fn after_help_set_enabled(
    enabled: bool,
    scope_note: Rich,
    examples: Rich,
) -> StyledStr {
    let mut help = Help::new();
    let (action_desc, idempotent_desc) = if enabled {
        (
            "Renames `.jar.disabled` files to `.jar` and checks whether enabling them introduces missing required dependencies, incompatible versions, declared breaks/conflicts, or duplicate top-level mod IDs.",
            "Files already ending in `.jar` succeed with status `already_enabled`.",
        )
    } else {
        (
            "Renames `.jar` files to `.jar.disabled` and checks whether remaining enabled mods lose any required dependencies.",
            "Files already ending in `.jar.disabled` succeed with status `already_disabled`.",
        )
    };
    let mut selection = scope_note;
    selection.extend(rich!(
        "Positional inputs match filename, exact modid, then exact display name. Redirected stdin appends one query per nonblank line (`--input` controls interpretation). Use `-a`/`--all` to select every mod archive in the directory. Queries matching only nested sub-mods are rejected; pass `--file` to target an outer archive explicitly."
    ));
    help.section("Selection", &selection)
        .section(
            "Behavior",
            &rich!(
                "
                - {action_desc} Pre-existing unrelated dependency issues do not block the operation. {idempotent_desc}
                - In interactive Console mode, detected dependency impacts ask for `[y/N]` confirmation before modifying files; in non-interactive Console or JSON mode, impacts exit non-zero unless `-f`/`--force` is passed.
                - Existing files at the destination path are rejected by default and replaced only with `-f`/`--force`. Symbolic links and paths outside the target directory are always rejected.
                - Pass `-n`/`--dry-run` to preview changes and impacts without modifying disk.
                "
            ),
        )
        .section("Examples", &examples)
        .section(
            "Modes",
            &rich!(
                "
                - [Console](primary) (default on TTY and non-TTY): per-file status lines, `[y/N]` confirmation prompts on interactive TTYs, and a summary; plain uncolored text when redirected.
                - [JSON](primary) (`--json`): JSON object with `action`, `outcome`, `directory`, `dry_run`, `blocked`, `items`, `impacts`, `ignored_impacts`, and `nested_only_matches`.
                "
            ),
        );
    help.finish()
}

/// Shared rich CLI help body for `mods remove` (`rm`).
pub(in crate::commands) fn after_help_remove(scope_note: Rich, examples: Rich) -> StyledStr {
    let mut help = Help::new();
    let mut selection = scope_note;
    selection.extend(rich!(
        "Positional inputs match filename, exact modid, then exact display name. Redirected stdin appends one query per nonblank line (`--input` controls interpretation). Use `-a`/`--all` to remove every mod archive in the directory. Queries matching only nested sub-mods are rejected; pass `--file` to remove an outer archive explicitly."
    ));
    help.section("Selection", &selection)
        .section(
            "Behavior",
            &rich!(
                "
                - Removes only regular `.jar` and `.jar.disabled` files directly inside the target mod directory. Cache entries are never removed, and symbolic links or paths outside the target directory are always rejected.
                - Removing enabled `.jar` files checks whether remaining enabled mods lose any required dependencies (removing `.jar.disabled` files or emptying the entire directory skips dependency blocking).
                - In interactive Console mode, dependency impacts or `-a`/`--all` ask for `[y/N]` confirmation; in non-interactive Console or JSON mode, pass `-y`/`--yes` for `-a`/`--all` and `-f`/`--force` to bypass dependency impacts.
                - Pass `-n`/`--dry-run` to preview removals without deleting files.
                "
            ),
        )
        .section("Examples", &examples)
        .section(
            "Modes",
            &rich!(
                "
                - [Console](primary) (default on TTY and non-TTY): removed file list with sizes, `[y/N]` confirmation prompts on interactive TTYs, and a total summary; plain uncolored text when redirected.
                - [JSON](primary) (`--json`): JSON object with `action`, `outcome`, `directory`, `dry_run`, `blocked`, `requires_confirm_all`, `items`, `impacts`, `ignored_impacts`, and `nested_only_matches`.
                "
            ),
        );
    help.finish()
}
