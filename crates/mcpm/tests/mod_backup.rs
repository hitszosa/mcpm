//! Contract and multi-target continuation tests for `mcpm-tools mods backup`.

use std::{
    fs,
    io::Write,
    num::NonZeroUsize,
    path::Path,
    process::{Command, Output, Stdio},
};

use kacco_lib::local::{
    cache::{CacheLinkPreference, mods::ModsCacheDir},
    mcmod::backup::{self, CreateOptions, CreateStorage},
};
use serde_json::Value;

fn run_raw(root: &Path, args: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_mcpm-tools"))
        .args(["--log-level", "off"])
        .args(args)
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn run_tsv(root: &Path, operation: &str, paths: &[&str], input: &str) -> Output {
    let mut args = vec!["--tsv", "mods", "backup", operation, "--headers"];
    args.extend_from_slice(paths);
    run_raw(root, &args, input)
}

#[test]
fn arguments_and_literal_stdin_paths_verify_all_backups_after_a_failure() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    fs::create_dir(&source).unwrap();
    fs::write(
        source.join("file.jar"),
        b"not a zip; verification must not unpack this file",
    )
    .unwrap();
    mcpm::init_layout();
    let cache = ModsCacheDir::initialize(root.path().join("cache")).unwrap();
    let valid = root.path().join("valid backup");
    let created = backup::create(
        &source,
        &valid,
        &kacco_lib::local::runtime::RuntimeEnvironment::new().with_backup_cache(
            kacco_lib::local::cache::mods::ModsCacheSelection::Directory {
                path: cache.path().to_owned(),
            },
        ),
        CreateOptions {
            storage: CreateStorage::Full(CacheLinkPreference::Copy),
            parallelism: NonZeroUsize::new(2).unwrap(),
        },
        |_| Ok(()),
    )
    .unwrap();
    for file in created.manifest().files() {
        cache.remove(&file.blake3()).unwrap();
    }

    // Default 5-column TSV preserves input order and continues after failure.
    let output = run_tsv(
        root.path(),
        "verify",
        &["missing-backup"],
        "\nvalid backup\nvalid backup\n",
    );
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8(output.stdout).unwrap();
    let rows: Vec<Vec<_>> = stdout
        .lines()
        .map(|line| line.split('\t').collect())
        .collect();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0], ["backup", "status", "files", "size", "checksum"]);
    assert_eq!(rows[1], ["missing-backup", "invalid", "", "", ""]);
    assert_eq!(rows[2][1], "valid");
    assert_eq!(rows[2][2], "1");
    assert_eq!(rows[2][4], created.manifest().checksum().to_string());
    assert_eq!(
        fs::read(valid.join("data/file.jar")).unwrap(),
        fs::read(source.join("file.jar")).unwrap()
    );

    // Extended TSV columns (`manifest_size`, `error`) populate properly.
    let ext = run_raw(
        root.path(),
        &[
            "--tsv",
            "mods",
            "backup",
            "verify",
            "-H",
            "--columns",
            "backup,status,manifest_size,error",
            "missing-backup",
            "valid backup",
        ],
        "",
    );
    assert_eq!(ext.status.code(), Some(1));
    let ext_stdout = String::from_utf8(ext.stdout).unwrap();
    let ext_rows: Vec<Vec<_>> = ext_stdout
        .lines()
        .map(|line| line.split('\t').collect())
        .collect();
    assert_eq!(ext_rows[0], ["backup", "status", "manifest_size", "error"]);
    assert_eq!(ext_rows[1][1], "invalid");
    assert_eq!(ext_rows[1][2], "");
    assert!(!ext_rows[1][3].is_empty());
    assert_eq!(ext_rows[2][1], "valid");
    assert!(!ext_rows[2][2].is_empty());
    assert_eq!(ext_rows[2][3], "");

    // JSON top-level Array embeds structured ErrorJson, keeps stderr empty, and exits 1.
    let json_out = run_raw(
        root.path(),
        &["--json", "mods", "backup", "verify", "missing-backup"],
        "valid backup\n",
    );
    assert_eq!(json_out.status.code(), Some(1));
    assert!(
        json_out.stderr.is_empty(),
        "expected 0-byte stderr in JSON mode, got: {}",
        String::from_utf8_lossy(&json_out.stderr)
    );
    let parsed: Value = serde_json::from_slice(&json_out.stdout).unwrap();
    let items = parsed.as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["status"], "invalid");
    assert!(items[0]["files"].is_null());
    assert!(items[0]["error"]["message"].is_string());
    assert!(items[0]["error"]["causes"].is_array());
    assert_eq!(items[1]["status"], "valid");
    assert_eq!(items[1]["file_count"], 1);
    assert!(items[1]["manifest_size"].as_u64().unwrap() > 0);
    assert_eq!(items[1]["files"].as_array().unwrap().len(), 1);
    assert!(items[1]["error"].is_null());

    let valid_output = run_tsv(root.path(), "verify", &[], "valid backup\n");
    assert!(valid_output.status.success());
    assert!(valid_output.stderr.is_empty());

    // Empty input returns exit code 2 (UsageError).
    assert_eq!(run_tsv(root.path(), "verify", &[], "\n").status.code(), Some(2));
    backup::delete(&valid).unwrap();
}

