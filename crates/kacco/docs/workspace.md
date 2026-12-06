# Workspace & routing

A workspace is the directory-level registration unit managed by `kacco::workspace`. Every workspace is one of three mutually exclusive kinds:

- `Kind::Server` — local Minecraft Server workspace (`.mcpm/server.json` + `launch.toml` + `conf.toml`).
- `Kind::Node` — local Velocity Node workspace (`.mcpm/node.json` + `node.toml`).
- `Kind::Remote` — lightweight local connection stub (`.mcpm/remote.json`) pointing to a directory on an SSH Host.

Executable Host workspaces form the subset `HostDomain::{Server, Node}`. A `Remote` workspace is strictly a connection pointer equivalent to explicit `--ssh <COMMAND>` plus the remote path: it never caches whether the remote directory is a `Server` or a `Node`. Domain identity is always resolved on the owning Host.

## Operations

| Operation | Classification | Input | Output |
| --- | --- | --- | --- |
| `workspace.inspect` | Shallow | `InspectInput { path }` | `WorkspaceInfo { kind, connection, remote_path }` |
| `workspace.register_remote` | Shallow | `RegisterRemoteInput { path, connection, remote_path, force }` | `()` |
| `info` | Host | `WorkspaceInfoInput { path, expected_domain, full_command, allow_legacy, upgrade_requested }` | `WorkspaceInfoOutput::{Server(ServerInfo), Node(NodeInfo)}` |

## Disk schemas & compatibility

Filenames below use `AppLayout` (`<meta_dir>` defaults to `.kacco/`, `<app>.json` defaults to `kacco.json`; `mcpm` uses `.mcpm/` and `mcpm.json`).

### 1. Workspace manifest: `<meta_dir>/<app>.json` (v2)

```json
{
  "version": 2,
  "type": "node"
}
```

- **Version 2 (written by all current flows)**: strictly accepts `"server"`, `"node"`, or `"remote"` with `deny_unknown_fields`.
- **Version 1 (backward-compatible read)**: `"local"` normalizes to `Kind::Server`; `"remote"` normalizes to `Kind::Remote` (allowing `Remote::load` to fall back to legacy v3 `<meta_dir>/server.json`).
- **Missing manifest**:
  - If `<meta_dir>/node.json`, `node.toml`, or `<meta_dir>/remote.json` is present, decoding fails closed with `WorkspaceError::MissingManifest` rather than treating the directory as a legacy Server.
  - Exception during initialization: `require_init_kind(root, Kind::Node)` allows a fresh directory containing only a user-authored `node.toml` (with no workspace metadata) to initialize as `Kind::Node`.
  - Otherwise, an absent manifest preserves legacy compatibility as `Kind::Server`.

`AppLayout::is_reserved_server_root_entry` protects `<meta_dir>`, `<app>.json`, `conf.toml`, `launch.toml`, and `node.toml`.

### 2. Remote connection pointer: `<meta_dir>/remote.json` (v1)

```json
{
  "version": 1,
  "ssh": "ssh -i key user@host",
  "ssh_daemon": null,
  "path": "/srv/velocity-proxy"
}
```

- `Remote` is owned solely by `kacco::workspace::Remote`.
- Accepts legacy field alias `ssh_mcpmd` for `ssh_daemon`.
- Never records or caches remote `Server` or `Node` domain metadata.

## Workspace gates & cross-type protection

`kacco::workspace` enforces strict domain boundaries on the owning Host:

| Helper | Behavior |
| --- | --- |
| `resolve_host_domain(root, expected)` | Resolves `HostDomain::{Server, Node}`; rejects `Kind::Remote` (`WorkspaceError::RemoteTargetNotLocal`, forbidding chained Remote stubs) and rejects domain mismatch when `expected` is `Some` (`WorkspaceError::DomainMismatch`). |
| `require_host_domain` / `require_server` / `require_node` | Strict single-domain gates built on `resolve_host_domain`. |
| `require_init_kind(root, requested)` | Initialization gate used by `server.init`, `node.init`, and `workspace.register_remote`. Rejects converting between `Server`, `Node`, and `Remote` (`WorkspaceError::CrossTypeConversion`) even when `force = true`. |
| `require_current_for_domain(root, domain)` | Verifies current metadata schema (`server.json` v5 for `Server`, `node.json` v1 for `Node`). |
| `Writer` | Serializes registration writes across processes using the shared `<meta_dir>/server.lock` (`WorkspaceLock`), ensures `<meta_dir>/.gitignore`, and provides `mark_server()`, `mark_node()`, and `remote()`. |

