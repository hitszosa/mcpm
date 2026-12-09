//! Real CLI and parser coverage for composite archives and their list output.

use std::path::Path;
use std::process::Command;

use kacco_lib::local::{
    mcmod::{self, IdentificationErrorAction, ModEntry, ModMeta},
    modloader::ModLoaderKind,
};

/// Exercise the real clap dispatch, all three parsers, nested archives, and output.
#[test]
fn complex_mod_tree_and_output_match_reviewed_expectations() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let file = mcmod::open(
        ModEntry::new(fixtures.join("complex-mod.jar")).unwrap(),
        ModLoaderKind::ALL,
        &kacco_lib::local::runtime::RuntimeEnvironment::new().with_mods_cache(None),
        |_, _, _, _| IdentificationErrorAction::Abort,
    )
    .expect("failed to identify composite archive")
    .file;
    assert_eq!(file.metadata.len(), 3);
    for metadata in &file.metadata {
        let fml = matches!(metadata.loader, ModLoaderKind::Forge | ModLoaderKind::NeoForge);
        assert_eq!(metadata.mods.len(), if fml { 2 } else { 1 });
        assert_eq!(metadata.nested.len(), 3);
        assert_eq!(metadata.nested[1].meta.mods.len(), if fml { 3 } else { 1 });
        assert!(
            !metadata.nested[2].meta.has_mods(),
            "plain library must be retained without inventing mods"
        );
        assert_loader_tree(metadata, metadata.loader.as_str());
    }

    for (command, options, expected) in [
        (
            "list",
            &["--expanded", "-C", "IMFL"][..],
            include_str!("fixtures/complex-mod.list.txt"),
        ),
        (
            "list",
            &["--expanded", "--loader", "fabric", "-C", "IMFL"][..],
            include_str!("fixtures/complex-mod.list.fabric.txt"),
        ),
        (
            "list",
            &["--expanded", "--index-type", "tree", "-C", "INMFL"][..],
            include_str!("fixtures/complex-mod.list.tree.txt"),
        ),
        (
            "list",
            &[
                "--expanded",
                "--index-type",
                "tree",
                "--loader",
                "fabric",
                "-C",
                "INMFL",
            ][..],
            include_str!("fixtures/complex-mod.list.tree.fabric.txt"),
        ),
        (
            "list",
            &[
                "--expanded",
                "--index-type",
                "tree",
                "--loader",
                "neoforge",
                "-C",
                "INMFL",
            ][..],
            include_str!("fixtures/complex-mod.list.tree.neoforge.txt"),
        ),
    ] {
        let mut process = Command::new(env!("CARGO_BIN_EXE_mcpm-tools"));
        process.current_dir(&fixtures);
        process.arg("--tsv");
        let output = process
            .args(["mods", command, "complex-mod.jar", "--no-cache"])
            .args(options)
            .output()
            .expect("failed to run mcpm");
        let actual = String::from_utf8(output.stdout).expect("output must be UTF-8");
        assert!(
            output.status.success(),
            "{command}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(actual, expected, "{command}, options={options:?}");
    }
}

fn assert_loader_tree(metadata: &ModMeta, loader: &str) {
    assert_eq!(metadata.loader.as_str(), loader);
    for child in &metadata.nested {
        assert!(!child.path.starts_with('/'));
        assert!(!child.path.contains('!'));
        assert_loader_tree(&child.meta, loader);
    }
}