#[test]
fn deletion_uses_console_and_json_only_and_continues_after_refused_directory() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("file.jar"), b"cached content").unwrap();
    mcpm::init_layout();
    let cache = ModsCacheDir::initialize(root.path().join("cache")).unwrap();
    let options = CreateOptions {
        storage: CreateStorage::Full(CacheLinkPreference::HardLink),
        parallelism: NonZeroUsize::new(2).unwrap(),
    };
    let create_named = |name: &str| {
        backup::create(
            &source,
            &root.path().join(name),
            &kacco_lib::local::runtime::RuntimeEnvironment::new().with_backup_cache(
                kacco_lib::local::cache::mods::ModsCacheSelection::Directory {
                    path: cache.path().to_owned(),
                },
            ),
            options,
            |_| Ok(()),
        )
        .unwrap();
    };
    create_named("first backup");
    create_named("second backup");

    // TSV mode and TSV flags are rejected with exit code 2.
    assert_eq!(
        run_raw(root.path(), &["--tsv", "mods", "backup", "delete", "source"], "")
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        run_raw(root.path(), &["mods", "backup", "delete", "-H", "source"], "")
            .status
            .code(),
        Some(2)
    );

    // Non-TTY default is plain uncolored Console without leading blank line.
    let output = run_raw(
        root.path(),
        &["mods", "backup", "delete", "source", "first backup"],
        "\nfirst backup\nsecond backup\nsecond backup\n",
    );
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(!stdout.contains('\x1b'));
    assert_eq!(
        stdout,
        "Backup: source\n  The backup could not be deleted.\n\nBackup: first backup\n  The backup was deleted successfully.\n\nBackup: second backup\n  The backup was deleted successfully.\n"
    );
    assert_eq!(
        fs::read(source.join("file.jar")).unwrap(),
        b"cached content"
    );
    assert!(!root.path().join("first backup").exists());
    assert!(!root.path().join("second backup").exists());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("caused by:"));

    // JSON mode embeds structured ErrorJson, keeps stderr empty on partial failure, and exits 1.
    create_named("json backup");
    let json_out = run_raw(
        root.path(),
        &["--json", "mods", "backup", "delete", "source"],
        "json backup\n",
    );
    assert_eq!(json_out.status.code(), Some(1));
    assert!(
        json_out.stderr.is_empty(),
        "expected 0-byte stderr in JSON mode, got: {}",
        String::from_utf8_lossy(&json_out.stderr)
    );
    let parsed: Value = serde_json::from_slice(&json_out.stdout).unwrap();
    let items = parsed.as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["backup"], "source");
    assert_eq!(items[0]["status"], "failed");
    assert!(items[0]["error"]["message"].is_string());
    assert_eq!(items[1]["backup"], "json backup");
    assert_eq!(items[1]["status"], "deleted");
    assert!(items[1]["error"].is_null());

    create_named("last backup");
    let ok_output = run_raw(root.path(), &["mods", "backup", "delete"], "last backup\n");
    assert!(ok_output.status.success());
    assert!(ok_output.stderr.is_empty());
}

