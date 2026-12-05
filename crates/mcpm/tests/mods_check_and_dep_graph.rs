//! End-to-end CLI coverage for `mods check` exit codes / Raw TSV and reorganized `dep-graph` flows.

use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};

use kacco_lib::local::mc::server::SERVER_METADATA_VERSION;
use serde_json::json;

fn fixtures_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/dependency-problems/mods")
}

fn init_fabric_server(root: &Path) {
    fs::create_dir_all(root.join(".mcpm")).unwrap();
    fs::create_dir_all(root.join("mods")).unwrap();
    fs::write(
        root.join(".mcpm/mcpm.json"),
        br#"{"version":1,"type":"local"}"#,
    )
    .unwrap();
    fs::write(
        root.join(".mcpm/server.json"),
        serde_json::to_vec(&json!({
            "version": SERVER_METADATA_VERSION,
            "minecraft_version": "1.21.1",
            "loader": {"type": "fabric", "version": "0.16.0"}
        }))
        .unwrap(),
    )
    .unwrap();
}

fn run_bin(bin: &str, home: &Path, cwd: &Path, args: &[&str], stdin_bytes: Option<&[u8]>) -> Output {
    fs::create_dir_all(home).unwrap();
    let mut command = Command::new(bin);
    command
        .env("HOME", home)
        .current_dir(cwd)
        .args(["--raw", "--log-level", "off"])
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if stdin_bytes.is_some() {
        command.stdin(Stdio::piped());
    } else {
        command.stdin(Stdio::null());
    }
    let mut child = command.spawn().unwrap();
    if let Some(bytes) = stdin_bytes {
        child.stdin.take().unwrap().write_all(bytes).unwrap();
    }
    child.wait_with_output().unwrap()
}

