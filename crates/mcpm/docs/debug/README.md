# Debug commands

[简体中文](../../docs-zh/debug/README.md)

The `debug` command family provides tools for diagnostics, recursive help export, terminal palette preview, concurrent lock debugging, and installation integrity validation. See [Overview](../README.md) for general terminology, global options, and output modes.

## Entry points

All three entry points expose the same `debug` subcommands. Examples in this directory use `mcpm debug`:

| Entry point | Form |
| --- | --- |
| `mcpm` | `mcpm debug <command>` |
| `mcpm-server` | `mcpm-server debug <command>` |
| `mcpm-tools` | `mcpm-tools debug <command>` |

Global output options (`--format` / `--tui` / `--console` / `--tsv` / `--json`) and `--log-level` apply to all `debug` commands; see each command's page for its supported output modes.

## Command overview

| Command | Purpose | Remote `--ssh` | Documentation |
| --- | --- | --- | --- |
| `debug hello` | Display the current version and a quick-start overview of common server operations | Local only | [Welcome & quick start](hello.md) |
| `debug palette` | Preview the terminal's 16 colors, default foreground, and active theme semantic role mappings | Local only | [Palette preview](palette.md) |
| `debug all-help` | Recursively export long help for the entire command tree of the current executable | Local only | [Recursive command help](all-help.md) |
| `debug lock server` | Acquire and hold a server file lock for concurrency debugging until released with `Ctrl+C` | Supported | [Lock debugging](lock.md) |
| `debug validate` | Verify the current installation directory and SHA-256 checksums of all files against its release manifest | Local only | [Installation validation](validate.md) |

## Remote `--ssh` support

- **`debug lock server`**: supports `--ssh`, `--ssh-daemon`, and `--remote-logs` to acquire and hold the corresponding server file lock on a remote host.
- **Other subcommands (`hello`, `palette`, `all-help`, `validate`)**: run locally only; passing `--ssh` returns an error with exit code `1`.

## Common usage

```sh
# View version info and quick-start guide
mcpm debug hello

# Preview the current terminal color scheme and active theme roles
mcpm debug palette

# Export the full command-tree help as plain text or JSON
mcpm-tools debug all-help > all-help.txt
mcpm-tools debug all-help --json > all-help.json

# Acquire and hold an exclusive lock on a remote server for concurrency testing
mcpm --ssh 'ssh user@host' debug lock server /srv/mc --name server --type exclusive

# Verify SHA-256 checksums for all files in the current release installation
mcpm debug validate --exact
```
