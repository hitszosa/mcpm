//! Real CLI coverage for filter validation, hidden declarations and independent server inputs.

use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn run(args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_mcpm-tools"));
    command
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"))
        .args(args);
    command.arg("--no-cache");
    command.output().unwrap()
}

fn stdout(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn filters_find_hidden_declarations_before_compacting_and_realign_visible_tree_indices() {
    let expression = "@modid (=omnibus_nested | =omnibus_leaf) & @loaders =Fabric";
    let mut args = vec![
        "--tsv",
        "mods",
        "list",
        "complex-mod.jar",
        "--filter",
        expression,
        "-C",
        "M",
    ];
    assert_eq!(stdout(run(&args)), "omnibus_nested\n");
    args.push("--expanded");
    assert_eq!(stdout(run(&args)), "omnibus_nested\nomnibus_leaf\n");
    let tree = stdout(run(&[
        "--tsv",
        "mods",
        "list",
        "complex-mod.jar",
        "-F",
        "@modid =omnibus_leaf & @loaders =Fabric",
        "--index-type",
        "tree",
        "-C",
        "IM",
    ]));
    assert_eq!(tree, "1-fabric+1+1\tomnibus_leaf\n");
    let plain = stdout(run(&["mods", "list", "complex-mod.jar"]));
    assert_eq!(
        stdout(run(&["mods", "list", "complex-mod.jar", "-F", " "])),
        plain
    );
}

#[test]
fn server_input_selection_is_independent_of_filter_and_all_can_be_combined_with_it() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join(".mcpm")).unwrap();
    fs::create_dir(root.path().join("mods")).unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    fs::copy(
        fixtures.join("servers/forge/.mcpm/server.json"),
        root.path().join(".mcpm/server.json"),
    )
    .unwrap();
    for name in ["first.jar", "second.jar"] {
        fs::copy(
            fixtures.join("complex-mod.jar"),
            root.path().join("mods").join(name),
        )
        .unwrap();
    }
    let server = root.path().to_str().unwrap();
    let base = [
        "--tsv", "server", "mods", "list", "--server", server, "-C", "M",
    ];
    for (selection, expected) in [
        (vec!["--all"], "omnibus_leaf\nomnibus_leaf\n"),
        (vec!["--file", "first.jar"], "omnibus_leaf\n"),
        (
            vec!["--name", "Complex Mod / Forge"],
            "omnibus_leaf\nomnibus_leaf\n",
        ),
        (vec!["--modid", "omnibus"], "omnibus_leaf\nomnibus_leaf\n"),
        (vec!["--file", "second.jar"], "omnibus_leaf\n"),
    ] {
        let mut args = base.to_vec();
        args.extend(selection);
        args.extend(["-F", "@modid =omnibus_leaf"]);
        assert_eq!(stdout(run(&args)), expected);
    }
    let mut args = base.to_vec();
    args.extend(["--file", "first.jar", "-F", "@file second.jar"]);
    assert!(
        stdout(run(&args)).is_empty(),
        "Filter must not select new input files"
    );
}

#[test]
fn mods_list_json_plain_console_and_partial_failure_error_folding() {
    let expression = "@modid (=omnibus_nested | =omnibus_leaf) & @loaders =Fabric";
    let json_out = stdout(run(&[
        "--json",
        "mods",
        "list",
        "complex-mod.jar",
        "--expanded",
        "--filter",
        expression,
        "--path-style",
        "inner",
        "-C",
        "M",
    ]));
    let rows: serde_json::Value = serde_json::from_str(&json_out).unwrap();
    let arr = rows.as_array().unwrap();
    assert_eq!(arr.len(), 2);
    assert_eq!(arr[0]["modid"], "omnibus_nested");
    assert_eq!(arr[0]["path"], "complex-mod.jar");
    assert_eq!(arr[0]["filename"], "complex-mod.jar");
    assert_eq!(
        arr[0]["source"],
        serde_json::json!(["META-INF/jars/child.jar"])
    );
    assert_eq!(arr[0]["extra_declarations"], 0);
    assert!(arr[0]["error"].is_null());
    assert_eq!(arr[1]["modid"], "omnibus_leaf");
    assert_eq!(
        arr[1]["source"],
        serde_json::json!(["META-INF/jars/child.jar", "META-INF/jars/grandchild.jar"])
    );

    // Non-TTY `--console` renders unwrapped, ANSI-free plain blocks.
    let plain = stdout(run(&[
        "--console",
        "mods",
        "list",
        "complex-mod.jar",
        "--expanded",
        "--loader",
        "fabric",
        "-C",
        "INMFSL",
    ]));
    assert!(!plain.contains("\x1b["));
    assert!(
        plain.contains("  filename: complex-mod.jar!META-INF/jars/child.jar!META-INF/jars/grandchild.jar\n"),
        "long nested filename must not be wrapped in plain console mode: {plain}"
    );

    // Partial failure in `--json` mode folds diagnostics into one JsonErrorEnvelope on stderr.
    let partial = run(&[
        "--json",
        "mods",
        "list",
        "complex-mod.jar",
        "missing-one.jar",
        "missing-two.jar",
    ]);
    assert_eq!(partial.status.code(), Some(1), "{partial:?}");
    let partial_stdout: serde_json::Value = serde_json::from_slice(&partial.stdout).unwrap();
    assert_eq!(partial_stdout.as_array().unwrap().len(), 1);
    let partial_stderr = String::from_utf8(partial.stderr).unwrap();
    assert_eq!(
        partial_stderr.lines().count(),
        1,
        "stderr must be a single JSON line: {partial_stderr:?}"
    );
    let envelope: serde_json::Value = serde_json::from_str(partial_stderr.trim()).unwrap();
    assert_eq!(envelope["error"]["branches"].as_array().unwrap().len(), 2);
}
