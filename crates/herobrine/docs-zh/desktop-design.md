# Herobrine 桌面端设计提案

[English](../docs/desktop-design.md)

Herobrine 是 mcpm 工作区中的桌面前端，位于 `crates/herobrine`，目前尚未实现。首个预览版将使用 **Iced** 打开已有的 mcpm 服务器工作区、列出已安装的 Mod，并帮助管理员排查依赖问题。

桌面端维护者已在另一个项目中使用 Iced，可以沿用熟悉的开发方式，降低实现成本。Kacco 已经提供了 Rust 后端。借助 Iced 的消息机制，Herobrine 可以将界面交互和后端调用分开处理，无需在 Kacco 中引入界面类型。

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

## Iced 界面设计

`view` 根据当前状态绘制工作区标题栏、Mod 表格、详情面板和底部状态栏。控件发出 `Message`，由 `update` 更新状态。筛选、排序和键盘选择只影响本地界面。使用归档文件标识记录选中项，确保排序后详情面板仍显示同一个文件。

以“重新扫描”为例，用户点击按钮后，`update` 记录当前工作区和新的扫描编号，并返回一个 `Task`。Herobrine 的适配模块调用 Kacco，将扫描进度、部分结果和最终结果传回界面。每条消息都带有工作区和扫描编号。只有两者都与当前扫描匹配时，`update` 才应用结果。这样，即使用户在同一工作区连续发起两次扫描，第一次扫描也不会覆盖第二次的结果。

先用测试数据在一个窗口中实现 Mod 表格和详情面板。覆盖重复的 Mod ID、嵌套声明、已禁用的文件和无法读取的文件。验证方向键导航、滚动时表头固定，以及筛选和排序后选中项保持不变。再模拟切换工作区和连续扫描时旧结果延迟返回的情况。最后接入一次真实的 Kacco 扫描，并用 RFD 实现文件夹选择器。

[Iced 架构](https://github.com/iced-rs/iced) · [Task](https://docs.iced.rs/iced/struct.Task.html) · [Table](https://docs.iced.rs/iced/widget/fn.table.html) · [rfd](https://github.com/PolyMeilex/rfd)

## 集成边界

桌面端通过 `kacco_exec::service::Executor` 调用带类型的 Kacco 操作。先接入工作区和服务器信息查询、`mod.list`，以及依赖图操作返回的问题列表。用一个小型 Rust 模块将操作结果转换为表格行、详情和进度信息。后端配置应与 CLI 使用相同的 `mcpm` 命名空间，确保两者都能识别已有工作区。对于 Remote 工作区，沿用现有执行器和 `kaccod` 的执行流程，并确保两端版本兼容。加载器规则、依赖检查和工作区编解码由后端负责。[操作注册表](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/kacco/src/operations/mod.rs) · [执行器](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/kacco-exec/src/service/mod.rs) · [应用命名空间](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/kacco/docs/README.md)

在 Tokio 后台任务中运行执行器并处理扫描事件。这样，界面在接收进度、部分结果和最终可能出现的错误时仍能响应用户操作。将每个任务与发起它的工作区关联，避免用户切换服务器后，上一台服务器的扫描结果才返回并显示在当前界面上。通过测试确认打开工作区和扫描都不会改动工作区文件。当前的服务器加载逻辑可能会在 `mods/` 目录缺失时创建该目录，与维护者商定只读操作的行为时也要考虑这种情况。[Mod 列表操作](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/kacco/src/operations/mods/list.rs) · [服务器加载器行为](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/mcpm/docs/server/basics.md#loader-capabilities)

## 附录：最初的仓库与协作方案

以下内容保留了 Herobrine 加入 mcpm 工作区之前的讨论。仓库布局、版本和许可证信息均反映当时的情况。

上游仓库由 HITSZ Open Source Association 公开托管。你本地的 `../mcpm` 停留在 `dd47cf9`，仍使用 `mcpm-backend`。上游公开的 `main` 分支在 `0bf54f1` 版本中使用 `kacco` 定义带类型的操作，由 `kacco-exec` 负责本地和远程执行，并通过 `kaccod` 支持基于 SSH 的执行。Herobrine 的 Cargo 包描述中也已提到 Kacco。建议以上游较新的架构为集成基准。[上游仓库](https://github.com/hitszosa/mcpm) · [HITSZ Open Source Association](https://github.com/hitszosa) · [上游工作区（0bf54f1）](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/Cargo.toml) · [后端操作](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/crates/kacco/docs/README.md)

| 方案 | 优点 | 适用时机与做法 |
| --- | --- | --- |
| **Herobrine 使用独立仓库** | 你可以自行决定何时评审上游变更、更新依赖和发布版本。将各个 Kacco crate 固定到同一个经过测试的 Git 提交，并在 Herobrine 引入依赖后提交 `Cargo.lock`。 | 建议从这个方案起步。每次更新上游版本时，单独提交一个小型 PR，并在其中验证桌面端的操作流程。[Cargo 的 Git 依赖](https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html#specifying-dependencies-from-git-repositories) |
| **Herobrine 加入 mcpm 工作区** | 一个 PR 就能同时修改后端操作和两个前端。共用的 CI 可以在引入不兼容的 API 变更时及时发现问题。 | 预览版发布后，如果修复问题经常需要跨仓库改动，可以重新考虑这个方案。为 Herobrine 设置独立的 crate、桌面端 CI 任务和发布周期。约定由谁评审桌面端改动，以及共享操作变更时由谁同步更新桌面端。[Cargo 工作区](https://doc.rust-lang.org/cargo/reference/workspaces.html) |

协作初期，可以先通过 fork 向上游提交后端 PR。如果桌面端要迁入上游，可以向维护者了解哪位仓库管理员能授予仓库级访问权限，以及组织政策是否允许这样做。GitHub 支持邀请组织以外的人员作为仓库协作者。如果双方都希望自动发出评审请求，等你获得写入权限后，可以通过 `CODEOWNERS` 指定桌面端负责人。[通过 fork 参与 GitHub 项目](https://docs.github.com/en/get-started/exploring-projects-on-github/contributing-to-a-project) · [外部协作者](https://docs.github.com/en/organizations/managing-user-access-to-your-organizations-repositories/managing-outside-collaborators/adding-outside-collaborators-to-repositories-in-your-organization) · [代码所有者](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/about-code-owners)

与维护者商定桌面端首批要用的少量操作，以及这些操作发生变更时在哪里通知对方。维护者可以继续发布 CLI 功能，你则可以每次完成一个便于评审的桌面端操作流程。固定依赖版本后，每次恢复开发时都有一个已验证可用的版本，也可以等有时间时再评审后端变更。

原方案中，Herobrine 声明使用 Apache-2.0 许可证，上游采用 GPLv3。如果要分发链接了 GPLv3 后端的 Herobrine 二进制文件，应计划按 GPLv3 条款分发组合作品，并提供相应的源代码。Apache-2.0 允许按这一方式与 GPLv3 兼容使用。发布链接了后端的构建产物前，双方应就许可证和相关声明达成一致。[上游许可证](https://github.com/hitszosa/mcpm/blob/0bf54f10444348c5f3d873a69c14a0c0e6ab1781/LICENSE) · [Apache 软件基金会关于 GPL 兼容性的说明](https://www.apache.org/licenses/GPL-compatibility.html)
