//! End-to-end CLI coverage for `mods check` exit codes / TSV / JSON and reorganized
//! `dep-graph` (`build`, `view`, `stats`) Console / Plain / TSV / JSON flows.

use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};

use kacco_lib::local::mc::server::SERVER_METADATA_VERSION;
use serde_json::{Value, json};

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

fn run_bin_raw(
    bin: &str,
    home: &Path,
    cwd: &Path,
    extra_global: &[&str],
    args: &[&str],
    stdin_bytes: Option<&[u8]>,
) -> Output {
    fs::create_dir_all(home).unwrap();
    let mut command = Command::new(bin);
    command
        .env("HOME", home)
        .current_dir(cwd)
        .args(extra_global)
        .args(["--log-level", "off"])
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

fn run_bin(bin: &str, home: &Path, cwd: &Path, args: &[&str], stdin_bytes: Option<&[u8]>) -> Output {
    run_bin_raw(bin, home, cwd, &["--tsv"], args, stdin_bytes)
}

fn run_bin_default(
    bin: &str,
    home: &Path,
    cwd: &Path,
    args: &[&str],
    stdin_bytes: Option<&[u8]>,
) -> Output {
    run_bin_raw(bin, home, cwd, &[], args, stdin_bytes)
}

fn run_bin_with_format(
    bin: &str,
    home: &Path,
    cwd: &Path,
    format_flag: &str,
    args: &[&str],
    stdin_bytes: Option<&[u8]>,
) -> Output {
    run_bin_raw(bin, home, cwd, &[format_flag], args, stdin_bytes)
}

#[test]
fn check_four_scenarios_exit_codes_tsv_json_and_disabled_external_options() {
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
    assert!(
        ok_tools.status.success(),
        "{}",
        String::from_utf8_lossy(&ok_tools.stderr)
    );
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
        lines
            .iter()
            .any(|l| l.starts_with("duplicate_primary\tfabric\tisolated\t\t\t\tduplicate_primary:2")),
        "missing duplicate_primary row in:\n{stdout}"
    );
    assert!(
        lines.iter().any(|l| {
            l.starts_with("missing_dependency\tfabric\trequired_missing\tcase_required_fabric\trequired\t")
        }),
        "missing missing_dependency row in:\n{stdout}"
    );
    assert!(
        lines.iter().any(|l| {
            l.starts_with("incompatible_version\tfabric\trequired_unmatched\tcase_required_fabric\trequired\t")
        }),
        "missing incompatible_version row in:\n{stdout}"
    );
    assert!(
        lines.iter().any(|l| {
            l.starts_with("unverified_dependency\tfabric\trequired_unknown_fabric\tcase_required_fabric\trequired\t")
        }),
        "missing unverified_dependency row in:\n{stdout}"
    );
    let stderr = String::from_utf8_lossy(&fail.stderr);
    assert!(
        stderr.contains("Check failed:"),
        "expected failure summary on stderr, got: {stderr}"
    );

    // JSON check output: structured Problem schema, no issue_count, zero-byte stderr on exit 1.
    let fail_json = run_bin_with_format(
        env!("CARGO_BIN_EXE_mcpm"),
        &home,
        root.path(),
        "--json",
        &[
            "mods",
            "check",
            "-s",
            "broken",
            "--no-cache",
            "--include-disabled",
        ],
        None,
    );
    assert_eq!(fail_json.status.code(), Some(1));
    assert!(
        fail_json.stderr.is_empty(),
        "JSON check stderr must be empty, got: {}",
        String::from_utf8_lossy(&fail_json.stderr)
    );
    let check_val: Value = serde_json::from_slice(&fail_json.stdout).unwrap();
    assert_eq!(check_val["passed"], false);
    assert_eq!(check_val["allow_incomplete"], false);
    assert_eq!(check_val["identification_failures"], 0);
    assert!(check_val.get("issue_count").is_none());
    let issues = check_val["issues"].as_array().unwrap();
    assert!(issues.iter().any(|issue| {
        issue["kind"] == "duplicate_primary"
            && issue["modid"] == "isolated"
            && issue["declared_by"].is_null()
            && issue["relation_kind"].is_null()
            && issue["version_requirement"].is_null()
            && issue["candidate_state"]["kind"] == "primary_duplicates"
            && issue["candidate_state"]["count"] == 2
    }));
    assert!(issues.iter().any(|issue| {
        issue["kind"] == "missing_dependency"
            && issue["modid"] == "required_missing"
            && issue["declared_by"] == "case_required_fabric"
            && issue["relation_kind"] == "required"
            && issue["version_requirement"]["type"].is_string()
            && issue["candidate_state"]["kind"] == "missing"
    }));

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
    assert!(
        !out.contains("missing_dependency"),
        "external should satisfy required_missing:\n{out}"
    );
    assert!(
        !out.contains("duplicate_primary"),
        "disabled duplicate should be excluded by default:\n{out}"
    );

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

    // Scenario 3 in JSON mode: exit 1, valid JSON report, and strictly 0 bytes on stderr.
    let fail_incomplete_json = run_bin_with_format(
        env!("CARGO_BIN_EXE_mcpm-tools"),
        &home,
        root.path(),
        "--json",
        &["mods", "check", "incomplete/mods", "-l", "fabric", "--no-cache"],
        None,
    );
    assert_eq!(fail_incomplete_json.status.code(), Some(1));
    assert!(
        fail_incomplete_json.stderr.is_empty(),
        "JSON check stderr must remain 0 bytes even with corrupt.jar, got: {}",
        String::from_utf8_lossy(&fail_incomplete_json.stderr)
    );
    let incomplete_val: Value = serde_json::from_slice(&fail_incomplete_json.stdout).unwrap();
    assert_eq!(incomplete_val["passed"], false);
    assert_eq!(incomplete_val["allow_incomplete"], false);
    assert!(incomplete_val["identification_failures"].as_u64().unwrap() >= 1);
    assert_eq!(incomplete_val["issues"].as_array().unwrap().len(), 0);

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
fn dep_graph_build_view_and_stats_console_plain_tsv_and_json_contracts() {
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

    // 1. Non-TTY default `dep-graph build` (no --json flag) writes raw v2 snapshot directly to stdout.
    let built = run_bin_default(
        env!("CARGO_BIN_EXE_mcpm"),
        &home,
        root.path(),
        &["mods", "dep-graph", "build", "-s", "srv", "--no-cache", "-p", "2"],
        None,
    );
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let snapshot_val: Value = serde_json::from_slice(&built.stdout).unwrap();
    assert_eq!(snapshot_val["format_version"], 2);

    // 1b. Non-TTY `dep-graph build -o <FILE>` defaults to Plain summary; `--json` emits write receipt.
    let out_file = root.path().join("graph.json");
    let out_file_str = out_file.to_string_lossy().into_owned();
    let build_file_plain = run_bin_default(
        env!("CARGO_BIN_EXE_mcpm"),
        &home,
        root.path(),
        &["mods", "dep-graph", "build", "-s", "srv", "--no-cache", "-o", &out_file_str],
        None,
    );
    assert!(
        build_file_plain.status.success(),
        "{}",
        String::from_utf8_lossy(&build_file_plain.stderr)
    );
    let plain_summary = String::from_utf8(build_file_plain.stdout).unwrap();
    assert!(plain_summary.contains("Wrote dependency graph to"));
    assert!(plain_summary.contains(&out_file_str));
    assert!(!plain_summary.contains('\x1b'), "Plain summary must not contain ANSI escapes");

    let build_file_json = run_bin_with_format(
        env!("CARGO_BIN_EXE_mcpm"),
        &home,
        root.path(),
        "--json",
        &["mods", "dep-graph", "build", "-s", "srv", "--no-cache", "-o", &out_file_str],
        None,
    );
    assert!(build_file_json.status.success());
    assert!(build_file_json.stderr.is_empty());
    let receipt: Value = serde_json::from_slice(&build_file_json.stdout).unwrap();
    assert_eq!(receipt["output"], out_file_str);
    assert!(receipt["bytes"].as_u64().unwrap() > 0);
    assert_eq!(receipt["identification_failures"], 0);

    // 1c. `dep-graph build --tsv` is rejected with exit code 2.
    let build_tsv = run_bin(
        env!("CARGO_BIN_EXE_mcpm"),
        &home,
        root.path(),
        &["mods", "dep-graph", "build", "-s", "srv", "--no-cache"],
        None,
    );
    assert_eq!(build_tsv.status.code(), Some(2));

    // 2. Feed snapshot into `dep-graph stats -H` (default non-TTY TSV) and `--json` (7 fields, no candidates).
    let stats_stdin = run_bin_default(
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

    let stats_json = run_bin_with_format(
        env!("CARGO_BIN_EXE_mcpm-tools"),
        &home,
        root.path(),
        "--json",
        &["mods", "dep-graph", "stats"],
        Some(&built.stdout),
    );
    assert!(stats_json.status.success());
    assert!(stats_json.stderr.is_empty());
    let stats_val: Value = serde_json::from_slice(&stats_json.stdout).unwrap();
    let stats_obj = stats_val.as_object().unwrap();
    assert_eq!(stats_obj.len(), 7);
    assert!(stats_obj.get("candidates").is_none());
    assert_eq!(stats_val["primary"], 2);
    assert_eq!(stats_val["identification_failures"], 0);

    // 3. `dep-graph view` rejects `--tsv`, `-H`, and `--columns` with exit code 2.
    let view_tsv = run_bin(
        env!("CARGO_BIN_EXE_mcpm-tools"),
        &home,
        root.path(),
        &["mods", "dep-graph", "view", "-p"],
        Some(&built.stdout),
    );
    assert_eq!(view_tsv.status.code(), Some(2));
    let view_headers = run_bin_default(
        env!("CARGO_BIN_EXE_mcpm-tools"),
        &home,
        root.path(),
        &["mods", "dep-graph", "view", "-H"],
        None,
    );
    assert_eq!(view_headers.status.code(), Some(2));
    let view_columns = run_bin_default(
        env!("CARGO_BIN_EXE_mcpm-tools"),
        &home,
        root.path(),
        &["mods", "dep-graph", "view", "--columns", "loader"],
        None,
    );
    assert_eq!(view_columns.status.code(), Some(2));

    // 4. Pipe snapshot into `dep-graph view -p` (non-TTY default = Plain console tree).
    let piped_view = run_bin_default(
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
    assert!(!piped_text.contains('\x1b'), "Plain view must not contain ANSI escapes");
    assert!(piped_text.contains("case_required_fabric"));
    assert!(piped_text.contains("required_missing"));
    assert!(piped_text.contains("[no candidate]"));

    // 4b. `dep-graph view --json` produces recursive nested `children` trees.
    let view_json = run_bin_with_format(
        env!("CARGO_BIN_EXE_mcpm-tools"),
        &home,
        root.path(),
        "--json",
        &["mods", "dep-graph", "view", "-p"],
        Some(&built.stdout),
    );
    assert!(view_json.status.success());
    assert!(view_json.stderr.is_empty());
    let view_val: Value = serde_json::from_slice(&view_json.stdout).unwrap();
    assert_eq!(view_val["reverse"], false);
    assert_eq!(view_val["identification_failures"], 0);
    let trees = view_val["trees"].as_array().unwrap();
    assert!(!trees.is_empty());
    let root_node = &trees[0];
    assert_eq!(root_node["kind"], "node");
    assert_eq!(root_node["root"], true);
    let children = root_node["children"].as_array().unwrap();
    assert!(children.iter().any(|child| {
        child["kind"] == "node"
            && child["identifier"]["id"] == "required_missing"
            && child["candidates"]["kind"] == "missing"
            && child["relation"]["version_requirement"]["type"].is_string()
    }));

    // 5. Live `dep-graph view` on server and standalone matches offline piped Plain output.
    let live_server_view = run_bin_default(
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

    let live_tools_view = run_bin_default(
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

    // 6. Local-only offline commands reject `--ssh` cleanly without silently running locally.
    let view_offline_ssh = run_bin_default(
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
