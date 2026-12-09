//! End-to-end binary contract tests for `mcpmc` (`list`, `check`, `launch`) across Console,
//! TSV, JSON/NDJSON, usage gates, stderr purity, and child exit code passthrough.

use std::{
    path::PathBuf,
    process::{Command, Stdio},
};

fn fixture_dir(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

fn mcpmc_cmd(config_dir: &std::path::Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mcpmc"));
    cmd.env("MCPM_CONFIG_DIR", config_dir)
        .env_remove("MCPM_FORMAT")
        .stdin(Stdio::null());
    cmd
}

#[test]
fn list_enforces_table_defaults_plain_console_and_json_contract() {
    let config_dir = tempfile::tempdir().unwrap();
    let clients = fixture_dir("clients");

    // 1. Non-TTY default is TSV with all 5 columns, exit 0, 0-byte stderr even with broken profile.
    let tsv = mcpmc_cmd(config_dir.path())
        .arg("list")
        .arg(&clients)
        .output()
        .unwrap();
    assert_eq!(tsv.status.code(), Some(0), "{tsv:?}");
    assert!(
        tsv.stderr.is_empty(),
        "TSV list with broken profile must keep stderr 0 bytes, got: {:?}",
        String::from_utf8_lossy(&tsv.stderr)
    );
    let tsv_out = String::from_utf8(tsv.stdout).unwrap();
    assert!(!tsv_out.is_empty());
    for line in tsv_out.lines() {
        assert_eq!(line.split('\t').count(), 5, "expected 5 columns: {line:?}");
    }

    // 2. -H -C NSL filters columns and emits headers.
    let filtered = mcpmc_cmd(config_dir.path())
        .args(["list", "-H", "-C", "NSL"])
        .arg(&clients)
        .output()
        .unwrap();
    assert_eq!(filtered.status.code(), Some(0), "{filtered:?}");
    let filtered_out = String::from_utf8(filtered.stdout).unwrap();
    assert_eq!(filtered_out.lines().next(), Some("name\tstate\tloaders"));
    assert!(filtered_out.contains("broken\tbroken\t"));
    assert!(filtered_out.contains("fabric\tnormal\tFabric "));

    // 3. Explicit --console in non-TTY renders ANSI-free Plain Console.
    let console = mcpmc_cmd(config_dir.path())
        .args(["list", "--console"])
        .arg(&clients)
        .output()
        .unwrap();
    assert_eq!(console.status.code(), Some(0), "{console:?}");
    let console_out = String::from_utf8(console.stdout).unwrap();
    assert!(!console_out.contains("\x1b["), "leaked ANSI: {console_out:?}");
    assert!(console_out.contains("  loader: vanilla\n"), "{console_out}");
    assert!(console_out.contains("  reason: "), "{console_out}");

    // 4. --json emits top-level Array with path, modded, loaders[].loader, and ErrorJson on broken.
    let json = mcpmc_cmd(config_dir.path())
        .args(["list", "--json"])
        .arg(&clients)
        .output()
        .unwrap();
    assert_eq!(json.status.code(), Some(0), "{json:?}");
    assert!(
        json.stderr.is_empty(),
        "JSON list stderr must be empty, got: {:?}",
        String::from_utf8_lossy(&json.stderr)
    );
    let parsed: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    let arr = parsed.as_array().unwrap();
    let fabric = arr.iter().find(|v| v["name"] == "fabric").unwrap();
    assert_eq!(fabric["state"], "normal");
    assert_eq!(fabric["modded"], true);
    assert!(fabric["path"].is_string());
    assert_eq!(fabric["loaders"][0]["loader"], "fabric");
    assert!(fabric["detail"].is_null());
    assert!(fabric["error"].is_null());

    let broken = arr.iter().find(|v| v["name"] == "broken").unwrap();
    assert_eq!(broken["state"], "broken");
    assert!(broken["modded"].is_null());
    assert_eq!(broken["error"]["remote"], false);
    assert!(broken["error"]["message"].is_string());
    assert!(broken["error"]["causes"].is_array());
}

#[test]
fn check_rejects_tsv_defaults_to_plain_console_and_keeps_stderr_empty_on_failures() {
    let config_dir = tempfile::tempdir().unwrap();
    let frontend_dir = config_dir.path().join("frontend");
    std::fs::create_dir_all(&frontend_dir).unwrap();
    // Even with cli.toml non_tty_format = "json", check must default to Console (Plain).
    std::fs::write(
        frontend_dir.join("cli.toml"),
        "version = 1\n\n[output]\nnon_tty_format = \"json\"\n",
    )
    .unwrap();

    let check_root = fixture_dir("client-check");

    // 1. --tsv exits with code 2 and 0-byte stdout.
    let tsv_err = mcpmc_cmd(config_dir.path())
        .args(["check", "--tsv", "good", "-d"])
        .arg(&check_root)
        .output()
        .unwrap();
    assert_eq!(tsv_err.status.code(), Some(2), "{tsv_err:?}");
    assert!(tsv_err.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&tsv_err.stderr).contains("does not support output format 'tsv'")
    );

    // 2. Non-TTY default is Plain Console (ignores cli.toml non_tty_format = "json").
    let plain_ok = mcpmc_cmd(config_dir.path())
        .args(["check", "good", "-d"])
        .arg(&check_root)
        .output()
        .unwrap();
    assert_eq!(plain_ok.status.code(), Some(0), "{plain_ok:?}");
    assert!(plain_ok.stderr.is_empty(), "{:?}", String::from_utf8_lossy(&plain_ok.stderr));
    let plain_out = String::from_utf8(plain_ok.stdout).unwrap();
    assert!(!plain_out.contains("\x1b["), "leaked ANSI: {plain_out:?}");
    assert!(plain_out.contains("version: good\nstate: intact\n"), "{plain_out}");
    assert!(plain_out.contains("options: libraries="), "{plain_out}");
    assert!(plain_out.contains("summary: files="), "{plain_out}");
    assert!(serde_json::from_str::<serde_json::Value>(plain_out.trim()).is_err());

    // 3. Console Plain on corrupt + unverified + missing exits 1 with 0-byte stderr.
    let plain_fail = mcpmc_cmd(config_dir.path())
        .args(["check", "corrupt", "unverified", "missing-ver", "-d"])
        .arg(&check_root)
        .output()
        .unwrap();
    assert_eq!(plain_fail.status.code(), Some(1), "{plain_fail:?}");
    assert!(
        plain_fail.stderr.is_empty(),
        "Console check failures must keep stderr 0 bytes, got: {:?}",
        String::from_utf8_lossy(&plain_fail.stderr)
    );
    let plain_fail_out = String::from_utf8(plain_fail.stdout).unwrap();
    assert!(plain_fail_out.contains("version: corrupt\nstate: failed\n"), "{plain_fail_out}");
    assert!(plain_fail_out.contains("issues:\n"), "{plain_fail_out}");
    assert!(plain_fail_out.contains("version: unverified\nstate: unverified\n"), "{plain_fail_out}");
    assert!(plain_fail_out.contains("unverified:\n"), "{plain_fail_out}");
    assert!(plain_fail_out.contains("version: missing-ver\nstate: failed\n"), "{plain_fail_out}");

    // 4. --json on corrupt + unverified + missing emits top-level Array, exits 1, 0-byte stderr.
    let json_fail = mcpmc_cmd(config_dir.path())
        .args(["check", "--json", "corrupt", "unverified", "missing-ver", "-d"])
        .arg(&check_root)
        .output()
        .unwrap();
    assert_eq!(json_fail.status.code(), Some(1), "{json_fail:?}");
    assert!(
        json_fail.stderr.is_empty(),
        "JSON check failures must keep stderr 0 bytes, got: {:?}",
        String::from_utf8_lossy(&json_fail.stderr)
    );
    let arr: serde_json::Value = serde_json::from_slice(&json_fail.stdout).unwrap();
    let items = arr.as_array().unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(items[0]["version"], "corrupt");
    assert_eq!(items[0]["state"], "failed");
    assert_eq!(items[0]["intact"], false);
    assert!(!items[0]["issues"].as_array().unwrap().is_empty());

    assert_eq!(items[1]["version"], "unverified");
    assert_eq!(items[1]["state"], "unverified");
    assert_eq!(items[1]["intact"], false);
    assert!(!items[1]["unverified"].as_array().unwrap().is_empty());

    assert_eq!(items[2]["version"], "missing-ver");
    assert_eq!(items[2]["state"], "failed");
    assert_eq!(items[2]["issues"][0]["kind"], "version");
    assert_eq!(items[2]["issues"][0]["target"]["kind"], "version");
}

