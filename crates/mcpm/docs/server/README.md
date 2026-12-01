# Server commands

Entry points:

| Entry point | Command form |
| --- | --- |
| `mcpm` | `mcpm <command>` |
| `mcpm-server` | `mcpm-server <command>` |
| `mcpm-tools` | `mcpm-tools server <command>` |

Examples use `mcpm`. See [README](../README.md) for general terminology, global options, and output modes.

`mcpm --help` organizes server commands into five sections:

| Section | Pages | Commands and scope |
| --- | --- | --- |
| **Setup & Inspection** | [Create a server](new.md), [Basics](basics.md) | `new`, `init`, `info`; create, register, inspect, and upgrade server metadata. |
| **Configuration** | [Add a mod loader](add-loader.md) | `add-loader`; in-place Forge, Fabric, or NeoForge installation on a Vanilla server. |
| **Server Operations** | [Launch and attach](launch.md), [Server status](status.md), [Server logs](logs.md), [Execute commands](exec.md), [Stop, kill, and wait](control.md) | `launch`, `attach`, `status`, `logs`, `exec`, `stop`, `kill`, `wait`. |
| **Mod Management** | [Stash](stash.md), [Legacy](../legacy/README.md) | `mods`, `stash` (`create`, `switch`, `status`, `list`, `info`, `rename`, `delete`, `verify`). |
| **Other** | [Recursive command help](../debug/all-help.md), [Legacy](../legacy/README.md) | `crash-report`, `debug`, `help`. |

## Target selection

| How to specify the target | Commands |
| --- | --- |
| Supply the path directly as the positional argument | `new`, `info`, `init` |
| Specify `-s` / `--server PATH` | `add-loader`, `launch`, `attach`, `logs`, `exec`, `stop`, `kill`, `wait`, `status` |
| Specify `--server PATH` | `stash` |

When the target path is omitted, the current directory `.` is used.

See [legacy documentation](../legacy/README.md) for `mods` and other commands not yet included in this directory.

## Output

All commands support Console and Raw. Each command page defines its fields and Raw column order. Diagnostics and progress use stderr; confirmation before displaying large inventories reads and writes the terminal directly. Redirecting stdout selects Raw.

`info`, `init`, `new`, and `add-loader` share the same server summary, including identity, RCON status, and launch-configuration file status. RCON passwords are masked in the summary; `new` separately displays the full password after creating RCON settings.
