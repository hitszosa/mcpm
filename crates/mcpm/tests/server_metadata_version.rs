//! Legacy registrations cannot drive server commands or leak partial structured output.

use std::{fs, process::Command};

use serde_json::json;

#[test]
fn structured_server_commands_reject_legacy_registration_before_other_preparation() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join(".mcpm")).unwrap();
    let path = root.path().join(".mcpm/server.json");
    let bytes = serde_json::to_vec(&json!({
        "version":3,"minecraft_version":"1.12.2",
        "loader":{"type":"fabric","version":"0.16.10"}
    }))
    .unwrap();
    fs::write(&path, &bytes).unwrap();
    fs::write(root.path().join("launch.toml"), "invalid unrelated TOML [").unwrap();
    fs::write(
        root.path().join("conf.toml"),
        "[java]\nexecutable='not-installed-java'\n",
    )
    .unwrap();

    for (mode_flag, expected_code, args) in [
        ("--json", 1, vec!["info"]),
        ("--json", 1, vec!["info", "--full-command"]),
        ("--json", 2, vec!["info", "--upgrade"]),
        ("--json", 1, vec!["launch", "--detach"]),
        ("--console", 1, vec!["attach"]),
        ("--json", 1, vec!["stash", "status"]),
        ("--tsv", 1, vec!["mods", "list"]),
        (
            "--json",
            1,
            vec![
                "init",
                "--force",
                "--minecraft-version",
                "1.12.2",
                "--loader",
                "vanilla",
                "--no-git",
            ],
        ),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_mcpm"))
            .arg(mode_flag)
            .args(&args)
            .current_dir(root.path())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(expected_code), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        if mode_flag == "--json" {
            assert_eq!(stderr.lines().count(), 1, "{args:?}: {stderr:?}");
            let parsed: serde_json::Value = serde_json::from_str(stderr.trim()).unwrap();
            assert!(parsed["error"]["message"].is_string(), "{parsed:?}");
            if expected_code == 1 {
                let tips = parsed["error"]["tips"].as_array().unwrap();
                assert!(
                    tips.iter()
                        .any(|tip| tip.as_str().is_some_and(|s| s.contains("info --upgrade"))),
                    "{args:?}: {parsed:?}"
                );
            }
        } else {
            assert!(stderr.contains("info --upgrade"), "{args:?}: {output:?}");
        }
        assert_eq!(fs::read(&path).unwrap(), bytes, "{args:?}");
        assert!(!root.path().join("mods").exists());
        assert!(!root.path().join(".mcpm/run").exists());
        assert!(!root.path().join(".git").exists());
    }

    // Default non-TTY `info` (Plain Console) still prints the legacy metadata snapshot and exits 1.
    let plain_info = Command::new(env!("CARGO_BIN_EXE_mcpm"))
        .arg("info")
        .current_dir(root.path())
        .output()
        .unwrap();
    assert_eq!(plain_info.status.code(), Some(1), "{plain_info:?}");
    let stdout = String::from_utf8(plain_info.stdout).unwrap();
    assert!(!stdout.contains("\x1b["), "{stdout:?}");
    assert!(stdout.contains("Domain: server"), "{stdout}");
    assert!(stdout.contains("Metadata version: 3"), "{stdout}");
    assert!(
        String::from_utf8_lossy(&plain_info.stderr).contains("info --upgrade"),
        "{}",
        String::from_utf8_lossy(&plain_info.stderr)
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);
}
