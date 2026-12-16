# Registration and info (`info`, `init`)

Inspect server identity and configuration summaries, upgrade legacy (v1–v4) metadata registrations, register existing local Minecraft servers, and create Remote workspaces pointing to remote servers.

[简体中文](../../docs-zh/server/basics.md)

---

## `mcpm info`

Inspect Minecraft server identity (`.mcpm/server.json` v5), RCON status, `launch.toml` and `conf.toml` configuration state, and an optional full startup command. Running `mcpm info` against a Velocity node directory automatically routes to [Velocity node info](../node/basics.md#mcpm-node-info).

```text
mcpm info [OPTIONS] [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Server directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` |
| `--full-command` | Generate the full startup command from `launch.toml` and `conf.toml` |

See [Overview](../README.md) for global options.

### Examples

```sh
# Inspect the server in the current directory
mcpm info

# Inspect a specified directory and print the full startup command
mcpm info ./server --full-command

# Inspect a remote server via a Remote workspace
mcpm info ./workspace

# Inspect a remote server over SSH and output JSON
mcpm --ssh 'ssh user@host' info /srv/minecraft --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Displays a server summary in a terminal; outputs a key-value tree when redirected |
| `json` | `--json` / `--format json` | Outputs a single JSON object (distinguished by `domain`) |

### Output format

#### Console

In a terminal, prints server identity, RCON status, metadata, and configuration summary:

```text
survival at /srv/mc/survival
1.21.4 Fabric 0.16.10
RCON: 25575
RCON password: s****

metadata version 5 · launch.toml configured · conf.toml configured
Start command: java -Xmx4G -jar fabric-server-launch.jar nogui
```

When redirected (non-terminal), outputs key-value format:

```text
Domain: server
Name: survival
Path: /srv/mc/survival
Minecraft version: 1.21.4
Metadata version: 5
Loader: fabric 0.16.10 (Fabric)
Configuration: launch.toml=configured, conf.toml=configured
RCON: enabled (port=25575, password=s****)
Start command: java -Xmx4G -jar fabric-server-launch.jar nogui
```

#### JSON

Schema definition (when routed to a Velocity node, `domain` is `"node"`; see [`mcpm node info`](../node/basics.md#json-2) for the full node schema):

```ts
type ServerInfoOutput = {
  domain: "server";
} & ServerSnapshot & {
  remote: Remote | null;
};

type ServerSnapshot = {
  name: string;
  path: string;
  minecraft_version: string;
  metadata_version: number;
  loader: {
    state: "vanilla" | "unrecognized" | "known";
    kind: string | null;
    name: string | null;
    version: string | null;
  };
  configuration: {
    launch: boolean;
    conf: boolean;
  } | null;
  rcon: {
    status: "disabled" | "enabled" | "parse_failed" | "properties_parse_failed";
    port: number | null;
    masked_password: string | null;
  };
  start: StartCommand | null; // populated when --full-command is passed
};

type StartCommand = {
  directory: string;
  executable: string;
  arguments: string[];
  windows: boolean;
};

type Remote = {
  path: string;
  ssh: string;
  destination: string | null;
  executable: string;
};
```

Example:

```json
{
  "domain": "server",
  "name": "survival",
  "path": "/srv/mc/survival",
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
    "masked_password": "s****"
  },
  "start": null,
  "remote": null
}
```

### Notes

- **RCON status resolution**: Reads `server.properties` from the Java working directory (`process.workingDirectory` in `launch.toml`, defaulting to the server root). Missing files or settings report `disabled`; masked passwords keep only the first character (single-character passwords are fully masked).
- **Legacy registrations (v1–v4)**: Console mode prints an upgrade notice to `stderr`, displays the legacy registration snapshot on `stdout`, and exits with code `1`. JSON mode writes a structured error to `stderr` and exits with code `1`. Upgrade legacy registrations using [`mcpm info --upgrade`](#mcpm-info---upgrade).
- **Startup command preview**: `--full-command` constructs the command from `launch.toml` and `conf.toml` without checking whether Java or the JAR file exists on disk.

---

## `mcpm info --upgrade`

Upgrade a local Minecraft server registration (`.mcpm/server.json`) from legacy v1–v4 to v5. This mode applies to Minecraft server workspaces in Console output mode.

```text
mcpm info --upgrade [OPTIONS] [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Server directory or Remote workspace; defaults to `.` |
| `-u`, `--upgrade` | Upgrade a legacy v1–v4 registration to v5 (Console mode only; mutually exclusive with `--json`) |
| `--full-command` | Generate the full startup command from current configuration after upgrading |

See [Overview](../README.md) for global options.

### Examples

```sh
# Upgrade a local legacy server registration
mcpm info ./server --upgrade

# Upgrade using the short flag and print the full startup command
mcpm info ./server -u --full-command

# Upgrade a legacy server registration on a remote host
mcpm --ssh 'ssh user@host' info /srv/minecraft --upgrade
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prompts when confirmation is required and displays the upgrade result and summary in a terminal; completes confirmation-free upgrades automatically when redirected |

### Output format

#### Console

When confirmation of a vanilla entry point is required, prompts on `stderr`:

```text
Detected Vanilla entry: net.minecraft.server.Main
Launch JAR: server.jar

`Yes` changes the loader to Vanilla; `no` keeps Unrecognized; Cancel leaves the registration unchanged.

Set loader to Vanilla? [y(es)/n(o)/C(ancel)]
```

After upgrading, prints the upgrade record to `stderr` and the v5 server summary to `stdout`:

```text
Upgraded server registration from version 4 to 5.
```

```text
survival at /srv/mc/survival
1.21.4 Vanilla
RCON: 25575
RCON password: s****

metadata version 5 · launch.toml configured · conf.toml configured
```

### Notes

- **v5 registration format**: Requires a strongly typed `loader` object—`vanilla`, `unrecognized` (both without `version`), or a supported known type (`forge`, `neoforge`, `fabric`, `paper`, `purpur`, `folia`, `leaves`, each with a non-empty `version`). Already-v5 registrations display info directly without modifying files.
- **Vanilla entry confirmation**: For legacy `Unrecognized` registrations, checks the main class according to the `launch.toml` entry type (reading the JAR manifest for JAR entries, or inspecting the explicit `mainClass` for Class/Module entries). When a vanilla entry is detected, `y(es)` writes `Vanilla`, `n(o)` writes `Unrecognized`, and `C(ancel)`, Enter, Esc, or Ctrl-C cancels.
- **Unsupported legacy loader confirmation**: If a legacy registration declares a loader type that is no longer supported, prompts to confirm replacing it with `Unrecognized` (`y(es)` upgrades and replaces; any other input cancels).
- **Non-interactive terminals and remote execution**: Upgrades requiring manual confirmation return an error in non-interactive terminals and leave the registration unchanged; upgrades that need no confirmation complete directly. For remote targets, inspection and disk writes run on the remote host while confirmation prompts stay in the local terminal; if the registration or launch evidence changes during confirmation, the confirmation becomes invalid.
- **Modification scope**: Upgrading updates only `.mcpm/server.json`; Remote workspace connection settings remain unchanged. Mod loaders (`forge`, `neoforge`, `fabric`) support `mods` commands and create `mods/` as needed; plugin cores (`paper`, `purpur`, `folia`, `leaves`) have no mod loader.

---

## `mcpm init`

Register an existing local Minecraft server directory as an mcpm workspace (writing `.mcpm/server.json` and `.mcpm/mcpm.json`), either by scanning startup scripts to import configuration automatically or by specifying server identity and launch parameters manually. Use [`mcpm node init`](../node/basics.md#mcpm-node-init) to register a Velocity node.

```text
mcpm init [OPTIONS] [PATH]
```

### Options

#### Startup script detection

When identity options are omitted, startup script detection is enabled by default:

| Option | Description |
| --- | --- |
| `[PATH]` | Existing server directory or Remote workspace; defaults to `.` |
| `-S`, `--start-script <FILE>` | Scan a specific relative script path (defaults to `run.sh`/`start.sh` or `run.bat`/`start.bat` by platform) |
| `-I`, `--ignore-unknown-vars` | Skip unresolvable script statements with a warning, keeping known working directory and variables |

#### Manual identity and launch configuration

Passing `-v`/`--minecraft-version` and `-l`/`--loader` enters manual initialization mode (mutually exclusive with `-S`, `-I`, and `--remote`):

| Option | Description |
| --- | --- |
| `-v`, `--minecraft-version <VERSION>` | Minecraft version string (alias `--mc-version`) |
| `-l`, `--loader <LOADER>` | `vanilla`, `unrecognized`, `fabric`, `forge`, `neoforge`, `paper`, `purpur`, `folia`, or `leaves` |
| `-L`, `--loader-version <VERSION>` | Required for known loaders (loader version or core build number); omitted for `vanilla` and `unrecognized` |
| `-e`, `--entry <ENTRY>` | Generate `launch.toml`: `jar@<path>`, `class@<mainClass>`, or `module@<module>[:<mainClass>]` |
| `--launch-platform <unix\|windows>` | Record the source platform in `launch.toml` (defaults to current platform); requires `--entry` |
| `--launch-cwd <PATH>` | Java working directory relative to the server root; requires `--entry` |
| `--launch-env <NAME=VALUE>` | Process environment variable (repeatable, unique names); requires `--entry` |
| `--java-args <ARGS>` / `--java-arg <ARG>` | JVM argument group or single verbatim argument (repeatable); requires `--entry` |
| `--app-args <ARGS>` / `--app-arg <ARG>` | Fixed application argument group or single verbatim argument (repeatable); requires `--entry` |
| `-c`, `--conf <KEY=VALUE>` | Write a `conf.toml` field (supports `=`, `+=`, `:=`, and shortcuts; repeatable) |

#### Overwrite, RCON, Git, and output

| Option | Description |
| --- | --- |
| `-f`, `--force` | Replace existing registration and `launch.toml`, preserving existing `conf.toml` by default |
| `-F` | Shorthand for `--force --foverride-conf` |
| `--foverride-conf` | Regenerate `conf.toml` (overwriting existing settings and comments); requires `--force` |
| `--preserve-conf` | Apply `--conf` only when creating a new `conf.toml`, keeping existing `conf.toml`; mutually exclusive with `--foverride-conf` |
| `--rcon` | Enable RCON in `server.properties` non-interactively |
| `--rcon-port <PORT>` | Set `rcon.port` (`1`–`65535`); implies `--rcon` |
| `--rcon-password <PASSWORD>` | Set `rcon.password`; implies `--rcon` |
| `-g`, `--git` | Ensure the server directory itself contains a Git repository; mutually exclusive with `--no-git` |
| `-G`, `--no-git` | Skip Git detection and repository creation; mutually exclusive with `--git` |
| `--full-command` | Print the full startup command when launch configuration is present |

See [Overview](../README.md) for global options.

### Examples

```sh
# Scan default startup scripts (run.sh / start.sh) to detect and import configuration
mcpm init ./server

# Scan a specific startup script and skip unresolvable statements
mcpm init ./server --start-script scripts/start.sh -I

# Force re-import, overwrite conf.toml, and ensure the directory has its own Git repository
mcpm init -FIg ./server

# Register server identity manually only
mcpm init ./server --minecraft-version 1.21.4 --loader vanilla

# Register manually and generate launch.toml and conf.toml
mcpm init ./server -v 1.21.4 -l vanilla \
  --entry jar@server.jar --launch-env TZ=UTC \
  --java-args '-Dfile.encoding=UTF-8' \
  --app-arg=--safeMode --conf jvm.heap.maximum=4G --conf p=25565

# Register on a remote host and output JSON
mcpm --ssh 'ssh user@host' init /srv/minecraft -v 1.21.4 -l vanilla --no-git --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints the server summary and status on `stdout`, and file changes, skipped-statement warnings, and RCON outcomes on `stderr` |
| `json` | `--json` / `--format json` | Runs non-interactively and outputs a single JSON object |

### Output format

#### Console

In a terminal, lists modified files and RCON outcomes on `stderr`, and prints the server summary on `stdout`:

```text
Created .mcpm/server.json
Created launch.toml
Created conf.toml
```

```text
Created Git repository at /srv/mc/survival

survival at /srv/mc/survival
1.21.4 Vanilla
RCON: disabled

metadata version 5 · launch.toml configured · conf.toml configured

Initialized successfully.
```

When redirected (non-terminal), outputs key-value format (appending `Launch config: missing` if `launch.toml` is absent):

```text
Git: created (/srv/mc/survival)
Domain: server
Name: survival
Path: /srv/mc/survival
Minecraft version: 1.21.4
Metadata version: 5
Loader: vanilla
Configuration: launch.toml=configured, conf.toml=configured
RCON: disabled
Status: initialized
```

#### JSON

Schema definition (see [`mcpm info`](#json) for full definitions of `ServerSnapshot` and `Remote`):

```ts
type InitOutput = {
  server: ServerSnapshot; // populates server.start when --full-command is passed
  git: {
    status: "created" | "existing";
    path: string;
  } | null;
  publication: {
    created: string[];
    replaced: string[];
    preserved: string[];
    removed: string[];
    imported: {
      field: string;
      value: string | boolean | number | string[];
    }[];
    entry_configured: boolean;
  } | null; // null in --remote mode
  rcon_outcome: {
    status: "enabled" | "disabled" | "warning";
    port: number | null;
    generated_password: string | null;
    message: string | null;
  } | null;
  skipped_statements: {
    script: string;
    line: number;
    reason: string;
  }[];
  remote: Remote | null;
};
```

Example:

```json
{
  "server": {
    "name": "survival",
    "path": "/srv/mc/survival",
    "minecraft_version": "1.21.4",
    "metadata_version": 5,
    "loader": {
      "state": "vanilla",
      "kind": null,
      "name": null,
      "version": null
    },
    "configuration": {
      "launch": true,
      "conf": true
    },
    "rcon": {
      "status": "disabled",
      "port": null,
      "masked_password": null
    },
    "start": null
  },
  "git": {
    "status": "created",
    "path": "/srv/mc/survival"
  },
  "publication": {
    "created": [".mcpm/server.json", "launch.toml", "conf.toml"],
    "replaced": [],
    "preserved": [],
    "removed": [],
    "imported": [],
    "entry_configured": true
  },
  "rcon_outcome": null,
  "skipped_statements": [],
  "remote": null
}
```

### Notes

- **Startup script detection and candidate selection**:
  - Follows statically resolvable script invocations from the entry script (such as `sh scripts/launch.sh` or `call scripts\launch.bat`), expands Java argument files, and extracts server identity and draft configuration.
  - Forge and NeoForge are identified from launch declarations and Maven paths (see [Forge and NeoForge detection](../../../kacco/kacco-lib/docs/server/forge.md)); Paper, Purpur, Folia, and Leaves are identified from static Paperclip/Leavesclip metadata inside the JAR; vanilla servers are identified in order via `version.json`, `META-INF/versions.list`, and an offline SHA-1 table.
  - When a single candidate is found, it is used directly. When multiple candidates are found, terminal Console prompts for selection by number (alongside equivalent manual init commands), while non-terminal Console and JSON modes list the candidates and return an error.
- **Java Agent and authlib-injector import**: When a single `moe.yushi.authlibinjector.Premain` agent is detected, its JAR, API URL, and supported `-Dauthlibinjector.*` properties are imported into `[authlib-injector]` in `conf.toml`; other agents and properties remain as JVM arguments.
- **RCON configuration**:
  - For `1.9-pre4` and newer, terminal Console prompts to enable RCON if `server.properties` does not have it fully configured (default `Y`, default port `25575`, generating a UUID when the password is missing).
  - Non-terminal and JSON modes skip prompting and leave `server.properties` unchanged. Passing `--rcon`, `--rcon-port`, or `--rcon-password` updates `server.properties` directly (requiring valid port and password values from flags or the existing file).
- **Manual argument syntax**: Pass single arguments starting with `-` using equals syntax such as `--java-arg=-Dkey=value`; specify each scalar field once per `-c`/`--conf` invocation.
- **Git and write scope**: Reuses an existing repository in the server directory, a parent directory, or a worktree by default; otherwise initializes a new repository in the server directory with files left unstaged. `--force` keeps the existing workspace type intact; if configuration publication is interrupted, rerunning `init` recovers cleanly.

---

## `mcpm init --remote`

Create a local Remote workspace pointing to an existing Minecraft server on an SSH remote host (writing `.mcpm/remote.json` and `.mcpm/mcpm.json`).

```text
mcpm --ssh <SSH_CMD> init --remote <REMOTE_PATH> [OPTIONS] [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Existing local workspace directory; defaults to `.` |
| `-r`, `--remote <REMOTE_PATH>` | Required; directory of a registered local Minecraft server on the remote host |
| `--ssh <COMMAND>` | Required; SSH command for connecting to the remote host |
| `--ssh-daemon <PATH>` | Optional; path to `kaccod` executable on the remote host |
| `-f`, `--force` | Update the SSH connection and remote path of an existing Remote workspace |
| `-g`, `--git` | Ensure the remote server directory itself contains a Git repository; mutually exclusive with `--no-git` |
| `-G`, `--no-git` | Skip remote Git detection and repository creation; mutually exclusive with `--git` |
| `--full-command` | Print the remote server's full startup command when launch configuration is present |

See [Overview](../README.md) for global options.

### Examples

```sh
# Create a Remote workspace pointing to a remote server
mcpm --ssh 'ssh user@host' init ./workspace --remote /srv/minecraft --git

# Update the connection target of an existing Remote workspace and skip remote Git checks
mcpm --ssh 'ssh user@new-host' init ./workspace --remote /srv/new-server --force --no-git

# Create and output JSON
mcpm --ssh 'ssh user@host' init ./workspace --remote /srv/minecraft --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Displays remote connection details and server summary |
| `json` | `--json` / `--format json` | Outputs a single JSON object (`publication` is `null`) |

### Output format

#### Console

In a terminal, prepends the remote connection header above the server summary:

```text
Git repository already exists; skipped initialization for `/srv/minecraft`

Remote path: /srv/minecraft
Remote SSH: user@host (full command: ssh***ost)
Remote daemon: kaccod

────────────────────────────────

minecraft at /srv/minecraft
1.21.4 Fabric 0.16.10
RCON: 25575
RCON password: s****

metadata version 5 · launch.toml configured · conf.toml configured

Initialized successfully.
```

When redirected (non-terminal), outputs key-value format with an appended `Remote:` block:

```text
Git: existing (/srv/minecraft)
Domain: server
Name: minecraft
Path: /srv/minecraft
Minecraft version: 1.21.4
Metadata version: 5
Loader: fabric 0.16.10 (Fabric)
Configuration: launch.toml=configured, conf.toml=configured
RCON: enabled (port=25575, password=s****)
Remote:
  Path: /srv/minecraft
  SSH: user@host (ssh***ost)
  Executable: kaccod
Status: initialized
```

#### JSON

Uses the same `InitOutput` schema as [`mcpm init`](#json-1), with `publication` set to `null` and `remote` populated with connection details:

```json
{
  "server": {
    "name": "minecraft",
    "path": "/srv/minecraft",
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
      "masked_password": "s****"
    },
    "start": null
  },
  "git": {
    "status": "existing",
    "path": "/srv/minecraft"
  },
  "publication": null,
  "rcon_outcome": null,
  "skipped_statements": [],
  "remote": {
    "path": "/srv/minecraft",
    "ssh": "ssh***ost",
    "destination": "user@host",
    "executable": "kaccod"
  }
}
```

### Notes

- **Registration order**: Verifies on the remote host that `<REMOTE_PATH>` is a registered local server and completes Git preparation before writing `.mcpm/remote.json` and `.mcpm/mcpm.json` (`"type": "remote"`) locally.
- **Subsequent operations**: After creation, running `mcpm info`, `launch`, `status`, `config`, and other commands against this directory automatically reuses the saved SSH connection and remote path.
- **Re-initializing the remote server itself**: To re-initialize the remote server over an existing Remote connection, omit `--remote` and use script detection or manual initialization mode directly.
