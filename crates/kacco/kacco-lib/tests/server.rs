//! Server launch identification, argument expansion, and diagnostic context.

use std::fs;
use tempfile::TempDir;

#[test]
fn identification_rejects_scripts_outside_the_server_without_creating_registration() {
    use kacco_lib::local::{
        loader::LoaderKind,
        mc::server::{ServerScriptError, identify},
    };
    for script in [
        "",
        ".",
        "/server/run.sh",
        "../run.sh",
        "sub/../../run.sh",
        r"C:\server\run.bat",
        r"\\host\share\run.bat",
    ] {
        let root = TempDir::new().unwrap();
        let error = identify::identify(root.path(), script, LoaderKind::ALL).unwrap_err();
        assert!(
            error.downcast_ref::<ServerScriptError>().is_some(),
            "{script}: {error:#}"
        );
        assert!(!root.path().join(".kacco").exists());
    }
}

#[cfg(unix)]
#[test]
fn identification_rejects_script_symlinks_escaping_the_server() {
    use kacco_lib::local::{
        loader::LoaderKind,
        mc::server::{ServerScriptError, identify},
    };
    use std::os::unix::fs::symlink;
    let parent = TempDir::new().unwrap();
    let root = parent.path().join("server");
    let outside = parent.path().join("outside");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&outside).unwrap();
    symlink(&outside, root.join("external")).unwrap();
    let error = identify::identify(&root, "external/run.sh", LoaderKind::ALL).unwrap_err();
    assert!(
        error.downcast_ref::<ServerScriptError>().is_some(),
        "{error:#}"
    );
    assert!(!root.join(".kacco").exists());
}

