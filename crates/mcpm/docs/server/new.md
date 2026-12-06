# `mcpm new`

Create a Minecraft server in a new or empty directory: either a Vanilla server (optionally with a mod loader) or a standalone server core (`paper`, `purpur`, `folia`, or `leaves`). To create a Velocity proxy node instead, use [`mcpm node new`](../node/setup.md#mcpm-node-new).

```text
mcpm new [OPTIONS] [DIR_PATH]
```

## Arguments and options

| Argument or option | Description |
| --- | --- |
| `[DIR_PATH]` | Target directory; defaults to `.`. Must be absent or empty, with an existing parent directory. Files and symbolic links are rejected. |
| `-v`, `--version <VERSION>` | Minecraft version ID, `latest`, or `latest-snapshot`. Defaults to `latest`. For Vanilla and mod loaders, `latest` resolves to Mojang's latest release and `latest-snapshot` is supported. For server cores, `latest` resolves to the newest release Minecraft version published by that core; `latest-snapshot` is rejected. |
| `-l`, `--loader <LOADER[:VERSION]>` | Optional mod loader (`forge`, `fabric`, `neoforge`) or standalone server core (`paper`, `purpur`, `folia`, `leaves`), with an optional `:<version>` suffix (loader version or core build number). |
| `-L`, `--loader-version <VERSION>` | Exact loader version or core build number. Requires `--loader` and conflicts with inline `:<version>`. |
| `--mirrors <MIRROR1,MIRROR2,...>` | Mirrors/sources tried in order: `bmclapi`, `mcim`, `official` (or custom mirrors from `backend/mirrors.toml`). Replaces the Host's configured order (`bmclapi,mcim,official` by default). |
| `--mirror-timeout <CONNECT[:READ]>` | Positive integer seconds. `CONNECT` alone sets `READ` to `3 * CONNECT`. Defaults to `10:30`. `READ` applies per response read, not to the whole download. |
| `-e`, `--eula` | Fetch the current Minecraft EULA and prompt for confirmation. Defaults to decline. |
| `--rcon-port <PORT>` | RCON port in generated `server.properties`; defaults to `25575`. |
| `--rcon-password <PASSWORD>` | RCON password. Defaults to a random UUID/GUID generated on the server Host and printed after creation. |
| `-R`, `--no-rcon` | Skip generating `server.properties`. Conflicts with `--rcon-port` and `--rcon-password`. |
| `-G`, `--no-git` | Skip Git discovery and repository creation on the server Host. |
| `-g`, `--git` | Ensure the server directory itself has a Git repository. Conflicts with `--no-git`. |
| `--full-command` | Show the complete generated startup command after installation. |

## Examples

```sh
mcpm new ./server --version 1.20.1
mcpm new ./server --version 1.21.1 --loader fabric
mcpm new ./server --version 1.20.1 --loader forge:47.3.0 --eula
mcpm new ./server --loader paper --eula
mcpm new ./server --version 1.21.4 --loader purpur:2416
mcpm new ./server --version 1.20.1 --mirrors official --mirror-timeout 5:20
mcpm --ssh 'ssh user@host' new /srv/minecraft --version 1.21.1 --loader neoforge
```

## Generated files

```text
server/
├── server.jar          # Vanilla server or standalone core JAR
├── cache/              # Prefetched Paperclip vanilla cache (when declared by a server core)
├── eula.txt            # EULA status
├── server.properties   # RCON settings (1.9-pre4+, unless --no-rcon)
├── launch.toml         # Startup entry
├── conf.toml           # User configuration (nogui enabled by default)
└── .mcpm/
    ├── server.json     # Server identity (version 5)
    └── mcpm.json       # Workspace registration (version 2, type: "server")
```

- **Mod loaders (`forge`, `fabric`, `neoforge`)**: Installed onto the newly created Vanilla server, adding runtime files (such as `libraries/` and launcher JARs) and updating `.mcpm/server.json` and `launch.toml`.
- **Server cores (`paper`, `purpur`, `folia`, `leaves`)**: Downloaded directly as `server.jar` and registered in `.mcpm/server.json` without creating a `mods/` directory.

If download or initialization fails, completed files remain in the target directory.

## Mod loaders

- With `--loader <forge|fabric|neoforge>`, mcpm validates the loader version and download source before prompting for `--eula`, without writing to disk.
- Loader installation runs after vanilla setup finishes and follows the same staging, mirror, and cancellation behavior as [`mcpm add-loader`](add-loader.md).
- If vanilla setup succeeds and loader installation fails, the vanilla server stays registered and usable. mcpm prints the error and a `mcpm add-loader` retry command to stderr, then exits non-zero.

## Server cores

Supported standalone cores: `paper`, `purpur`, `folia`, and `leaves`.

- **Version and build resolution**: Resolved and validated before prompting for `--eula`, without writing to disk.
  - `--version latest` (default) selects the newest release Minecraft version published by that core (preferring the core's declared current release when provided). `latest-snapshot` is rejected.
  - Omitting the build number (or passing `:latest`) selects the highest build for that Minecraft version according to the core's release channel preference. Passing a build number (via `:<build>` or `--loader-version <build>`) requires a positive integer build ID.
- **Verification**: Core JARs are verified against upstream digests before publication (SHA-256 for Paper, Folia, and Leaves; official MD5 for Purpur).
- **Paperclip vanilla cache prefetch**: After downloading `server.jar`, mcpm inspects its static Paperclip metadata. When a vanilla server JAR cache dependency is declared, mcpm prefetches it through the configured `--mirrors` order with SHA-256 verification into Paperclip's expected relative cache path, avoiding a direct Mojang download on first launch.
- **No `mods/` directory**: Plugin cores do not create a `mods/` directory.

## RCON

For both Vanilla servers (including mod loaders) and server cores, Minecraft versions released on or after `1.9-pre4` receive default RCON settings in `server.properties`:

```properties
enable-rcon=true
rcon.port=25575
rcon.password=<generated UUID>
```

- On earlier versions (such as Paper `1.8.8`), explicit `--rcon-port` or `--rcon-password` fails during version validation; `--no-rcon` is still accepted.
- On Unix, generated `server.properties` is readable and writable only by its owner.
- Creation output displays the full RCON password. Protect terminal recordings and redirected output.

## EULA

- mcpm validates the Minecraft version (and `--loader`, if set) before fetching <https://www.minecraft.net/en-us/eula> on the execution Host.
- EULA retrieval connects directly to `www.minecraft.net` using `--mirror-timeout`, regardless of `--mirrors`.
- Enter `y` or `yes` (case-insensitive) to write `eula=true`; any other input cancels creation.
- Without `--eula`, mcpm writes `eula=false`.
- `--eula` requires an interactive terminal and conflicts with `--raw`.

## Execution and Git

Creation runs locally by default. With `--ssh`, directory checks, version resolution, EULA retrieval, downloads, Paperclip cache prefetch, loader installation, Git setup, and registration run on the remote Host using the invocation's `--mirrors` and `--mirror-timeout`; interactive EULA confirmation remains local.

By default, mcpm reuses an existing Git repository in the target or a parent directory, or initializes one in the server directory. See [`init`](basics.md#git) for Git details and [README](../README.md) for global options and output modes.
