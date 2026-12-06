# `server.new`

## Inputs and results

`server.new` accepts two inputs and returns `StreamingOutput<NewEvent>`:

| Input | Result |
| --- | --- |
| `NewInput::Prepare { path, version, mirror_overrides, fetch_eula, rcon_requested, target }` | Validates the directory, target version/build, and RCON eligibility without writing to disk (and optionally fetches a live EULA preview directly from Mojang); returns `NewEvent::Prepared { prepared, eula }`. |
| `NewInput::Install { prepared, accept_eula, no_git, git, rcon }` | Installs the frozen prepared artifact; returns `Installed { server, git, java_major, rcon, loader_error }`. |

- `target: NewTarget` is a mutually exclusive enum preventing invalid combinations:
  - `NewTarget::Vanilla { loader: Option<LoaderRequest> }` — Mojang Vanilla server, optionally followed by an installer-based mod loader (`forge`, `fabric`, `neoforge`).
  - `NewTarget::Core(CoreRequest)` — Standalone server core (`CoreKind::{Paper, Purpur, Folia, Leaves}`) with an optional build number.
- `mirror_overrides` (`MirrorOverrides`) applies per-invocation mirror order and connect/read timeout overrides on top of Host `BackendConfig` (`backend/download.toml` and `backend/mirrors.toml`).
- When `fetch_eula` is `true`, `Prepare` fetches the official EULA preview on the Host using an official-only `Downloader` with the effective timeouts and user agent, returning it as `eula: Some(EulaPreview)` inside `NewEvent::Prepared`.
- `Prepared` freezes the resolved `download_config` and opaque `PreparedArtifact` (`Vanilla { release, loader }` or `Core { release, rcon_supported, java_major }`) so `Install` operates on the exact artifact and mirror configuration confirmed by the caller without re-querying catalogs.

## Creation behavior

- The parent directory must exist and the target must be absent or empty; files and symbolic links are rejected.
- `Prepare` runs without writing to disk so the caller can prompt for EULA consent before installation begins.
- `Install` downloads and verifies `server.jar`, runs any target-specific setup, writes `eula.txt`, generates RCON settings when applicable, initializes Git, publishes launch configuration, and registers `.mcpm/server.json` (version 5) and the `.mcpm/mcpm.json` v2 (`"server"`) workspace manifest.
- Download or initialization failures keep completed files and report the failed stage.

## Mod loader (`NewTarget::Vanilla`)

- When `loader` is set, `Prepare` validates installer source compatibility (including bundled mirror agent verification when needed) and freezes the canonical `PreparedLoader` version.
- After vanilla setup completes, `Install` runs the shared [`server.loader.add`](loader.md) pipeline against the new server.
- On a loader failure, `Install` still returns `Installed` carrying the vanilla `ServerInfo`, RCON details, and `loader_error: Some(...)`. Stream cancellation aborts with `Err`.

## Server core (`NewTarget::Core`)

- `Prepare` resolves `CoreRelease` via `download::core` (with `latest` selecting the core's newest release Minecraft version and rejecting `latest-snapshot`), checks RCON eligibility via Mojang metadata (falling back to a version-number check if Mojang metadata is unreachable), and freezes the `Core` artifact.
- `Install` downloads and verifies the core JAR to `server.jar`, then statically inspects it for Paperclip vanilla patch metadata (`paperclip::inspect_vanilla_patch_target`).
- When a vanilla patch cache target is declared, `Install` prefetches the required vanilla server JAR through `Downloader` (following the configured download sources, with strict SHA-256 verification) into Paperclip's expected relative cache path before finalizing configuration.
- Finalization registers the core identity in `.mcpm/server.json` (version 5) without creating a `mods/` directory.

## RCON

- Applies to both Vanilla and server cores: Minecraft releases with `releaseTime` on or after `1.9-pre4` receive default RCON settings; omitted passwords generate a UUID v4.
- Earlier releases (such as Paper `1.8.8`) reject explicit `--rcon-port` or `--rcon-password` (`rcon_requested: true`); `--no-rcon` (`rcon: None`) remains valid.
- Result status is `Created { port, password }`, `Disabled`, or `UnsupportedVersion`. `Created` returns the plaintext password for display and redacts it in `Debug`.

[Server operations](README.md) · [简体中文](../../docs-zh/server/new.md)
