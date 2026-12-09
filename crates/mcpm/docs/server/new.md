# Create a server (`mcpm new`)

[简体中文](../../docs-zh/server/new.md)

## `mcpm new`

Create a Minecraft server in a new or empty directory, supporting vanilla servers (with optional immediate installation of `forge`, `fabric`, or `neoforge`) and standalone plugin server cores (`paper`, `purpur`, `folia`, `leaves`). Use [`mcpm node new`](../node/new.md#mcpm-node-new) to create a Velocity proxy node.

```text
mcpm new [OPTIONS] [DIR_PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[DIR_PATH]` | Target directory; defaults to `.` (must not exist yet or must be empty, with an existing parent directory) |
| `-v`, `--version <VERSION>` | Minecraft version ID, `latest` (default), or `latest-snapshot` (for vanilla and mod loaders) |
| `-l`, `--loader <LOADER[:VERSION]>` | Mod loader (`forge`, `fabric`, `neoforge`) or plugin core (`paper`, `purpur`, `folia`, `leaves`), with optional `:<version>` |
| `-L`, `--loader-version <VERSION>` | Exact loader version or core build number; requires `--loader` and is mutually exclusive with inline `:<version>` |
| `--mirrors <MIRROR,...>` | Comma-separated download source order (for example, `bmclapi,mcim,official`) |
| `--mirror-timeout <CONNECT[:READ]>` | Connection and single-response read timeouts in positive integer seconds; defaults to `10:30` |
| `-e`, `--eula` | Fetch the current Minecraft EULA and prompt for confirmation (terminal Console only; mutually exclusive with `--json`) |
| `--rcon-port <PORT>` | Generated RCON port; defaults to `25575` |
| `--rcon-password <PASSWORD>` | RCON password; generates a random UUID and displays it in the result when omitted |
| `-R`, `--no-rcon` | Skip RCON `server.properties` generation; mutually exclusive with `--rcon-port` and `--rcon-password` |
| `-g`, `--git` | Ensure the server directory itself contains a Git repository; mutually exclusive with `--no-git` |
| `-G`, `--no-git` | Skip Git detection and repository creation; mutually exclusive with `--git` |
| `--full-command` | Display the full startup command after creation |

See [Overview](../README.md) for global options.

### Examples

```sh
# Create a vanilla server with a specific version
mcpm new ./server --version 1.21.4

# Create a Fabric server
mcpm new ./server --version 1.21.4 --loader fabric

# Create a Forge server with a specific version and confirm the EULA interactively
mcpm new ./server --version 1.20.1 --loader forge:47.3.0 --eula

# Create the latest release Paper server
mcpm new ./server --loader paper --eula

# Create a Purpur server with a specific build number
mcpm new ./server --version 1.21.4 --loader purpur:2416

# Specify download source and timeouts
mcpm new ./server --version 1.21.4 --mirrors official --mirror-timeout 5:20

# Create a NeoForge server directly on a remote host and output JSON
mcpm --ssh 'ssh user@host' new /srv/minecraft --version 1.21.1 --loader neoforge --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Displays download progress, server summary, and notices in a terminal; outputs key-value pairs when redirected |
| `json` | `--json` / `--format json` | Outputs a single JSON object (including full RCON credentials and optional `loader_error`) |

### Output format

#### Console

In a terminal, `stdout` prints the Git outcome, server summary, and status:

```text
Created Git repository at /srv/mc/server

server at /srv/mc/server
1.21.4 Fabric 0.16.10
RCON: 25575
RCON password: a****

metadata version 5 · launch.toml configured · conf.toml configured
Start command: java -jar fabric-server-launch.jar nogui

Server created successfully.
```

At the same time, `stderr` prints the full RCON credentials and a reminder when the EULA has not been accepted:

```text
Successfully configured RCON.
RCON port: 25575
RCON password: a1b2c3d4-e5f6-4789-abcd-ef0123456789
Minecraft EULA has not been accepted. Review `https://www.minecraft.net/en-us/eula` and edit the server's `eula.txt` before launching.
```

When redirected (non-terminal), `stdout` outputs key-value format (`Status: created_vanilla_loader_failed` if vanilla creation succeeded but mod loader installation failed):

```text
Git: created (/srv/mc/server)
Domain: server
Name: server
Path: /srv/mc/server
Minecraft version: 1.21.4
Metadata version: 5
Loader: fabric 0.16.10 (Fabric)
Configuration: launch.toml=configured, conf.toml=configured
RCON: enabled (port=25575, password=a****)
Start command: java -jar fabric-server-launch.jar nogui
Status: created
```

#### JSON

Schema definition (see [`mcpm info`](basics.md#json) for full definitions of `ServerSnapshot` and `Remote`):

```ts
type NewOutput = {
  server: ServerSnapshot; // populates server.start by default
  git: {
    status: "created" | "existing";
    path: string;
  } | null; // null when --no-git is passed
  java_major: number | null;
  eula_accepted: boolean;
  rcon: {
    status: "created" | "disabled" | "unsupported_version";
    port: number | null;
    password: string | null; // plaintext password when status is "created"
  };
  notices: string[];
  loader_error: ErrorDetail | null; // populated when vanilla succeeds and mod loader fails
  remote: Remote | null; // null for local execution
};

type ErrorDetail = {
  remote: boolean;
  message: string;
  causes: string[];
  branches: ErrorBranch[];
  tips: string[];
};

type ErrorBranch = {
  message: string;
  causes: string[];
  branches: ErrorBranch[];
};
```

Example:

```json
{
  "server": {
    "name": "server",
    "path": "/srv/mc/server",
    "minecraft_version": "1.21.4",
    "metadata_version": 5,
    "loader": {
      "state": "known",
      "kind": "fabric",
      "name": "Fabric",
      "version": "0.16.10"
    },
    "configuration": {
      "launch": true,
      "conf": true
    },
    "rcon": {
      "status": "enabled",
      "port": 25575,
      "masked_password": "a****"
    },
    "start": {
      "directory": "/srv/mc/server",
      "executable": "java",
      "arguments": ["-jar", "fabric-server-launch.jar", "nogui"],
      "windows": false
    }
  },
  "git": {
    "status": "created",
    "path": "/srv/mc/server"
  },
  "java_major": 21,
  "eula_accepted": false,
  "rcon": {
    "status": "created",
    "port": 25575,
    "password": "a1b2c3d4-e5f6-4789-abcd-ef0123456789"
  },
  "notices": [],
  "loader_error": null,
  "remote": null
}
```

### Notes

- **Generated directory layout**:

```text
server/
├── server.jar          # Vanilla server or standalone plugin server core JAR
├── cache/              # Pre-populated Paperclip vanilla patch cache (when declared by the core)
├── eula.txt            # EULA status
├── server.properties   # RCON configuration (1.9-pre4+, unless --no-rcon is passed)
├── launch.toml         # Launch entry configuration
├── conf.toml           # User configuration (nogui enabled by default)
└── .mcpm/
    ├── .gitignore      # Metadata ignore rules
    ├── server.json     # Server identity registration (version 5)
    └── mcpm.json       # Workspace manifest (type: "server")
```

- **Mod loaders (`forge`, `fabric`, `neoforge`)**: Version validation completes before `--eula` confirmation. The command creates and registers the vanilla server first, then installs the loader in place using the [`mcpm add-loader`](add-loader.md) flow. If vanilla creation succeeds and loader installation fails, the vanilla server remains usable, the command exits with code `1`, and it provides a retry command (JSON mode populates `loader_error`).
- **Standalone plugin server cores (`paper`, `purpur`, `folia`, `leaves`)**:
  - `--version latest` resolves to the latest release Minecraft version published by that core; the build number is specified as a positive integer via `:<build>` or `--loader-version <build>`, or selected automatically as the latest build for the core's release channel when omitted.
  - Core JARs are verified against upstream digests before writing to disk (SHA-256 for Paper, Folia, and Leaves; MD5 for Purpur).
  - When a core JAR declares a Paperclip vanilla server dependency, mcpm pre-populates and verifies the cache following `--mirrors` order so the first launch avoids direct upstream downloads. Plugin cores omit the `mods/` directory.
- **RCON configuration**: Versions `1.9-pre4` and newer enable RCON in `server.properties` by default (restricting permissions to owner read/write on Unix). Earlier versions omit RCON configuration and return an error if `--rcon-port` or `--rcon-password` is explicitly specified.
- **EULA confirmation**: After version validation passes, mcpm fetches the EULA directly from `https://www.minecraft.net/en-us/eula` (applying `--mirror-timeout`). Entering `y` or `yes` writes `eula=true`; any other input cancels creation. Omitting `--eula` writes `eula=false`.
- **Remote creation and Git**: With `--ssh`, directory validation, version resolution, downloads, digest verification, Git setup, and file writes run on the remote host while interactive EULA confirmation stays in the local terminal. Existing Git repositories in the target or parent directories are reused by default; otherwise a new repository is initialized in the server directory with files left unstaged. If creation fails mid-way, already-written files remain in the directory.