#[test]
fn check_four_scenarios_exit_codes_raw_tsv_and_disabled_external_options() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    let fixtures = fixtures_dir();

    // Scenario 1: Healthy mod set (both standalone and registered server).
    let healthy = root.path().join("healthy");
    init_fabric_server(&healthy);
    fs::copy(fixtures.join("isolated.jar"), healthy.join("mods/isolated.jar")).unwrap();

    let ok_tools = run_bin(
        env!("CARGO_BIN_EXE_mcpm-tools"),
        &home,
        root.path(),
        &["mods", "check", "healthy/mods", "-l", "fabric", "--no-cache"],
        None,
    );
    assert!(ok_tools.status.success(), "{}", String::from_utf8_lossy(&ok_tools.stderr));
    assert!(ok_tools.stdout.is_empty(), "healthy raw stdout must emit no prose");

    let ok_server_headers = run_bin(
        env!("CARGO_BIN_EXE_mcpm"),
        &home,
        root.path(),
        &["mods", "check", "-s", "healthy", "--no-cache", "-H"],
        None,
    );
    assert!(
        ok_server_headers.status.success(),
        "{}",
        String::from_utf8_lossy(&ok_server_headers.stderr)
    );
    assert_eq!(
        String::from_utf8(ok_server_headers.stdout).unwrap(),
        "issue_kind\tloader\tmodid\tdeclared_by\trelation_kind\tversion_req\tcandidate_state\n"
    );

    // Scenario 2: Dependency, version mismatch, unknown, and duplicate primary problems.
    let broken = root.path().join("broken");
    init_fabric_server(&broken);
    fs::copy(
        fixtures.join("case_required_fabric.jar"),
        broken.join("mods/case_required_fabric.jar"),
    )
    .unwrap();
    fs::copy(
        fixtures.join("required_matched.jar"),
        broken.join("mods/required_matched.jar"),
    )
    .unwrap();
    fs::copy(
        fixtures.join("required_unmatched.jar"),
        broken.join("mods/required_unmatched.jar"),
    )
    .unwrap();
    fs::copy(
        fixtures.join("required_unknown_fabric.jar"),
        broken.join("mods/required_unknown_fabric.jar"),
    )
    .unwrap();
    fs::copy(fixtures.join("isolated.jar"), broken.join("mods/dup1.jar")).unwrap();
    fs::copy(
        fixtures.join("isolated.jar"),
        broken.join("mods/dup2.jar.disabled"),
    )
    .unwrap();

    let fail = run_bin(
        env!("CARGO_BIN_EXE_mcpm"),
        &home,
        root.path(),
        &[
            "mods",
            "check",
            "-s",
            "broken",
            "--no-cache",
            "--include-disabled",
            "-H",
        ],
        None,
    );
    assert_eq!(fail.status.code(), Some(1));
    let stdout = String::from_utf8(fail.stdout).unwrap();
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines[0],
        "issue_kind\tloader\tmodid\tdeclared_by\trelation_kind\tversion_req\tcandidate_state"
    );
    assert!(lines.iter().skip(1).all(|line| line.split('\t').count() == 7));
    assert!(
        lines.iter().any(|l| l.starts_with("duplicate_primary\tfabric\tisolated\t\t\t\tduplicate_primary:2")),
        "missing duplicate_primary row in:\n{stdout}"
    );
    assert!(
        lines.iter().any(|l| l.starts_with("missing_dependency\tfabric\trequired_missing\tcase_required_fabric\trequired\t")),
        "missing missing_dependency row in:\n{stdout}"
    );
    assert!(
        lines.iter().any(|l| l.starts_with("incompatible_version\tfabric\trequired_unmatched\tcase_required_fabric\trequired\t")),
        "missing incompatible_version row in:\n{stdout}"
    );
    assert!(
        lines.iter().any(|l| l.starts_with("unverified_dependency\tfabric\trequired_unknown_fabric\tcase_required_fabric\trequired\t")),
        "missing unverified_dependency row in:\n{stdout}"
    );
    let stderr = String::from_utf8_lossy(&fail.stderr);
    assert!(stderr.contains("Check failed:"), "expected failure summary on stderr, got: {stderr}");

    // Supplying `--external` resolves missing_dependency.
    let resolved_missing = run_bin(
        env!("CARGO_BIN_EXE_mcpm-tools"),
        &home,
        root.path(),
        &[
            "mods",
            "check",
            "broken/mods",
            "-l",
            "fabric",
            "--no-cache",
            "--external",
            "fabric:required_missing",
        ],
        None,
    );
    assert_eq!(resolved_missing.status.code(), Some(1));
    let out = String::from_utf8(resolved_missing.stdout).unwrap();
    assert!(!out.contains("missing_dependency"), "external should satisfy required_missing:\n{out}");
    assert!(!out.contains("duplicate_primary"), "disabled duplicate should be excluded by default:\n{out}");

    // Scenario 3 & 4: Identification failures only (without vs with `--allow-incomplete`).
    let incomplete = root.path().join("incomplete");
    init_fabric_server(&incomplete);
    fs::copy(
        fixtures.join("isolated.jar"),
        incomplete.join("mods/isolated.jar"),
    )
    .unwrap();
    fs::write(incomplete.join("mods/corrupt.jar"), b"not a zip archive").unwrap();

    let fail_incomplete = run_bin(
        env!("CARGO_BIN_EXE_mcpm-tools"),
        &home,
        root.path(),
        &["mods", "check", "incomplete/mods", "-l", "fabric", "--no-cache"],
        None,
    );
    assert_eq!(fail_incomplete.status.code(), Some(1));
    assert!(
        fail_incomplete.stdout.is_empty(),
        "raw stdout must stay empty when only identification failed"
    );
    assert!(
        String::from_utf8_lossy(&fail_incomplete.stderr).contains("identification failure"),
        "stderr should report identification failures"
    );

    let pass_incomplete = run_bin(
        env!("CARGO_BIN_EXE_mcpm"),
        &home,
        root.path(),
        &[
            "mods",
            "check",
            "-s",
            "incomplete",
            "--no-cache",
            "--allow-incomplete",
        ],
        None,
    );
    assert!(
        pass_incomplete.status.success(),
        "{}",
        String::from_utf8_lossy(&pass_incomplete.stderr)
    );
    assert!(pass_incomplete.stdout.is_empty());
}

