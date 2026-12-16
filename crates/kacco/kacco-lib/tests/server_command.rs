//! Read-only startup command composition uses current TOML, without preparing Java or authentication.

use std::fs;

use kacco_lib::local::mc::server::launch;

#[test]
fn command_description_preserves_argument_regions_without_resolving_files_or_java() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join(".kacco")).unwrap();
    fs::write(root.path().join("launch.toml"), "[process]\nworkingDirectory='absent-work'\n[jvm]\nextraArguments=['-Dfixed=one']\n[entry]\ntype='jar'\npath='missing-server.jar'\n[application]\nextraArguments=['fixed-application']\n").unwrap();
    fs::write(root.path().join("conf.toml"), "[java]\nexecutable='nonexistent-java'\n[jvm.heap]\nmaximum='3G'\n[jvm]\nextraArguments=['-Dextra=two']\n[server]\nnogui=true\nport=25566\nworld='world with spaces'\n[application]\nextraArguments=['custom-application','']\n").unwrap();
    let command = launch::describe(root.path()).unwrap().unwrap();
    assert_eq!(command.executable, "nonexistent-java");
    assert!(command.directory.ends_with("absent-work"));
    assert_eq!(
        command.arguments,
        [
            "-Dfixed=one",
            "-Xmx3G",
            "-Dextra=two",
            "-jar",
            "missing-server.jar",
            "fixed-application",
            "nogui",
            "--port",
            "25566",
            "--world",
            "world with spaces",
            "custom-application",
            ""
        ]
    );
}
