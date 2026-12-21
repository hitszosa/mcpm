# Herobrine desktop design proposal

[简体中文](../docs-zh/desktop-design.md)

Herobrine now lives in `crates/herobrine` in the mcpm workspace. The repository discussion below records the original standalone proposal. The library is currently empty, and the wireframes describe the planned desktop app.

Keep Herobrine in its own repository for the first preview. Build a small Rust desktop app with **egui** that opens an existing mcpm server, lists its mods, and explains dependency problems. A shared Cargo workspace is a good long-term option if you and the mcpm maintainer find yourselves regularly changing the same backend operations and can agree on how to review and release the desktop.

## Repository and collaboration

The upstream repository is public under the HITSZ Open Source Association. Your local `../mcpm` is at `dd47cf9` and still has `mcpm-backend`. Public `main` at `0bf54f1` uses `kacco` for typed operations, `kacco-exec` for local and remote execution, and `kaccod` for SSH-backed execution. Herobrine's existing Cargo description already points to Kacco. Use the newer upstream architecture as the integration baseline. [Upstream repository](https://github.com/hitszosa/mcpm) · [HITSZ Open Source Association](https://github.com/hitszosa) · [Upstream workspace at 0bf54f1](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/Cargo.toml) · [Backend operations](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/kacco/docs/README.md)

