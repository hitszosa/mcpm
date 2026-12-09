//! Offline CLI regressions for unified multi-source validation, headers, `--force`, and non-TUI isolation.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

use kacco_lib::{
    local::cache::mods::ModsCacheDir,
    source::{
        FileHash, FileId, FileMatch, FileRef, FileSummary, MatchedFileRole, ProjectId, ProjectRef,
        SourceId,
    },
};

fn run_bin_raw(bin: &str, root: &Path, args: &[&str]) -> Output {
    let home = root.join("home");
    fs::create_dir_all(&home).unwrap();
    Command::new(bin)
        .env("HOME", &home)
        .args(["--log-level", "off"])
        .args(args)
        .current_dir(root)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn run_bin(bin: &str, root: &Path, args: &[&str]) -> Output {
    let home = root.join("home");
    fs::create_dir_all(&home).unwrap();
    let has_format = args.iter().any(|arg| {
        matches!(*arg, "--tui" | "--console" | "--tsv" | "--json" | "--format")
            || arg.starts_with("--format=")
    });
    let mut cmd = Command::new(bin);
    cmd.env("HOME", &home);
    if !has_format {
        cmd.arg("--tsv");
    }
    cmd.args(["--log-level", "off"])
        .args(args)
        .current_dir(root)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn seed_both_sources(cache: &ModsCacheDir, file: &Path) {
    let id = cache
        .import(file, kacco_lib::local::cache::CacheLinkPreference::Copy)
        .unwrap();
    let summary = FileSummary::read(file, Default::default()).unwrap();
    for (source, project, file_id) in [
        ("modrinth", "AANobbMI", "mr-file-1"),
        ("curseforge", "394468", "cf-file-1"),
    ] {
        cache
            .write_ident_info(
                id,
                &FileMatch {
                    reference: FileRef {
                        project: ProjectRef {
                            source: SourceId(source.into()),
                            id: ProjectId(project.into()),
                        },
                        id: FileId(file_id.into()),
                    },
                    filename: "fixture.jar".into(),
                    size: summary.size,
                    hashes: vec![FileHash::Sha1(summary.sha1.clone())],
                    role: MatchedFileRole::Primary,
                },
            )
            .unwrap();
    }
}

#[test]
fn duplicate_and_unselected_sources_fail_locally_without_emitting_headers() {
    let root = tempfile::tempdir().unwrap();
    let tools = env!("CARGO_BIN_EXE_mcpm-tools");

    let duplicate_search = run_bin(
        tools,
        root.path(),
        &[
            "mods",
            "source",
            "search",
            "sodium",
            "-H",
            "--source",
            "curseforge",
            "--source",
            "curseforge@SECRET-KEY",
        ],
    );
    assert!(!duplicate_search.status.success(), "{duplicate_search:?}");
    assert!(
        duplicate_search.stdout.is_empty(),
        "failed preflight must not emit headers: {:?}",
        String::from_utf8_lossy(&duplicate_search.stdout)
    );
    let stderr = String::from_utf8_lossy(&duplicate_search.stderr);
    assert!(stderr.contains("duplicate source"), "stderr={stderr}");
    assert!(
        !stderr.contains("SECRET-KEY"),
        "credentials must never leak: {stderr}"
    );

    let unselected_files = run_bin(
        tools,
        root.path(),
        &[
            "mods",
            "source",
            "files",
            "modrinth:sodium",
            "-H",
            "--source",
            "curseforge",
        ],
    );
    assert!(!unselected_files.status.success(), "{unselected_files:?}");
    assert!(unselected_files.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&unselected_files.stderr).contains("not in the selected sources")
    );

    let unselected_download = run_bin_raw(
        tools,
        root.path(),
        &[
            "mods",
            "source",
            "download",
            "modrinth:sodium",
            "--source",
            "curseforge",
        ],
    );
    assert!(
        !unselected_download.status.success(),
        "{unselected_download:?}"
    );
    assert!(unselected_download.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&unselected_download.stderr)
            .contains("not in the selected sources")
    );

    // `mods source download` no longer supports TSV or TSV column/header flags.
    for bin in [tools, env!("CARGO_BIN_EXE_mcpm")] {
        let tsv_rejected = run_bin_raw(
            bin,
            root.path(),
            &["mods", "source", "download", "--tsv", "sodium"],
        );
        assert_eq!(tsv_rejected.status.code(), Some(2), "{tsv_rejected:?}");
        assert!(tsv_rejected.stdout.is_empty());

        let header_rejected = run_bin_raw(
            bin,
            root.path(),
            &["mods", "source", "download", "-H", "sodium"],
        );
        assert_eq!(
            header_rejected.status.code(),
            Some(2),
            "{header_rejected:?}"
        );
        assert!(header_rejected.stdout.is_empty());
    }

    let missing_identify = run_bin(
        tools,
        root.path(),
        &["mods", "source", "identify", "-H", "missing.jar"],
    );
    assert!(!missing_identify.status.success(), "{missing_identify:?}");
    assert!(
        missing_identify.stdout.is_empty(),
        "failed identify must not emit orphan headers: {:?}",
        String::from_utf8_lossy(&missing_identify.stdout)
    );
}

