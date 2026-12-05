# Backend modules

Backend (`kacco`) defines operations and codecs for workspace, server, mod, and cache data. Operations do not choose an execution location; the caller's `kacco_exec::service::Executor` selects local or remote execution.

| Module | Content |
| --- | --- |
| [Server operations](server/README.md) | Server information, initialization, Remote stub preparation, and Mod snapshots |
| [Workspace operations](workspace.md) | Local workspace inspection and Remote connection registration |

Metadata directory and manifest names follow `kacco::config::AppLayout` (defaulting to `.kacco/` and `kacco.json`; callers such as `mcpm` configure their own namespace such as `.mcpm/` and `mcpm.json` at startup).

[mcpm commands](../../mcpm/docs/README.md) · [简体中文](../docs-zh/README.md)
