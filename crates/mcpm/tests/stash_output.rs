//! End-to-end output contract tests for `mcpm stash` modes, TSV flags, Plain Console, and JSON errors.

use std::{fs, path::Path, process::Command};

fn init_server(dir: &Path) {
    let out = Command::new(env!("CARGO_BIN_EXE_mcpm"))
        .args([
            "init",
            "--minecraft-version",
            "1.21.1",
            "--loader",
            "vanilla",
            "--no-git",
        ])
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "init failed: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    fs::create_dir_all(dir.join("mods")).unwrap();
}

#[test]
fn non_tsv_stash_commands_reject_tsv_and_column_flags_with_exit_2() {
    let dir = tempfile::tempdir().unwrap();
    for args in [
        vec!["stash", "status", "--tsv"],
        vec!["stash", "create", "snap1", "--tsv"],
        vec!["stash", "switch", "--name", "snap1", "--format", "tsv"],
        vec!["stash", "rename", "--name", "a", "b", "--tsv"],
        vec!["stash", "delete", "--name", "snap1", "--tsv"],
        vec!["stash", "verify", "--name", "snap1", "--tsv"],
        vec!["stash", "verify", "-H", "--name", "snap1"],
        vec!["stash", "delete", "--columns", "id", "--name", "snap1"],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_mcpm"))
            .args(&args)
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(2),
            "{args:?}: stdout={} stderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(out.stdout.is_empty(), "{args:?}: stdout must be empty");
    }
}

#[test]
fn stash_plain_console_tsv_json_and_embedded_partial_failures() {
    let dir = tempfile::tempdir().unwrap();
    init_server(dir.path());
    fs::write(dir.path().join("mods/alpha.jar"), b"alpha-v1").unwrap();

    // 1. Non-TTY default `stash status` is Plain Console (no ANSI) and exits 0.
    let untracked = Command::new(env!("CARGO_BIN_EXE_mcpm"))
        .args(["stash", "status"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(untracked.status.success());
    assert!(untracked.stderr.is_empty());
    let untracked_stdout = String::from_utf8(untracked.stdout).unwrap();
    assert!(!untracked_stdout.contains("\x1b["));
    assert!(untracked_stdout.contains("Status: untracked"));
    assert!(untracked_stdout.contains("HEAD: none"));

    // 2. `stash create --json` emits clean Snapshot object.
    let created = Command::new(env!("CARGO_BIN_EXE_mcpm"))
        .args(["stash", "create", "snap1", "--json"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(
        created.status.success(),
        "{}",
        String::from_utf8_lossy(&created.stderr)
    );
    assert!(created.stderr.is_empty());
    let created_json: serde_json::Value = serde_json::from_slice(&created.stdout).unwrap();
    assert_eq!(created_json["name"], "snap1");
    assert!(created_json["id"].is_string());
    assert!(created_json["created_at"].is_string());
    assert!(created_json["backup_id"].is_string());
    assert!(created_json.get("operation").is_none());

    // 3. `stash list` defaults to TSV on non-TTY; `stash info --json` gates `files` on `--details`.
    let list_tsv = Command::new(env!("CARGO_BIN_EXE_mcpm"))
        .args(["stash", "list", "-H"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(list_tsv.status.success());
    let list_text = String::from_utf8(list_tsv.stdout).unwrap();
    assert!(list_text.starts_with("name\ttime\thead\nsnap1\t"));

    let info_no_details = Command::new(env!("CARGO_BIN_EXE_mcpm"))
        .args(["stash", "info", "--name", "snap1", "--json"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(info_no_details.status.success());
    let info_json: serde_json::Value = serde_json::from_slice(&info_no_details.stdout).unwrap();
    assert_eq!(info_json[0]["file_count"], 1);
    assert!(info_json[0]["files"].is_null());

    let info_details = Command::new(env!("CARGO_BIN_EXE_mcpm"))
        .args(["stash", "info", "--name", "snap1", "--details", "--json"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(info_details.status.success());
    let info_details_json: serde_json::Value =
        serde_json::from_slice(&info_details.stdout).unwrap();
    assert_eq!(info_details_json[0]["files"][0]["path"], "alpha.jar");

    // 4. Modify workspace and verify `stash status` Plain Console + JSON `differences`.
    fs::write(dir.path().join("mods/alpha.jar"), b"alpha-v2-changed").unwrap();
    let modified_plain = Command::new(env!("CARGO_BIN_EXE_mcpm"))
        .args(["stash", "status"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(modified_plain.status.success());
    assert!(modified_plain.stderr.is_empty());
    let mod_text = String::from_utf8(modified_plain.stdout).unwrap();
    assert!(!mod_text.contains("\x1b["));
    assert!(mod_text.contains("Status: modified"));
    assert!(mod_text.contains("Differences (1):"));
    assert!(mod_text.contains("modified: alpha.jar"));
    assert!(mod_text.contains("blake3="));

    let modified_json = Command::new(env!("CARGO_BIN_EXE_mcpm"))
        .args(["stash", "status", "--json"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(modified_json.status.success());
    let status_val: serde_json::Value = serde_json::from_slice(&modified_json.stdout).unwrap();
    assert_eq!(status_val["state"], "modified");
    assert_eq!(status_val["differences"][0]["change"], "modified");
    assert_eq!(status_val["differences"][0]["path"], "alpha.jar");

    // 5. Partial failure in `stash verify --json` and `stash delete --json`:
    //    valid Array on stdout with embedded `ErrorJson`, 0 bytes stderr, exit 1.
    let verify_partial = Command::new(env!("CARGO_BIN_EXE_mcpm"))
        .args([
            "stash", "verify", "--name", "snap1", "--name", "missing", "--json",
        ])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert_eq!(verify_partial.status.code(), Some(1));
    assert!(
        verify_partial.stderr.is_empty(),
        "verify --json stderr must be 0 bytes, got: {}",
        String::from_utf8_lossy(&verify_partial.stderr)
    );
    let verify_arr: serde_json::Value = serde_json::from_slice(&verify_partial.stdout).unwrap();
    assert_eq!(verify_arr.as_array().unwrap().len(), 2);
    assert_eq!(verify_arr[0]["status"], "valid");
    assert!(verify_arr[0]["error"].is_null());
    assert_eq!(verify_arr[1]["status"], "failed");
    assert_eq!(verify_arr[1]["target_type"], "name");
    assert!(verify_arr[1]["error"]["message"].is_string());

    let delete_partial = Command::new(env!("CARGO_BIN_EXE_mcpm"))
        .args(["stash", "delete", "--name", "missing", "--json"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert_eq!(delete_partial.status.code(), Some(1));
    assert!(
        delete_partial.stderr.is_empty(),
        "delete --json stderr must be 0 bytes, got: {}",
        String::from_utf8_lossy(&delete_partial.stderr)
    );
    let delete_arr: serde_json::Value = serde_json::from_slice(&delete_partial.stdout).unwrap();
    assert_eq!(delete_arr[0]["status"], "failed");
    assert!(delete_arr[0]["error"]["message"].is_string());
}