## `workspace.inspect`

Reads local workspace registration and returns `WorkspaceInfo { kind, connection, remote_path }`:

| Situation | Result |
| --- | --- |
| `Kind::Server` or `Kind::Node` | Returns `kind` with `connection: None`, `remote_path: None` |
| `Kind::Remote` | Loads `<meta_dir>/remote.json` v1 (or legacy v3 `<meta_dir>/server.json` when manifest is v1) and returns `connection` and `remote_path` |
| Missing manifest with `node.json`, `node.toml`, or `remote.json` | Returns `WorkspaceError::MissingManifest` |
| Damaged, unreadable, or unsupported manifest | Returns an error |

It reads local registration only; it never opens SSH or inspects remote metadata.

### Target selection (`workspace::resolve`)

| Situation | Target |
| --- | --- |
| Explicit `--ssh` | The specified remote Host; `path` is interpreted on that Host |
| No explicit `--ssh`; path is a `Remote` workspace | Saved `connection` and `remote_path` from registration |
| No explicit `--ssh`; path is `Server`, `Node`, or unregistered | Local machine |
| No path | Explicit `--ssh` or local; workspace is not inspected |

Explicit `--ssh` always takes precedence over saved registration. Failures never fall back to local execution.

## `workspace.register_remote`

Canonicalizes an existing local directory, acquires `<meta_dir>/server.lock` via `Writer`, enforces `require_init_kind(root, Kind::Remote)`, and writes:

| File | Content |
| --- | --- |
| `<meta_dir>/remote.json` | Version 1: `ssh`, `ssh_daemon`, `path` |
| `<meta_dir>/<app>.json` | Version 2: `type: "remote"` |
| `<meta_dir>/.gitignore` | Workspace ignore rules |

- `force` allows replacing an existing `Remote` connection (and migrates a legacy v1 Remote by removing obsolete v3 `<meta_dir>/server.json` after writing v2 manifest + `remote.json`).
- `force` cannot convert an existing `Server` or `Node` workspace to `Remote`, nor replace a directory at a metadata path.
- Concurrent registration writes fail immediately as busy.
- The two JSON files are written atomically per file; if initial manifest publication fails, the newly created `remote.json` is removed.

### Remote stub creation flows

- **Minecraft Server stub**:
  1. Host `server.init.prepare_remote` validates the remote Local Server and prepares Git.
  2. Shallow `workspace.register_remote` writes local `remote.json` v1 and manifest v2 (`"remote"`).
- **Velocity Node stub**:
  1. Host `node.init.prepare_remote` validates the remote Local Node and prepares Git.
  2. Shallow `workspace.register_remote` writes local `remote.json` v1 and manifest v2 (`"remote"`).

The local stub runs no Git commands and republishes no remote configuration. Failure in step 2 does not roll back Git preparation completed in step 1.

## Unified Host `info` (`operations::info::Info`)

The `info` operation performs single-roundtrip Host-side domain resolution so top-level `mcpm info` auto-routes across local directories, `--ssh`, and Remote stubs without an extra probe roundtrip:

- Calls `workspace::resolve_host_domain(&input.path, input.expected_domain)`.
- For `HostDomain::Server`: delegates to `server::info::inspect_server_info` and returns `WorkspaceInfoOutput::Server(ServerInfo)`.
- For `HostDomain::Node`:
  - Rejects `upgrade_requested == true` explicitly (`--upgrade` applies only to legacy Minecraft Server workspaces).
  - Ignores `allow_legacy` and delegates to `node::info::inspect_node_info`, returning `WorkspaceInfoOutput::Node(NodeInfo)`.
- Shares the transport-safe `StartCommand { directory, executable, arguments, windows }` type across both domains.

[Backend modules](README.md) · [简体中文](../docs-zh/workspace.md)