#[test]
fn launch_enforces_tsv_and_json_game_output_gates() {
    let config_dir = tempfile::tempdir().unwrap();

    // 1. --tsv exits 2, 0-byte stdout.
    let tsv_err = mcpmc_cmd(config_dir.path())
        .args(["launch", "--tsv", "good"])
        .output()
        .unwrap();
    assert_eq!(tsv_err.status.code(), Some(2), "{tsv_err:?}");
    assert!(tsv_err.stdout.is_empty());

    // 2. --json --game-output inherit exits 2 immediately, 0-byte stdout, single-line JSON stderr.
    let conflict = mcpmc_cmd(config_dir.path())
        .args(["launch", "--json", "--game-output", "inherit", "good"])
        .output()
        .unwrap();
    assert_eq!(conflict.status.code(), Some(2), "{conflict:?}");
    assert!(conflict.stdout.is_empty());
    let stderr = String::from_utf8(conflict.stderr).unwrap();
    assert_eq!(stderr.lines().count(), 1, "expected 1 JSON error line: {stderr:?}");
    let parsed: serde_json::Value = serde_json::from_str(stderr.trim()).unwrap();
    assert_eq!(parsed["error"]["remote"], false);
    assert!(
        parsed["error"]["message"]
            .as_str()
            .unwrap()
            .contains("--game-output inherit")
    );
}