| Arrangement | What it buys you | When it fits |
| --- | --- | --- |
| **Standalone Herobrine** | You control when to review upstream changes, update dependencies, and ship. Pin the Kacco crates to a single tested Git revision and commit Herobrine's `Cargo.lock` once it has dependencies. | Start here. Handle each upstream revision bump in a small PR that exercises the desktop workflow. [Cargo Git dependencies](https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html#specifying-dependencies-from-git-repositories) |
| **Herobrine in the mcpm workspace** | One PR can change an operation and both frontends. Shared CI can catch API breakage when it is introduced. | Revisit after a preview if fixes frequently cross repositories. Give Herobrine its own crate, desktop CI job, and release cadence. Agree on who reviews desktop changes and who updates it when a shared operation changes. [Cargo workspaces](https://doc.rust-lang.org/cargo/reference/workspaces.html) |

Your collaboration can begin with fork-based backend PRs. If the desktop moves upstream, ask the maintainer which repository admin can grant repository-level access and whether organization policy allows it. GitHub supports outside collaborators without organization membership. If you both want automatic review requests, `CODEOWNERS` can assign desktop ownership once you have write access. [GitHub fork contributions](https://docs.github.com/en/get-started/exploring-projects-on-github/contributing-to-a-project) · [Outside collaborators](https://docs.github.com/en/organizations/managing-user-access-to-your-organizations-repositories/managing-outside-collaborators/adding-outside-collaborators-to-repositories-in-your-organization) · [Code owners](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/about-code-owners)

Agree with the maintainer on the small set of operations the desktop will use first and where to flag changes to those operations. He can keep shipping CLI features while you take on one reviewable desktop workflow at a time. A pinned dependency gives you a known working version between sessions and lets you review backend changes when you have time.

Herobrine declares Apache-2.0 and upstream carries GPLv3. If you distribute a Herobrine binary linked with the GPLv3 backend, plan to distribute the combined work under GPLv3 terms, including the corresponding source. Apache-2.0 is compatible with that direction. Agree on the licensing and notices before publishing a linked build. [Upstream license](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/LICENSE) · [Apache Software Foundation on GPL compatibility](https://www.apache.org/licenses/GPL-compatibility.html)

## Desktop workflow and wireframes

The first preview should let a server owner see what is installed and identify which dependency issue to investigate. The three preview screens use an illustrative Fabric workspace. Begin with a local test copy. If your server lives on a separate host, make opening its saved Remote workspace the first real-world acceptance check using the same UI.

### Open an existing workspace

Select a registered server or a saved Remote workspace and show its name, Minecraft version, loader, and target before opening it. Keep the target visible on every screen. If a folder is unregistered, explain how to open a registered one. For a remote connection failure, keep the target visible and offer Retry with diagnostic details. [mcpm workspace routing](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/kacco/docs/workspace.md) · [SSH execution](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/kaccod/docs/README.md)

![Open workspace screen with recent workspaces, a folder picker, and a detected server summary.](wireframes/open-workspace.png)

### Browse mods and inspect an archive

Use a searchable table with a fixed header and a right-hand inspector. Start with one row per outer archive so file counts are meaningful. Show the archive's declarations, including nested mods, in the inspector. Preserve selection by archive identity when filtering or sorting. Show progress and unreadable files alongside successful results. [mcpm server mod inspection](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/mcpm/docs/server/mods.md)

![Mod inventory with a filter field, a state selector, a selected archive inspector, and a scan result in the footer.](wireframes/mod-inventory.png)

### Diagnose dependency problems

Show what declared the dependency, the required version, and what the checker found. From a finding, jump to the declaring archive in Mods. Distinguish a completed scan with findings, incomplete results, and a failed check. An unreadable archive can leave a requirement unverified. A list of findings is enough to start. An interactive dependency graph can follow if server owners need wider context. [mcpm dependency checks](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/mcpm/docs/mods/check.md)

![Dependency check results with an unreadable-file warning and a selected finding that links to its declaring mod.](wireframes/dependency-check.png)

### Save and switch mod snapshots later

Snapshots are a natural second workflow before a modpack change. Show the baseline snapshot and current modifications separately. Before switching, show the target and snapshot, verify the saved content, and ask for confirmation that the switch replaces the entire `mods/` file set. The illustrated flow asks users to save unsaved changes before continuing. Snapshots cover files under `mods/`, including disabled mods and non-JAR files. Worlds and server configuration are outside their scope. Server status and recent logs are another follow-up if day-to-day operations matter more than rollback. [mcpm stash behavior](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/mcpm/docs/server/stash.md) · [mcpm server commands](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/mcpm/docs/server/README.md)

![Snapshot list with a baseline marker, a selected snapshot awaiting verification, and a warning about unsaved changes.](wireframes/mod-snapshots.png)

## Integration boundary

Have the desktop call typed Kacco operations through `kacco_exec::service::Executor`. Start with workspace and server inspection, `mod.list`, and the dependency graph operation's findings. Keep a small Rust module that turns operation results into rows, details, and progress. Configure the backend with the same `mcpm` namespace as the CLI so both understand existing workspaces. For Remote workspaces, use the existing executor and `kaccod` path with compatible builds. The backend owns loader rules, dependency checks, and workspace codecs. [Operation registry](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/kacco/src/operations/mod.rs) · [Executor](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/kacco-exec/src/service/mod.rs) · [Application namespace](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/kacco/docs/README.md)

Run the executor and consume scan events on a worker with Tokio. The UI can keep responding while it receives progress, partial results, and any final error. Associate each job with the workspace that started it so late results cannot appear under a different server. Test that opening and scanning leave workspace files untouched. The current server loader can create a missing `mods/` directory, so include that case when agreeing on a read-only operation with the maintainer. [Mod list operation](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/kacco/src/operations/mods/list.rs) · [Server loader behavior](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/mcpm/docs/server/basics.md#loader-capabilities)

## Desktop stack

**Choose `eframe` + `egui` + `egui_extras` for the preview.** The app's central widget is a scrollable data table, and `TableBuilder` gives you a fixed header, resizable columns, and the option to render only visible rows. Your WinForms and WPF experience with selection, filters, and a details pane transfers directly. In egui, Rust describes the interface on each frame and app state stays in ordinary Rust structs. Keep network and disk work outside the drawing code. Use `rfd` for the folder chooser. [egui and eframe](https://github.com/emilk/egui) · [TableBuilder](https://docs.rs/egui_extras/latest/egui_extras/struct.TableBuilder.html) · [Visible rows](https://docs.rs/egui_extras/latest/egui_extras/struct.TableBody.html#method.rows) · [rfd](https://github.com/PolyMeilex/rfd)

| Stack | Why you might choose it |
| --- | --- |
| **egui** | The shortest path to this inventory and inspector in one Rust codebase. Budget time for keyboard selection, focus behavior, and testing accessibility on your target OS. [egui accessibility](https://github.com/emilk/egui#accessibility) |
| **Slint** | The closest fit to your WPF experience. Declarative `.slint` files define layouts and bind to Rust models. It has a standard table with sorting callbacks. Try it if separating layout from Rust makes the screens easier for you to maintain. Check Slint's license options alongside the backend's. [Slint Rust documentation](https://docs.rs/slint/latest/slint/) · [StandardTableView](https://docs.slint.dev/latest/docs/slint/reference/std-widgets/views/standardtableview/) · [Slint licensing](https://github.com/slint-ui/slint#license) |
| **Iced** | A good Rust-only choice if you want explicit messages, state transitions, and asynchronous tasks in the framework. Its table is worth trying with your own keyboard selection and scan progress before committing. [Iced architecture](https://github.com/iced-rs/iced) · [Task](https://docs.iced.rs/iced/struct.Task.html) · [Table](https://docs.iced.rs/iced/widget/fn.table.html) |
| **Tauri** | Choose it if learning web UI is part of your goal or a browser frontend becomes a real requirement. Start with TypeScript, Vite, and plain HTML/CSS. A system WebView renders the UI and invokes Rust commands. A hosted browser edition would also need a service API and authentication for server access. [Tauri process model](https://v2.tauri.app/concept/process-model/) · [Rust commands](https://v2.tauri.app/develop/calling-rust/) · [Platform prerequisites](https://v2.tauri.app/start/prerequisites/) |
| **GPUI** | Worth exploring if you specifically want to learn Zed's rendering and component model. GPUI documents active development and frequent breaking changes before 1.0, which can add maintenance between the sessions you have available. [GPUI README](https://github.com/zed-industries/zed/blob/main/crates/gpui/README.md) |

For the first implementation session, try one window with the inventory and inspector on your own desktop. Use a representative mod list with duplicate IDs, nested declarations, disabled files, and an unreadable file. Check keyboard navigation, scroll behavior, and whether selection survives filtering. Then connect that same screen to one real Kacco scan. Give Slint one short comparison if egui's table interactions cost more work than the rest of the screen.
