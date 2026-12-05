# `mcpm add-loader`

Install `forge`, `fabric`, or `neoforge` in place on a registered v5 Vanilla server. Standalone server cores (`paper`, `purpur`, `folia`, `leaves`) are not accepted by `add-loader`; create a new server with [`mcpm new --loader <core>`](new.md) instead.

```text
mcpm add-loader <LOADER[:VERSION]> [OPTIONS]
```

## Arguments and options

| Argument or option | Description |
| --- | --- |
| `<LOADER[:VERSION]>` | Mod loader (`forge`, `fabric`, `neoforge`), with an optional `:<version>` suffix (for example `fabric:0.16.10`). Standalone server cores (`paper`, `purpur`, `folia`, `leaves`) are rejected. |
| `-s`, `--server <PATH>` | Registered Vanilla server directory; defaults to `.`. |
| `-L`, `--loader-version <VERSION>` | Exact loader version. Conflicts with inline `:<version>`. Omit to select the recommended or latest version for the server's Minecraft version. |
| `--mirrors <MIRROR1,MIRROR2,...>` | Mirrors/sources tried in order: `bmclapi`, `mcim`, `official` (or custom mirrors from `backend/mirrors.toml`). May be repeated or comma-separated; replaces the Host's configured order (`bmclapi,mcim,official` by default). |
| `--mirror-timeout <CONNECT[:READ]>` | Positive integer seconds. `CONNECT` alone sets `READ` to `3 * CONNECT`. Defaults to `10:30`. Applies to metadata, installer JAR, and installer multi-source downloads. |
| `-f`, `--force` | Replace conflicting non-vanilla runtime files (such as existing library JARs or legacy Fabric launcher properties). |
| `--full-command` | Show the complete generated startup command after installation. |

## Examples

```sh
mcpm add-loader fabric
mcpm add-loader forge --server ./server --loader-version 47.3.0
mcpm add-loader neoforge:21.1.72 --server ./server --mirrors official
mcpm --ssh 'ssh user@host' add-loader fabric --server /srv/minecraft
```

## Requirements

The target server must satisfy all of the following:

- Registered as a v5 `Vanilla` server in `.mcpm/server.json` (modded, plugin-core, unrecognized, and legacy v1–v4 registrations are rejected; upgrade legacy registrations with `mcpm info --upgrade` first).
- Stopped (no running server instance).
- `launch.toml` matches the Host platform (or is platform-independent), uses a `-jar` entry, and points to an existing vanilla JAR matching the registered Minecraft version.
- `process.workingDirectory` stays inside the server directory.

Servers that do not meet these conditions fail during preflight before any files are written. If an interrupted previous configuration publication is present, mcpm restores the previous configuration and exits so you can inspect the server before retrying.

## File changes and cancellation

| Scope | Behavior |
| --- | --- |
| Updated | `.mcpm/server.json`, `launch.toml`, required loader runtime files (such as `libraries/` and launcher JARs), and `fabric-server-launcher.properties` for Fabric `< 0.12.0` (preserving comments and other keys). |
| Unchanged | `conf.toml`, the original vanilla JAR, startup scripts, `eula.txt`, `server.properties`, worlds, and `mods/`. |
| Staging | Installer execution runs inside `.mcpm/loader-install/<id>/` (added to `.mcpm/.gitignore`) and is removed afterward. |

- `--force` allows overwriting conflicting non-vanilla runtime files. It does not relax target requirements and never overwrites the original vanilla JAR.
- Interrupting (`Ctrl-C` or SSH disconnect) before publication kills the installer process tree and removes the staging directory without changing server files. Once publication begins, mcpm waits for the configuration commit to finish.

## Download mirrors

- **Metadata and installer JAR**: tried across `--mirrors` in order with `--mirror-timeout`. If none of the configured sources provides the installer's `.sha1` checksum (for example `--mirrors bmclapi`), mcpm prints a warning on stderr and continues downloading without checksum verification.
- **Installer internal downloads**: follows all compatible sources in `--mirrors` in order through the bundled mirror agent beside `mcpm` / `kaccod`:
  - Individual files automatically fall back to the next configured source on connection errors, timeouts, HTTP `4xx`/`5xx` statuses, or truncated transfers.
  - Direct sources (`official`) are also routed through the agent in pass-through mode so live file download progress is reported consistently.
  - If the bundled agent is missing or corrupted, run `mcpm-tools debug validate` or reinstall mcpm.

## Output and execution

- **Console**: while the installer runs on an interactive terminal, renders a 4-line live activity panel beneath the spinner (3 most recent file downloads including source fallbacks, plus the latest installer stdout line dimmed). After completion, prints the updated server summary (same layout as `info`, `init`, and `new`, respecting `--full-command`). Progress, warnings, and errors go to stderr.
- **Raw** (`--raw` or redirected stdout): prints the 6-column server snapshot TSV (`name`, `path`, `mc_version`, `loader`, `loader_version`, `command`). Remote targets prepend `remote_path`, masked `remote_ssh`, and `remote_daemon`.

Runs locally by default, or on the remote Host via `kaccod` for a Remote workspace or `--ssh`. See [README](../README.md) for global options and output modes.
