//! Shared CLI options, confirmation handshakes, and rich help builders for mod lifecycle commands
//! (`enable`, `disable`, `remove`).

use clap::builder::StyledStr;
use mcpm_rich::{Rich, rich};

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
            "Renames `.jar.disabled` files to `.jar`. Checks whether enabling the selected mods introduces missing required dependencies, incompatible versions, declared breaks/conflicts, or duplicate top-level mod IDs.",
            "Files already ending in `.jar` succeed with status `already_enabled`.",
        )
    } else {
        (
            "Renames `.jar` files to `.jar.disabled`. Checks whether remaining enabled mods lose any required dependencies.",
            "Files already ending in `.jar.disabled` succeed with status `already_disabled`.",
        )
    };
    help.section(
        "Modes",
        &rich!(
            "- [Console](important) (default in a terminal): per-file status lines and a summary. Prompts `[y/N]` on the controlling terminal when dependency impacts are detected.\n\
             - [Raw](important) ([--raw](important) or redirected stdout): 4-column TSV (`source_path`, `target_path`, `status`, `dry_run`). Pass [-H/--headers](important) to include column names."
        ),
    );
    let mut selection = scope_note;
    selection.extend(rich!(
        "Positional inputs match filename, exact modid, then exact display name. Redirected stdin appends one query per nonblank line; [--input](important) controls stdin interpretation. Use [-a/--all](important) to select every mod archive in the directory. Queries that match only nested sub-mods are rejected to protect outer archives; pass [--file](important) to target an outer archive explicitly."
    ));
    help.section("Selection", &selection);
    help.section(
        "Behavior",
        &rich!(
            "{action_desc} Pre-existing unrelated dependency issues in the directory do not block the operation. {idempotent_desc}\n\n\
             In Console mode, detected dependency impacts ask for confirmation before modifying files; in Raw or non-interactive mode, impacts fail with a non-zero exit code unless [-f/--force](important) is passed. Existing files at the destination path are rejected by default and replaced only with [-f/--force](important). Symbolic links and paths outside the target directory are always rejected. Pass [-n/--dry-run](important) to preview changes and impacts without modifying disk."
        ),
    );
    help.section("Examples", &examples);
    help.finish()
}

/// Shared rich CLI help body for `mods remove` (`rm`).
pub(in crate::commands) fn after_help_remove(scope_note: Rich, examples: Rich) -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Modes",
        &rich!(
            "- [Console](important) (default in a terminal): removed file list with sizes and total summary. Prompts `[y/N]` on the controlling terminal when removing all files or when dependency impacts are detected.\n\
             - [Raw](important) ([--raw](important) or redirected stdout): 4-column TSV (`path`, `filename`, `size`, `status`). Pass [-H/--headers](important) to include column names."
        ),
    );
    let mut selection = scope_note;
    selection.extend(rich!(
        "Positional inputs match filename, exact modid, then exact display name. Redirected stdin appends one query per nonblank line; [--input](important) controls stdin interpretation. Use [-a/--all](important) to remove every mod archive in the directory. Queries that match only nested sub-mods are rejected; pass [--file](important) to remove an outer archive explicitly."
    ));
    help.section("Selection", &selection);
    help.section(
        "Behavior",
        &rich!(
            "Removes only regular `.jar` and `.jar.disabled` files directly inside the target mod directory. Cache entries are never removed, and symbolic links or paths outside the target directory are always rejected.\n\n\
             Removing enabled `.jar` files checks whether remaining enabled mods lose any required dependencies (removing `.jar.disabled` files or emptying the entire directory skips dependency blocking). In Console mode, dependency impacts or [-a/--all](important) ask for `[y/N]` confirmation; in Raw or non-interactive mode, pass [-y/--yes](important) for [-a/--all](important) and [-f/--force](important) to bypass dependency impacts. Pass [-n/--dry-run](important) to preview removals without deleting files."
        ),
    );
    help.section("Examples", &examples);
    help.finish()
}
