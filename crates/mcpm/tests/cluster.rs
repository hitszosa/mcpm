//! End-to-end CLI integration tests for Velocity cluster orchestration:
//! nested Velocity + diamond shared target launch, first-boot JAR `velocity.toml` extraction,
//! 17-column unified `status` TSV & `--no-graph`, single-layer `reload` (`--no-start` & partial
//! failure warnings), `--no-cluster`, 3-way `onStop` shutdown & `kill` isolation, and
//! cross-domain rejections on Minecraft Server workspaces.

#![cfg(unix)]

use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::{Duration, Instant},
};

use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const SAMPLE_DEFAULT_VELOCITY_TOML: &str = r#"# Velocity default config
config-version = "2.7"
bind = "0.0.0.0:25565"
motd = "<#09add3>A Velocity Server"

[servers]
lobby = "127.0.0.1:30066"
factions = "127.0.0.1:30067"
try = ["lobby"]

[forced-hosts]
"lobby.example.com" = ["lobby"]
"#;

const SERVER_RUNNER_SCRIPT: &str = r#"#!/bin/sh
printf '%s\n' "$@" > args.log
printf '[00:00:01 INFO]: Done (0.10s)! For help, type "help"\n'
while IFS= read -r line; do
  printf '%s\n' "$line" >> commands.log
  if [ "$line" = "stop" ]; then
    printf '[00:00:02 INFO]: Stopping server\n'
    exit 0
  fi
done
exit 0
"#;

const NODE_RUNNER_SCRIPT: &str = r#"#!/bin/sh
printf '%s\n' "$@" > args.log
printf '[00:00:01 INFO]: Done (0.10s)!\n'
while IFS= read -r line; do
  printf '%s\n' "$line" >> commands.log
  if [ "$line" = "shutdown" ]; then
    printf '[00:00:02 INFO]: Shutting down the proxy...\n'
    exit 0
  fi
done
exit 0
"#;