#[test]
fn inspection_resolves_loader_without_creating_missing_mod_directory() {
    use kacco_lib::local::mc::server::MinecraftServer;

    let root = TempDir::new().unwrap();
    fs::create_dir(root.path().join(".kacco")).unwrap();
    fs::write(root.path().join(".kacco/server.json"), br#"{"version":5,"minecraft_version":"1.21.1","loader":{"type":"fabric","version":"0.16.10"}}"#).unwrap();
    let inspected = MinecraftServer::inspect(root.path()).unwrap();
    assert_eq!(inspected.loader().unwrap().1, "0.16.10");
    assert!(inspected.mods().is_none());
    assert!(!root.path().join("mods").exists());
    assert!(MinecraftServer::load(root.path()).unwrap().mods().is_some());
    assert!(root.path().join("mods").is_dir());
}

#[test]
fn batch_invocation_arguments_expand_empty_without_losing_surrounding_arguments() {
    use kacco_lib::local::{loader::LoaderKind, mc::server::identify::identify};

    let root = TempDir::new().unwrap();
    let argument_file = "libraries/net/neoforged/neoforge/21.1.233/win_args.txt";
    let arguments = "cpw.mods.bootstraplauncher.BootstrapLauncher --launchTarget neoforgeserver \
        --fml.neoForgeVersion 21.1.233 --fml.mcVersion 1.21.1";
    fs::create_dir_all(root.path().join(argument_file).parent().unwrap()).unwrap();
    fs::write(root.path().join(argument_file), arguments).unwrap();
    fs::write(root.path().join("user_jvm_args.txt"), "-Xmx2G\n").unwrap();
    let executable = r"C:\Program Files\Java\jdk-21\bin\java.exe";

    for (suffix, expected) in [
        ("%*", vec![]),
        ("%* nogui", vec!["nogui"]),
        ("nogui %*", vec!["nogui"]),
        (
            "%* --custom \"value with spaces\"",
            vec!["--custom", "value with spaces"],
        ),
        ("%*\tnogui %* --demo", vec!["nogui", "--demo"]),
        ("\"%*\" nogui", vec!["", "nogui"]),
        ("before%*after nogui", vec!["beforeafter", "nogui"]),
        ("%EXTRA% %* nogui", vec!["--demo", "nogui"]),
    ] {
        fs::write(
            root.path().join("run.bat"),
            format!(
                "@echo off\r\nset \"EXTRA=--demo\"\r\n\"{executable}\" \
                 @user_jvm_args.txt -XX:+UseZGC @{argument_file} {suffix}\r\npause\r\n"
            ),
        )
        .unwrap();
        let candidates = identify(root.path(), "run.bat", LoaderKind::ALL)
            .unwrap_or_else(|error| panic!("{suffix:?}: {error:#}"));
        assert_eq!(candidates.len(), 1, "{suffix:?}");
        let candidate = &candidates[0];
        assert_eq!(candidate.launch.executable, executable);
        let expected: Vec<_> = ["-Xmx2G", "-XX:+UseZGC"]
            .into_iter()
            .chain(arguments.split_whitespace())
            .chain(expected)
            .map(str::to_owned)
            .collect();
        assert_eq!(candidate.launch.command.arguments(), expected, "{suffix:?}");
    }
}

/// Minimal modern launch evidence; no Java process or installed libraries are needed.
fn script_candidates(
    script: &str,
    extension: &str,
) -> anyhow::Result<Vec<kacco_lib::local::mc::server::identify::ServerCandidate>> {
    use kacco_lib::local::{loader::LoaderKind, mc::server::identify::identify};
    let root = TempDir::new().unwrap();
    fs::write(root.path().join("server.args"), "cpw.mods.bootstraplauncher.BootstrapLauncher --launchTarget neoforgeserver --fml.neoForgeVersion 21.1.233 --fml.mcVersion 1.21.1").unwrap();
    let name = format!("run.{extension}");
    fs::write(root.path().join(&name), script).unwrap();
    identify(root.path(), &name, LoaderKind::ALL)
}

#[test]
fn duplicate_java_commands_deduplicate_candidates_while_keeping_first_line() {
    use kacco_lib::local::{
        loader::LoaderKind,
        mc::server::{identify::identify, launch::JavaEntry},
    };

    let root = TempDir::new().unwrap();
    let main_class = "cpw.mods.bootstraplauncher.BootstrapLauncher";
    let command = format!(
        "java {main_class} --launchTarget neoforgeserver --fml.neoForgeVersion 21.1.233 --fml.mcVersion 1.21.1\n"
    );
    fs::write(root.path().join("run.sh"), format!("{command}{command}")).unwrap();

    let candidates = identify(root.path(), "run.sh", LoaderKind::ALL).unwrap();
    assert_eq!(candidates.len(), 1);
    let (kind, version) = candidates[0].metadata.loader.known().unwrap();
    assert_eq!((kind, version), (LoaderKind::NeoForge, "21.1.233"));
    assert_eq!(candidates[0].launch.line, 1);
    assert_eq!(
        candidates[0].configuration.launch.entry,
        JavaEntry::Class {
            main_class: main_class.into()
        }
    );
}

#[test]
fn unsupported_launch_lines_do_not_hide_later_java_commands() {
    for skipped in [
        "java @server.args --precheck || exit 1",
        "java @server.args | tee log.txt",
        "java @server.args && exit 1",
        "java @server.args ; echo ignored",
        "java @server.args &",
        "java @server.args > log.txt",
        "java @server.args < input.txt",
        "(java @server.args)",
        "java @server.args `echo extra`",
        "java @server.args \"$(echo extra)\"",
        "exit 0 | cat",
        "(echo ignored; exit 0)",
        "echo ignored > if",
        "exit 0 > log | cat",
        "echo ignored > cd",
    ] {
        let candidates = script_candidates(&format!("{skipped}\njava @server.args --real\n"), "sh")
            .unwrap_or_else(|error| panic!("{skipped}: {error:#}"));
        assert_eq!(candidates.len(), 1, "{skipped}");
        assert_eq!(candidates[0].launch.line, 2, "{skipped}");
        assert_eq!(
            candidates[0]
                .launch
                .command
                .application
                .last()
                .map(String::as_str),
            Some("--real")
        );
    }
}

#[test]
fn skipped_control_blocks_never_supply_launches_and_resume_after_the_block() {
    for (extension, block) in [
        (
            "sh",
            "if test -f missing; then\nif true; then\njava @server.args --nested\nfi\nelse\njava @server.args --else\nfi",
        ),
        (
            "sh",
            "for item in one two; do\nwhile false; do\njava @server.args --nested\ndone\ndone",
        ),
        ("sh", "until true; do\njava @server.args --loop\ndone"),
        (
            "sh",
            "case value in\nvalue)\njava @server.args --case\n;;\nesac",
        ),
        ("sh", "case value in\nif) : ;;\nesac"),
        ("sh", "case value in\ncd) : ;;\nesac"),
        (
            "bat",
            "if %ERRORLEVEL% NEQ 0 (\n  if exist missing (\n    java @server.args --nested\n  )\n  goto :exit\n) else (\n  java @server.args --else\n)",
        ),
        (
            "bat",
            "for %%x in (one two) do (\n  java @server.args --loop\n)",
        ),
    ] {
        let script = format!("java @server.args --before\n{block}\njava @server.args --after\n");
        let candidates = script_candidates(&script, extension)
            .unwrap_or_else(|error| panic!("{script}: {error:#}"));
        let arguments: Vec<_> = candidates
            .iter()
            .map(|candidate| {
                candidate
                    .launch
                    .command
                    .application
                    .last()
                    .unwrap()
                    .as_str()
            })
            .collect();
        assert_eq!(arguments, ["--before", "--after"], "{script}");
    }
}

#[test]
fn unconditional_exit_stops_but_batch_labels_and_exec_java_do_not() {
    for exit in ["echo stopping; exit 0", "echo stopping; exit 0 2>&1"] {
        let candidates = script_candidates(
            &format!("java @server.args --before\n{exit}\njava @server.args --after\n"),
            "sh",
        )
        .unwrap();
        assert_eq!(candidates.len(), 1, "{exit}");
        assert_eq!(candidates[0].launch.line, 1);
    }
    for (extension, script) in [
        (
            "sh",
            "exec java @server.args --first\njava @server.args --second\n",
        ),
        (
            "bat",
            "java @server.args --first\ngoto :exit\n:exit\njava @server.args --second\n",
        ),
    ] {
        let candidates = script_candidates(script, extension).unwrap();
        assert_eq!(candidates.len(), 2, "{script}");
    }
}

#[test]
fn skipped_state_mutations_do_not_leak_stale_directory_or_variable_values() {
    for (extension, script, expected) in [
        (
            "sh",
            "cd elsewhere || echo failed\njava @server.args\n",
            "script working directory is unknown",
        ),
        (
            "sh",
            "if true; then\ncd elsewhere\nfi\njava @server.args\n",
            "script working directory is unknown",
        ),
        (
            "sh",
            "source helper.sh || echo failed\njava @server.args\n",
            "script working directory is unknown",
        ),
        (
            "sh",
            "ARGS=--old\nARGS=--new || echo failed\njava @server.args $ARGS\n",
            "unresolved shell variable ARGS",
        ),
        (
            "bat",
            "set ARGS=--old\nif exist missing (\nset ARGS=--new\n)\njava @server.args %ARGS%\n",
            "unresolved batch variable ARGS",
        ),
        (
            "bat",
            "set ARGS=--old\nif exist marker set ARGS=--new\njava @server.args %ARGS%",
            "unresolved batch variable ARGS",
        ),
        (
            "sh",
            "if ! cd elsewhere; then\n:\nfi\njava @server.args",
            "script working directory is unknown",
        ),
        (
            "sh",
            "c\"d\" elsewhere || echo failed\njava @server.args",
            "script working directory is unknown",
        ),
        (
            "sh",
            "c\\d elsewhere || echo failed\njava @server.args",
            "script working directory is unknown",
        ),
        (
            "bat",
            "c^d elsewhere || echo failed\njava @server.args",
            "script working directory is unknown",
        ),
        (
            "sh",
            "> log cd elsewhere\njava @server.args",
            "script working directory is unknown",
        ),
        (
            "sh",
            "2> log cd elsewhere\njava @server.args",
            "script working directory is unknown",
        ),
        (
            "bat",
            "echo ignored &> log cd elsewhere\njava @server.args",
            "script working directory is unknown",
        ),
    ] {
        let error = script_candidates(script, extension).unwrap_err();
        assert!(
            format!("{error:#}").contains(expected),
            "{script}: {error:#}"
        );
    }
    let candidates = script_candidates(
        "KEEP=--kept\nOTHER=--old\nOTHER=$(echo new)\njava @server.args $KEEP\n",
        "sh",
    )
    .unwrap();
    assert_eq!(
        candidates[0]
            .launch
            .command
            .application
            .last()
            .map(String::as_str),
        Some("--kept")
    );
}

#[test]
fn unsupported_batch_input_assignment_cannot_reuse_the_old_value() {
    for assignment in [
        "set /p ARGS=Arguments:",
        "set /a ARGS+=1",
        "set /a \"ARGS+=1,OTHER=2\"",
    ] {
        let candidates = script_candidates(&format!("set ARGS=--old\n{assignment}\njava @server.args %ARGS%\njava @server.args --independent"), "bat").unwrap();
        assert_eq!(candidates.len(), 1, "{assignment}");
        assert_eq!(candidates[0].launch.line, 4, "{assignment}");
        assert_eq!(
            candidates[0]
                .launch
                .command
                .application
                .last()
                .map(String::as_str),
            Some("--independent")
        );
    }
}

#[test]
fn skipped_mutations_preserve_unaffected_saved_state() {
    for (extension, script) in [
        (
            "bat",
            "set ARGS=--kept\nsetlocal\nset ARGS=--new || echo failed\nendlocal\njava @server.args %ARGS%",
        ),
        (
            "sh",
            "pushd .\ncd elsewhere || echo failed\npopd\njava @server.args --kept",
        ),
    ] {
        let candidates = script_candidates(script, extension)
            .unwrap_or_else(|error| panic!("{script}: {error:#}"));
        assert_eq!(
            candidates[0]
                .launch
                .command
                .application
                .last()
                .map(String::as_str),
            Some("--kept")
        );
    }
}

#[test]
fn versioned_java_executables_match_while_non_java_tools_and_child_scripts_do_not() {
    use kacco_lib::local::{loader::LoaderKind, mc::server::identify::identify};

    for (extension, executable, script) in [
        (
            "sh",
            "/opt/java21",
            "/opt/java21 @server.args \"$@\"\nfor i in 1 2; do\necho $i\ndone\n",
        ),
        ("sh", "java-21", "java-21 @server.args\n"),
        ("sh", "java_21", "java_21 @server.args\n"),
        ("sh", "jdk17", "jdk17 @server.args\n"),
        (
            "sh",
            "/opt/jdk-21.0.2+13",
            "/opt/jdk-21.0.2+13 @server.args\n",
        ),
        ("sh", "jre8", "jre8 @server.args\n"),
        ("sh", "openjdk21", "openjdk21 @server.args\n"),
        ("sh", "openjdk-17", "openjdk-17 @server.args\n"),
        ("sh", "openjre_21", "openjre_21 @server.args\n"),
        ("sh", "java1.8.0_392", "java1.8.0_392 @server.args\n"),
        ("sh", "java8u402-b08", "java8u402-b08 @server.args\n"),
        (
            "bat",
            r"C:\Java\javaw.exe",
            "\"C:\\Java\\javaw.exe\" @server.args %*\r\n",
        ),
    ] {
        let candidates = script_candidates(script, extension)
            .unwrap_or_else(|error| panic!("{executable}: {error:#}"));
        assert_eq!(candidates.len(), 1, "{executable}");
        assert_eq!(candidates[0].launch.executable, executable, "{executable}");
    }

    let ignored_lines = [
        "javac",
        "javac21",
        "javadoc",
        "javap",
        "javah",
        "javaws",
        "java_home",
        "java-config",
        "openjdk-install",
        "zulu21",
        "temurin-21",
        "java21.",
        "java--21",
        "java-",
    ]
    .into_iter()
    .map(|tool| format!("{tool} @server.args"))
    .collect::<Vec<_>>()
    .join("\n");
    let candidates = script_candidates(
        &format!("{ignored_lines}\n/opt/java21 @server.args\n"),
        "sh",
    )
    .unwrap();
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].launch.executable, "/opt/java21");

    let root = TempDir::new().unwrap();
    fs::write(
        root.path().join("server.args"),
        "cpw.mods.bootstraplauncher.BootstrapLauncher --launchTarget neoforgeserver \
         --fml.neoForgeVersion 21.1.233 --fml.mcVersion 1.21.1",
    )
    .unwrap();
    fs::write(root.path().join("run.sh"), "./java21.sh\n").unwrap();
    fs::write(
        root.path().join("java21.sh"),
        "/opt/java21 @server.args --from-child\n",
    )
    .unwrap();
    let candidates = identify(root.path(), "run.sh", LoaderKind::ALL).unwrap();
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].launch.executable, "/opt/java21");
    assert_eq!(
        candidates[0]
            .launch
            .command
            .application
            .last()
            .map(String::as_str),
        Some("--from-child")
    );
}