#[cfg(unix)]
#[test]
fn launch_streams_ndjson_mutes_game_output_and_passes_through_single_exit_code() {
    use std::os::unix::fs::PermissionsExt;

    let config_dir = tempfile::tempdir().unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let scratch_root = scratch.path().canonicalize().unwrap();
    let game_dir = scratch_root.join("game");
    let natives_dir = scratch_root.join("natives");
    std::fs::create_dir_all(&game_dir).unwrap();
    std::fs::create_dir_all(&natives_dir).unwrap();

    let stub_java = scratch_root.join("fake-java.sh");
    std::fs::write(
        &stub_java,
        "#!/bin/sh\necho 'JVM STDOUT NOISE'\necho 'JVM STDERR NOISE' >&2\nexit 42\n",
    )
    .unwrap();
    let mut perms = std::fs::metadata(&stub_java).unwrap().permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&stub_java, perms).unwrap();

    let check_root = scratch_root.join("mc");
    std::fs::create_dir_all(check_root.join("versions/good")).unwrap();
    std::fs::create_dir_all(check_root.join("libraries")).unwrap();
    std::fs::create_dir_all(check_root.join("assets/indexes")).unwrap();
    std::fs::write(check_root.join("versions/good/good.jar"), b"jar").unwrap();
    std::fs::write(check_root.join("libraries/good.jar"), b"abc").unwrap();
    std::fs::write(check_root.join("assets/indexes/test.json"), b"{\"objects\":{}}").unwrap();
    std::fs::write(
        check_root.join("versions/good/good.json"),
        serde_json::json!({
            "id": "good",
            "mainClass": "net.minecraft.client.main.Main",
            "minecraftArguments": "--username ${auth_player_name}",
            "assetIndex": { "id": "test" },
            "libraries": [{
                "name": "example:library:1",
                "downloads": { "artifact": { "path": "good.jar" } }
            }]
        })
        .to_string(),
    )
    .unwrap();

    // 1. --json defaults --game-output to null, emits 3 NDJSON events, keeps stderr 0 bytes,
    //    and passes through exit code 42.
    let json_run = mcpmc_cmd(config_dir.path())
        .args(["launch", "--json", "good", "-d"])
        .arg(&check_root)
        .args(["--java"])
        .arg(&stub_java)
        .args(["--java-version-check", "skip", "--game-directory"])
        .arg(&game_dir)
        .args(["--natives-directory"])
        .arg(&natives_dir)
        .output()
        .unwrap();
    assert_eq!(json_run.status.code(), Some(42), "{json_run:?}");
    assert!(
        json_run.stderr.is_empty(),
        "JSON launch must keep stderr 0 bytes (game output muted), got: {:?}",
        String::from_utf8_lossy(&json_run.stderr)
    );
    let stdout = String::from_utf8(json_run.stdout).unwrap();
    assert!(!stdout.contains("JVM STDOUT NOISE"), "{stdout}");
    let events: Vec<serde_json::Value> = stdout
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(events.len(), 3, "{stdout}");
    assert_eq!(events[0]["event"], "preparing");
    assert_eq!(events[0]["version"], "good");
    assert_eq!(events[1]["event"], "started");
    assert!(events[1]["pid"].as_u64().is_some());
    assert_eq!(events[2]["event"], "exited");
    assert_eq!(events[2]["exit_code"], 42);
    assert!(events[2]["signal"].is_null());
    assert_eq!(events[2]["success"], false);

    // 2. Non-TTY Console (Plain) with --game-output null prints structured plain lines and exits 42.
    let plain_run = mcpmc_cmd(config_dir.path())
        .args(["launch", "good", "--game-output", "null", "-d"])
        .arg(&check_root)
        .args(["--java"])
        .arg(&stub_java)
        .args(["--java-version-check", "skip", "--game-directory"])
        .arg(&game_dir)
        .args(["--natives-directory"])
        .arg(&natives_dir)
        .output()
        .unwrap();
    assert_eq!(plain_run.status.code(), Some(42), "{plain_run:?}");
    let plain_err = String::from_utf8_lossy(&plain_run.stderr);
    assert!(
        !plain_err.contains("JVM STDERR NOISE"),
        "muted game stderr leaked: {plain_err:?}"
    );
    let plain_out = String::from_utf8(plain_run.stdout).unwrap();
    assert!(!plain_out.contains("\x1b["), "leaked ANSI: {plain_out:?}");
    let lines: Vec<_> = plain_out.lines().collect();
    assert_eq!(lines.len(), 3, "{plain_out}");
    assert_eq!(lines[0], "Preparing good");
    assert!(lines[1].starts_with("Started good pid="), "{plain_out}");
    assert_eq!(lines[2], "Exited good exit_code=42");

    // 3. --json on missing version emits preparing + failed NDJSON, exits 1, stderr 0 bytes.
    let missing_run = mcpmc_cmd(config_dir.path())
        .args(["launch", "--json", "does-not-exist", "-d"])
        .arg(&check_root)
        .output()
        .unwrap();
    assert_eq!(missing_run.status.code(), Some(1), "{missing_run:?}");
    assert!(
        missing_run.stderr.is_empty(),
        "JSON failed launch must keep stderr 0 bytes, got: {:?}",
        String::from_utf8_lossy(&missing_run.stderr)
    );
    let missing_events: Vec<serde_json::Value> = String::from_utf8(missing_run.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(missing_events.len(), 2);
    assert_eq!(missing_events[0]["event"], "preparing");
    assert_eq!(missing_events[1]["event"], "failed");
    assert_eq!(missing_events[1]["success"], false);
    assert_eq!(missing_events[1]["error"]["remote"], false);
}
