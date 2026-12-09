//! End-to-end Velocity node CLI integration tests: manual init, read-only info & velocity.toml
//! inspection, top-level auto-routing, cross-domain rejection, and mock-Java managed lifecycle.

use std::{
    fs,
    path::Path,
    process::{Command, Output, Stdio},
};

fn mcpm(home: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mcpm"));
    cmd.env("HOME", home)
        .env("USERPROFILE", home)
        .env_remove("MCPM_CONFIG_DIR")
        .env("NO_COLOR", "1");
    cmd
}

fn mcpm_tools(home: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mcpm-tools"));
    cmd.env("HOME", home)
        .env("USERPROFILE", home)
        .env_remove("MCPM_CONFIG_DIR")
        .env("NO_COLOR", "1");
    cmd
}

fn run_ok(mut cmd: Command) -> Output {
    let output = cmd.stdin(Stdio::null()).output().unwrap();
    assert!(
        output.status.success(),
        "command failed ({:?}):\nstdout: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    output
}

fn run_err(mut cmd: Command) -> Output {
    let output = cmd.stdin(Stdio::null()).output().unwrap();
    assert!(
        !output.status.success(),
        "expected command to fail:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    output
}

fn init_node_with_entry(home: &Path, root: &Path) {
    let mut cmd = mcpm(home);
    cmd.args([
        "node",
        "init",
        "--no-git",
        "-v",
        "4.3.1",
        "-b",
        "45",
        "-e",
        "jar@velocity.jar",
        "-c",
        "jvm.maximumHeap=1G",
        "-c",
        "port=25577",
    ])
    .arg(root);
    run_ok(cmd);
}

fn init_server(home: &Path, root: &Path) {
    let mut cmd = mcpm(home);
    cmd.args([
        "init",
        "--no-git",
        "--minecraft-version",
        "1.21.1",
        "--loader",
        "vanilla",
    ])
    .arg(root);
    run_ok(cmd);
}

#[test]
fn node_init_info_auto_routing_and_cross_domain_gates() {
    let home = tempfile::tempdir().unwrap();
    let node_dir = tempfile::tempdir().unwrap();
    let server_dir = tempfile::tempdir().unwrap();
    init_node_with_entry(home.path(), node_dir.path());
    init_server(home.path(), server_dir.path());

    // Verify v2 workspace manifest and node.toml were written cleanly.
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(node_dir.path().join(".mcpm/mcpm.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["version"], 2);
    assert_eq!(manifest["type"], "node");
    assert!(node_dir.path().join(".mcpm/node.json").is_file());
    assert!(node_dir.path().join("node.toml").is_file());

    // Write velocity.toml and a forwarding secret; secret bytes must never be exposed.
    fs::write(
        node_dir.path().join("forwarding.secret"),
        "SUPER_SECRET_DO_NOT_LEAK",
    )
    .unwrap();
    fs::write(
        node_dir.path().join("velocity.toml"),
        r#"
config-version = "2.8"
bind = "0.0.0.0:25577"
player-info-forwarding-mode = "modern"
forwarding-secret-file = "forwarding.secret"

[servers]
lobby = "127.0.0.1:30066"
survival = "127.0.0.1:30067"
try = ["lobby", "survival"]
"#,
    )
    .unwrap();

    // Explicit `mcpm node info --json`, `mcpm info --json`, and `mcpm-tools node info --json`
    // must emit byte-for-byte identical JSON with nested contracts and never leak forwarding.secret.
    let mut node_info_cmd = mcpm(home.path());
    node_info_cmd
        .args(["node", "info", "--json"])
        .arg(node_dir.path());
    let node_info = run_ok(node_info_cmd);
    assert!(
        node_info.stderr.is_empty(),
        "JSON mode must keep stderr 0 bytes: {:?}",
        String::from_utf8_lossy(&node_info.stderr)
    );
    let node_info_stdout = String::from_utf8(node_info.stdout).unwrap();
    assert!(
        !node_info_stdout.contains("SUPER_SECRET_DO_NOT_LEAK"),
        "forwarding.secret content must never be exposed"
    );
    let parsed: serde_json::Value = serde_json::from_str(node_info_stdout.trim()).unwrap();
    assert_eq!(parsed["domain"], "node");
    assert_eq!(parsed["identity"]["type"], "velocity");
    assert_eq!(parsed["identity"]["version"], "4.3.1");
    assert_eq!(parsed["identity"]["build"], "45");
    assert_eq!(parsed["configuration"]["node_toml"], true);
    assert_eq!(parsed["velocity_toml"]["status"], "loaded");
    assert_eq!(parsed["velocity_toml"]["summary"]["bind"], "0.0.0.0:25577");
    assert_eq!(parsed["velocity_toml"]["summary"]["bind_port"], 25577);
    assert_eq!(
        parsed["velocity_toml"]["summary"]["forwarding_mode"],
        "modern"
    );
    assert_eq!(
        parsed["velocity_toml"]["summary"]["secret_status"],
        "present"
    );
    assert_eq!(
        parsed["velocity_toml"]["summary"]["server_addresses"]["lobby"],
        "127.0.0.1:30066"
    );
    assert!(parsed["remote"].is_null());

    let mut top_info_cmd = mcpm(home.path());
    top_info_cmd.args(["info", "--json"]).arg(node_dir.path());
    let top_info = run_ok(top_info_cmd);
    assert!(top_info.stderr.is_empty());
    assert_eq!(
        String::from_utf8(top_info.stdout).unwrap(),
        node_info_stdout
    );

    let mut tools_info_cmd = mcpm_tools(home.path());
    tools_info_cmd
        .args(["node", "info", "--json"])
        .arg(node_dir.path());
    let tools_info = run_ok(tools_info_cmd);
    assert!(tools_info.stderr.is_empty());
    assert_eq!(
        String::from_utf8(tools_info.stdout).unwrap(),
        node_info_stdout
    );

    // Default non-TTY `node info` emits ANSI-free Plain Console key-value output without secrets.
    let mut plain_info_cmd = mcpm(home.path());
    plain_info_cmd.args(["node", "info"]).arg(node_dir.path());
    let plain_info = run_ok(plain_info_cmd);
    let plain_stdout = String::from_utf8(plain_info.stdout).unwrap();
    assert!(!plain_stdout.contains("\x1b["), "{plain_stdout:?}");
    assert!(!plain_stdout.contains("SUPER_SECRET_DO_NOT_LEAK"));
    assert!(plain_stdout.contains("Domain: node"), "{plain_stdout}");
    assert!(
        plain_stdout.contains("Identity: velocity 4.3.1 (build 45)"),
        "{plain_stdout}"
    );
    assert!(
        plain_stdout.contains("Velocity TOML: loaded"),
        "{plain_stdout}"
    );
    assert!(
        plain_stdout.contains("Servers: lobby=127.0.0.1:30066, survival=127.0.0.1:30067"),
        "{plain_stdout}"
    );

    // Top-level `mcpm status` and `mcpm node status` auto-route to the 13-column Node TSV.
    let mut top_status_cmd = mcpm(home.path());
    top_status_cmd
        .args(["status", "-H", "--tsv"])
        .arg(node_dir.path());
    let top_status = run_ok(top_status_cmd);
    let status_lines: Vec<String> = String::from_utf8(top_status.stdout)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(status_lines.len(), 2, "{status_lines:?}");
    assert_eq!(
        status_lines[0],
        "target\tstate\tstage\trun_id\tpid\tuptime_ms\tplanned_port\tport_source\tlisten\tjava_listen\tlisteners\torigin\tdetail"
    );
    let status_cols: Vec<&str> = status_lines[1].split('\t').collect();
    assert_eq!(status_cols.len(), 13, "{status_cols:?}");
    assert_eq!(
        status_cols[0],
        fs::canonicalize(node_dir.path())
            .unwrap()
            .to_str()
            .unwrap()
    );
    assert_eq!(status_cols[1], "no_managed_run");
    assert!(status_cols[2..].iter().all(|field| field.is_empty()));

    // Top-level `info --upgrade` must be rejected on a Node workspace.
    let mut upgrade_on_node = mcpm(home.path());
    upgrade_on_node.args(["info", "-u"]).arg(node_dir.path());
    let out = run_err(upgrade_on_node);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Velocity Node") || stderr.contains("--upgrade"),
        "{stderr}"
    );

    // Server-only commands (`add-loader`, `mods list`, `init --force`) must fail on a Node workspace.
    let mut add_loader_on_node = mcpm(home.path());
    add_loader_on_node
        .args(["add-loader", "fabric", "-s"])
        .arg(node_dir.path());
    let out = run_err(add_loader_on_node);
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("Velocity Node"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let mut mods_on_node = mcpm(home.path());
    mods_on_node
        .args(["mods", "list", "--tsv", "-s"])
        .arg(node_dir.path());
    let out = run_err(mods_on_node);
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("Velocity Node"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let mut cross_init_server = mcpm(home.path());
    cross_init_server
        .args([
            "init",
            "--force",
            "--no-git",
            "-v",
            "1.21.1",
            "-l",
            "vanilla",
        ])
        .arg(node_dir.path());
    let out = run_err(cross_init_server);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("cannot convert") && stderr.contains("mcpm node init"),
        "{stderr}"
    );

    // Explicit `mcpm node info`, `mcpm node status`, and `mcpm node init --force` must reject a Server workspace.
    let mut node_info_on_server = mcpm(home.path());
    node_info_on_server
        .args(["node", "info"])
        .arg(server_dir.path());
    let out = run_err(node_info_on_server);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("Minecraft Server"), "{stderr}");

    let mut node_status_on_server = mcpm(home.path());
    node_status_on_server
        .args(["node", "status", "--tsv"])
        .arg(server_dir.path());
    let out = run_err(node_status_on_server);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("Minecraft Server"), "{stderr}");

    let mut cross_init_node = mcpm(home.path());
    cross_init_node
        .args(["node", "init", "--force", "--no-git", "-v", "4.3.1"])
        .arg(server_dir.path());
    let out = run_err(cross_init_node);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("cannot convert") && stderr.contains("mcpm init"),
        "{stderr}"
    );

    // node init -c auth=... writes an active [authlib-injector] table into node.toml.
    let auth_init_dir = tempfile::tempdir().unwrap();
    let mut auth_init = mcpm(home.path());
    auth_init
        .args([
            "node",
            "init",
            "--no-git",
            "-v",
            "4.3.1",
            "-e",
            "jar@velocity.jar",
            "-c",
            "auth=https://auth.example/api/yggdrasil/",
        ])
        .arg(auth_init_dir.path());
    run_ok(auth_init);
    let auth_node_toml = fs::read_to_string(auth_init_dir.path().join("node.toml")).unwrap();
    assert!(
        auth_node_toml.contains("\n[authlib-injector]")
            && auth_node_toml.contains("apiUrl = \"https://auth.example/api/yggdrasil/\""),
        "{auth_node_toml}"
    );

    // Help for both `mcpm launch` and `mcpm node launch` exposes Auth options without Server-only badge.
    for help_args in [&["launch", "--help"][..], &["node", "launch", "--help"][..]] {
        let mut cmd = mcpm(home.path());
        cmd.args(help_args);
        let out = run_ok(cmd);
        let help_text = String::from_utf8(out.stdout).unwrap();
        assert!(help_text.contains("Auth options:"), "{help_text}");
        assert!(
            !help_text.contains("Auth options [Minecraft Server Only]"),
            "{help_text}"
        );
        assert!(help_text.contains("-A, --auth"), "{help_text}");
        assert!(help_text.contains("--auth-jar-policy"), "{help_text}");
        assert!(help_text.contains("--mirrors"), "{help_text}");
        assert!(help_text.contains("--mirror-timeout"), "{help_text}");
    }

    // Unrecognized manual init without `-e` skips writing `node.toml`.
    let minimal_node = tempfile::tempdir().unwrap();
    let mut minimal_init = mcpm(home.path());
    minimal_init
        .args(["node", "init", "--no-git", "--unrecognized", "--json"])
        .arg(minimal_node.path());
    let out = run_ok(minimal_init);
    assert!(out.stderr.is_empty());
    let minimal_json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(minimal_json["node"]["identity"]["type"], "unrecognized");
    assert!(minimal_json["node"]["identity"]["version"].is_null());
    assert!(minimal_json["node"]["identity"]["build"].is_null());
    assert_eq!(minimal_json["node"]["configuration"]["node_toml"], false);
    assert_eq!(minimal_json["publication"]["entry_configured"], false);
    assert!(!minimal_node.path().join("node.toml").exists());
}

#[cfg(unix)]
#[test]
fn mock_velocity_managed_lifecycle_auto_routes_and_sends_graceful_shutdown() {
    use std::os::unix::fs::PermissionsExt;

    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    init_node_with_entry(home.path(), root.path());

    // Mock Java executable simulating Velocity console startup, optional first-boot velocity.toml
    // generation, command echo, and `shutdown` exit.
    let runner = root.path().join("runner");
    fs::write(
        &runner,
        r#"#!/bin/sh
printf '%s\n' "$@" > argv.log
printf '[00:00:01 INFO]: Booting up Velocity 4.3.1 (git-test-b45)...\n'
if [ -f write-velocity-toml ]; then
  printf 'bind = "0.0.0.0:25577"\n' > velocity.toml.tmp
  mv velocity.toml.tmp velocity.toml
fi
printf '[00:00:01 INFO]: Done (0.52s)!\n'
while IFS= read -r line; do
  printf '%s\n' "$line" >> commands.log
  if [ "$line" = "shutdown" ]; then
    printf '[00:00:03 INFO]: Shutting down the proxy...\n'
    exit 0
  fi
  printf '[00:00:02 INFO]: echo:%s\n' "$line"
done
exit 0
"#,
    )
    .unwrap();
    fs::set_permissions(&runner, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(root.path().join("velocity.jar"), b"stub").unwrap();
    fs::write(
        root.path().join("node.toml"),
        "version = 1\n[java]\nexecutable = \"./runner\"\n[entry]\ntype = \"jar\"\npath = \"velocity.jar\"\n",
    )
    .unwrap();

    // Server-only launch options must be rejected before spawning Java.
    for rejected_args in [
        vec!["launch", "-D", "-w", "rcon"],
        vec!["launch", "-D", "-c", "rcon"],
        vec!["launch", "-D", "--world", "world"],
    ] {
        let mut cmd = mcpm(home.path());
        cmd.args(&rejected_args).arg(root.path());
        run_err(cmd);
        assert!(
            !root.path().join("argv.log").exists(),
            "rejected launch {rejected_args:?} must not spawn Java"
        );
    }

    // --auth-jar-policy on a Node without authlib-injector enabled fails cleanly before Java starts.
    let mut bad_policy = mcpm(home.path());
    bad_policy
        .args(["node", "launch", "-D", "--auth-jar-policy", "local"])
        .arg(root.path());
    let policy_err = run_err(bad_policy);
    assert!(
        String::from_utf8_lossy(&policy_err.stderr)
            .contains("--auth-jar-policy requires an enabled authlib-injector configuration"),
        "{}",
        String::from_utf8_lossy(&policy_err.stderr)
    );
    assert!(!root.path().join("argv.log").exists());

    // Launch via top-level `mcpm launch` (auto-routed to Node!) with -m, -p, -E, -A, manual JAR,
    // --mirrors, and -D -w done.
    fs::write(root.path().join("manual-auth.jar"), b"stub-agent").unwrap();
    let mut launch = mcpm(home.path());
    launch
        .args([
            "launch",
            "-D",
            "-w",
            "done",
            "-m",
            "256M:512M",
            "-p",
            "25577",
            "-E",
            "-Dproxy.test=1",
            "-A",
            "https://auth.example/api/yggdrasil/",
            "-O",
            "authlib-injector.jar=manual-auth.jar",
            "--mirrors",
            "official",
            "--json",
        ])
        .arg(root.path());
    let launch_out = run_ok(launch);
    assert!(launch_out.stderr.is_empty(), "{launch_out:?}");
    let launch_json: serde_json::Value = serde_json::from_slice(&launch_out.stdout).unwrap();
    assert_eq!(launch_json["domain"], "node");
    assert!(launch_json["channel"].is_null());
    assert_eq!(launch_json["actual_channel"], "stdin");
    assert_eq!(launch_json["waited"], "done");
    let run_id = launch_json["run_id"]
        .as_str()
        .expect("detached launch JSON must contain run_id")
        .to_owned();
    assert!(!run_id.is_empty(), "detached launch must print run_id");

    // Verify translated JVM/auth/proxy arguments arrived at mock Java.
    let expected_agent = format!(
        "-javaagent:{}=https://auth.example/api/yggdrasil/",
        fs::canonicalize(root.path())
            .unwrap()
            .join("manual-auth.jar")
            .display()
    );
    let argv = fs::read_to_string(root.path().join("argv.log")).unwrap();
    let argv_lines: Vec<&str> = argv.lines().collect();
    assert_eq!(
        argv_lines,
        vec![
            "-Xms256M",
            "-Xmx512M",
            "-Dproxy.test=1",
            expected_agent.as_str(),
            "-jar",
            "velocity.jar",
            "--port",
            "25577",
        ]
    );

    // Top-level `mcpm status` and `mcpm node status` report running + done + planned port 25577.
    let mut status_cmd = mcpm(home.path());
    status_cmd
        .args(["status", "-H", "--tsv"])
        .arg(root.path());
    let status_out = run_ok(status_cmd);
    let status_text = String::from_utf8(status_out.stdout).unwrap();
    let row = status_text.lines().nth(1).unwrap();
    let cols: Vec<&str> = row.split('\t').collect();
    assert_eq!(cols.len(), 13, "{cols:?}");
    assert_eq!(cols[1], "running");
    assert_eq!(cols[2], "done");
    assert_eq!(cols[3], run_id);
    assert_eq!(cols[6], "25577");
    assert_eq!(cols[7], "argument");
    assert_eq!(cols[11], "direct");

    // Top-level `mcpm logs` captures Velocity startup logs.
    let mut logs_cmd = mcpm(home.path());
    logs_cmd.args(["logs"]).arg(root.path());
    let logs_out = run_ok(logs_cmd);
    let logs_text = String::from_utf8(logs_out.stdout).unwrap();
    assert!(logs_text.contains("Done (0.52s)!"), "{logs_text}");

    // Server-only RCON flags on running Node must be rejected cleanly.
    let mut exec_rcon = mcpm(home.path());
    exec_rcon
        .args(["exec", "-r", "-s"])
        .arg(root.path())
        .args(["velocity", "info"]);
    let out = run_err(exec_rcon);
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("RCON"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let mut wait_rcon = mcpm(home.path());
    wait_rcon.args(["wait", "-u", "rcon"]).arg(root.path());
    let out = run_err(wait_rcon);
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("RCON"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // Top-level `mcpm exec` delivers Velocity console commands over stdin.
    let mut exec_cmd = mcpm(home.path());
    exec_cmd
        .args(["exec", "-s"])
        .arg(root.path())
        .args(["velocity", "info"]);
    run_ok(exec_cmd);

    // Top-level `mcpm stop` sends `CommandPayload::GracefulStop` -> Velocity's `shutdown`.
    let mut stop_cmd = mcpm(home.path());
    stop_cmd.args(["stop"]).arg(root.path());
    let stop_out = run_ok(stop_cmd);
    assert!(stop_out.stderr.is_empty(), "{stop_out:?}");
    let stop_text = String::from_utf8(stop_out.stdout).unwrap();
    assert!(
        stop_text.starts_with("Stopped node (exit=EXITED(0), run_id="),
        "{stop_text}"
    );

    let commands = fs::read_to_string(root.path().join("commands.log")).unwrap();
    let command_lines: Vec<&str> = commands.lines().collect();
    assert_eq!(command_lines, vec!["velocity info", "shutdown"]);

    // Final `mcpm node status` reflects clean exit.
    let mut final_status_cmd = mcpm(home.path());
    final_status_cmd
        .args(["node", "status", "--tsv"])
        .arg(root.path());
    let final_out = run_ok(final_status_cmd);
    let final_stdout = String::from_utf8(final_out.stdout).unwrap();
    let final_cols: Vec<&str> = final_stdout.trim_end_matches('\n').split('\t').collect();
    assert_eq!(final_cols.len(), 13, "{final_cols:?}");
    assert_eq!(final_cols[1], "exited");
    assert_eq!(final_cols[11], "direct");
    assert_eq!(final_cols[12], "exited");

    // Second boot via `mcpm node launch` with NO pre-existing `velocity.toml` and NO `-p`
    // override: mock Java generates `velocity.toml` before `Done`, and `mcpm status --raw`
    // must lazily discover planned_port = 25577 from `velocity.toml`.
    assert!(!root.path().join("velocity.toml").exists());
    fs::write(root.path().join("write-velocity-toml"), "").unwrap();

    let mut lazy_launch = mcpm(home.path());
    lazy_launch
        .args(["node", "launch", "-D", "-w", "done", "--json"])
        .arg(root.path());
    let lazy_launch_out = run_ok(lazy_launch);
    let lazy_launch_json: serde_json::Value =
        serde_json::from_slice(&lazy_launch_out.stdout).unwrap();
    let lazy_run_id = lazy_launch_json["run_id"].as_str().unwrap().to_owned();
    assert!(!lazy_run_id.is_empty());
    assert!(root.path().join("velocity.toml").is_file());

    let mut lazy_status = mcpm(home.path());
    lazy_status
        .args(["status", "--tsv"])
        .arg(root.path());
    let lazy_status_out = run_ok(lazy_status);
    let lazy_status_stdout = String::from_utf8(lazy_status_out.stdout).unwrap();
    let lazy_cols: Vec<&str> = lazy_status_stdout
        .trim_end_matches('\n')
        .split('\t')
        .collect();
    assert_eq!(lazy_cols.len(), 13, "{lazy_cols:?}");
    assert_eq!(lazy_cols[1], "running");
    assert_eq!(lazy_cols[2], "done");
    assert_eq!(lazy_cols[3], lazy_run_id);
    assert_eq!(lazy_cols[6], "25577");
    assert_eq!(lazy_cols[7], "velocity.toml");
    assert_eq!(lazy_cols[11], "direct");

    let mut lazy_stop = mcpm(home.path());
    lazy_stop
        .args(["node", "stop", "--json"])
        .arg(root.path());
    let lazy_stop_out = run_ok(lazy_stop);
    assert!(lazy_stop_out.stderr.is_empty(), "{lazy_stop_out:?}");
    let lazy_stop_val: serde_json::Value =
        serde_json::from_slice(&lazy_stop_out.stdout).unwrap();
    assert_eq!(lazy_stop_val["action"], "stopped");
    assert_eq!(lazy_stop_val["state"], "exited");
    assert_eq!(lazy_stop_val["domain"], "node");
    assert_eq!(lazy_stop_val["exit"]["kind"], "exited");
    assert_eq!(lazy_stop_val["exit"]["shell_code"], 0);
}
