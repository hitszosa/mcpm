# Download source conventions

- Download sources only translate URLs. They do not interpret metadata, select versions, or install files; the shared download layer does not require capability registration by component.
- A shared download flow owns source ordering, requests, fallback, and file verification. Callers must not duplicate this logic.
- Each download target (such as authlib-injector, Minecraft, or Forge) has a dedicated, unified API that owns upstream request URLs, protocol path construction, metadata encoding and decoding, metadata validation, and field semantics. Reuse existing parsers.
- Callers use only the API's typed operations and data. They must not hardcode request URLs, construct protocol paths, or parse metadata independently.
- Raw responses, JSON values, and protocol DTOs remain private to the wrapper. Do not expose interfaces that let callers bypass it to retain, read, or interpret raw data.
- When the API lacks required information, extend it rather than adding another parsing entry point or exposing raw data. The wrapper also interprets download URLs embedded in responses before passing them to the shared download flow.
- URL translation applies only to protocol-compatible mirrors. Version catalogs with incompatible mirror response formats are adapted through optional `Catalog` composition executed by the shared query flow, without mixing format adaptation into URL translation or performing HTTP I/O inside `DownloadSource` / `Catalog`.

## API and examples

- `download::DownloadSource` translates addresses, optionally exports `static_forwarding() -> Result<Option<StaticForwarding>>` (`Direct` pass-through or ordered non-empty `Tables(Vec<MappingTable>)` without overloading empty tables), and optionally returns `catalog() -> Option<&dyn Catalog>` for mirror-specific catalog protocols. `sources::MappedSource` supports custom directory-prefix mappings plus `with_catalog(Arc<dyn Catalog>)` composition, matching the host, port, and path boundary. Mirror URLs are restored only when the original is unambiguous; shared Maven paths do not imply a particular upstream.
- `download::catalog::{Catalog, CatalogEndpoint}` is a pure descriptive catalog contract (target `Url` + pure byte decoder, no I/O) producing normalized version list models for Minecraft, authlib-injector, Forge, NeoForge, Fabric, and server cores (Paper, Purpur, Folia, Leaves via optional `core_versions`, `core_builds`, `purpur_builds`, and `purpur_build_detail`). Raw upstream JSON/XML DTOs stay private inside their owning target wrappers and catalog implementations.
- `download::config` owns pure TOML/endpoint schemas (`DownloadConfig`, `OfficialEndpoints`, `MirrorsConfig`) without referencing concrete `sources::*` implementations. `OfficialEndpoints` includes canonical server core API bases (`papermc_fill_api`, `purpur_api`, `leaves_api`). `sources::OfficialCatalog` wires `OfficialEndpoints` to each target wrapper's single canonical upstream decoder (`OfficialSource::catalog()` returns it); `sources::BmclapiCatalog` overrides BMCLAPI's Forge and NeoForge JSON endpoints (`/forge/minecraft/{mc}`, `/forge/promos`, and `/neoforge/list/{mc}`), while all other methods return `Ok(None)` so `bmclapi()` translates official URLs through its prefix table and reuses official decoders.
- `DownloadConfig` uses the existing `Codec` for TOML. `sources::downloader` assembles the built-in `bmclapi` and `official` sources. Defaults try BMCLAPI before upstream; an explicit list replaces defaults completely. An empty list disables network downloads; no source is appended implicitly.
- `Downloader` tries deduplicated addresses in order. Network, metadata decoding, and verification failures allow fallback; local file errors stop immediately. `Downloader::query_catalog_with_progress` resolves each source's catalog override or translated official endpoint, decodes it, and runs target selection inside the same attempt so lagging mirrors fall back automatically. Parent directories must exist. Files are published after verification without overwriting existing destinations. Dropping the future cancels the operation.
- `download::authlib_injector::{latest, build}` returns a fixed `Release`. Use `Release::download_to` to download it; fallback never selects another version. Raw responses and protocol types are private.
- `download::mojang::resolve_server` resolves an exact ID, `latest`, or `latest-snapshot` to a fixed vanilla server artifact. The catalog, version JSON, and JAR follow the caller's source order; JARs are verified against upstream SHA1 and size. `download::eula::fetch` fetches the official page live and returns its first twenty nonempty body lines, heading structure, and remaining line count without caching or embedding the EULA.
- `download::core::{resolve, resolve_with_progress}` resolves Paper, Purpur, Folia, and Leaves builds (`CoreKind`) to a fixed `CoreRelease` whose sole `Codec` preserves the resolved artifact across confirmation without re-querying catalogs. `download::core::vanilla_patch_request` normalizes Paperclip's embedded vanilla URL through `Downloader::original_url` so configured mirrors apply with SHA-256 verification.
- `download::ChecksumAlgorithm` supports `Sha1`, `Sha256`, `Sha512`, and `Md5`. `ChecksumAlgorithm::Md5` exists solely for official upstream core APIs that only publish MD5 build digests (Purpur v2); third-party `source` uploads (mods and plugins) continue to require `SHA-1`, `SHA-256`, or `SHA-512`.
- Mojang `ServerRelease` retains the catalog's original `releaseTime`, not the metadata modification `time`. Its sole Codec carries the same fixed artifact across EULA confirmation without reselecting latest or exposing upstream JSON for caller-side interpretation.
- The CLI's shared `SourceArgs` exports `--source` and `--source-timeout CONNECT[:READ]` as per-invocation `DownloadOverrides` (or an explicit `DownloadConfig`). Explicit sources replace defaults; CONNECT alone derives READ as three times CONNECT. When `download_config` is omitted, `new` and `add-loader` send `DownloadOverrides` to the Host, which resolves the effective `DownloadConfig` from its `BackendConfig` and freezes it into the prepared payload across confirmation.
- `Downloader::download_to_with_progress`, `authlib_injector::latest_with_progress` and `Release::download_to_with_progress` report typed events through synchronous callbacks without text output or UI dependencies. Request events distinguish metadata from files and identify the actual source. Each attempt resets byte counters; totals prefer protocol expectations over HTTP size hints. Size hints never replace digest verification.
- Observers must return promptly. Observer failures stop the operation without remote fallback. Failure-notification errors retain the original request error too. Completion follows successful metadata decoding or verified file publication; notification failure does not roll back published files. Dropping the future still cancels the operation.
- Server launch reuses this API through `local::mc::server::authlib_injector`, which owns local metadata, verification and replacement. The shared download layer has no server dependency. Launch lazily constructs the default source downloader; automatic global download configuration loading and cache integration remain unconnected. Callers must enable Tokio I/O and time drivers.

Run from `mcpm-lib`:

```sh
# Inspect a release; add a destination to download the selected build
cargo run --example download_authlib_injector -- latest
cargo run --example download_authlib_injector -- 56 ./authlib-injector.jar
```

An optional configuration file path may follow the destination. Pass `-` as the destination to inspect metadata without downloading. The configuration file uses this TOML format:

```toml
sources = ["bmclapi", "official"]
connect_timeout_seconds = 10
read_timeout_seconds = 30
```

[简体中文](../../docs-zh/conventions/download-source.md)
