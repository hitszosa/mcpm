# Server remote mod sources (`mcpm mods source`)

`mcpm mods source` combines a registered server's Minecraft version, declared loader, and `mods/` directory to search compatible projects, browse release files, download archives, and identify server mods by content digest on Modrinth, CurseForge, and other configured platforms. To install mods directly into the server's `mods/` directory, see [`mcpm mods install`](../install.md); for `sources.toml` configuration, search expression syntax, and mirror routing rules, see [Remote mod sources](../../../mods/source/README.md).

[简体中文](../../../../docs-zh/server/mods/source/README.md)

## Command map

```text
mcpm mods source <COMMAND> [OPTIONS]
```

| Command | Purpose | Documentation |
| --- | --- | --- |
| `search` | Search remote projects using the server's Minecraft version and loader as defaults | [Search projects](search.md) |
| `files` (`file`) | Browse project release files using the server's version and loader as defaults | [Release files](files.md) |
| `download` | Download mod archives to a specified directory or file using the server's version and loader as defaults | [Download archives](download.md) |
| `identify` | Identify remote projects and release files for selected mods in the server's `mods/` directory by content digest | [Identify by content](identify.md) |

All subcommands accept `-s` / `--server <PATH>` to select a registered server directory or Remote workspace (defaults to `.`), and require a server declaring a supported mod loader (`fabric`, `forge`, `neoforge`).

## Server compatibility defaults

`search`, `files`, and `download` automatically load the registered server's Minecraft version and loader as default compatibility filters:

| Scenario | Effective behavior |
| --- | --- |
| Default invocation | Applies both the server's Minecraft version and loader |
| Explicit `-g` or `-l` | Overrides only that filter while retaining the server's default for the other |
| `--all-versions` | Disables both automatic server defaults; explicit `-g`, `-l`, or search expression fields still apply |
| `@version *` / `@loader *` in `search` | Clears only that field's filter (including CLI flags and server defaults) |

## Common workflows

```sh
# Search compatible mods using the server's version and loader
mcpm mods source search create -s ./my-server

# Browse compatible release files for a project
mcpm mods source files sodium -s ./my-server

# Identify remote sources for all installed archives in the server's mods/ directory
mcpm mods source identify -s ./my-server -a --tsv -H
```

## Remote execution

When targeting a registered Remote workspace or passing `--ssh`, server metadata reads, mod selection, file I/O, cache lookups, remote platform requests, and verified downloads execute on the remote host while interactive TUI and rendering remain local.