fn mcpm(home: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mcpm"));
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

/// Ensures any managed workspace started during a test is killed even if an assertion fails.
struct CleanupGuard {
    home: PathBuf,
    workspaces: Vec<PathBuf>,
}

impl CleanupGuard {
    fn new(home: &Path) -> Self {
        Self {
            home: home.to_path_buf(),
            workspaces: Vec::new(),
        }
    }

    fn track(&mut self, dir: &Path) {
        self.workspaces.push(dir.to_path_buf());
    }
}

impl Drop for CleanupGuard {
    fn drop(&mut self) {
        for ws in &self.workspaces {
            let mut cmd = mcpm(&self.home);
            cmd.args(["kill"]).arg(ws);
            let _ = cmd.stdin(Stdio::null()).output();
        }
    }
}

fn allocate_free_ports(count: usize) -> Vec<u16> {
    let mut listeners = Vec::with_capacity(count);
    let mut ports = Vec::with_capacity(count);
    for _ in 0..count {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        ports.push(listener.local_addr().unwrap().port());
        listeners.push(listener);
    }
    drop(listeners);
    ports
}

fn write_velocity_jar(path: &Path) {
    let file = File::create(path).unwrap();
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zip.start_file("default-velocity.toml", options).unwrap();
    zip.write_all(SAMPLE_DEFAULT_VELOCITY_TOML.as_bytes())
        .unwrap();
    zip.finish().unwrap();
}

fn create_mock_server(home: &Path, dir: &Path, loader: &str, properties_port: Option<u16>) {
    let mut cmd = mcpm(home);
    cmd.args([
        "init",
        "--no-git",
        "--minecraft-version",
        "1.21.4",
        "--loader",
        loader,
    ]);
    if loader != "vanilla" {
        cmd.args(["--loader-version", "1.0.0"]);
    }
    cmd.arg(dir);
    run_ok(cmd);

    let runner = dir.join("runner");
    fs::write(&runner, SERVER_RUNNER_SCRIPT).unwrap();
    fs::set_permissions(&runner, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(dir.join("server.jar"), b"stub").unwrap();
    fs::write(
        dir.join("launch.toml"),
        "version = 1\n[entry]\ntype = \"jar\"\npath = \"server.jar\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("conf.toml"),
        "version = 1\n[java]\nexecutable = \"./runner\"\n[server]\nnogui = true\n",
    )
    .unwrap();
    if let Some(port) = properties_port {
        fs::write(
            dir.join("server.properties"),
            format!("server-port={port}\n"),
        )
        .unwrap();
    }
}

fn create_mock_node(home: &Path, dir: &Path, node_toml: &str) {
    let mut cmd = mcpm(home);
    cmd.args([
        "node",
        "init",
        "--no-git",
        "-v",
        "4.3.1",
        "-b",
        "45",
    ])
    .arg(dir);
    run_ok(cmd);

    let runner = dir.join("runner");
    fs::write(&runner, NODE_RUNNER_SCRIPT).unwrap();
    fs::set_permissions(&runner, fs::Permissions::from_mode(0o700)).unwrap();
    write_velocity_jar(&dir.join("velocity.jar"));
    fs::write(dir.join("node.toml"), node_toml).unwrap();
}

fn status_state(home: &Path, dir: &Path, no_graph: bool) -> String {
    let mut cmd = mcpm(home);
    cmd.args(["status", "--tsv"]).arg(dir);
    if no_graph {
        cmd.arg("--no-graph");
    }
    let out = run_ok(cmd);
    let stdout = String::from_utf8(out.stdout).unwrap();
    stdout
        .lines()
        .next()
        .unwrap_or("")
        .split('\t')
        .nth(1)
        .unwrap_or("")
        .to_owned()
}

fn wait_until_exited(home: &Path, dir: &Path, no_graph: bool, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if status_state(home, dir, no_graph) == "exited" {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!(
        "workspace {} did not reach exited within {:?} (state={})",
        dir.display(),
        timeout,
        status_state(home, dir, no_graph)
    );
}

#[test]
fn velocity_cluster_cli_end_to_end_topology_reload_shutdown_and_domain_gates() {
    let home = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let mut guard = CleanupGuard::new(home.path());

    let ports = allocate_free_ports(7);
    let root_port = ports[0];
    let lobby_port = ports[1];
    let pool_ports: Vec<String> = ports[2..].iter().map(u16::to_string).collect();
    let port_range = pool_ports.join(",");

    let root_dir = workspace.path().join("root");
    let sub_dir = workspace.path().join("sub-proxy");
    let lobby_dir = workspace.path().join("lobby");
    let survival_dir = workspace.path().join("survival");
    let bed_dir = workspace.path().join("bed");
    let creative_dir = workspace.path().join("creative");
    let standalone_srv_dir = workspace.path().join("standalone-srv");
    for dir in [
        &root_dir,
        &sub_dir,
        &lobby_dir,
        &survival_dir,
        &bed_dir,
        &creative_dir,
        &standalone_srv_dir,
    ] {
        fs::create_dir_all(dir).unwrap();
        guard.track(dir);
    }

    create_mock_server(home.path(), &lobby_dir, "paper", Some(lobby_port));
    create_mock_server(home.path(), &survival_dir, "fabric", None);
    create_mock_server(home.path(), &bed_dir, "paper", None);
    create_mock_server(home.path(), &creative_dir, "vanilla", None);
    create_mock_server(home.path(), &standalone_srv_dir, "vanilla", None);

    // 1. Cross-domain rejections against a Minecraft Server workspace.
    let mut top_reload_server = mcpm(home.path());
    top_reload_server
        .args(["reload"])
        .arg(&standalone_srv_dir);
    let out = run_err(top_reload_server);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("requires a Velocity Node workspace") && stderr.contains("Tip:"),
        "expected domain mismatch with Tip, got:\n{stderr}"
    );

    let mut node_reload_server = mcpm(home.path());
    node_reload_server
        .args(["node", "reload"])
        .arg(&standalone_srv_dir);
    let out = run_err(node_reload_server);
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("requires a Velocity Node workspace")
    );

    let mut no_cluster_server = mcpm(home.path());
    no_cluster_server
        .args(["launch", "--no-cluster", "-D"])
        .arg(&standalone_srv_dir);
    let out = run_err(no_cluster_server);
    assert!(
        String::from_utf8_lossy(&out.stderr)
            .contains("--no-cluster is only supported for Velocity Node workspaces"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let mut no_graph_server = mcpm(home.path());
    no_graph_server
        .args(["status", "--no-graph", "--tsv"])
        .arg(&standalone_srv_dir);
    let out = run_err(no_graph_server);
    assert!(
        String::from_utf8_lossy(&out.stderr)
            .contains("--no-graph is only supported for Velocity Node workspaces"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let mut dynamic_server = mcpm(home.path());
    dynamic_server
        .args(["status", "-d", "--tsv"])
        .arg(&standalone_srv_dir);
    let out = run_err(dynamic_server);
    assert!(
        String::from_utf8_lossy(&out.stderr)
            .contains("--dynamic is only supported for Velocity Node workspaces"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // 2. Configure nested Velocity cluster with diamond shared `lobby`.
    let sub_toml = format!(
        r#"version = 1
[java]
executable = "./runner"
[entry]
type = "jar"
path = "velocity.jar"

[cluster]
portRange = "{port_range}"
onStop = "always"

[cluster.servers]
lobby = {{ path = "../lobby", port = "auto", onStop = "keep" }}
bed = {{ path = "../bed", port = "auto", onStop = "always" }}
"#
    );
    create_mock_node(home.path(), &sub_dir, &sub_toml);

    let root_toml = format!(
        r#"version = 1
[java]
executable = "./runner"
[entry]
type = "jar"
path = "velocity.jar"
[proxy]
port = {root_port}

[cluster]
portRange = "{port_range}"
onStop = "owned"
try = ["lobby"]

[cluster.servers]
lobby = {{ path = "../lobby", port = "inherit" }}
survival = {{ path = "../survival", port = "auto" }}
minigames = {{ path = "../sub-proxy", port = "auto", onStop = "keep" }}
legacy = {{ address = "192.168.1.20:25565" }}
"#
    );
    create_mock_node(home.path(), &root_dir, &root_toml);

    // Verify `mcpm info --json` exposes structured `[cluster]` topology with 0-byte stderr.
    let mut info_cmd = mcpm(home.path());
    info_cmd.args(["info", "--json"]).arg(&root_dir);
    let info_out = run_ok(info_cmd);
    assert!(info_out.stderr.is_empty());
    let info_json: serde_json::Value = serde_json::from_slice(&info_out.stdout).unwrap();
    assert_eq!(info_json["domain"], "node");
    let cluster_servers = info_json["cluster"]["servers"].as_array().unwrap();
    assert_eq!(cluster_servers.len(), 4, "{cluster_servers:?}");
    let legacy = cluster_servers
        .iter()
        .find(|entry| entry["route"] == "legacy")
        .unwrap();
    assert_eq!(legacy["target"]["kind"], "external");
    assert_eq!(legacy["target"]["address"], "192.168.1.20:25565");

    // 3. Test `--no-cluster`: starts ONLY root Velocity without touching children.
    let mut no_cluster_launch = mcpm(home.path());
    no_cluster_launch
        .args(["launch", "--no-cluster", "-D", "-w", "done"])
        .arg(&root_dir);
    run_ok(no_cluster_launch);
    assert_eq!(status_state(home.path(), &lobby_dir, false), "no_managed_run");
    assert_eq!(status_state(home.path(), &sub_dir, true), "no_managed_run");
    let mut stop_solo = mcpm(home.path());
    stop_solo.args(["stop"]).arg(&root_dir);
    run_ok(stop_solo);

    // 4. Full recursive cluster launch (`mcpm launch -D -w done`) with first-boot JAR extraction.
    assert!(!root_dir.join("velocity.toml").exists());
    assert!(!sub_dir.join("velocity.toml").exists());
    let mut launch_cmd = mcpm(home.path());
    launch_cmd
        .args(["launch", "-D", "-w", "done", "--json"])
        .arg(&root_dir);
    let launch_out = run_ok(launch_cmd);
    let launch_json: serde_json::Value = serde_json::from_slice(&launch_out.stdout).unwrap();
    let root_run_id = launch_json["run_id"].as_str().unwrap().to_owned();
    assert!(!root_run_id.is_empty());

    let root_vtoml = fs::read_to_string(root_dir.join("velocity.toml")).unwrap();
    assert!(root_vtoml.contains(&format!("lobby = \"127.0.0.1:{lobby_port}\"")));
    assert!(root_vtoml.contains("legacy = \"192.168.1.20:25565\""));
    assert!(!root_vtoml.contains("factions"));
    assert!(!root_vtoml.contains("lobby.example.com"));

    // 5. `mcpm status --tsv -H` emits unified 17-column TSV (row 1 = root, subsequent rows = DFS).
    let mut status_cmd = mcpm(home.path());
    status_cmd
        .args(["status", "--tsv", "-H"])
        .arg(&root_dir);
    let status_out = run_ok(status_cmd);
    let status_text = String::from_utf8(status_out.stdout).unwrap();
    let rows: Vec<Vec<&str>> = status_text
        .lines()
        .map(|line| line.split('\t').collect())
        .collect();
    assert_eq!(
        rows[0],
        vec![
            "parent_path",
            "route",
            "target_kind",
            "target",
            "domain",
            "loader",
            "state",
            "stage",
            "run_id",
            "pid",
            "planned_addr",
            "routed_addr",
            "listening",
            "port_policy",
            "on_stop",
            "origin",
            "flag"
        ]
    );
    // Header + root + 4 direct children (legacy, lobby, minigames, survival) + 2 sub children (bed, lobby)
    assert_eq!(rows.len(), 8, "unexpected rows:\n{status_text}");
    for row in &rows {
        assert_eq!(row.len(), 17, "every row must have 17 columns: {row:?}");
    }
    // Row 1 is root Velocity itself.
    let root_row = &rows[1];
    assert_eq!(root_row[0], "");
    assert_eq!(root_row[1], "");
    assert_eq!(root_row[2], "managed");
    assert_eq!(root_row[4], "node");
    assert_eq!(root_row[5], "velocity");
    assert_eq!(root_row[6], "running");
    assert_eq!(root_row[7], "done");
    assert_eq!(root_row[8], root_run_id);
    assert_eq!(root_row[10], format!(":{root_port}"));
    assert_eq!(root_row[15], "direct");
    assert_eq!(root_row[16], "ok");

    // Check diamond shared `lobby` under `sub-proxy` has flag = "shared".
    let shared_lobby_row = rows
        .iter()
        .skip(2)
        .find(|row| row[1] == "lobby" && row[16] == "shared")
        .expect("expected folded shared lobby row");
    assert_eq!(shared_lobby_row[5], "paper");
    assert_eq!(shared_lobby_row[10], format!("127.0.0.1:{lobby_port}"));

    let external_row = rows
        .iter()
        .skip(2)
        .find(|row| row[1] == "legacy")
        .expect("expected legacy external row");
    assert_eq!(external_row[2], "external");
    assert_eq!(external_row[5], "external");
    assert_eq!(external_row[6], "unmanaged");
    assert_eq!(external_row[10], "192.168.1.20:25565");
    assert_eq!(external_row[16], "ok");

    // 6. `mcpm status --no-graph --tsv -H` returns 13-column single-node TSV.
    let mut no_graph_cmd = mcpm(home.path());
    no_graph_cmd
        .args(["status", "--no-graph", "--tsv", "-H"])
        .arg(&root_dir);
    let no_graph_out = run_ok(no_graph_cmd);
    let no_graph_lines: Vec<&str> = std::str::from_utf8(&no_graph_out.stdout)
        .unwrap()
        .lines()
        .collect();
    assert_eq!(no_graph_lines.len(), 2);
    assert_eq!(
        no_graph_lines[0],
        "target\tstate\tstage\trun_id\tpid\tuptime_ms\tplanned_port\tport_source\tlisten\tjava_listen\tlisteners\torigin\tdetail"
    );
    assert_eq!(no_graph_lines[1].split('\t').count(), 13);

    // 6b. `mcpm status -d --interval 150ms --tsv -H` streams blank-line-separated 17-column frames
    //     with the TSV header on frame 1 only, and exits cleanly when stdout closes.
    let mut dynamic_cmd = mcpm(home.path());
    dynamic_cmd
        .args(["status", "-d", "--interval", "150ms", "--tsv", "-H"])
        .arg(&root_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = dynamic_cmd.spawn().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);
    let mut frames: Vec<Vec<String>> = vec![Vec::new()];
    let mut line = String::new();
    while frames.len() < 2 || frames[1].len() < 7 {
        line.clear();
        let read = reader.read_line(&mut line).unwrap();
        assert!(read > 0, "dynamic raw stream ended early: {frames:?}");
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            frames.push(Vec::new());
        } else {
            frames.last_mut().unwrap().push(trimmed.to_owned());
        }
    }
    drop(reader);
    let dynamic_exit = child.wait().unwrap();
    assert!(
        dynamic_exit.success(),
        "dynamic status must exit cleanly on broken pipe, got {dynamic_exit:?}"
    );
    assert_eq!(frames[0].len(), 8, "frame 1 = header + 7 rows: {:?}", frames[0]);
    assert!(frames[0][0].starts_with("parent_path\troute\t"));
    assert_eq!(frames[1].len(), 7, "frame 2 = 7 data rows without repeated header: {:?}", frames[1]);
    assert!(!frames[1][0].starts_with("parent_path\troute\t"));
    for row in frames[0].iter().chain(frames[1].iter()) {
        assert_eq!(row.split('\t').count(), 17, "expected 17 TSV columns: {row}");
    }

    // 7. `mcpm reload`: hot-add `creative`, test `--no-start`, then start it, then test partial failure.
    let updated_root_toml = format!(
        r#"{root_toml}
creative = {{ path = "../creative", port = "auto", onStop = "owned" }}
"#
    );
    fs::write(root_dir.join("node.toml"), &updated_root_toml).unwrap();

    let mut reload_no_start = mcpm(home.path());
    reload_no_start
        .args(["reload", "--no-start", "--json"])
        .arg(&root_dir);
    let out = run_ok(reload_no_start);
    assert!(out.stderr.is_empty(), "{out:?}");
    let reload_val: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(reload_val["cluster_configured"], true);
    assert_eq!(reload_val["proxy_running"], true);
    assert_eq!(reload_val["reloaded_proxy"], true);
    let routes = reload_val["routes"].as_array().unwrap();
    let creative_skipped = routes
        .iter()
        .find(|entry| entry["route"] == "creative")
        .expect("expected creative route in reload output");
    assert_eq!(creative_skipped["action"], "skipped");
    assert_eq!(creative_skipped["domain"], "server");
    assert!(creative_skipped["port"].is_null());
    let legacy_entry = routes
        .iter()
        .find(|entry| entry["route"] == "legacy")
        .expect("expected legacy route in reload output");
    assert_eq!(legacy_entry["action"], "external");
    assert!(legacy_entry["target"].is_null());

    // Now run normal `mcpm node reload --json` to start `creative`.
    let mut reload_start = mcpm(home.path());
    reload_start
        .args(["node", "reload", "--json"])
        .arg(&root_dir);
    let out = run_ok(reload_start);
    assert!(out.stderr.is_empty(), "{out:?}");
    let reload_start_val: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let creative_started = reload_start_val["routes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["route"] == "creative")
        .expect("expected creative route in reload output");
    assert_eq!(creative_started["action"], "started");
    assert!(creative_started["port"].as_u64().is_some());
    assert!(creative_started["run_id"].is_string());
    assert!(
        fs::read_to_string(root_dir.join("velocity.toml"))
            .unwrap()
            .contains("creative = ")
    );
    // Verify single-layer reload did NOT cascade `velocity reload` to `sub_proxy`.
    let sub_commands = fs::read_to_string(sub_dir.join("commands.log")).unwrap_or_default();
    assert!(
        !sub_commands.contains("velocity reload"),
        "reload must never cascade to child Velocity nodes: {sub_commands}"
    );

    // Add a broken route and verify non-fatal failure warning on stderr + `failed` in Plain Console
    // and embedded `issues` with 0-byte stderr in `--json`.
    let broken_root_toml = format!(
        r#"{updated_root_toml}
broken = {{ path = "../does-not-exist", port = "auto" }}
"#
    );
    fs::write(root_dir.join("node.toml"), &broken_root_toml).unwrap();
    let mut reload_broken = mcpm(home.path());
    reload_broken.args(["reload"]).arg(&root_dir);
    let out = run_ok(reload_broken);
    let broken_stdout = String::from_utf8(out.stdout).unwrap();
    let broken_stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        broken_stdout.contains("status: reloaded") && broken_stdout.contains("- broken: failed"),
        "expected broken route failed entry:\n{broken_stdout}"
    );
    assert!(
        broken_stderr.contains("warning: cluster route \"broken\""),
        "expected plain cluster warning on stderr:\n{broken_stderr}"
    );
    let mut reload_broken_json = mcpm(home.path());
    reload_broken_json
        .args(["reload", "--json"])
        .arg(&root_dir);
    let out_json = run_ok(reload_broken_json);
    assert!(
        out_json.stderr.is_empty(),
        "reload --json must keep stderr empty even with issues: {:?}",
        String::from_utf8_lossy(&out_json.stderr)
    );
    let broken_val: serde_json::Value = serde_json::from_slice(&out_json.stdout).unwrap();
    assert!(
        broken_val["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["route"] == "broken"),
        "{broken_val:?}"
    );

    // 8. `mcpm stop` 3-way shutdown policy:
    //    root stops `lobby`, `survival`, `creative` (all `owned`), keeps `sub-proxy` (`keep`).
    let mut stop_root = mcpm(home.path());
    stop_root.args(["stop"]).arg(&root_dir);
    run_ok(stop_root);

    wait_until_exited(home.path(), &lobby_dir, false, Duration::from_secs(10));
    wait_until_exited(home.path(), &survival_dir, false, Duration::from_secs(10));
    wait_until_exited(home.path(), &creative_dir, false, Duration::from_secs(10));
    assert_eq!(status_state(home.path(), &sub_dir, true), "running");
    assert_eq!(status_state(home.path(), &bed_dir, false), "running");

    // 9. `mcpm kill` isolation: killing `sub-proxy` MUST NOT stop `bed` (even with `onStop = "always"`).
    let mut kill_sub = mcpm(home.path());
    kill_sub.args(["kill"]).arg(&sub_dir);
    run_ok(kill_sub);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(status_state(home.path(), &sub_dir, true), "exited");
    assert_eq!(
        status_state(home.path(), &bed_dir, false),
        "running",
        "killing Velocity proxy must never stop cluster children"
    );

    // 10. Verify `onStop = "always"` stops a pre-running child on graceful `mcpm stop`:
    //     relaunch `sub-proxy` (which reuses running `bed`), then gracefully stop `sub-proxy`.
    let mut relaunch_sub = mcpm(home.path());
    relaunch_sub
        .args(["node", "launch", "-D", "-w", "done"])
        .arg(&sub_dir);
    run_ok(relaunch_sub);
    assert_eq!(status_state(home.path(), &bed_dir, false), "running");

    let mut stop_sub = mcpm(home.path());
    stop_sub.args(["node", "stop"]).arg(&sub_dir);
    run_ok(stop_sub);
    wait_until_exited(home.path(), &bed_dir, false, Duration::from_secs(10));
}

#[test]
fn velocity_launch_attaches_by_default() {
    let home = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let mut guard = CleanupGuard::new(home.path());

    let node_dir = workspace.path().join("short-proxy");
    fs::create_dir_all(&node_dir).unwrap();
    guard.track(&node_dir);

    let [port] = allocate_free_ports(1).try_into().unwrap();
    let node_toml = format!(
        "version = 1\n[java]\nexecutable = \"./runner\"\n[entry]\ntype = \"jar\"\npath = \"velocity.jar\"\n[proxy]\nport = {port}\n"
    );
    create_mock_node(home.path(), &node_dir, &node_toml);

    // Short-lived mock Velocity runner that prints Done, waits briefly, and exits cleanly.
    let runner = node_dir.join("runner");
    fs::write(
        &runner,
        "#!/bin/sh\nprintf '[00:00:01 INFO]: Done (0.05s)!\\n'\nsleep 0.3\nprintf '[00:00:01 INFO]: Shutting down the proxy...\\n'\nexit 0\n",
    )
    .unwrap();
    fs::set_permissions(&runner, fs::Permissions::from_mode(0o700)).unwrap();

    // Default `mcpm node launch` (without `-D`) attaches and streams Velocity console logs.
    // Keep stdin open (instead of immediate EOF, which detaches attach clients) until the short-lived
    // mock Velocity runner exits on its own.
    let mut attach_launch = mcpm(home.path());
    attach_launch
        .args(["node", "launch", "--console"])
        .arg(&node_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut attach_child = attach_launch.spawn().unwrap();
    let _keep_stdin_open = attach_child.stdin.take().unwrap();
    let attach_out = attach_child.wait_with_output().unwrap();
    assert!(
        attach_out.status.success(),
        "default Velocity launch failed ({:?}):\nstdout: {}\nstderr: {}",
        attach_out.status,
        String::from_utf8_lossy(&attach_out.stdout),
        String::from_utf8_lossy(&attach_out.stderr),
    );
    let attach_stdout = String::from_utf8(attach_out.stdout).unwrap();
    assert!(
        attach_stdout.contains("Done (0.05s)!"),
        "default Velocity launch must attach and stream console logs, got:\n{attach_stdout}"
    );
}

#[test]
fn cluster_at_selector_lifecycle_launch_and_guards() {
    let home = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let mut guard = CleanupGuard::new(home.path());

    let ports = allocate_free_ports(6);
    let root_port = ports[0];
    let pool_ports: Vec<String> = ports[1..].iter().map(u16::to_string).collect();
    let port_range = pool_ports.join(",");

    let root_dir = workspace.path().join("root");
    let sub_dir = workspace.path().join("sub");
    let lobby_dir = workspace.path().join("lobby");
    let event_dir = workspace.path().join("event");
    let leaf_dir = workspace.path().join("leaf");
    let local_at_dir = root_dir.join("@local-srv");
    for dir in [
        &root_dir,
        &sub_dir,
        &lobby_dir,
        &event_dir,
        &leaf_dir,
        &local_at_dir,
    ] {
        fs::create_dir_all(dir).unwrap();
        guard.track(dir);
    }

    create_mock_server(home.path(), &lobby_dir, "paper", None);
    create_mock_server(home.path(), &event_dir, "fabric", None);
    create_mock_server(home.path(), &leaf_dir, "vanilla", None);
    create_mock_server(home.path(), &local_at_dir, "vanilla", None);

    let sub_toml = format!(
        r#"version = 1
[java]
executable = "./runner"
[entry]
type = "jar"
path = "velocity.jar"

[cluster]
portRange = "{port_range}"
onStop = "owned"

[cluster.servers]
leaf = {{ path = "../leaf", port = "auto" }}
"#
    );
    create_mock_node(home.path(), &sub_dir, &sub_toml);

    let root_toml = format!(
        r#"version = 1
[java]
executable = "./runner"
[entry]
type = "jar"
path = "velocity.jar"
[proxy]
port = {root_port}

[cluster]
portRange = "{port_range}"
onStop = "owned"

[cluster.servers]
lobby = {{ path = "../lobby", port = "auto" }}
event = {{ path = "../event", port = "auto", autoStart = false, onStop = "owned" }}
sub = {{ path = "../sub", port = "auto", onStop = "owned" }}
"#
    );
    create_mock_node(home.path(), &root_dir, &root_toml);

    let mcpm_in = |cwd: &Path| {
        let mut cmd = mcpm(home.path());
        cmd.current_dir(cwd);
        cmd
    };

    // 1. Missing route gives `@path/to/subnode` + `./@missing` guidance; `./@local-srv` targets local dir.
    let mut missing = mcpm_in(&root_dir);
    missing.args(["status", "@missing", "--tsv"]);
    let out = run_err(missing);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("was not found")
            && stderr.contains("@path/to/subnode")
            && stderr.contains("./@missing"),
        "expected missing route guidance, got:\n{stderr}"
    );

    let mut local_escape = mcpm_in(&root_dir);
    local_escape.args(["info", "./@local-srv"]);
    run_ok(local_escape);

    // 2. While root is stopped, `@lobby` still resolves statically (parent does not need to run)
    //    and `launch @event -D` works offline by syncing root's `velocity.toml` on disk.
    let mut stopped_parent = mcpm_in(&root_dir);
    stopped_parent.args(["status", "@lobby", "--tsv"]);
    let out = run_ok(stopped_parent);
    let stopped_parent_stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        stopped_parent_stdout.split('\t').nth(1),
        Some("no_managed_run"),
        "{stopped_parent_stdout}"
    );

    let mut offline_launch_event = mcpm_in(&root_dir);
    offline_launch_event.args(["launch", "@event", "-D", "-w", "done"]);
    run_ok(offline_launch_event);
    assert!(
        fs::read_to_string(root_dir.join("velocity.toml"))
            .unwrap()
            .contains("event = \"127.0.0.1:"),
        "offline `launch @event` must sync parent velocity.toml on disk"
    );
    let mut stop_offline_event = mcpm_in(&root_dir);
    stop_offline_event.args(["stop", "@event"]);
    run_ok(stop_offline_event);
    wait_until_exited(home.path(), &event_dir, false, Duration::from_secs(10));

    // 3. Launch root cluster: starts lobby, sub, leaf; skips event (autoStart = false).
    let mut launch_root = mcpm_in(&root_dir);
    launch_root.args(["launch", "-D", "-w", "done"]);
    run_ok(launch_root);
    assert_eq!(status_state(home.path(), &event_dir, false), "exited");

    // 4. Single-hop and multi-hop `@` commands work while parents are Running (`status`, `info`, `logs`, `exec`, `stash -s`).
    let mut sub_leaf_status = mcpm_in(&root_dir);
    sub_leaf_status.args(["status", "@sub/leaf", "--tsv"]);
    let leaf_out = run_ok(sub_leaf_status);
    let leaf_stdout = String::from_utf8_lossy(&leaf_out.stdout);
    assert_eq!(leaf_stdout.split('\t').nth(1), Some("running"), "{leaf_stdout}");

    let mut sub_leaf_info = mcpm_in(&root_dir);
    sub_leaf_info.args(["info", "@sub/leaf"]);
    run_ok(sub_leaf_info);

    let mut lobby_exec = mcpm_in(&root_dir);
    lobby_exec.args(["exec", "-s", "@lobby", "say hi-at"]);
    run_ok(lobby_exec);

    fs::create_dir_all(event_dir.join("mods")).unwrap();
    let mut event_stash = mcpm_in(&root_dir);
    event_stash.args(["stash", "-s", "@event", "status", "--json"]);
    run_ok(event_stash);

    // 5. Cluster-aware `launch @event`: rejects explicit port override, then starts with auto port,
    //    syncs parent velocity.toml + sends `velocity reload`, and registers `owned` shutdown.
    let mut bad_port_override = mcpm_in(&root_dir);
    bad_port_override.args(["launch", "@event", "-p", "25599", "-D"]);
    let out = run_err(bad_port_override);
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("cannot override server port"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let mut launch_event = mcpm_in(&root_dir);
    launch_event.args(["launch", "@event", "-D", "-w", "done", "--json"]);
    let event_launch_out = run_ok(launch_event);
    let event_launch_json: serde_json::Value =
        serde_json::from_slice(&event_launch_out.stdout).unwrap();
    assert_eq!(event_launch_json["route"], "event");
    assert_eq!(event_launch_json["domain"], "server");
    assert_eq!(event_launch_json["waited"], "done");

    let root_vtoml = fs::read_to_string(root_dir.join("velocity.toml")).unwrap();
    assert!(
        root_vtoml.contains("event = \"127.0.0.1:"),
        "launching @event must sync parent velocity.toml:\n{root_vtoml}"
    );
    let root_commands = fs::read_to_string(root_dir.join("commands.log")).unwrap_or_default();
    assert!(
        root_commands.contains("velocity reload"),
        "launching @event must send velocity reload to parent:\n{root_commands}"
    );

    let mut event_status = mcpm_in(&root_dir);
    event_status.args(["status", "@event", "--tsv"]);
    let event_status_out = run_ok(event_status);
    let event_status_line = String::from_utf8(event_status_out.stdout).unwrap();
    assert!(
        event_status_line.contains("\tcluster:"),
        "launched @event must record Cluster origin:\n{event_status_line}"
    );

    // 6. Stop intermediate `@sub`: afterward `@sub/leaf` STILL resolves statically without requiring `@sub` to be running.
    let mut stop_sub = mcpm_in(&root_dir);
    stop_sub.args(["stop", "@sub"]);
    run_ok(stop_sub);
    wait_until_exited(home.path(), &leaf_dir, false, Duration::from_secs(10));

    let mut dead_sub_leaf = mcpm_in(&root_dir);
    dead_sub_leaf.args(["status", "@sub/leaf", "--tsv"]);
    let out = run_ok(dead_sub_leaf);
    let dead_stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(dead_stdout.split('\t').nth(1), Some("exited"), "{dead_stdout}");

    // 7. Stopping root also stops `event` (proving cluster-state.json recorded `Owned`!).
    let mut stop_root = mcpm_in(&root_dir);
    stop_root.args(["stop"]);
    run_ok(stop_root);
    wait_until_exited(home.path(), &lobby_dir, false, Duration::from_secs(10));
    wait_until_exited(home.path(), &event_dir, false, Duration::from_secs(10));
}

#[test]
fn cluster_attach_switch_controls_launch_at_and_exit_fallback() {
    let home = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let mut guard = CleanupGuard::new(home.path());

    let ports = allocate_free_ports(5);
    let root_port = ports[0];
    let pool_ports: Vec<String> = ports[1..].iter().map(u16::to_string).collect();
    let port_range = pool_ports.join(",");

    let root_dir = workspace.path().join("root");
    let lobby_dir = workspace.path().join("lobby");
    let event_dir = workspace.path().join("event");
    let worker_dir = workspace.path().join("worker");
    for dir in [&root_dir, &lobby_dir, &event_dir, &worker_dir] {
        fs::create_dir_all(dir).unwrap();
        guard.track(dir);
    }

    create_mock_server(home.path(), &lobby_dir, "paper", None);
    create_mock_server(home.path(), &event_dir, "fabric", None);
    create_mock_server(home.path(), &worker_dir, "vanilla", None);

    let root_toml = format!(
        r#"version = 1
[java]
executable = "./runner"
[entry]
type = "jar"
path = "velocity.jar"
[proxy]
port = {root_port}

[cluster]
portRange = "{port_range}"
onStop = "keep"

[cluster.servers]
lobby = {{ path = "../lobby", port = "auto", onStop = "keep" }}
event = {{ path = "../event", port = "auto", autoStart = false, onStop = "owned" }}
worker = {{ path = "../worker", port = "auto", onStop = "keep" }}
"#
    );
    create_mock_node(home.path(), &root_dir, &root_toml);

    // 1. Start cluster root detached (`lobby` + `worker` start, `event` stays offline).
    let mut launch_root = mcpm(home.path());
    launch_root
        .current_dir(&root_dir)
        .args(["launch", "-D", "-w", "done"]);
    run_ok(launch_root);

    // 2. `mcpm launch @event --console` (without `-D`) opens global cluster attach pre-focused on `@event`.
    let mut launch_event = mcpm(home.path());
    launch_event
        .current_dir(&root_dir)
        .args(["launch", "@event", "--console"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut proc = launch_event.spawn().unwrap();
    let mut stdin = proc.stdin.take().unwrap();
    let stderr = proc.stderr.take().unwrap();
    let (line_tx, line_rx) = std::sync::mpsc::channel::<String>();
    let stderr_reader = std::thread::spawn(move || {
        let mut reader = BufReader::new(stderr);
        let mut buf = String::new();
        let mut all = String::new();
        while reader.read_line(&mut buf).unwrap_or(0) > 0 {
            all.push_str(&buf);
            let _ = line_tx.send(buf.trim_end_matches(['\r', '\n']).to_owned());
            buf.clear();
        }
        all
    });

    let wait_stderr = |needle: &str, timeout: Duration| {
        let deadline = Instant::now() + timeout;
        let mut seen = Vec::new();
        while Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match line_rx.recv_timeout(remaining.min(Duration::from_millis(200))) {
                Ok(line) => {
                    let matched = line.contains(needle);
                    seen.push(line);
                    if matched {
                        return;
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        panic!("timed out waiting for stderr containing {needle:?}; seen:\n{}", seen.join("\n"));
    };

    // Global attach opens pre-focused on `@event`.
    wait_stderr("[switch] @event", Duration::from_secs(10));

    // `@status` targets active focus (`@event`); `@status /` targets `Root`; `@status lobby` targets `@lobby`.
    writeln!(stdin, "@status").unwrap();
    stdin.flush().unwrap();
    wait_stderr("[status: @event]", Duration::from_secs(10));

    writeln!(stdin, "@status /").unwrap();
    stdin.flush().unwrap();
    wait_stderr("[status: Root]", Duration::from_secs(10));

    writeln!(stdin, "@status lobby").unwrap();
    stdin.flush().unwrap();
    wait_stderr("[status: @lobby]", Duration::from_secs(10));

    // `@switch /` returns to Root, then `@switch lobby` switches to `@lobby`.
    writeln!(stdin, "@switch /").unwrap();
    stdin.flush().unwrap();
    wait_stderr("[switch] Root", Duration::from_secs(10));

    writeln!(stdin, "@switch lobby").unwrap();
    stdin.flush().unwrap();
    wait_stderr("[switch] @lobby", Duration::from_secs(10));

    // Stopping active child `@lobby` falls back automatically to `Root`.
    writeln!(stdin, "@stop").unwrap();
    stdin.flush().unwrap();
    wait_stderr("[switch] Root", Duration::from_secs(10));
    wait_until_exited(home.path(), &lobby_dir, false, Duration::from_secs(10));

    // `@launch lobby` starts `@lobby` asynchronously while staying on `Root`.
    writeln!(stdin, "@launch lobby").unwrap();
    stdin.flush().unwrap();
    wait_stderr("Launched @lobby", Duration::from_secs(10));

    // Stopping `Root` cascades to `@event` (`owned`), while `@lobby` and `@worker` (`keep`) stay open;
    // attach automatically falls back from `Root` to `@lobby` (first open DFS child: event is owned/exiting, lobby is first).
    writeln!(stdin, "@stop").unwrap();
    stdin.flush().unwrap();
    wait_stderr("[switch] @lobby", Duration::from_secs(10));
    wait_until_exited(home.path(), &root_dir, true, Duration::from_secs(10));
    wait_until_exited(home.path(), &event_dir, false, Duration::from_secs(10));

    // Verify `mcpm node attach @lobby` works on a Minecraft child (validates Root is Node, not child)
    // and `mcpm attach` on an exited Root auto-lands on the first open child `@lobby`.
    {
        let mut node_attach_child = mcpm(home.path());
        node_attach_child
            .current_dir(&root_dir)
            .args(["node", "attach", "@lobby", "--console"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut sub = node_attach_child.spawn().unwrap();
        let mut sub_in = sub.stdin.take().unwrap();
        writeln!(sub_in, "@detach").unwrap();
        drop(sub_in);
        let out = sub.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "mcpm node attach @lobby failed:\nstderr: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("[switch] @lobby"),
            "expected [switch] @lobby:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );

        let mut root_attach_fallback = mcpm(home.path());
        root_attach_fallback
            .current_dir(&root_dir)
            .args(["attach", "--console"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut sub2 = root_attach_fallback.spawn().unwrap();
        let mut sub2_in = sub2.stdin.take().unwrap();
        writeln!(sub2_in, "@detach").unwrap();
        drop(sub2_in);
        let out2 = sub2.wait_with_output().unwrap();
        assert!(
            out2.status.success(),
            "mcpm attach with exited Root and running child failed:\nstderr: {}",
            String::from_utf8_lossy(&out2.stderr)
        );
        assert!(
            String::from_utf8_lossy(&out2.stderr).contains("[switch] @lobby"),
            "expected fallback onto @lobby:\n{}",
            String::from_utf8_lossy(&out2.stderr)
        );
    }

    // `@launch root` relaunches `Root` while focused on `@lobby`, `@switch root` switches to `Root`,
    // and `@stop /` stops `Root` (falling back to `@lobby`).
    writeln!(stdin, "@launch root").unwrap();
    stdin.flush().unwrap();
    wait_stderr("Launched Root", Duration::from_secs(10));

    writeln!(stdin, "@switch root").unwrap();
    stdin.flush().unwrap();
    wait_stderr("[switch] Root", Duration::from_secs(10));

    writeln!(stdin, "@stop /").unwrap();
    stdin.flush().unwrap();
    wait_stderr("[switch] @lobby", Duration::from_secs(10));
    wait_until_exited(home.path(), &root_dir, true, Duration::from_secs(10));

    // Stop non-focused `@worker` via `@stop worker`, then stop `@lobby` (last open server) -> attach exits 0.
    writeln!(stdin, "@stop worker").unwrap();
    stdin.flush().unwrap();
    wait_stderr("Sent graceful stop to @worker", Duration::from_secs(10));
    wait_until_exited(home.path(), &worker_dir, false, Duration::from_secs(10));

    writeln!(stdin, "@stop").unwrap();
    stdin.flush().unwrap();

    let status = proc.wait().unwrap();
    let all_stderr = stderr_reader.join().unwrap();
    assert!(
        status.success(),
        "cluster attach did not exit cleanly after last server closed ({status:?}):\nstderr:\n{all_stderr}"
    );
}