#[test]
fn server_identify_rejects_empty_selection_and_non_tui_list_ignores_sources() {
    let root = tempfile::tempdir().unwrap();
    let server_bin = env!("CARGO_BIN_EXE_mcpm");
    let tools_bin = env!("CARGO_BIN_EXE_mcpm-tools");

    // Empty selection in `server mods source identify` must exit non-zero rather than printing a notice and succeeding.
    let empty_identify = run_bin(
        server_bin,
        root.path(),
        &["mods", "source", "identify", "-s", "."],
    );
    assert!(!empty_identify.status.success(), "{empty_identify:?}");
    assert!(empty_identify.stdout.is_empty());

    // Non-TUI `mods list` must ignore `--source` completely (never validate, build clients, or fail on invalid/duplicate specs).
    let mods_dir = root.path().join("mods");
    fs::create_dir_all(&mods_dir).unwrap();
    fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/complex-mod.jar"),
        mods_dir.join("complex-mod.jar"),
    )
    .unwrap();

    let raw_list = run_bin(
        tools_bin,
        root.path(),
        &[
            "mods", "list", "mods", "--source", "invalid", "--source", "invalid",
        ],
    );
    assert!(raw_list.status.success(), "{raw_list:?}");
    assert!(
        String::from_utf8_lossy(&raw_list.stdout).contains("complex-mod.jar"),
        "stdout={}",
        String::from_utf8_lossy(&raw_list.stdout)
    );

    let console_list = run_bin(
        tools_bin,
        root.path(),
        &[
            "mods",
            "list",
            "mods",
            "--console",
            "--width",
            "160",
            "--source",
            "curseforge",
            "--source",
            "curseforge@KEY",
        ],
    );
    assert!(console_list.status.success(), "{console_list:?}");
    assert!(
        String::from_utf8_lossy(&console_list.stdout).contains("complex-mod.jar"),
        "stdout={}",
        String::from_utf8_lossy(&console_list.stdout)
    );
}

