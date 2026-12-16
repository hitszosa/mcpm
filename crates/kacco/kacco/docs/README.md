# Backend modules

Backend (`kacco`) defines operations and codecs for workspaces, Minecraft servers, Velocity nodes, managed runtimes, mods, and caches. Operations do not choose an execution location; the caller's `kacco_exec::service::Executor` selects local or remote execution.

| Module | Content |
| --- | --- |
| [Workspace & routing](workspace.md) | 3-state workspace model (`Server`, `Node`, `Remote`), `.mcpm/mcpm.json` v2, `.mcpm/remote.json` v1, Shallow `workspace.*` operations, and unified Host `info` auto-routing |
| [Server operations](server/README.md) | Minecraft Server information, initialization, Remote stub preparation, creation, loader installation, and Mod snapshots |
| [Node operations](node/README.md) | Velocity Node creation (`node.new`), registration (`node.init`, `node.init.prepare_remote`), inspection (`node.info`), `node.toml`, and read-only `velocity.toml` |
| [Managed shim & runtime](shim.md) | Domain-neutral `kacco::shim`, `operations::shim::*`, `RuntimeProfile`, `CommandPayload`, `LaunchOverrides`, and `kacco_lib::local::managed` infrastructure |

Metadata directory and manifest names follow `kacco_lib::config::AppLayout` (defaulting to `.kacco/` and `kacco.json`; callers such as `mcpm` configure their own namespace such as `.mcpm/` and `mcpm.json` at startup).

[mcpm commands](../../../mcpm/docs/README.md) · [简体中文](../docs-zh/README.md)
