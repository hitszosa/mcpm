# Herobrine 桌面端设计提案

[English](../docs/desktop-design.md)

Herobrine 现已加入 mcpm 工作区，位于 `crates/herobrine`。下文关于仓库安排的讨论保留了最初的独立仓库方案。目前库中还没有实现代码，线框图展示的是规划中的桌面应用。

建议首个预览版先将 Herobrine 放在独立仓库中。用 Rust 和 **egui** 开发一个小型桌面应用，支持打开已有的 mcpm 服务器、列出已安装的 Mod，并解释依赖问题。如果你和 mcpm 维护者经常需要修改同一批后端操作，也能就桌面端的评审和发布方式达成共识，长期来看可以考虑共用一个 Cargo 工作区。

## 仓库与协作

上游仓库由 HITSZ Open Source Association 公开托管。你本地的 `../mcpm` 停留在 `dd47cf9`，仍使用 `mcpm-backend`。上游公开的 `main` 分支在 `0bf54f1` 版本中使用 `kacco` 定义带类型的操作，由 `kacco-exec` 负责本地和远程执行，并通过 `kaccod` 支持基于 SSH 的执行。Herobrine 的 Cargo 包描述中也已提到 Kacco。建议以上游较新的架构为集成基准。[上游仓库](https://github.com/hitszosa/mcpm) · [HITSZ Open Source Association](https://github.com/hitszosa) · [上游工作区（0bf54f1）](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/Cargo.toml) · [后端操作](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/kacco/docs/README.md)

| 方案 | 优点 | 适用时机与做法 |
| --- | --- | --- |
| **Herobrine 使用独立仓库** | 你可以自行决定何时评审上游变更、更新依赖和发布版本。将各个 Kacco crate 固定到同一个经过测试的 Git 提交，并在 Herobrine 引入依赖后提交 `Cargo.lock`。 | 建议从这个方案起步。每次更新上游版本时，单独提交一个小型 PR，并在其中验证桌面端的操作流程。[Cargo 的 Git 依赖](https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html#specifying-dependencies-from-git-repositories) |
| **Herobrine 加入 mcpm 工作区** | 一个 PR 就能同时修改后端操作和两个前端。共用的 CI 可以在引入不兼容的 API 变更时及时发现问题。 | 预览版发布后，如果修复问题经常需要跨仓库改动，可以重新考虑这个方案。为 Herobrine 设置独立的 crate、桌面端 CI 任务和发布周期。约定由谁评审桌面端改动，以及共享操作变更时由谁同步更新桌面端。[Cargo 工作区](https://doc.rust-lang.org/cargo/reference/workspaces.html) |

协作初期，可以先通过 fork 向上游提交后端 PR。如果桌面端要迁入上游，可以向维护者了解哪位仓库管理员能授予仓库级访问权限，以及组织政策是否允许这样做。GitHub 支持邀请组织以外的人员作为仓库协作者。如果双方都希望自动发出评审请求，等你获得写入权限后，可以通过 `CODEOWNERS` 指定桌面端负责人。[通过 fork 参与 GitHub 项目](https://docs.github.com/en/get-started/exploring-projects-on-github/contributing-to-a-project) · [外部协作者](https://docs.github.com/en/organizations/managing-user-access-to-your-organizations-repositories/managing-outside-collaborators/adding-outside-collaborators-to-repositories-in-your-organization) · [代码所有者](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/about-code-owners)

与维护者商定桌面端首批要用的少量操作，以及这些操作发生变更时在哪里通知对方。维护者可以继续发布 CLI 功能，你则可以每次完成一个便于评审的桌面端操作流程。固定依赖版本后，每次恢复开发时都有一个已验证可用的版本，也可以等有时间时再评审后端变更。

原方案中，Herobrine 声明使用 Apache-2.0 许可证，上游采用 GPLv3。如果要分发链接了 GPLv3 后端的 Herobrine 二进制文件，应计划按 GPLv3 条款分发组合作品，并提供相应的源代码。Apache-2.0 允许按这一方式与 GPLv3 兼容使用。发布链接了后端的构建产物前，双方应就许可证和相关声明达成一致。[上游许可证](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/LICENSE) · [Apache 软件基金会关于 GPL 兼容性的说明](https://www.apache.org/licenses/GPL-compatibility.html)

## 桌面端操作流程与线框图

首个预览版应让服务器管理员看清已安装的 Mod，并判断需要排查哪些依赖问题。以下三个预览版界面以一个 Fabric 工作区为例。先用本地测试副本试用。如果服务器部署在另一台主机上，首次在实际环境中验收时，先用同一套界面打开已保存的 Remote 工作区。

### 打开已有工作区

选择已注册的服务器或已保存的 Remote 工作区，在打开前显示名称、Minecraft 版本、加载器和操作目标。每个界面都应始终显示当前目标。如果所选文件夹尚未注册，提示用户如何打开已注册的工作区。远程连接失败时，保留目标信息，提供“重试”按钮并显示诊断详情。[mcpm 工作区路由](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/kacco/docs/workspace.md) · [通过 SSH 执行操作](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/kaccod/docs/README.md)

![打开工作区界面，列出最近使用的工作区，并显示文件夹选择器和检测到的服务器概要。](../docs/wireframes/open-workspace.png)

### 浏览 Mod 并查看归档文件详情

使用可搜索的表格，固定表头，在右侧设置详情面板。初版中，每个最外层归档文件占一行，方便核对文件数量。详情面板列出归档文件中的所有 Mod 声明，包括嵌套的 Mod。筛选或排序时，根据归档文件的标识保留选中项。显示成功扫描的结果时，也要显示扫描进度和无法读取的文件。[查看 mcpm 服务器的 Mod 信息](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/mcpm/docs/server/mods.md)

![Mod 列表，包含筛选框、状态选择器、所选归档文件的详情面板，以及底部的扫描结果。](../docs/wireframes/mod-inventory.png)

### 诊断依赖问题

对每个问题，显示哪个 Mod 声明了该依赖、所需的版本以及检查器实际检测到的情况。用户可以从问题条目跳转到“Mods”页中声明该依赖的归档文件。界面应区分三种情况，即扫描完成且发现问题、结果不完整、检查失败。某个归档文件无法读取时，部分依赖要求可能无法验证。初版列出问题即可。如果服务器管理员需要了解更广泛的依赖关系，后续可以增加交互式依赖图。[mcpm 依赖检查](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/mcpm/docs/mods/check.md)

![依赖检查结果，包含文件无法读取的警告，选中的问题条目可跳转到声明该依赖的 Mod。](../docs/wireframes/dependency-check.png)

### 后续支持保存和切换 Mod 快照

更换整合包前，管理员可能需要保存当前状态，因此可以将快照管理作为第二个操作流程。分别显示基准快照和当前改动。切换前，展示目标服务器和目标快照，校验已保存的内容，并请用户确认切换会替换 `mods/` 下的全部文件。图示流程要求用户先保存当前改动，再继续操作。快照涵盖 `mods/` 下的文件，包括已禁用的 Mod 和非 JAR 文件。世界存档和服务器配置不在快照范围内。如果日常运维比回滚更重要，后续也可以优先支持查看服务器状态和近期日志。[mcpm 的 stash 行为](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/mcpm/docs/server/stash.md) · [mcpm 服务器命令](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/mcpm/docs/server/README.md)

![快照列表，标出了基准快照，当前选中的快照有待校验，界面同时提示有尚未保存的改动。](../docs/wireframes/mod-snapshots.png)

## 集成边界

桌面端通过 `kacco_exec::service::Executor` 调用带类型的 Kacco 操作。先接入工作区和服务器信息查询、`mod.list`，以及依赖图操作返回的问题列表。用一个小型 Rust 模块将操作结果转换为表格行、详情和进度信息。后端配置应与 CLI 使用相同的 `mcpm` 命名空间，确保两者都能识别已有工作区。对于 Remote 工作区，沿用现有执行器和 `kaccod` 的执行流程，并确保两端版本兼容。加载器规则、依赖检查和工作区编解码由后端负责。[操作注册表](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/kacco/src/operations/mod.rs) · [执行器](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/kacco-exec/src/service/mod.rs) · [应用命名空间](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/kacco/docs/README.md)

在 Tokio 后台任务中运行执行器并处理扫描事件。这样，界面在接收进度、部分结果和最终可能出现的错误时仍能响应用户操作。将每个任务与发起它的工作区关联，避免用户切换服务器后，上一台服务器的扫描结果才返回并显示在当前界面上。通过测试确认打开工作区和扫描都不会改动工作区文件。当前的服务器加载逻辑可能会在 `mods/` 目录缺失时创建该目录，与维护者商定只读操作的行为时也要考虑这种情况。[Mod 列表操作](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/kacco/src/operations/mods/list.rs) · [服务器加载器行为](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/mcpm/docs/server/basics.md#loader-capabilities)

## 桌面端技术选型

**预览版建议使用 `eframe` + `egui` + `egui_extras`。** 应用的核心控件是可滚动的数据表格。`TableBuilder` 支持固定表头、调整列宽，还可以只渲染可见行。你在 WinForms 和 WPF 中处理选中项、筛选条件和详情面板的经验都能直接用上。在 egui 中，每一帧都用 Rust 代码描述界面，应用状态保存在普通的 Rust 结构体中。网络和磁盘操作应放在绘制代码之外。文件夹选择器使用 `rfd`。[egui 与 eframe](https://github.com/emilk/egui) · [TableBuilder](https://docs.rs/egui_extras/latest/egui_extras/struct.TableBuilder.html) · [可见行](https://docs.rs/egui_extras/latest/egui_extras/struct.TableBody.html#method.rows) · [rfd](https://github.com/PolyMeilex/rfd)

| 技术栈 | 选用理由 |
| --- | --- |
| **egui** | 用一套 Rust 代码实现 Mod 列表和详情面板，选用 egui 最为直接。需要为键盘选择、焦点管理以及目标操作系统上的无障碍测试预留时间。[egui 无障碍支持](https://github.com/emilk/egui#accessibility) |
| **Slint** | 与你熟悉的 WPF 最为接近。通过声明式的 `.slint` 文件定义布局并绑定 Rust 模型，标准表格控件支持排序回调。如果将布局与 Rust 代码分开有助于维护界面，可以试试 Slint。还要结合后端许可证评估 Slint 的许可选项。[Slint Rust 文档](https://docs.rs/slint/latest/slint/) · [StandardTableView](https://docs.slint.dev/latest/docs/slint/reference/std-widgets/views/standardtableview/) · [Slint 许可方式](https://github.com/slint-ui/slint#license) |
| **Iced** | 如果希望全程使用 Rust，并在框架中显式处理消息、状态转换和异步任务，Iced 是个不错的选择。决定采用前，值得用它的表格试做键盘选择和扫描进度展示。[Iced 架构](https://github.com/iced-rs/iced) · [Task](https://docs.iced.rs/iced/struct.Task.html) · [Table](https://docs.iced.rs/iced/widget/fn.table.html) |
| **Tauri** | 如果你的目标之一是学习 Web 界面开发，或确实需要浏览器前端，可以选择 Tauri。先从 TypeScript、Vite 和原生 HTML/CSS 入手。系统 WebView 负责渲染界面并调用 Rust 命令。如果还要提供在线托管的浏览器版本，就需要另行提供服务端 API 和访问服务器所需的身份验证机制。[Tauri 进程模型](https://v2.tauri.app/concept/process-model/) · [Rust 命令](https://v2.tauri.app/develop/calling-rust/) · [各平台的准备工作](https://v2.tauri.app/start/prerequisites/) |
| **GPUI** | 如果你特别想学习 Zed 的渲染和组件模型，值得探索 GPUI。其文档指出，GPUI 仍在积极开发中，1.0 之前会频繁引入不兼容的变更。如果只能间歇性地投入开发，每次恢复工作时可能都要花时间维护代码。[GPUI 自述文件](https://github.com/zed-industries/zed/blob/main/crates/gpui/README.md) |

首次动手实现时，先在自己的桌面环境中用一个窗口试做 Mod 列表和详情面板。准备一份有代表性的 Mod 列表，涵盖重复的 ID、嵌套声明、已禁用的文件和一个无法读取的文件。检查键盘导航、滚动行为，以及筛选后能否保留选中项。然后让同一个界面接入一次真实的 Kacco 扫描。如果实现 egui 表格交互比实现界面的其余部分还费工夫，可以花一点时间用 Slint 做个对比。