#[test]
fn identify_defaults_to_multi_source_and_force_bypasses_cached_hits() {
    let root = tempfile::tempdir().unwrap();
    let tools = env!("CARGO_BIN_EXE_mcpm-tools");
    let mod_file = root.path().join("mod.jar");
    fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/complex-mod.jar"),
        &mod_file,
    )
    .unwrap();
    mcpm::init_layout();
    let cache = ModsCacheDir::initialize(root.path().join("cache")).unwrap();
    seed_both_sources(&cache, &mod_file);
    let cache_str = cache.path().to_str().unwrap();

    // Omitting --source queries default sources (modrinth, curseforge) in order and emits one -H header row.
    let multi = run_bin(
        tools,
        root.path(),
        &[
            "mods",
            "source",
            "identify",
            "mod.jar",
            "-H",
            "--cache-dir",
            cache_str,
        ],
    );
    assert!(multi.status.success(), "{multi:?}");
    let stdout = String::from_utf8_lossy(&multi.stdout);
    let lines: Vec<_> = stdout.lines().collect();
    assert_eq!(lines.len(), 3, "expected header + 2 source rows:\n{stdout}");
    assert!(lines[0].starts_with("index\tpath\tsource\t"));
    assert!(lines[1].contains("\tmodrinth\tAANobbMI\tmr-file-1\t"));
    assert!(lines[2].contains("\tcurseforge\t394468\tcf-file-1\t"));

    // Without -f, an empty direct API key still succeeds via cached hit.
    let cached = run_bin(
        tools,
        root.path(),
        &[
            "mods",
            "source",
            "identify",
            "mod.jar",
            "--source",
            "curseforge@",
            "--cache-dir",
            cache_str,
        ],
    );
    assert!(cached.status.success(), "{cached:?}");
    assert!(String::from_utf8_lossy(&cached.stdout).contains("cf-file-1"));

    // With -f/--force, cache hits are bypassed and client construction fails offline on the empty key.
    let forced = run_bin(
        tools,
        root.path(),
        &[
            "mods",
            "source",
            "identify",
            "mod.jar",
            "--source",
            "curseforge@",
            "-f",
            "--cache-dir",
            cache_str,
        ],
    );
    assert!(
        !forced.status.success(),
        "expected -f to bypass cache hit and fail client build: {forced:?}"
    );

    // `--json` emits the structured nested IdentifyReport object with hashes and empty stderr.
    let json_ok = run_bin_raw(
        tools,
        root.path(),
        &[
            "mods",
            "source",
            "identify",
            "--json",
            "mod.jar",
            "--cache-dir",
            cache_str,
        ],
    );
    assert!(json_ok.status.success(), "{json_ok:?}");
    assert!(
        json_ok.stderr.is_empty(),
        "expected 0-byte stderr in --json mode: {}",
        String::from_utf8_lossy(&json_ok.stderr)
    );
    let parsed: serde_json::Value =
        serde_json::from_slice(&json_ok.stdout).expect("valid identify JSON object");
    assert_eq!(parsed["summary"]["total"], 1);
    assert_eq!(parsed["summary"]["success"], 1);
    assert_eq!(parsed["diagnostics"], serde_json::json!([]));
    assert_eq!(parsed["items"][0]["query_status"], "success");
    assert_eq!(parsed["items"][0]["cache_coverage"], "all");
    assert_eq!(parsed["items"][0]["sources"][0]["source"], "modrinth");
    assert_eq!(parsed["items"][0]["sources"][0]["status"], "matched");
    assert_eq!(parsed["items"][0]["sources"][0]["origin"], "cache");
    assert_eq!(parsed["items"][0]["sources"][0]["project_id"], "AANobbMI");
    assert_eq!(parsed["items"][0]["sources"][0]["file_id"], "mr-file-1");
    assert!(
        !parsed["items"][0]["sources"][0]["hashes"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    // `--json` on missing file embeds ErrorJson on stdout, keeps stderr 0 bytes, and exits 1.
    let json_missing = run_bin_raw(
        tools,
        root.path(),
        &[
            "mods",
            "source",
            "identify",
            "--json",
            "missing.jar",
            "--cache-dir",
            cache_str,
        ],
    );
    assert_eq!(json_missing.status.code(), Some(1), "{json_missing:?}");
    assert!(
        json_missing.stderr.is_empty(),
        "expected 0-byte stderr on structured JSON failure: {}",
        String::from_utf8_lossy(&json_missing.stderr)
    );
    let missing_parsed: serde_json::Value =
        serde_json::from_slice(&json_missing.stdout).expect("valid identify failure JSON object");
    assert_eq!(missing_parsed["summary"]["preparation_failed"], 1);
    assert_eq!(missing_parsed["items"][0]["query_status"], serde_json::Value::Null);
    assert_eq!(missing_parsed["items"][0]["sources"], serde_json::json!([]));
    assert!(missing_parsed["items"][0]["error"]["message"].is_string());

    // `--console` when redirected emits Plain ANSI-free output.
    let plain_console = run_bin_raw(
        tools,
        root.path(),
        &[
            "mods",
            "source",
            "identify",
            "--console",
            "mod.jar",
            "--cache-dir",
            cache_str,
        ],
    );
    assert!(plain_console.status.success(), "{plain_console:?}");
    let plain_stdout = String::from_utf8_lossy(&plain_console.stdout);
    assert!(!plain_stdout.contains("\x1b["), "stdout={plain_stdout}");
    assert!(plain_stdout.contains("Project ID: AANobbMI"));
    assert!(plain_stdout.contains("Status: matched"));
}