#[test]
fn checksum_tsv_and_json_preserve_alignment_and_embed_errors() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("mods dir");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("example.jar"), b"sample payload").unwrap();

    let output = run_tsv(root.path(), "checksum", &["missing-dir", "mods dir"], "");
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8(output.stdout).unwrap();
    let rows: Vec<Vec<_>> = stdout
        .lines()
        .map(|line| line.split('\t').collect())
        .collect();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0], ["directory", "checksum"]);
    assert_eq!(rows[1], ["missing-dir", ""]);
    assert_eq!(rows[2].len(), 2);
    assert!(rows[2][0].ends_with("mods dir"));
    assert_eq!(rows[2][1].len(), 64);
    assert!(!output.stderr.is_empty());

    // JSON top-level Array with files and embedded ErrorJson, 0-byte stderr.
    let json_out = run_raw(
        root.path(),
        &["--json", "mods", "backup", "checksum", "missing-dir", "mods dir"],
        "",
    );
    assert_eq!(json_out.status.code(), Some(1));
    assert!(json_out.stderr.is_empty());
    let parsed: Value = serde_json::from_slice(&json_out.stdout).unwrap();
    let items = parsed.as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["status"], "failed");
    assert!(items[0]["checksum"].is_null());
    assert!(items[0]["files"].is_null());
    assert!(items[0]["error"]["message"].is_string());
    assert_eq!(items[1]["status"], "ok");
    assert_eq!(items[1]["file_count"], 1);
    assert_eq!(items[1]["size"], 14);
    assert_eq!(items[1]["files"].as_array().unwrap().len(), 1);
    assert!(items[1]["error"].is_null());
}