#[test]
fn dep_graph_build_live_view_offline_view_and_stats_stdin_tsv() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    let fixtures = fixtures_dir();
    let srv = root.path().join("srv");
    init_fabric_server(&srv);
    fs::copy(
        fixtures.join("case_required_fabric.jar"),
        srv.join("mods/case_required_fabric.jar"),
    )
    .unwrap();
    fs::copy(
        fixtures.join("required_matched.jar"),
        srv.join("mods/required_matched.jar"),
    )
    .unwrap();

    // 1. Build to stdout (raw / piped) and feed directly into `dep-graph stats -H`.
    let built = run_bin(
        env!("CARGO_BIN_EXE_mcpm"),
        &home,
        root.path(),
        &["mods", "dep-graph", "build", "-s", "srv", "--no-cache", "-p", "2"],
        None,
    );
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    assert!(!built.stdout.is_empty());

    let stats_stdin = run_bin(
        env!("CARGO_BIN_EXE_mcpm-tools"),
        &home,
        root.path(),
        &["mods", "dep-graph", "stats", "-H"],
        Some(&built.stdout),
    );
    assert!(
        stats_stdin.status.success(),
        "{}",
        String::from_utf8_lossy(&stats_stdin.stderr)
    );
    let stats_out = String::from_utf8(stats_stdin.stdout).unwrap();
    let stats_lines: Vec<&str> = stats_out.lines().collect();
    assert_eq!(
        stats_lines[0],
        "nodes\tprimary\tnested\texternal\tedges\tempty_nodes\tidentification_failures"
    );
    assert_eq!(stats_lines.len(), 2);
    let cols: Vec<usize> = stats_lines[1]
        .split('\t')
        .map(|s| s.parse().unwrap())
        .collect();
    assert_eq!(cols.len(), 7);
    assert_eq!(cols[1], 2); // primary mods: case_required_fabric + required_matched
    assert_eq!(cols[6], 0); // identification_failures

    // 2. Pipe JSON into `dep-graph view -p` (offline stdin mode).
    let piped_view = run_bin(
        env!("CARGO_BIN_EXE_mcpm-tools"),
        &home,
        root.path(),
        &["mods", "dep-graph", "view", "-p"],
        Some(&built.stdout),
    );
    assert!(
        piped_view.status.success(),
        "{}",
        String::from_utf8_lossy(&piped_view.stderr)
    );
    let piped_text = String::from_utf8(piped_view.stdout).unwrap();
    assert!(piped_text.contains("case_required_fabric"));
    assert!(piped_text.contains("required_missing"));

    // 3. Live `dep-graph view` on server and standalone matches offline piped output.
    let live_server_view = run_bin(
        env!("CARGO_BIN_EXE_mcpm"),
        &home,
        root.path(),
        &[
            "mods",
            "dep-graph",
            "view",
            "-s",
            "srv",
            "--no-cache",
            "-p",
            "--parallelism",
            "2",
        ],
        None,
    );
    assert!(
        live_server_view.status.success(),
        "{}",
        String::from_utf8_lossy(&live_server_view.stderr)
    );
    assert_eq!(
        String::from_utf8(live_server_view.stdout).unwrap(),
        piped_text
    );

    let live_tools_view = run_bin(
        env!("CARGO_BIN_EXE_mcpm-tools"),
        &home,
        root.path(),
        &[
            "mods",
            "dep-graph",
            "view",
            "-d",
            "srv/mods",
            "-l",
            "fabric",
            "--no-cache",
            "-p",
            "--parallelism",
            "2",
        ],
        None,
    );
    assert!(
        live_tools_view.status.success(),
        "{}",
        String::from_utf8_lossy(&live_tools_view.stderr)
    );
    assert_eq!(
        String::from_utf8(live_tools_view.stdout).unwrap(),
        piped_text
    );

    // 4. Local-only offline commands reject `--ssh` cleanly without silently running locally.
    let view_offline_ssh = run_bin(
        env!("CARGO_BIN_EXE_mcpm"),
        &home,
        root.path(),
        &[
            "--ssh",
            "ssh user@example",
            "mods",
            "dep-graph",
            "view",
            "-i",
            "graph.json",
        ],
        None,
    );
    assert!(!view_offline_ssh.status.success());
    assert!(
        String::from_utf8_lossy(&view_offline_ssh.stderr).contains("--from-file"),
        "expected --from-file/--ssh rejection, got: {}",
        String::from_utf8_lossy(&view_offline_ssh.stderr)
    );

    let stats_ssh = run_bin(
        env!("CARGO_BIN_EXE_mcpm-tools"),
        &home,
        root.path(),
        &[
            "--ssh",
            "ssh user@example",
            "mods",
            "dep-graph",
            "stats",
            "graph.json",
        ],
        None,
    );
    assert!(!stats_ssh.status.success());
    assert!(
        String::from_utf8_lossy(&stats_ssh.stderr).contains("dep-graph stats"),
        "expected stats --ssh rejection, got: {}",
        String::from_utf8_lossy(&stats_ssh.stderr)
    );
}
