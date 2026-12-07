# 下载源约定

- 下载源只负责 URL 地址翻译并可声明展示名称与版权提示，不解释元数据，不负责版本选择或安装；公共下载层不要求按 component 注册能力。
- `kacco-lib` 内所有出站 HTTP 请求（包括文件/元数据下载与 Mod 平台 API）统一经唯一出口 `download::http::MirrorHttp::send` 发出。
- 下载源顺序、请求执行、失败回退及文件校验由统一下载流程处理，不散落在调用方。
- 每类下载对象（如 authlib-injector、Minecraft、Forge）由独立的统一入口封装。官方请求地址、路径拼接、元数据编解码、校验及字段含义均由该入口维护；已有解析逻辑必须复用。
- 调用方只使用封装提供的类型化接口和数据，不在外部硬编码请求地址、拼接协议路径或重复解析元数据。
- 原始响应、JSON Value、协议 DTO 等 raw 数据保持封装内部私有，不提供绕过封装直接持有、读取或解释 raw 的接口。
- 封装提供的信息不足时，扩展原入口，不另建解析入口或透传 raw。响应中包含的下载地址也由该入口解释，再交给统一下载流程。
- URL 翻译仅适用于协议兼容的镜像；响应格式不同的版本目录接口通过可选的 `Catalog` 组合适配并由统一查询流程执行，不污染地址翻译层，也不在 `DownloadSource` / `Catalog` 内执行 HTTP I/O。

## 接口与示例

- `download::DownloadSource` 负责地址翻译，可选提供 `display_name() -> Option<&str>` 与 `copyright() -> Option<&kacco_rich::Rich>` 声明镜像归属与版权提示，可选导出 `static_forwarding() -> Result<Option<StaticForwarding>>`（显式区分直连 `Direct` 与有序非空前缀表 `Tables(Vec<MappingTable>)`，不以空表充当魔术值），并可选提供 `catalog() -> Option<&dyn Catalog>` 声明镜像专属目录协议；`sources::MappedSource` 支持自定义目录前缀映射、`with_metadata(display_name, copyright)` 以及 `with_catalog(Arc<dyn Catalog>)`，按域名、端口和路径边界匹配。仅在原地址唯一时还原镜像地址，不猜测共用 Maven 路径的上游。
- `download::http::MirrorHttp` 是 `kacco-lib` 内唯一持有 `reqwest::Client` 的模块。所有出站请求统一通过 `MirrorHttp::send(source, OutboundRequest)` 发送：
  - 通过 `http::validate_http_url` 统一校验 HTTP(S) URL；
  - 执行架构级敏感头硬隔离：`sensitive_headers`（如 CurseForge 的 `x-api-key`）**仅**在 `source.static_forwarding()` 返回 `Some(StaticForwarding::Direct)` 时附加并标记为敏感值，任何非直连镜像在底层静默剥离；
  - 当 `source.copyright()` 非空时，在单个 `MirrorHttp` 实例内按 `source.id()` 首次命中触发可选 `MirrorObserver` 上报 `MirrorUsage`，未命中的镜像绝不误报；
  - 暴露 `MirrorHttp::direct_source()` 供无镜像链的单端点直连场景使用，并统一提供 `http::finish_attempts` 聚合 `CombinedError`。
- `download::catalog::{Catalog, CatalogEndpoint}` 为纯描述型目录契约（目标 `Url` + 纯解码函数，不做 I/O），统一输出 Minecraft、authlib-injector、Forge、NeoForge、Fabric 以及服务端核心（Paper、Purpur、Folia、Leaves，通过可选方法 `core_versions`、`core_builds`、`purpur_builds`、`purpur_build_detail`）的标准版本列表模型；原始上游 JSON/XML DTO 私有封装在各自目标模块与 `Catalog` 实现内。
- `download::config` 仅承载纯配置与端点结构（`DownloadConfig`、`DownloadPolicyConfig` v2、`OfficialEndpoints`、`MirrorsConfig` v2），不反向引用具体 `sources::*` 实现：
  - `download.toml`（`version = 2`）在 `[policy]` 下定义 `mirrors`（兼容 `sources` 别名）、`connect_timeout`、`read_timeout` 与 `user_agent`；
  - `mirrors.toml`（`version = 2`）在 `[official]` 下统一收纳 Mojang、Forge、NeoForge、Fabric、authlib-injector、Paper/Purpur/Leaves 以及 Mod 平台官方基址（`modrinth_api`、`modrinth_project_url`、`curseforge_api`、`curseforge_proxy_api`、`curseforge_proxy_redirect_workaround`），在 `[mirrors.<id>]` 下定义可选 `name`、`root`、富文本标记 `copyright`、`catalog` 与 `mappings`。内置 `bmclapi` 与 `mcim` 默认附带名称与富文本版权声明；
  - `sources::OfficialCatalog` 将 `OfficialEndpoints` 连接到各目标模块唯一的官方解码器（`OfficialSource::catalog()` 返回它）；`sources::BmclapiCatalog` 覆写 Forge 与 NeoForge 专属 JSON 接口（`/forge/minecraft/{mc}`、`/forge/promos` 与 `/neoforge/list/{mc}`），其余目录返回 `Ok(None)` 自动经 `bmclapi()` 前缀表翻译并复用官方解码器。