#[test]
fn create_apply_and_verify_with_follow_mode_and_json_contracts() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("a.jar"), b"alpha").unwrap();
    fs::write(source.join("b.jar"), b"bravo").unwrap();
    mcpm::init_layout();
    let cache = ModsCacheDir::initialize(root.path().join("cache")).unwrap();
    let cache_str = cache.path().to_str().unwrap();

    // `create` and `apply` reject `--tsv` with exit code 2.
    assert_eq!(
        run_raw(
            root.path(),
            &["--tsv", "mods", "backup", "create", "source", "b_tsv"],
            ""
        )
        .status
        .code(),
        Some(2)
    );
    assert_eq!(
        run_raw(
            root.path(),
            &["--tsv", "mods", "backup", "apply", "b_tsv", "target"],
            ""
        )
        .status
        .code(),
        Some(2)
    );

    // Non-TTY `create` defaults to Plain Console (zero ANSI, no Tip:).
    let plain_create = run_raw(
        root.path(),
        &[
            "mods",
            "backup",
            "create",
            "source",
            "b_plain",
            "--cache-dir",
            cache_str,
            "--mode",
            "copy",
        ],
        "",
    );
    assert!(plain_create.status.success());
    let plain_stdout = String::from_utf8(plain_create.stdout).unwrap();
    assert!(!plain_stdout.contains('\x1b'));
    assert!(plain_stdout.starts_with("The backup was created successfully.\n"));
    assert!(!plain_stdout.contains("Tip:"));

    // `create --cache-only --json` keeps stderr 0 bytes and reports snake_case schema.
    let cache_only = run_raw(
        root.path(),
        &[
            "--json",
            "mods",
            "backup",
            "create",
            "source",
            "b_cache_only",
            "--cache-only",
            "--cache-dir",
            cache_str,
        ],
        "",
    );
    assert!(cache_only.status.success());
    assert!(
        cache_only.stderr.is_empty(),
        "cache-only --json must have 0-byte stderr, got: {}",
        String::from_utf8_lossy(&cache_only.stderr)
    );
    let co_json: Value = serde_json::from_slice(&cache_only.stdout).unwrap();
    assert_eq!(co_json["operation"], "create");
    assert_eq!(co_json["storage"], "cache_only");
    assert!(co_json["cache_dir"].is_string());
    assert_eq!(co_json["file_count"], 2);
    assert!(co_json["manifest_size"].as_u64().unwrap() > 0);
    assert_eq!(co_json["files"][0]["method"], "cache_only");
    assert!(co_json["files"][0]["source"].is_null());

    // `apply --json` reports provenance and snake_case method.
    let applied = run_raw(
        root.path(),
        &[
            "--json",
            "mods",
            "backup",
            "apply",
            "b_plain",
            "restored",
            "--mode",
            "copy",
        ],
        "",
    );
    assert!(applied.status.success());
    assert!(applied.stderr.is_empty());
    let apply_json: Value = serde_json::from_slice(&applied.stdout).unwrap();
    assert_eq!(apply_json["operation"], "apply");
    assert_eq!(apply_json["file_count"], 2);
    assert_eq!(apply_json["from_backup"], 2);
    assert_eq!(apply_json["from_cache"], 0);
    assert_eq!(apply_json["files"][0]["method"], "copy");
    assert_eq!(apply_json["files"][0]["source"], "backup");

    // Mutate restored dir to test `verify-with` mismatch vs checksum match.
    fs::remove_file(root.path().join("restored/a.jar")).unwrap();
    fs::write(root.path().join("restored/b.jar"), b"bravo-modified").unwrap();
    let checksum_out = run_raw(
        root.path(),
        &["--tsv", "mods", "backup", "checksum", "restored"],
        "",
    );
    assert!(checksum_out.status.success());
    let restored_checksum = String::from_utf8(checksum_out.stdout)
        .unwrap()
        .lines()
        .next()
        .unwrap()
        .split('\t')
        .nth(1)
        .unwrap()
        .to_owned();

    // TSV extended diff columns: numeric counts for backup, blank for checksum; pure mismatch has empty stderr.
    let vw_tsv = run_raw(
        root.path(),
        &[
            "--tsv",
            "mods",
            "backup",
            "verify-with",
            "restored",
            "--backup",
            "b_plain",
            "--checksum",
            &restored_checksum,
            "-H",
            "--columns",
            "target_type,status,missing,unexpected,changed",
        ],
        "",
    );
    assert_eq!(vw_tsv.status.code(), Some(1));
    assert!(
        vw_tsv.stderr.is_empty(),
        "pure mismatch must not write stderr, got: {}",
        String::from_utf8_lossy(&vw_tsv.stderr)
    );
    let vw_stdout = String::from_utf8(vw_tsv.stdout).unwrap();
    let vw_rows: Vec<Vec<_>> = vw_stdout
        .lines()
        .map(|l| l.split('\t').collect())
        .collect();
    assert_eq!(
        vw_rows,
        vec![
            vec!["target_type", "status", "missing", "unexpected", "changed"],
            vec!["backup", "mismatch", "1", "0", "1"],
            vec!["checksum", "match", "", "", ""],
        ]
    );

    // JSON top-level Array: backup has structured `differences`, checksum has `null`.
    let vw_json = run_raw(
        root.path(),
        &[
            "--json",
            "mods",
            "backup",
            "verify-with",
            "restored",
            "--backup",
            "b_plain",
            "--checksum",
            &restored_checksum,
        ],
        "",
    );
    assert_eq!(vw_json.status.code(), Some(1));
    assert!(vw_json.stderr.is_empty());
    let vw_items: Value = serde_json::from_slice(&vw_json.stdout).unwrap();
    let arr = vw_items.as_array().unwrap();
    assert_eq!(arr.len(), 2);
    assert_eq!(arr[0]["target_type"], "backup");
    assert_eq!(arr[0]["status"], "mismatch");
    assert_eq!(arr[0]["differences"].as_array().unwrap().len(), 2);
    assert!(arr[0]["error"].is_null());
    assert_eq!(arr[1]["target_type"], "checksum");
    assert_eq!(arr[1]["status"], "match");
    assert!(arr[1]["differences"].is_null());

    // ComputationFailed backfills structured `error` onto every target in JSON mode with 0-byte stderr.
    let vw_missing = run_raw(
        root.path(),
        &[
            "--json",
            "mods",
            "backup",
            "verify-with",
            "no-such-dir",
            "--backup",
            "b_plain",
            "--checksum",
            &restored_checksum,
        ],
        "",
    );
    assert_eq!(vw_missing.status.code(), Some(1));
    assert!(
        vw_missing.stderr.is_empty(),
        "ComputationFailed in JSON mode must have 0-byte stderr, got: {}",
        String::from_utf8_lossy(&vw_missing.stderr)
    );
    let missing_items: Value = serde_json::from_slice(&vw_missing.stdout).unwrap();
    for item in missing_items.as_array().unwrap() {
        assert_eq!(item["status"], "failed");
        assert!(item["differences"].is_null());
        assert!(item["error"]["message"].is_string());
    }

    // Missing targets returns exit code 2 (UsageError).
    assert_eq!(
        run_raw(root.path(), &["mods", "backup", "verify-with", "restored"], "")
            .status
            .code(),
        Some(2)
    );

    backup::delete(&root.path().join("b_plain")).unwrap();
    backup::delete(&root.path().join("b_cache_only")).unwrap();
}
