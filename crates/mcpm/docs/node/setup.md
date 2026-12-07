# Setup and inspection (`new`, `init`, `info`)

Commands for creating, registering, and inspecting Velocity proxy node workspaces. Target selection and workspace rules are described in [Node commands](README.md).

[简体中文](../../docs-zh/node/setup.md)

## `mcpm node new`

Download a verified Velocity proxy build from PaperMC Fill v3 and initialize a new or empty directory with `.mcpm/node.json` and [`node.toml`](config.md).

```text
mcpm node new [OPTIONS] [DIR_PATH]
```

### Arguments and options

| Argument or option | Description |
| --- | --- |
| `[DIR_PATH]` | Target directory; defaults to `.`. Must be absent or empty, with an existing parent directory. Files and symbolic links are rejected. |
| `-v`, `--version <VERSION>` | Velocity version: `latest` (default, newest non-snapshot release), `latest-snapshot` (newest build including `-SNAPSHOT` branches), or an exact version such as `4.3.1`, `3.5.1`, or `3.3.0-SNAPSHOT`. |
| `-b`, `--build <BUILD>` | Exact positive integer build number or `latest` (default: newest build in the highest available channel, preferring `STABLE`/`RECOMMENDED`). |
| `--mirrors <MIRROR1,MIRROR2,...>` | Ordered mirrors/sources (for example `bmclapi`, `mcim`, `official`, or custom mirrors from `backend/mirrors.toml`), overriding the Host's default order. |
| `--mirror-timeout <CONNECT[:READ]>` | Positive integer seconds for connect and per-read timeouts. `CONNECT` alone sets `READ` to `3 * CONNECT`. Defaults to `10:30`. |
| `-y`, `--yes` | Skip interactive confirmation in Console mode. |
| `-g`, `--git` | Ensure the node directory itself has a Git repository. Conflicts with `--no-git`. |
| `-G`, `--no-git` | Skip Git discovery and repository creation on the Host. Conflicts with `--git`. |
| `--full-command` | Show the complete generated startup command after installation. |

