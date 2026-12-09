//! End-to-end binary contract tests for four-state output modes, exit code 2, and JSON stderr purity.

use std::process::{Command, Stdio};

#[test]
fn early_boot_json_errors_and_usage_exit_code_2_keep_stdout_empty_and_stderr_json_pure() {
    let bin = env!("CARGO_BIN_EXE_mcpm-tools");

    // 1. Clap parse error under `--json`: exit code 2, 0-byte stdout, single-line JSON on stderr.
    let out = Command::new(bin)
        .args(["--json", "--definitely-not-a-flag"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(out.stdout.is_empty(), "expected empty stdout, got: {:?}", out.stdout);
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert_eq!(stderr.lines().count(), 1, "stderr must be a single JSON line: {stderr:?}");
    let parsed: serde_json::Value = serde_json::from_str(stderr.trim()).unwrap();
    assert_eq!(parsed["error"]["remote"], false);
    assert!(
        parsed["error"]["message"]
            .as_str()
            .unwrap()
            .contains("--definitely-not-a-flag")
    );

    // 2. Unsupported format for command (`debug palette --tsv`): exit code 2, 0-byte stdout.
    let out = Command::new(bin)
        .args(["debug", "palette", "--tsv"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(out.stdout.is_empty(), "expected empty stdout, got: {:?}", out.stdout);
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(
        stderr.contains("does not support output format 'tsv'"),
        "{stderr}"
    );

    // 3. Explicit `--tui` in non-TTY environment: exit code 2 (never silently degrades).
    let out = Command::new(bin)
        .args(["debug", "palette", "--tui"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(out.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("requires an interactive terminal"), "{stderr}");

    // 4. Invalid `MCPM_FORMAT` env var: exit code 2.
    let out = Command::new(bin)
        .env("MCPM_FORMAT", "xml")
        .args(["debug", "palette"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("invalid MCPM_FORMAT"), "{stderr}");

    // 5. Unsupported format via `MCPM_FORMAT=tsv`: exit code 2, 0-byte stdout.
    let out = Command::new(bin)
        .env("MCPM_FORMAT", "tsv")
        .args(["debug", "palette"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(out.stdout.is_empty(), "expected empty stdout, got: {:?}", out.stdout);
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(
        stderr.contains("does not support output format 'tsv'"),
        "{stderr}"
    );
}

#[test]
fn cli_toml_non_tty_format_applies_only_to_table_commands_and_keeps_json_stderr_pure() {
    let bin = env!("CARGO_BIN_EXE_mcpm-tools");
    let config_dir = tempfile::tempdir().unwrap();
    let frontend_dir = config_dir.path().join("frontend");
    std::fs::create_dir_all(&frontend_dir).unwrap();
    let cli_toml = frontend_dir.join("cli.toml");

    // 1. Non-table command (`debug hello`, default_non_tty == Console) MUST ignore
    //    `non_tty_format = "json"` and emit ANSI-free plain Console output.
    std::fs::write(&cli_toml, "version = 1\n\n[output]\nnon_tty_format = \"json\"\n").unwrap();
    let out = Command::new(bin)
        .env("MCPM_CONFIG_DIR", config_dir.path())
        .env_remove("MCPM_FORMAT")
        .args(["debug", "hello"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("Welcome to mcpm"), "{stdout}");
    assert!(!stdout.contains("\x1b["), "plain console must not leak ANSI: {stdout:?}");
    assert!(serde_json::from_str::<serde_json::Value>(stdout.trim()).is_err());

    // 2. Table command (`customize list`, default_non_tty == Tsv) obeys all three `cli.toml`
    //    `non_tty_format` values (`console`, `tsv`, `json`), and implicit JSON keeps stderr 0 bytes.
    std::fs::write(&cli_toml, "version = 1\n\n[output]\nnon_tty_format = \"console\"\n").unwrap();
    let console_out = Command::new(bin)
        .env("MCPM_CONFIG_DIR", config_dir.path())
        .env_remove("MCPM_FORMAT")
        .args(["customize", "list"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(console_out.status.code(), Some(0), "{console_out:?}");
    let console_stdout = String::from_utf8(console_out.stdout).unwrap();
    assert!(console_stdout.contains(" = "), "{console_stdout}");
    assert!(!console_stdout.contains("\x1b["), "{console_stdout:?}");

    std::fs::write(&cli_toml, "version = 1\n\n[output]\nnon_tty_format = \"tsv\"\n").unwrap();
    let tsv_out = Command::new(bin)
        .env("MCPM_CONFIG_DIR", config_dir.path())
        .env_remove("MCPM_FORMAT")
        .args(["customize", "list"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(tsv_out.status.code(), Some(0), "{tsv_out:?}");
    let tsv_stdout = String::from_utf8(tsv_out.stdout).unwrap();
    assert!(
        tsv_stdout.lines().all(|line| line.contains('\t')),
        "expected TSV rows, got: {tsv_stdout:?}"
    );

    std::fs::write(&cli_toml, "version = 1\n\n[output]\nnon_tty_format = \"json\"\n").unwrap();
    let implicit_json_out = Command::new(bin)
        .env("MCPM_CONFIG_DIR", config_dir.path())
        .env_remove("MCPM_FORMAT")
        .args(["customize", "list"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(implicit_json_out.status.code(), Some(0), "{implicit_json_out:?}");
    assert!(
        implicit_json_out.stderr.is_empty(),
        "implicit JSON via cli.toml must keep stderr 0 bytes, got: {:?}",
        String::from_utf8_lossy(&implicit_json_out.stderr)
    );
    let parsed: serde_json::Value =
        serde_json::from_slice(&implicit_json_out.stdout).expect("valid JSON array");
    assert!(parsed.is_array(), "{parsed:?}");

    // 3. Explicit `--json` also keeps stderr 0 bytes on success.
    let explicit_json_out = Command::new(bin)
        .env("MCPM_CONFIG_DIR", config_dir.path())
        .env_remove("MCPM_FORMAT")
        .args(["customize", "list", "--json"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(explicit_json_out.status.code(), Some(0), "{explicit_json_out:?}");
    assert!(
        explicit_json_out.stderr.is_empty(),
        "explicit --json must keep stderr 0 bytes, got: {:?}",
        String::from_utf8_lossy(&explicit_json_out.stderr)
    );
    assert_eq!(explicit_json_out.stdout, implicit_json_out.stdout);
}

#[test]
fn group_01_setup_commands_enforce_console_json_only_usage_gates_and_plain_non_tty_default() {
    let bin = env!("CARGO_BIN_EXE_mcpm");
    let config_dir = tempfile::tempdir().unwrap();
    let frontend_dir = config_dir.path().join("frontend");
    std::fs::create_dir_all(&frontend_dir).unwrap();
    std::fs::write(
        frontend_dir.join("cli.toml"),
        "version = 1\n\n[output]\nnon_tty_format = \"json\"\n",
    )
    .unwrap();

    // 1. `--tsv` on Group 01 commands (`info`, `new`) exits with code 2 (UnsupportedFormat).
    for args in [&["info", "--tsv"][..], &["new", "--tsv"][..]] {
        let out = Command::new(bin)
            .env("MCPM_CONFIG_DIR", config_dir.path())
            .env_remove("MCPM_FORMAT")
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
        assert!(out.stdout.is_empty(), "{args:?}: {out:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("does not support output format 'tsv'"),
            "{args:?}: {stderr}"
        );
    }

    // 2. Interactive-only flags combined with JSON mode (`info --upgrade --json`,
    //    `new --eula --format json`) exit with code 2, 0-byte stdout, and single-line JSON stderr.
    for args in [
        &["info", "--upgrade", "--json"][..],
        &["new", "--eula", "--format", "json"][..],
    ] {
        let out = Command::new(bin)
            .env("MCPM_CONFIG_DIR", config_dir.path())
            .env_remove("MCPM_FORMAT")
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
        assert!(out.stdout.is_empty(), "{args:?}: {out:?}");
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert_eq!(
            stderr.lines().count(),
            1,
            "{args:?}: stderr must be a single JSON line: {stderr:?}"
        );
        let parsed: serde_json::Value = serde_json::from_str(stderr.trim()).unwrap();
        assert_eq!(parsed["error"]["remote"], false);
        assert!(parsed["error"]["message"].is_string(), "{parsed:?}");
    }

    // 3. Non-TTY default for `mcpm info` ignores `cli.toml` `non_tty_format = "json"` and emits
    //    ANSI-free Plain Console key-value output.
    let server_dir = tempfile::tempdir().unwrap();
    let init = Command::new(bin)
        .env("MCPM_CONFIG_DIR", config_dir.path())
        .env_remove("MCPM_FORMAT")
        .args([
            "init",
            "--no-git",
            "--minecraft-version",
            "1.21.4",
            "--loader",
            "vanilla",
        ])
        .arg(server_dir.path())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(init.status.success(), "{init:?}");

    let info = Command::new(bin)
        .env("MCPM_CONFIG_DIR", config_dir.path())
        .env_remove("MCPM_FORMAT")
        .arg("info")
        .arg(server_dir.path())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(info.status.code(), Some(0), "{info:?}");
    let stdout = String::from_utf8(info.stdout).unwrap();
    assert!(!stdout.contains("\x1b["), "plain console leaked ANSI: {stdout:?}");
    assert!(stdout.contains("Domain: server"), "{stdout}");
    assert!(stdout.contains("Minecraft version: 1.21.4"), "{stdout}");
    assert!(stdout.contains("Loader: vanilla"), "{stdout}");
    assert!(serde_json::from_str::<serde_json::Value>(stdout.trim()).is_err());
}

#[test]
fn group_03_control_and_status_enforce_usage_gates_exit_code_2() {
    let bin = env!("CARGO_BIN_EXE_mcpm");
    let config_dir = tempfile::tempdir().unwrap();

    // 1. Control commands (`stop`, `kill`, `wait`, `reload`, both Server & Node) reject `--tsv` with exit code 2.
    for args in [
        &["stop", "--tsv"][..],
        &["kill", "--tsv"][..],
        &["wait", "-u", "exited", "--tsv"][..],
        &["reload", "--tsv"][..],
        &["node", "stop", "--tsv"][..],
        &["node", "kill", "--tsv"][..],
        &["node", "wait", "-u", "exited", "--tsv"][..],
        &["node", "reload", "--tsv"][..],
    ] {
        let out = Command::new(bin)
            .env("MCPM_CONFIG_DIR", config_dir.path())
            .env_remove("MCPM_FORMAT")
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
        assert!(out.stdout.is_empty(), "{args:?}: {out:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("does not support output format 'tsv'"),
            "{args:?}: {stderr}"
        );
    }

    // 2. Static `status --tui` rejects TUI as unsupported (exit code 2); dynamic `status -d --tui`
    //    in non-TTY rejects with TuiRequiresTerminal (exit code 2).
    for args in [&["status", "--tui"][..], &["node", "status", "--tui"][..]] {
        let out = Command::new(bin)
            .env("MCPM_CONFIG_DIR", config_dir.path())
            .env_remove("MCPM_FORMAT")
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
        assert!(out.stdout.is_empty(), "{args:?}: {out:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("does not support output format 'tui'"),
            "{args:?}: {stderr}"
        );
    }
    let dyn_tui = Command::new(bin)
        .env("MCPM_CONFIG_DIR", config_dir.path())
        .env_remove("MCPM_FORMAT")
        .args(["status", "-d", "--tui"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(dyn_tui.status.code(), Some(2), "{dyn_tui:?}");
    assert!(dyn_tui.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&dyn_tui.stderr).contains("requires an interactive terminal"),
        "{dyn_tui:?}"
    );

    // 3. `stop --wait none --timeout 5s` returns UsageError::InvalidArgument (exit code 2),
    //    including single-line JSON error envelope on stderr under `--json`.
    let invalid_stop = Command::new(bin)
        .env("MCPM_CONFIG_DIR", config_dir.path())
        .env_remove("MCPM_FORMAT")
        .args(["stop", "--wait", "none", "--timeout", "5s", "--json"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(invalid_stop.status.code(), Some(2), "{invalid_stop:?}");
    assert!(invalid_stop.stdout.is_empty(), "{invalid_stop:?}");
    let stderr = String::from_utf8(invalid_stop.stderr).unwrap();
    assert_eq!(stderr.lines().count(), 1, "expected 1 JSON line: {stderr:?}");
    let parsed: serde_json::Value = serde_json::from_str(stderr.trim()).unwrap();
    assert!(
        parsed["error"]["message"]
            .as_str()
            .unwrap()
            .contains("--wait none"),
        "{parsed:?}"
    );
}
