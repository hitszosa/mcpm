# Recursive command help (`mcpm debug all-help`)

[简体中文](../../docs-zh/debug/all-help.md)

## `mcpm debug all-help`

Recursively prints long help for the entire command tree of the current executable in pre-order (including the root command, every parent command group, and every leaf command), useful for offline reference, documentation checks, or scripted help indexing.

```text
mcpm debug all-help [OPTIONS]
mcpm-server debug all-help [OPTIONS]
mcpm-tools debug all-help [OPTIONS]
```

### Options

This command has no command-specific options. It accepts global output options (`console` and `json`) and `--log-level`. See [Overview](../README.md) for global options.

### Examples

```sh
# View full command help for the current entry point in a terminal
mcpm debug all-help

# Export the full toolset help to a text file
mcpm-tools debug all-help > all-help.txt

# Export the server entry-point help to a text file
mcpm-server debug all-help --console > server-help.txt

# Export the structured command tree as JSON
mcpm-tools debug all-help --json > all-help.json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints each command's long help preceded by a `=== <full command path> ===` separator |
| `json` | `--json` / `--format json` | Outputs a single JSON object containing the executable name, version, and pre-order array of command nodes |

### Output format

#### Console

Each command starts with `=== <full command path> ===`, followed by the same full help text produced by `<command> --help` (theme-highlighted in a terminal, plain text when redirected):

```text
=== mcpm-tools ===

Inspect and manage Minecraft clients, servers and mods

Usage: mcpm-tools [OPTIONS] <COMMAND>

Commands:
  cache         Manage explicitly stored cache objects
...

=== mcpm-tools debug ===

Inspect mcpm's terminal presentation and diagnostics

Usage: mcpm-tools debug [OPTIONS] <COMMAND>
...

=== mcpm-tools debug all-help ===

Print long help for the root, every command group, and every command (Console, JSON).

Usage: mcpm-tools debug all-help [OPTIONS]
...
```

#### JSON

Schema:

```ts
type AllHelpOutput = {
  program: string; // "mcpm" | "mcpm-server" | "mcpm-tools"
  version: string;
  commands: {
    path: string;
    segments: string[];
    name: string;
    about: string | null;
    aliases: string[];
    hidden: boolean;
    subcommands: string[];
    help: string;
  }[];
};
```

Example:

```json
{
  "program": "mcpm-tools",
  "version": "0.4.0",
  "commands": [
    {
      "path": "mcpm-tools debug all-help",
      "segments": [
        "mcpm-tools",
        "debug",
        "all-help"
      ],
      "name": "all-help",
      "about": "Print long help for the root, every command group, and every command (Console, JSON).",
      "aliases": [],
      "hidden": false,
      "subcommands": [],
      "help": "Print long help for the root, every command group, and every command (Console, JSON).\n\nUsage: mcpm-tools debug all-help [OPTIONS]\n"
    }
  ]
}
```

### Notes

- **Traversal order and scope**: walks the root command, each command group, and its subcommands in pre-order while skipping synthetic `help` subcommands. Command aliases are recorded in each node's `aliases` array in JSON, and each command is traversed once under its canonical name.
- **Entry-point scope**: `mcpm` and `mcpm-server` export the server and node command tree; `mcpm-tools` exports the complete toolset command tree (server, node, client, mods, cache, crash-report, customize, and debug commands).
- **Local execution**: this command runs locally only; passing `--ssh` returns an error with exit code `1`.
