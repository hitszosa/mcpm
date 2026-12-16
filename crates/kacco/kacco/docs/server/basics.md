# Basics

Identity operations read or establish what a server is, and publish the launch configuration that
goes with it. Shared execution and failure semantics are in [README](README.md).

| Operation | Classification | Input | Output |
| --- | --- | --- | --- |
| `server.info` | Host | `InfoInput { path, full_command, allow_legacy }` | `ServerInfo` |
| `server.metadata.upgrade.prepare` | Host | `PrepareUpgradeInput { path }` | `UpgradePreview` |
| `server.metadata.upgrade.apply` | Host | `ApplyUpgradeInput { path, expected_revision, decision }` | `ServerInfo` |
| `server.init.recognize` | Host | `Recognize { path, start_script, ignore_unknown_vars }` | `StreamingOutput<RecognizeEvent>` |
| `server.init` | Host | `Initialize { path, metadata, force, no_git, git, local }` | `StreamingOutput<InitEvent>` |
| `server.init.prepare_remote` | Host | `PrepareRemoteInput { path, no_git, git }` | `Initialized` |

`Recognize.start_script` and `Initialize.local` may be null. `Recognize.ignore_unknown_vars`, `PrepareRemoteInput.git`,
and `no_git` are booleans.

## `server.info`

Returns server name, path, Minecraft version, strongly typed `loader: ServerLoaderInfo` (`Vanilla`, `Unrecognized`, or `Known(LoaderInfo { kind: LoaderKind, name, version })`), startup command, RCON status, and launch-configuration file presence. Missing or invalid registration returns an error.

Current registrations use `.mcpm/server.json` **version 5** with a closed `LoaderKind` enum (`forge`, `neoforge`, `fabric`, `paper`, `purpur`, `folia`, `leaves`). Legacy versions 1–4 require explicit upgrade before normal server operations run. Loading a server only creates a missing `mods/` directory when the host loader has Mod capability; plugin cores (`paper`, `purpur`, `folia`, `leaves`) never create `mods/`, and `mods` operations reject them with an explicit diagnostic stating the server uses a plugin server core and has no mod loader.

RCON uses `server.properties` in the server directory. Results distinguish Disabled, Enabled, invalid RCON fields, and an invalid properties document. Enabled contains only the port and a masked password: the first character plus `****` for passwords of at least two characters, otherwise `****`.

`server.info`, `server.init`, `server.new`, Remote initialization preparation, and upgrade results share one complete server-information constructor. It reads configuration-file status and masked RCON information consistently. Pre-upgrade inspection of legacy registrations remains identity-only. For auto-routing `info` across `Server` and `Node` workspaces, see unified [`info`](../workspace.md#unified-host-info-operationsinfoinfo).

## `server.metadata.upgrade.prepare` & `server.metadata.upgrade.apply`

Explicitly upgrades `.mcpm/server.json` versions 1–4 to version 5 without holding a write lock across user confirmation:

- `prepare` inspects the registration (and `launch.toml` when `loader` is `Unrecognized`) under a read lock and returns `UpgradePreview { from_version, to_version, revision, vanilla, dropped_unsupported_loader, reason }`.
  - `vanilla: Option<VanillaCandidate>` is populated when static launch evidence matches a known Vanilla entry.
  - `dropped_unsupported_loader: Option<String>` carries the original unsupported loader name from a legacy V1–V4 file that will be normalized to `Unrecognized` upon confirmation.
- `apply` acquires the write lock, verifies `expected_revision` matches the current evidence, applies `UpgradeDecision` (`Preserve` or `UseVanilla`), and publishes V5 `.mcpm/server.json`.

## `server.init.recognize`

Reads the startup script and identity evidence statically, without executing scripts, Java, or
installers. A damaged existing registration does not prevent recognition; recognition itself
writes no files, creates no Git repository, and publishes no configuration.

Each candidate contains metadata, source line, main class, and a configuration draft.

The stream emits stage events and finally the candidate list. The frontend selects a candidate
locally and submits the selected draft to `server.init`; the Host retains no recognition session.

## `server.init`

Publishes one identity supplied manually or obtained through recognition. It owns validation, Git
preparation, configuration publication, and the workspace marker.

`local` selects local publication: `Some` publishes identity, launch configuration, and
`conf.toml` through kacco-lib; `None` registers identity only. Manual identity has no configuration
draft, so it does not generate `launch.toml`.

Git behavior:

| Input | Behavior |
| --- | --- |
| Default | Reuse the target repository, a parent repository, or a worktree; create a repository only when none exists |
| `git` | Require a repository in the server directory itself |
| `no_git` | Skip discovery and creation |

`git` and `no_git` cannot both be true. Files are not staged or committed automatically. A damaged
repository or failed Git command returns an error.

The stream emits validation and writing stages and finally `Initialized { server, git,
publication }`. kacco-lib coordinates publication of identity, launch, and `conf.toml`; the Local
workspace marker is written after publication succeeds.

## `server.init.prepare_remote`

Prepares an existing remote server before a Remote workspace points at it. It validates that the
target is a Local Server and performs the requested Git discovery or creation; it publishes no
server configuration and returns `publication: None`.

Returns `Initialized { server, git, publication: None }`. The local stub is written afterward by
Shallow `workspace.register_remote`; this operation does not modify the local stub or create a
local Git repository.