#[test]
fn mods_info_and_deps_enforce_non_tty_console_tsv_rejection_and_json_contract() {
    use std::process::Stdio;

    let bin = env!("CARGO_BIN_EXE_mcpm-tools");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let config_dir = tempfile::tempdir().unwrap();
    let frontend_dir = config_dir.path().join("frontend");
    std::fs::create_dir_all(&frontend_dir).unwrap();
    std::fs::write(
        frontend_dir.join("cli.toml"),
        "version = 1\n\n[output]\nnon_tty_format = \"json\"\n",
    )
    .unwrap();

    // 1. `mods info` non-TTY default stays Plain Console even when cli.toml sets non_tty_format=json.
    let info_plain = Command::new(bin)
        .current_dir(&fixtures)
        .env("MCPM_CONFIG_DIR", config_dir.path())
        .env_remove("MCPM_FORMAT")
        .args(["mods", "info", "complex-mod.jar", "--no-cache"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(info_plain.status.code(), Some(0), "{info_plain:?}");
    assert!(info_plain.stderr.is_empty());
    let actual = String::from_utf8(info_plain.stdout).unwrap();
    assert!(!actual.contains("\x1b["));
    let expected = include_str!("fixtures/complex-mod.info.txt");
    assert_eq!(
        actual,
        format!("{expected}\n0 fully cached · 0 partially cached · 1 total items\n")
    );

    // 2. `mods info --tsv` with no targets still fails early with UsageError (exit code 2).
    let info_tsv = Command::new(bin)
        .current_dir(&fixtures)
        .env("MCPM_CONFIG_DIR", config_dir.path())
        .env_remove("MCPM_FORMAT")
        .args(["mods", "info", "--tsv"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(info_tsv.status.code(), Some(2), "{info_tsv:?}");
    assert!(info_tsv.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&info_tsv.stderr).contains("does not support output format 'tsv'")
    );

    // 3. `mods info --json` partial failure folds diagnostics into ONE JsonErrorEnvelope line on stderr.
    let info_partial = Command::new(bin)
        .current_dir(&fixtures)
        .env("MCPM_CONFIG_DIR", config_dir.path())
        .env_remove("MCPM_FORMAT")
        .args([
            "mods",
            "info",
            "complex-mod.jar",
            "missing-a.jar",
            "missing-b.jar",
            "--no-cache",
            "--json",
        ])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(info_partial.status.code(), Some(1), "{info_partial:?}");
    let parsed_info: serde_json::Value = serde_json::from_slice(&info_partial.stdout).unwrap();
    assert_eq!(parsed_info.as_array().unwrap().len(), 1);
    let stderr_info = String::from_utf8(info_partial.stderr).unwrap();
    assert_eq!(
        stderr_info.lines().count(),
        1,
        "stderr must be a single JSON line: {stderr_info:?}"
    );
    let err_env: serde_json::Value = serde_json::from_str(stderr_info.trim()).unwrap();
    assert_eq!(err_env["error"]["branches"].as_array().unwrap().len(), 2);

    // 4. `mods deps --json` ignores `--path-style` and emits structured version_requirement AST + array source;
    //    `--tsv` supports optional `ordering` and `reason` columns.
    let deps_json = Command::new(bin)
        .current_dir(&fixtures)
        .env("MCPM_CONFIG_DIR", config_dir.path())
        .env_remove("MCPM_FORMAT")
        .args([
            "mods",
            "deps",
            "complex-mod.jar",
            "--no-cache",
            "--path-style",
            "inner",
            "--json",
        ])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(deps_json.status.code(), Some(0), "{deps_json:?}");
    assert!(deps_json.stderr.is_empty());
    let deps_arr: serde_json::Value = serde_json::from_slice(&deps_json.stdout).unwrap();
    let nested_dep = deps_arr
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["modid"] == "omnibus_nested")
        .expect("nested dep row should exist");
    assert_eq!(nested_dep["filename"], "complex-mod.jar");
    assert_eq!(nested_dep["name"], "Nested Module");
    assert_eq!(
        nested_dep["source"],
        serde_json::json!(["META-INF/jars/child.jar"])
    );
    assert_eq!(nested_dep["version_requirement"]["type"], "compare");

    let deps_tsv = Command::new(bin)
        .current_dir(&fixtures)
        .env("MCPM_CONFIG_DIR", config_dir.path())
        .env_remove("MCPM_FORMAT")
        .args([
            "mods",
            "deps",
            "complex-mod.jar",
            "--no-cache",
            "--tsv",
            "-H",
            "--columns",
            "modid,dep_kind,dep_modid,ordering,reason",
        ])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(deps_tsv.status.code(), Some(0), "{deps_tsv:?}");
    let deps_tsv_str = String::from_utf8(deps_tsv.stdout).unwrap();
    assert!(deps_tsv_str.starts_with("modid\tdep_kind\tdep_modid\tordering\treason\n"));
    assert!(deps_tsv_str.contains("omnibus\toptional\tclient_api\tafter_target\toptional client integration"));
}
