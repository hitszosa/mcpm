# `server.loader.add`

Host-side streaming operation that installs `forge`, `fabric`, or `neoforge` in place on a registered v5 Vanilla server (legacy v1–v4 and non-Vanilla servers, including plugin cores, are rejected).

## Inputs and results

| Field | Type | Description |
| --- | --- | --- |
| `path` | `PathBuf` | Server directory on the owning Host. |
| `family` | `InstallerKind` | `forge`, `fabric`, or `neoforge`. |
| `loader_version` | `Option<String>` | Exact loader version; `None` selects the recommended or latest version for the server's Minecraft version. |
| `download_config` | `Option<Vec<u8>>` | `DownloadConfig` encoded by its library codec; when omitted, resolved from Host `BackendConfig` + `download_overrides`. |
| `download_overrides` | `DownloadOverrides` | Per-invocation download source and timeout overrides applied on top of Host `BackendConfig` when `download_config` is `None`. |
| `force` | `bool` | Allows overwriting conflicting non-vanilla runtime files. |

Returns `StreamingOutput<AddLoaderEvent>`:

| Event | Meaning |
| --- | --- |
| `Stage { stage, message }` | Stage transition (`preflight`, `resolve`, `download`, `install`, `verify`, `publish`). |
| `DownloadProgress { message, received, total }` | Transfer progress for metadata or installer JAR downloads. |
| `InstallerStarted { sources }` | Ordered download sources passed to the installer agent. |
| `InstallerActivity(InstallerActivity)` | Live installer download/fallback events from `mcloader-injector` and installer stdout lines. |
| `Notice(String)` | Warning or informational notice. |
| `Completed(Box<ServerInfo>)` | Post-commit server summary (inspected without creating `mods/`). |

## Pipeline

1. **Preflight**: validates static-forwarding download sources, verifies the bundled `mcloader-injector-agent.jar` beside the Host executable by SHA-256, checks `workspace::require_local`, confirms no active `running.lock`, and snapshots `.mcpm/server.json`, `launch.toml`, `conf.toml`, and the vanilla JAR. If a pending v1 publication journal exists, acquires `.mcpm/server.lock`, restores the previous configuration, and returns an error.
2. **Resolve**: resolves and freezes the installer artifact via `download::loader`. Stages 1–2 perform no disk writes (except pending-journal recovery).
3. **Download and install**: ensures `/loader-install` in `.mcpm/.gitignore`, creates `.mcpm/loader-install/<id>/` (including an isolated `tmp/` spill directory), downloads the installer JAR, stages the verified agent JAR, and runs the installer inside the isolated staging tree while streaming live download/fallback events and stdout lines under cancellation monitoring.
4. **Verify**: expands platform argument files when present, merges `launch.toml` without touching `conf.toml`, and verifies the resulting loader identity through `LoaderKind`.
5. **Publish**: enters a non-interruptible window holding `.mcpm/server.lock` after confirming no active `running.lock`, re-verifies the snapshot and file conflicts, writes allowlisted runtime files, and commits `.mcpm/server.json` + `launch.toml` atomically via `config::commit`.
6. **Cleanup**: removes the staging directory and emits `Completed(ServerInfo)`.

## Download sources and errors

- **Missing `.sha1`**: if all configured sources fail to supply the installer's `.sha1` file (and the stream was not cancelled), emits `Notice` and downloads the installer JAR without checksum verification. When a checksum is obtained, mismatch fails strictly.
- **Multi-source agent forwarding**: collects all configured sources exporting `StaticForwarding` in order (`Tables` as prefix rules, `Direct` as `original`), skips dynamic sources with a `Notice`, passes configured connect/read timeouts plus the isolated staging `tmp/` directory, and subscribes to structured stderr events (`-Dmcloader.injector.events=stderr`). Individual HTTP requests automatically fall back to the next configured source on failure.
- **Installer failure**: non-zero exit returns `InstallerFailed` with the configured source chain and log tails (with structured agent event lines filtered from `stderr_tail` while retained in `reports/`).

[Server operations](README.md) · [简体中文](../../docs-zh/server/loader.md)
