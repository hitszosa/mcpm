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

fn run_bin(bin: &str, root: &Path, args: &[&str]) -> Output {
    let home = root.join("home");
    fs::create_dir_all(&home).unwrap();
    Command::new(bin)
        .env("HOME", &home)
        .args(["--raw", "--log-level", "off"])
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

    let unselected_download = run_bin(
        tools,
        root.path(),
        &[
            "mods",
            "source",
            "download",
            "modrinth:sodium",
            "-H",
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

    let no_ui_list = run_bin(
        tools_bin,
        root.path(),
        &[
            "mods",
            "list",
            "mods",
            "--no-ui",
            "--source",
            "curseforge",
            "--source",
            "curseforge@KEY",
        ],
    );
    assert!(no_ui_list.status.success(), "{no_ui_list:?}");
    assert!(String::from_utf8_lossy(&no_ui_list.stdout).contains("complex-mod.jar"));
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
}