- `DownloadConfig` 通过现有 `Codec` 统一读写 TOML；`sources::resolve_sources`、`sources::downloader` 与 `sources::downloader_with_observer` 装配内置 `bmclapi`、`mcim`、`official` 及自定义镜像。默认顺序为 `bmclapi`、`mcim`、`official`（未命中的域名静默跳过，不产生网络 I/O：普通 Minecraft 与加载器走 `bmclapi -> official`，Modrinth/CurseForge 的 API 与文件下载走 `mcim -> official`）；显式列表完整替换默认值，空列表禁用网络下载，不暗中追加来源。
- `Downloader` 持有共享的 `Arc<MirrorHttp>`（`Downloader::http()`），Mod 平台源（`ModrinthSource::from_downloader` / `from_endpoints` 与 `CurseForgeSource::from_downloader` / `from_endpoints`）可直接复用其连接池、超时、UA、镜像链与版权去重状态。`Downloader` 按顺序请求并去重地址；网络、元数据解析或校验失败可切源，本地文件错误立即返回。`Downloader::query_catalog_with_progress` 在单次源尝试内依次执行目录覆写/翻译、解码与目标版本选择，镜像滞后找不到目标版本时自动切源。目标父目录须存在，校验通过后发布文件，除非显式要求覆盖否则不覆盖已有目标；取消可通过丢弃 future 实现。
- `download::authlib_injector::{latest, build}` 返回固定的 `Release`；调用 `Release::download_to` 下载，切源不重新选择版本。原始响应和协议类型均不公开。
- `download::mojang::resolve_server` 按精确 ID、`latest` 或 `latest-snapshot` 解析确定的原版服务端下载对象；目录、版本 JSON 和 JAR 均遵循调用方的源顺序，JAR 按上游 SHA1 和大小校验。`download::eula::fetch` 实时获取官方网页，返回前 20 个非空正文行、标题结构和剩余行数，不缓存或内嵌 EULA。
- `download::core::{resolve, resolve_with_progress}` 将 Paper、Purpur、Folia、Leaves（`CoreKind`）构建解析为固定的 `CoreRelease`，其唯一 `Codec` 在确认前后保持同一工件，不重新查询目录；`download::core::vanilla_patch_request` 通过 `Downloader::original_url` 归一化 Paperclip 内嵌的原版地址，以便按已配置镜像下载并执行 SHA-256 校验。
- `download::ChecksumAlgorithm` 支持 `Sha1`、`Sha256`、`Sha512` 与 `Md5`。`ChecksumAlgorithm::Md5` 仅限仅提供 MD5 构建摘要的官方上游核心 API（Purpur v2）使用；`source` 中的第三方模组/插件上传物仍严格要求 `SHA-1`、`SHA-256` 或 `SHA-512`。
- Mojang `ServerRelease` 保留 catalog 的 `releaseTime`，不使用元数据修改时间 `time`。它的唯一 `Codec` 支持在确认前后传递同一个固定 artifact，不重新解析 latest，也不在调用方解释上游原始 JSON。
- `Downloader::download_to_with_progress`、`authlib_injector::latest_with_progress` 和 `Release::download_to_with_progress` 通过同步回调报告类型化事件；不输出文字、不依赖 UI。请求事件区分元数据与文件，报告实际来源；每次尝试重置字节计数。总大小优先使用协议期望，其次 HTTP 大小提示；大小提示不替代摘要验证。
- 回调必须快速返回；回调失败终止操作，不作为远端错误回退。失败通知本身出错时同时保留原请求错误；完成通知只在元数据解析或文件验证发布成功后发送，通知失败不会回滚已发布文件。取消仍由丢弃 future 实现。
- 托管 Minecraft 服务端与 Velocity 节点启动通过 `local::managed::authlib_injector` 复用此 API；该模块拥有本地 meta、验证及替换，通用下载层不依赖具体工作区。调用方运行 Tokio 时须启用 I/O 和时间驱动。

在 `kacco-lib` 目录运行：

```sh
# 查询版本；增加目标路径则下载该构建
cargo run --example download_authlib_injector -- latest
cargo run --example download_authlib_injector -- 56 ./authlib-injector.jar
```

目标路径后可选传入配置文件路径。用 `-` 代替目标路径时仅查询，不下载。配置文件使用以下 TOML 格式：

```toml
mirrors = ["bmclapi", "mcim", "official"]
connect_timeout_seconds = 10
read_timeout_seconds = 30
```

[English](../../docs/conventions/download-source.md)