Common options `--ssh`, `--ssh-daemon`, `--raw`, `--log-level`, and `--remote-logs` are documented in [README](../README.md#common-options).

### Examples

```sh
mcpm node new ./proxy
mcpm node new ./proxy --version 4.3.1 --build 45 -y
mcpm node new ./proxy --version latest-snapshot -y
mcpm node new ./proxy --mirrors official --mirror-timeout 5:20
mcpm --ssh 'ssh user@host' node new /srv/velocity -y --no-git
```

### Creation flow and generated files

1. **Resolve and confirm**: mcpm validates the target directory and resolves the requested Velocity version, build number, channel, artifact filename, size, and SHA-256 checksum without writing to disk. In Console mode (unless `-y` is passed), it displays the resolved build and asks for confirmation before downloading.
2. **Download and initialize**: mcpm downloads the resolved JAR as `velocity.jar` with strict SHA-256 verification, writes `.mcpm/node.json`, `node.toml`, `.mcpm/mcpm.json` (version 2, `"type": "node"`), and `.mcpm/.gitignore`, and prepares Git.

```text
proxy/
├── velocity.jar        # SHA-256-verified Velocity proxy JAR
├── node.toml           # Single-file managed configuration
└── .mcpm/
    ├── .gitignore      # Metadata ignore rules
    ├── node.json       # Node identity (version 1)
    └── mcpm.json       # Workspace manifest (version 2, type: "node")
```

- **Native Velocity files**: mcpm does not synthesize `velocity.toml` or `forwarding.secret`. Velocity creates both automatically on first launch.
- **No EULA or RCON**: Velocity proxies require neither a Minecraft EULA acceptance file nor RCON configuration.
- **Partial failures**: if creation fails after `velocity.jar` is written, completed files remain in the directory; inspect them before retrying.
- **Remote execution**: with `--ssh`, directory validation, catalog lookup, download, verification, Git setup, and file writes run on the remote Host while interactive confirmation stays local.
- **Raw output**: in Raw mode (`--raw` or redirected stdout), emits the same 9-column TSV row as [`mcpm node info`](#raw-output).

---

## `mcpm node init`

Register an existing local Velocity proxy directory manually, or create a local Remote workspace pointing to an existing Velocity Node on an SSH Host.

```text
mcpm node init [OPTIONS] [PATH]
```

After successful registration, Console output displays a Tip when `node.toml` is absent, reminding you to supply `--entry` or author `node.toml` before launching. Raw output omits the Tip.

### 1. Register a local node manually

```sh
mcpm node init ./proxy -v 4.3.1 -b 45
mcpm node init ./proxy -v 4.3.1 -e jar@velocity.jar -c jvm.maximumHeap=1G -c p=25577
mcpm node init ./proxy --unrecognized -e jar@proxy.jar --launch-env TZ=UTC --java-args '-XX:+UseG1GC'
mcpm --ssh 'ssh user@host' node init /srv/velocity -v 4.3.1 -e jar@velocity.jar --no-git
```

#### Identity and target options

| Argument or option | Description |
| --- | --- |
| `[PATH]` | Existing node or workspace directory. Defaults to `.`. With explicit `--ssh` (and without `--remote`), `[PATH]` is resolved on the SSH Host; otherwise a Remote workspace follows its saved connection. |
| `-v`, `--velocity-version <VERSION>` | Velocity version string to record in `.mcpm/node.json` (alias: `--version`). Mutually exclusive with `--unrecognized` and `--remote`. |
| `-b`, `--build <BUILD>` | Optional Velocity build string. Requires `--velocity-version`. |
| `--unrecognized` | Register the directory as an unrecognized proxy node without version or build. Mutually exclusive with `--velocity-version` and `--remote`. |
| `-f`, `--force` | Replace an existing `.mcpm/node.json` registration. Preserves existing `node.toml` unless `--foverride-node` is also set. |
| `-F` | Equivalent to `--force --foverride-node`: replace `.mcpm/node.json` and regenerate `node.toml`. Requires `-e`/`--entry`. |
| `--foverride-node` | Replace an existing `node.toml` when `--entry` is provided. Conflicts with `--preserve-node`. |
| `--preserve-node` | Keep an existing `node.toml` untouched when `--entry` is provided (writes `node.toml` only if absent). Conflicts with `--foverride-node`. |
| `-g`, `--git` / `-G`, `--no-git` | Require a Git repository in the node directory itself, or skip Git entirely. Mutually exclusive. |
| `--full-command` | Show the complete startup command derived from `node.toml` if available. |

#### Optional `node.toml` generation options

Omitting `-e`/`--entry` writes `.mcpm/node.json` only and leaves any existing `node.toml` untouched. Supplying `-e`/`--entry` generates a commented [`node.toml`](config.md) from the default template with your settings:

| Option | Description |
| --- | --- |
| `-e`, `--entry <ENTRY>` | Launch entry: `jar@<path>`, `class@<mainClass>`, or `module@<module>[:<mainClass>]`. |
| `--launch-cwd <PATH>` | Java working directory relative to the node root. Requires `--entry`. |
| `--launch-env <NAME=VALUE>` | Set one environment variable; repeat for multiple variables. Duplicate names are rejected. Requires `--entry`. |
| `--java-args <ARGS>` / `--java-arg <ARG>` | Add shell-split JVM arguments or one verbatim JVM argument; repeatable in command-line order. Requires `--entry`. |
| `--app-args <ARGS>` / `--app-arg <ARG>` | Add shell-split Velocity CLI arguments or one verbatim argument; repeatable in command-line order. Requires `--entry`. |
| `-c`, `--conf <KEY=VALUE>` | Set `node.toml` fields (`=` sets a scalar or appends to a list; `+=` / `+` appends; `:=` replaces or clears a list). Accepts full paths or unique shortcuts (for example `jvm.maximumHeap=1G`, `proxy.port=25577`, or `p=25577`). Requires `--entry`. |

- Argument groups do not expand shell variables, globs, or `@argfile`. Use `--java-arg=-Dkey=value` for arguments starting with `-`.
- A scalar field may be set only once across `--conf` entries.
- If `node.toml` already exists when `--entry` is passed, specify `--foverride-node` (or `-F`) to replace it, or `--preserve-node` to leave it intact.

### 2. Register a Remote workspace targeting a node

```sh
mcpm --ssh 'ssh user@host' node init ./proxy-stub --remote /srv/velocity
mcpm --ssh 'ssh user@new-host' node init ./proxy-stub --remote /srv/velocity-new --force --no-git
```

| Argument or option | Description |
| --- | --- |
| `[PATH]` | Existing local workspace directory. Defaults to `.`. |
| `-r`, `--remote <REMOTE_PATH>` | Required. Existing, registered Local Node directory on the SSH Host. |
| `--ssh <COMMAND>` / `--ssh-daemon <PATH>` | Explicit `--ssh` is required. The remote `kaccod` path is optional. |
| `-f`, `--force` | Replace saved connection settings in an existing Remote workspace. |
| `-g`, `--git` / `-G`, `--no-git` | Require a Git repository in the remote node directory itself, or skip Git on the remote Host. Mutually exclusive. |
| `--full-command` | Show the remote node's complete startup command if available. |

Registration order:

1. On the SSH Host, verify that `<REMOTE_PATH>` is a registered Local Node and prepare Git.
2. On this machine, write `.mcpm/remote.json` (version 1) and `.mcpm/mcpm.json` (version 2, `"type": "remote"`).

### Workspace and Git rules

- **Default Git behavior**: reuses an existing repository in the node directory, a parent directory, or a worktree; initializes one in the node directory if none exists. `--force` does not skip Git. Files are never staged or committed automatically.
- **No cross-type conversion**: `--force` cannot convert an existing Minecraft Server or Remote workspace into a Node workspace, nor convert a Local workspace into a Remote workspace.
- **Raw output**: in Raw mode (`--raw` or redirected stdout), emits the same 9-column TSV row as [`mcpm node info`](#raw-output) on stdout and writes publication diagnostics to stderr.

---

## `mcpm node info`

Inspect a Velocity Node's identity, `node.toml` status, read-only `velocity.toml` summary, and optional startup command. Top-level [`mcpm info`](../server/basics.md#mcpm-info) automatically routes here when targeting a Velocity Node workspace.

```text
mcpm node info [OPTIONS] [PATH]
```

### Arguments and options

| Argument or option | Description |
| --- | --- |
| `[PATH]` | Node directory or Remote workspace. Defaults to `.`. |
| `--full-command` | Generate the complete startup command from `node.toml`. Invalid `node.toml` returns an error; Java executable and JAR existence are not checked. |

Common options `--ssh`, `--ssh-daemon`, `--raw`, `--log-level`, and `--remote-logs` are documented in [README](../README.md#common-options).

### Examples

```sh
mcpm node info ./proxy
mcpm info ./proxy --full-command
mcpm node info ./proxy-stub
mcpm --ssh 'ssh user@host' node info /srv/velocity
```

### Console output

- **Remote connection**: when queried through a Remote workspace, shows the remote path, masked SSH command, and `kaccod` path.
- **Identity**: node name, path, and registered identity (`Velocity <version>` with optional build, or `Unrecognized`).
- **Configuration**: metadata version (`1`) and whether `node.toml` is configured or missing.
- **`velocity.toml` summary** (read-only from `process.workingDirectory`, defaulting to node root):
  - **Missing**: indicates `velocity.toml` has not been created yet (generated on first launch).
  - **Invalid**: reports TOML syntax or read errors without failing the command.
  - **Loaded**: displays `bind`, `player-info-forwarding-mode`, `forwarding-secret-file` status (`present`, `missing`, or `outside workspace` — secret file contents are never read), `[servers]` backend names, and `try` fallback order.
- **Cluster summary**: when `[cluster]` is configured in `node.toml`, displays static cluster defaults (`portRange`, `autoStart`, `onStop`, `host`, `try`) and declared direct routes without starting or probing any child workspace.
- **Start command**: shown when `--full-command` is requested (`unavailable` if `node.toml` is missing).

### Raw output

With `--raw` or redirected stdout, prints a single headerless TSV row in this column order:

```text
name	path	node_type	version	build	bind	forwarding_mode	secret_status	node_toml_configured
```

- A Remote workspace prepends the remote path, masked SSH command, and `kaccod` path.
- `node_type` is `velocity` or `unrecognized`; `version` and `build` are empty when absent.
- `secret_status` is `present`, `missing`, `outside_workspace`, or empty when `velocity.toml` is missing or invalid.
- `node_toml_configured` is `true` or `false`.
