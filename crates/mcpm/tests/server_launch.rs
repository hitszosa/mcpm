//! Persistent-shim integration: launch and attach behavior, live subscriptions, OS listener
//! ownership and generation-scoped status across automatic restarts.

#![cfg(unix)]

use std::{
    fs,
    io::{ErrorKind, Write},
    net::{SocketAddr, TcpListener},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Output, Stdio},
    time::{Duration, Instant},
};

use kacco::operations::shim::{
    CommandEvent, CommandsInput, Communication, FullStatus, FullStatusInput, FullStatusOutput,
    FullStatusSnapshot, LiveEndpoints, NetworkStatus, ServerObservedEndpoints, ServerPortSource,
    State, StatusInput, SubscribeCommands, SubscribeStatus,
};
use kacco_exec::operation::{Operation, StreamingOutput};
use kacco_lib::local::mc::server::properties::RconEndpointConfig;

fn initialize(root: &Path, body: &str) {
    mcpm::init_layout();
    let output = Command::new(env!("CARGO_BIN_EXE_mcpm"))
        .args([
            "init",
            "--no-git",
            "--minecraft-version",
            "1.21.1",
            "--loader",
            "vanilla",
        ])
        .current_dir(root)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    fs::create_dir(root.join("work")).unwrap();
    fs::write(root.join("runner"), format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(root.join("runner"), fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(root.join("conf.toml"), "[java]\nexecutable='./runner'\n[application]\nextraArguments=['-XmxApplicationOnly', '', 'space value']\n").unwrap();
    fs::write(root.join("launch.toml"), "[process]\nworkingDirectory='work'\n[process.environment]\nPROBE_VALUE='value with spaces'\n[jvm]\nextraArguments=['-Dmessage=quoted value', '-cp', 'a path']\n[entry]\ntype='class'\nmainClass='example.Main'\n[application]\nextraArguments=['fixed']\n").unwrap();
}

/// Starts an attached Raw launch over stdin; the returned stdin keeps the session attached.
fn attached(binary: &str, root: &Path, arguments: &[&str]) -> (Child, ChildStdin) {
    let mut command = Command::new(binary);
    if binary == env!("CARGO_BIN_EXE_mcpm-tools") {
        command.arg("server");
    }
    let mut child = command
        .arg("launch")
        .arg(root)
        .args(["--console", "-c", "stdin"])
        .args(arguments)
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdin = child.stdin.take().unwrap();
    (child, stdin)
}

/// Launches without attaching; Java keeps running in the shim after this returns.
fn detached(root: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mcpm"))
        .arg("launch")
        .arg(root)
        .arg("-D")
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn wait_for(path: &Path) {
    let started = Instant::now();
    while !path.exists() {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{path:?} did not appear"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The probe writes its argv as the last action before exiting with `code`.
fn observing(code: u8) -> String {
    format!(
        "case \" $* \" in *' -XX:+PrintFlagsFinal '*) printf 'bool UseG1GC = true\\n'; printf 'openjdk version \"26\"\\n' >&2; exit 0;; esac\nprintf '%s\\n' \"$@\" > observation.tmp\nmv observation.tmp observation\nexit {code}"
    )
}

#[test]
fn attached_launch_relays_console_input_streams_cwd_environment_argv_and_exit_code() {
    for binary in [
        env!("CARGO_BIN_EXE_mcpm"),
        env!("CARGO_BIN_EXE_mcpm-server"),
        env!("CARGO_BIN_EXE_mcpm-tools"),
    ] {
        let root = tempfile::tempdir().unwrap();
        initialize(
            root.path(),
            "printf '%s\\n' \"$PWD\" \"$PROBE_VALUE\" \"$@\" > observation\nread -r line\nprintf 'echo:%s\\n' \"$line\"\nprintf 'child stderr\\n' >&2\nexit 37",
        );
        let (child, mut stdin) = attached(binary, root.path(), &[]);
        writeln!(stdin, "console input").unwrap();
        // Keep stdin open: EOF detaches, and the session must end with Java's own exit.
        let output = child.wait_with_output().unwrap();
        drop(stdin);
        assert_eq!(output.status.code(), Some(37), "{output:?}");
        assert_eq!(output.stdout, b"echo:console input\n");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains("[java stderr] child stderr\n"), "{stderr}");
        let values = fs::read_to_string(root.path().join("work/observation")).unwrap();
        let expected = format!(
            "{}\nvalue with spaces\n-Dmessage=quoted value\n-cp\na path\nexample.Main\nfixed\n-XmxApplicationOnly\n\nspace value\n",
            fs::canonicalize(root.path().join("work"))
                .unwrap()
                .display()
        );
        assert_eq!(values, expected);
    }
}

#[test]
fn interrupt_stops_java_through_its_console_and_detaching_leaves_it_running() {
    let root = tempfile::tempdir().unwrap();
    initialize(
        root.path(),
        "printf '%s' \"$$\" > child.pid\nwhile read -r line; do\n  if [ \"$line\" = stop ]; then printf stopped > shutdown; exit 73; fi\ndone\nsleep 30",
    );
    let (child, stdin) = attached(env!("CARGO_BIN_EXE_mcpm"), root.path(), &[]);
    wait_for(&root.path().join("work/child.pid"));
    assert!(
        Command::new("/bin/kill")
            .args(["-INT", &child.id().to_string()])
            .status()
            .unwrap()
            .success()
    );
    let output = child.wait_with_output().unwrap();
    drop(stdin);
    assert_eq!(output.status.code(), Some(73), "{output:?}");
    assert_eq!(
        fs::read(root.path().join("work/shutdown")).unwrap(),
        b"stopped"
    );

    // Detach on EOF: the shim, not the CLI, owns Java.
    fs::remove_file(root.path().join("work/child.pid")).unwrap();
    let (child, stdin) = attached(env!("CARGO_BIN_EXE_mcpm"), root.path(), &[]);
    wait_for(&root.path().join("work/child.pid"));
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let pid = fs::read_to_string(root.path().join("work/child.pid")).unwrap();
    let alive = || {
        Command::new("/bin/kill")
            .args(["-0", &pid])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
    };
    assert!(alive(), "detaching must not stop Java");
    let (child, mut stdin) = Command::new(env!("CARGO_BIN_EXE_mcpm"))
        .arg("attach")
        .arg(root.path())
        .arg("--console")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map(|mut child| {
            let stdin = child.stdin.take().unwrap();
            (child, stdin)
        })
        .unwrap();
    writeln!(stdin, "stop").unwrap();
    let output = child.wait_with_output().unwrap();
    drop(stdin);
    assert_eq!(output.status.code(), Some(73), "{output:?}");
    assert!(!alive(), "Java was left running");
}

#[test]
fn launch_overrides_are_typed_ordered_and_do_not_rewrite_configuration() {
    let root = tempfile::tempdir().unwrap();
    initialize(root.path(), &observing(29));
    let launch = fs::read_to_string(root.path().join("launch.toml"))
        .unwrap()
        .replace("example.Main", "net.minecraft.server.Main");
    fs::write(root.path().join("launch.toml"), &launch).unwrap();
    let conf = fs::read(root.path().join("conf.toml")).unwrap();
    let output = detached(
        root.path(),
        &[
            "--java",
            "./runner",
            "-m1G:2G",
            "-Gg1",
            "--port",
            "25566",
            "--world",
            "new world",
            "-E",
            "-Dlast=one argument",
            "-Ojvm.extraArguments=-Ddiscard=yes",
            "-Ojvm.extraArguments:=",
            "-Ojvm.extraArguments=-Done=1",
            "-Ojvm.extraArguments+-Dtwo=2",
            "-Oapplication.extraArguments:=['replacement', '']",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    wait_for(&root.path().join("work/observation"));
    assert_eq!(
        fs::read_to_string(root.path().join("work/observation")).unwrap(),
        "-Dmessage=quoted value\n-cp\na path\n-Xms1G\n-Xmx2G\n-XX:+UseG1GC\n-Done=1\n-Dtwo=2\n-Dlast=one argument\nnet.minecraft.server.Main\nfixed\n--port\n25566\n--world\nnew world\nreplacement\n\n"
    );
    assert_eq!(fs::read(root.path().join("conf.toml")).unwrap(), conf);
    assert_eq!(
        fs::read_to_string(root.path().join("launch.toml")).unwrap(),
        launch
    );
    fs::remove_file(root.path().join("work/observation")).unwrap();
    for arguments in [
        vec!["-m2G", "-Ojvm.heap.maximum=4G"],
        vec!["--world", "one", "-Oserver.world=two"],
        vec!["--port", "25565", "-p25566"],
        vec!["--java", "./runner", "--java", "./runner"],
        vec!["-E-Done=1", "-E-Dtwo=2"],
        vec!["-Gauto"],
    ] {
        let output = detached(root.path(), &arguments);
        assert!(!output.status.success(), "{arguments:?}: {output:?}");
        assert!(!root.path().join("work/observation").exists());
    }
}

#[test]
fn rcon_launch_uses_only_working_directory_properties_and_forwards_config_arguments() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    initialize(root, &observing(29));
    let launch = root.join("launch.toml");
    let text = fs::read_to_string(&launch).unwrap().replace(
        "['fixed']",
        "['--config=one.properties', '-c', 'two.properties']",
    );
    fs::write(launch, text).unwrap();

    let rcon = "enable-rcon=true\nrcon.password=test-password\n";
    for path in [
        "server.properties",
        "work/one.properties",
        "work/two.properties",
    ] {
        fs::write(root.join(path), rcon).unwrap();
    }
    let output = detached(root, &["-c", "rcon"]);
    assert!(!output.status.success(), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("rcon mode requires enabled RCON"),
        "{stderr}"
    );

    fs::write(root.join("work/server.properties"), rcon).unwrap();
    fs::write(root.join("work/one.properties"), "enable-rcon=false\n").unwrap();
    fs::write(root.join("work/two.properties"), "enable-rcon=false\n").unwrap();
    let output = detached(root, &["-c", "rcon"]);
    assert!(output.status.success(), "{output:?}");
    let observation = root.join("work/observation");
    wait_for(&observation);
    let argv = fs::read_to_string(observation).unwrap();
    assert!(
        argv.contains("\n--config=one.properties\n-c\ntwo.properties\n"),
        "{argv}"
    );
    wait_until_exited(root);
}

#[test]
fn launch_leaves_jvm_and_application_legality_to_the_selected_process() {
    let root = tempfile::tempdir().unwrap();
    initialize(root.path(), &observing(29));
    let output = Command::new(env!("CARGO_BIN_EXE_mcpm"))
        .arg("launch")
        .arg(root.path())
        .arg("-D")
        .env("JAVA_TOOL_OPTIONS", "unterminated'quote")
        .args([
            "-m3G:0",
            "-Gserial",
            "--port",
            "0",
            "--world",
            "",
            "-Ojvm.heap.maximumPercentage=200",
            "-Ojvm.gc.g1.reservePercentage=90",
            "-Ojvm.gc.concurrentThreads=0",
            "-Ojvm.extraArguments=-Xmxnot-a-size",
        ])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("warning:")
            && stderr.contains("-Xmx0")
            && stderr.contains("-Xmxnot-a-size"),
        "expected non-blocking JVM override warning on stderr, got: {stderr}"
    );
    wait_for(&root.path().join("work/observation"));
    let observed = fs::read_to_string(root.path().join("work/observation")).unwrap();
    assert!(
        observed.contains("-Xms3G\n-Xmx0\n-XX:MaxRAMPercentage=200\n"),
        "{observed}"
    );
    assert!(
        observed.contains("-Xmxnot-a-size\nexample.Main\nfixed\n--port\n0\n--world\n\n"),
        "{observed}"
    );
}

#[test]
fn authentication_override_resolves_manual_jar_from_root_and_leaves_managed_state_untouched() {
    let root = tempfile::tempdir().unwrap();
    initialize(root.path(), &observing(29));
    fs::write(
        root.path().join("manual agent.jar"),
        b"user supplied file; no hash validation",
    )
    .unwrap();
    fs::create_dir(root.path().join(".mcpm/authlib-injector")).unwrap();
    let meta = root.path().join(".mcpm/authlib-injector/meta.json");
    fs::write(&meta, b"unreadable as metadata").unwrap();
    let original = fs::read(root.path().join("conf.toml")).unwrap();
    let output = detached(
        root.path(),
        &[
            "--auth",
            "https://example.com/api/?a=b",
            "-Oauthlib-injector.jar=manual agent.jar",
            "-Oauthlib-injector.noLogFile=true",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    wait_for(&root.path().join("work/observation"));
    let observed = fs::read_to_string(root.path().join("work/observation")).unwrap();
    let agent = format!(
        "-javaagent:{}=https://example.com/api/?a=b\n",
        fs::canonicalize(root.path())
            .unwrap()
            .join("manual agent.jar")
            .display()
    );
    assert!(observed.contains(&agent), "{observed}");
    assert!(observed.contains("-Dauthlibinjector.noLogFile\nexample.Main\n"));
    assert_eq!(fs::read(root.path().join("conf.toml")).unwrap(), original);
    assert_eq!(fs::read(&meta).unwrap(), b"unreadable as metadata");
    fs::remove_file(root.path().join("work/observation")).unwrap();
    wait_until_exited(root.path());
    for arguments in [
        vec![
            "-A",
            "https://example.com/",
            "-Oauthlib-injector.apiUrl=https://other.example/",
        ],
        vec!["--auth-jar-policy", "local"],
        vec!["-A", "https://example.com/", "--auth-jar-policy", "local"],
        vec![
            "-A",
            "https://example.com/",
            "-Oauthlib-injector.jar=manual agent.jar",
            "--auth-jar-policy",
            "auto",
        ],
        vec![
            "-A",
            "https://example.com/",
            "-Oauthlib-injector.jar=manual agent.jar",
            "-E-javaagent:../manual agent.jar=opaque",
        ],
    ] {
        let output = detached(root.path(), &arguments);
        assert!(!output.status.success(), "{arguments:?}: {output:?}");
        assert!(!root.path().join("work/observation").exists());
    }
}

/// A later launch is refused while the previous Java is still active.
fn wait_until_exited(root: &Path) {
    let started = Instant::now();
    loop {
        let output = Command::new(env!("CARGO_BIN_EXE_mcpm"))
            .arg("attach")
            .arg(root)
            .arg("--console")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        if String::from_utf8_lossy(&output.stderr).contains("Java has exited") {
            return;
        }
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "previous Java did not exit: {output:?}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn conditional_auto_restart_restarts_within_budget_and_supports_cancel_during_delay() {
    // Part 1: CEL rule restarts twice on crash with 100ms delay, streaming all 3 generations
    // over one attach session, then stops cleanly with the final exit code.
    let root = tempfile::tempdir().unwrap();
    initialize(
        root.path(),
        "count=0\n[ -f runs ] && count=$(cat runs)\ncount=$((count + 1))\nprintf '%s' \"$count\" > runs\nprintf 'gen:%s\\n' \"$count\"\nexit 42",
    );
    let mut conf = fs::read_to_string(root.path().join("conf.toml")).unwrap();
    conf.push_str(
        r#"
[[restart_on]]
name = "crash-cap"
type = "custom"
condition = "exit.type == 'crash' && exit.code == 42 && executed(['crash-cap'], '10m') < 2"
delay = "100ms"
"#,
    );
    fs::write(root.path().join("conf.toml"), &conf).unwrap();

    let (child, _stdin) = attached(env!("CARGO_BIN_EXE_mcpm"), root.path(), &[]);
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(42), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(stdout, "gen:1\ngen:2\ngen:3\n");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains("attempt #2") && stderr.contains("attempt #3"),
        "expected restart notices in stderr: {stderr}"
    );
    assert_eq!(
        fs::read_to_string(root.path().join("work/runs")).unwrap(),
        "3"
    );

    // Part 2: Sending @stop during a long restart delay cancels the pending restart immediately.
    let cancel_root = tempfile::tempdir().unwrap();
    initialize(
        cancel_root.path(),
        "printf 'started\\n' > started\nprintf 'crash-once\\n'\nexit 19",
    );
    let mut cancel_conf = fs::read_to_string(cancel_root.path().join("conf.toml")).unwrap();
    cancel_conf.push_str(
        r#"
[[restart_on]]
name = "slow-restart"
exit_type = "crash"
delay = "30s"
"#,
    );
    fs::write(cancel_root.path().join("conf.toml"), &cancel_conf).unwrap();

    let started = Instant::now();
    let (child, mut stdin) = attached(env!("CARGO_BIN_EXE_mcpm"), cancel_root.path(), &[]);
    wait_for(&cancel_root.path().join("work/started"));
    // Give the shim a brief moment to enter State::Restarting, then cancel with @stop.
    std::thread::sleep(Duration::from_millis(300));
    writeln!(stdin, "@stop").unwrap();
    let output = child.wait_with_output().unwrap();
    drop(stdin);
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "cancel during 30s delay should exit promptly"
    );
    assert_eq!(output.status.code(), Some(19), "{output:?}");
}

#[tokio::test]
async fn full_status_counts_independent_subscriptions_and_observes_only_java_owned_listeners() {
    let root = tempfile::tempdir().unwrap();
    let foreign = TcpListener::bind("127.0.0.1:0").unwrap();
    let foreign_address = foreign.local_addr().unwrap();
    let rcon_port = unused_ports().1;
    initialize_status_fixture(root.path(), 0, rcon_port);
    let _cleanup = StatusFixtureCleanup(root.path().join("work"));
    let properties = status_properties(foreign_address.port(), rcon_port);
    fs::write(root.path().join("work/server.properties"), &properties).unwrap();
    let output = detached(
        root.path(),
        &["-c", "stdin", "--port", &foreign_address.port().to_string()],
    );
    assert!(output.status.success(), "{output:?}");
    wait_for(&root.path().join("work/fixture-ready"));
    let (pid, game_address, rcon_address) = fixture_observation(root.path());
    assert_ne!(pid, std::process::id());

    let initial = await_full_status(root.path(), |status| {
        status
            .live
            .as_ref()
            .is_some_and(|live| live.process.is_some())
    })
    .await;
    let reference = initial.snapshot.reference.clone();
    assert_eq!(
        initial.snapshot.channel.communication(),
        Some(Communication::Stdin)
    );
    assert_eq!(initial.live.as_ref().unwrap().listeners, 0);
    let process = initial.live.as_ref().unwrap().process.as_ref().unwrap();
    assert_eq!(process.pid, pid);
    let LiveEndpoints::Server {
        game_port,
        rcon_config,
        network,
    } = &process.endpoints
    else {
        panic!("expected Server endpoints, got {:?}", process.endpoints);
    };
    let planned = game_port.as_ref().unwrap();
    assert_eq!(planned.port.get(), foreign_address.port());
    assert!(matches!(planned.source, ServerPortSource::Argument));
    assert_eq!(
        *rcon_config,
        RconEndpointConfig::Configured {
            host: "127.0.0.1".into(),
            port: rcon_port,
            default_port: false,
        }
    );
    match network {
        NetworkStatus::Observed {
            endpoints:
                ServerObservedEndpoints {
                    game_listen,
                    rcon_listen,
                },
            java_listen,
        } => {
            assert!(game_listen.is_empty(), "another PID owns the planned port");
            assert_eq!(rcon_listen.as_deref(), Some(&[rcon_address][..]));
            assert!(java_listen.contains(&game_address));
            assert!(java_listen.contains(&rcon_address));
            assert!(!java_listen.contains(&foreign_address));
        }
        NetworkStatus::Unavailable => panic!("OS listener observation unavailable"),
    }

    // Local StreamingOutput is lazy. Read an actual status item and both Ready events;
    // each command stream owns its own producer, so dropping one cannot cancel its peer.
    let mut status_stream = SubscribeStatus::run(StatusInput {
        reference: reference.clone(),
        expected_domain: None,
        interval_ms: Some(100),
    })
    .await
    .unwrap();
    assert_eq!(
        next_status_item(&mut status_stream).await.reference,
        reference
    );
    for _ in 0..3 {
        let status = full_status(root.path()).await;
        assert_eq!(status.live.unwrap().listeners, 0);
    }
    let first = ready_command_subscription(reference.clone()).await;
    let second = ready_command_subscription(reference.clone()).await;
    await_full_status(root.path(), |status| {
        status.live.as_ref().unwrap().listeners == 2
    })
    .await;
    drop(first);
    await_full_status(root.path(), |status| {
        status.live.as_ref().unwrap().listeners == 1
    })
    .await;
    drop(second);
    await_full_status(root.path(), |status| {
        status.live.as_ref().unwrap().listeners == 0
    })
    .await;
    assert_eq!(
        next_status_item(&mut status_stream).await.reference,
        reference
    );
    assert!(
        !root.path().join("work/fixture-connections").exists(),
        "status must not connect or authenticate to RCON"
    );
    assert_eq!(
        fs::read_to_string(root.path().join("work/server.properties")).unwrap(),
        properties
    );
    fs::write(root.path().join("work/fixture-stop"), "stop").unwrap();
    await_full_status(root.path(), |status| {
        matches!(status.snapshot.state, State::Exited { .. })
    })
    .await;
}

#[tokio::test]
async fn full_status_restart_refreshes_generation_but_keeps_run_and_listener() {
    let root = tempfile::tempdir().unwrap();
    let (first_game, first_rcon) = unused_ports();
    initialize_status_fixture(root.path(), first_game, first_rcon);
    let _cleanup = StatusFixtureCleanup(root.path().join("work"));
    let mut conf = fs::read_to_string(root.path().join("conf.toml")).unwrap();
    conf.push_str(
        "\n[[restart_on]]\nname='once'\ntype='custom'\ncondition=\"exit.type == 'crash' && exit.code == 42 && executed(['once'], '10m') < 1\"\ndelay='2s'\n",
    );
    fs::write(root.path().join("conf.toml"), conf).unwrap();
    let output = detached(root.path(), &["-c", "stdin"]);
    assert!(output.status.success(), "{output:?}");
    wait_for(&root.path().join("work/fixture-ready"));
    let first = full_status(root.path()).await;
    let reference = first.snapshot.reference.clone();
    let first_process = first.live.as_ref().unwrap().process.as_ref().unwrap();
    let first_pid = first_process.pid;
    assert_eq!(first_pid, fixture_observation(root.path()).0);
    assert_property_listener(first_process, first_game, first_rcon);
    let mut commands = ready_command_subscription(reference.clone()).await;
    await_full_status(root.path(), |status| {
        status.live.as_ref().unwrap().listeners == 1
    })
    .await;

    let (second_game, second_rcon) = unused_ports();
    fs::write(
        root.path().join("work/server.properties"),
        status_properties(second_game, second_rcon),
    )
    .unwrap();
    fs::write(
        root.path().join("work/fixture-ports"),
        format!("{second_game} {second_rcon}"),
    )
    .unwrap();
    // A query must not re-read the changed properties before the next generation starts.
    let unchanged = full_status(root.path()).await;
    assert_property_listener(
        unchanged.live.as_ref().unwrap().process.as_ref().unwrap(),
        first_game,
        first_rcon,
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    let restart_requested = Instant::now();
    fs::write(root.path().join("work/fixture-crash"), "crash").unwrap();
    let delay = await_full_status(root.path(), |status| {
        matches!(status.snapshot.state, State::Restarting { .. })
    })
    .await;
    assert_eq!(delay.snapshot.reference, reference);
    let live = delay.live.unwrap();
    assert!(
        live.process.is_none(),
        "restart delay must not retain the old generation"
    );
    assert_eq!(live.listeners, 1);

    let restarted = await_full_status(root.path(), |status| {
        status
            .live
            .as_ref()
            .and_then(|live| live.process.as_ref())
            .is_some_and(|process| {
                process.pid != first_pid
                    && matches!(
                        &process.endpoints,
                        LiveEndpoints::Server {
                            network: NetworkStatus::Observed {
                                endpoints: ServerObservedEndpoints {
                                    game_listen,
                                    rcon_listen,
                                },
                                ..
                            },
                            ..
                        } if game_listen.iter().any(|address| address.port() == second_game)
                            && rcon_listen.as_deref().is_some_and(|addrs| {
                                addrs.iter().any(|address| address.port() == second_rcon)
                            })
                    )
            })
    })
    .await;
    assert_eq!(restarted.snapshot.reference, reference);
    let live = restarted.live.unwrap();
    assert_eq!(live.listeners, 1);
    let process = live.process.unwrap();
    assert!(
        process.uptime_ms <= restart_requested.elapsed().as_millis() as u64,
        "uptime must start at the replacement process, not the run"
    );
    assert_property_listener(&process, second_game, second_rcon);
    // Registration survived the restart, rather than a stale counter surviving a dead stream.
    assert!(
        tokio::time::timeout(Duration::from_millis(100), commands.next())
            .await
            .is_err()
    );
    drop(commands);
    await_full_status(root.path(), |status| {
        status.live.as_ref().unwrap().listeners == 0
    })
    .await;
    fs::write(root.path().join("work/fixture-stop"), "stop").unwrap();
    await_full_status(root.path(), |status| {
        matches!(status.snapshot.state, State::Exited { .. })
    })
    .await;
}

fn assert_property_listener(
    process: &kacco::operations::shim::LiveProcessStatus,
    game_port: u16,
    rcon_port: u16,
) {
    let LiveEndpoints::Server {
        game_port: planned_port,
        rcon_config,
        network,
    } = &process.endpoints
    else {
        panic!("expected Server endpoints, got {:?}", process.endpoints);
    };
    let planned = planned_port.as_ref().unwrap();
    assert_eq!(planned.port.get(), game_port);
    assert!(matches!(planned.source, ServerPortSource::Properties));
    assert_eq!(
        *rcon_config,
        RconEndpointConfig::Configured {
            host: "127.0.0.1".into(),
            port: rcon_port,
            default_port: false,
        }
    );
    match network {
        NetworkStatus::Observed {
            endpoints:
                ServerObservedEndpoints {
                    game_listen,
                    rcon_listen,
                },
            java_listen,
        } => {
            let game: SocketAddr = ([127, 0, 0, 1], game_port).into();
            let rcon: SocketAddr = ([127, 0, 0, 1], rcon_port).into();
            assert_eq!(game_listen, &[game]);
            assert_eq!(rcon_listen.as_deref(), Some(&[rcon][..]));
            assert!(java_listen.contains(&game));
            assert!(java_listen.contains(&rcon));
        }
        NetworkStatus::Unavailable => panic!("OS listener observation unavailable"),
    }
}

async fn full_status(root: &Path) -> FullStatusSnapshot {
    mcpm::init_layout();
    let output = tokio::time::timeout(
        Duration::from_secs(5),
        FullStatus::run(FullStatusInput {
            server: root.to_owned(),
            expected_domain: None,
        }),
    )
    .await
    .expect("FullStatus timed out")
    .unwrap();
    match output {
        FullStatusOutput::Managed(status) => status,
        FullStatusOutput::NoManagedRun { .. } => panic!("launched fixture lost its managed run"),
    }
}

async fn await_full_status(
    root: &Path,
    predicate: impl Fn(&FullStatusSnapshot) -> bool,
) -> FullStatusSnapshot {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let status = full_status(root).await;
            if predicate(&status) {
                return status;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("live status did not reach the expected state")
}

async fn next_status_item(
    stream: &mut StreamingOutput<kacco::operations::shim::Snapshot>,
) -> kacco::operations::shim::Snapshot {
    tokio::time::timeout(Duration::from_secs(3), stream.next())
        .await
        .expect("status stream timed out")
        .expect("status stream ended")
        .unwrap()
}

async fn ready_command_subscription(
    reference: kacco::operations::shim::ShimRef,
) -> StreamingOutput<CommandEvent> {
    let mut stream = SubscribeCommands::run(CommandsInput {
        reference,
        expected_domain: None,
    })
        .await
        .unwrap();
    let item = tokio::time::timeout(Duration::from_secs(3), stream.next())
        .await
        .expect("command subscription timed out")
        .expect("command subscription ended")
        .unwrap();
    assert!(matches!(item, CommandEvent::Ready));
    stream
}

fn initialize_status_fixture(root: &Path, game_port: u16, rcon_port: u16) {
    let executable = std::env::current_exe().unwrap();
    let quoted = executable.to_str().unwrap().replace('\'', "'\\''");
    initialize(
        root,
        &format!("exec '{quoted}' --ignored --exact full_status_java_fixture --nocapture"),
    );
    fs::write(root.join("conf.toml"), "[java]\nexecutable='./runner'\n").unwrap();
    fs::write(root.join("launch.toml"), "[process]\nworkingDirectory='work'\n[process.environment]\nMCPM_STATUS_FIXTURE='1'\n[entry]\ntype='class'\nmainClass='net.minecraft.server.Main'\n").unwrap();
    fs::write(
        root.join("work/fixture-ports"),
        format!("{game_port} {rcon_port}"),
    )
    .unwrap();
    fs::write(
        root.join("work/server.properties"),
        status_properties(game_port, rcon_port),
    )
    .unwrap();
}

fn status_properties(game_port: u16, rcon_port: u16) -> String {
    format!(
        "server-port={game_port}\nenable-rcon=true\nrcon.port={rcon_port}\nrcon.password=must-not-be-used\nserver-ip=127.0.0.1\n"
    )
}

fn unused_ports() -> (u16, u16) {
    let first = TcpListener::bind("127.0.0.1:0").unwrap();
    let second = TcpListener::bind("127.0.0.1:0").unwrap();
    (
        first.local_addr().unwrap().port(),
        second.local_addr().unwrap().port(),
    )
}

fn fixture_observation(root: &Path) -> (u32, SocketAddr, SocketAddr) {
    let text = fs::read_to_string(root.join("work/fixture-ready")).unwrap();
    let mut lines = text.lines();
    (
        lines.next().unwrap().parse().unwrap(),
        lines.next().unwrap().parse().unwrap(),
        lines.next().unwrap().parse().unwrap(),
    )
}

/// The sentinel also prevents a pending automatic restart from leaving another process behind.
struct StatusFixtureCleanup(PathBuf);

impl Drop for StatusFixtureCleanup {
    fn drop(&mut self) {
        let _ = fs::write(self.0.join("fixture-stop"), "stop");
    }
}

/// Executed by the configured Java runner, never by the ordinary integration-test invocation.
#[test]
#[ignore = "Java subprocess fixture, invoked by full_status integration tests"]
fn full_status_java_fixture() {
    assert_eq!(std::env::var("MCPM_STATUS_FIXTURE").as_deref(), Ok("1"));
    if Path::new("fixture-stop").exists() {
        return;
    }
    let ports = fs::read_to_string("fixture-ports").unwrap();
    let mut ports = ports
        .split_whitespace()
        .map(|port| port.parse::<u16>().unwrap());
    let game = TcpListener::bind(("127.0.0.1", ports.next().unwrap())).unwrap();
    let rcon = TcpListener::bind(("127.0.0.1", ports.next().unwrap())).unwrap();
    game.set_nonblocking(true).unwrap();
    rcon.set_nonblocking(true).unwrap();
    fs::write(
        "fixture-ready.tmp",
        format!(
            "{}\n{}\n{}\n",
            std::process::id(),
            game.local_addr().unwrap(),
            rcon.local_addr().unwrap()
        ),
    )
    .unwrap();
    fs::rename("fixture-ready.tmp", "fixture-ready").unwrap();
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(30)
        && Path::new("fixture-ports").exists()
        && !Path::new("fixture-stop").exists()
    {
        if Path::new("fixture-crash").exists() {
            fs::remove_file("fixture-crash").unwrap();
            std::process::exit(42);
        }
        for listener in [&game, &rcon] {
            match listener.accept() {
                Ok((_connection, _)) => {
                    fs::write("fixture-connections", "unexpected connection").unwrap()
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => {}
                Err(error) => panic!("fixture accept failed: {error}"),
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn status_cli_distinguishes_no_run_active_exit_and_unreachable() {
    let workspace = tempfile::tempdir().unwrap();
    let root = workspace.path().canonicalize().unwrap();
    initialize(
        &root,
        "while [ -f keep-running ]; do sleep 0.05; done\nexit 23",
    );
    let query = |options: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_mcpm"))
            .arg("status")
            .current_dir(&root)
            .args(options)
            .output()
            .unwrap()
    };

    let directory = root.join(".mcpm/run");
    let empty = query(&["--headers"]);
    assert_eq!(empty.status.code(), Some(0), "{empty:?}");
    assert!(!directory.exists(), "the query created a run directory");
    let empty = String::from_utf8(empty.stdout).unwrap();
    let mut lines = empty.lines();
    let headers: Vec<_> = lines.next().unwrap().split('\t').collect();
    assert_eq!(
        headers,
        vec![
            "target",
            "state",
            "stage",
            "run_id",
            "pid",
            "uptime_ms",
            "planned_port",
            "port_source",
            "listen",
            "rcon_endpoint",
            "rcon_listen",
            "rcon_status",
            "listeners",
            "origin",
            "detail",
        ]
    );
    let row: Vec<_> = lines.next().unwrap().split('\t').collect();
    assert_eq!(row.len(), 15);
    assert_eq!((row[0], row[1]), (root.to_str().unwrap(), "no_managed_run"));
    assert!(row[2..].iter().all(|field| field.is_empty()));
    assert!(lines.next().is_none());

    fs::create_dir(&directory).unwrap();
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();
    let lock = fs::File::create(directory.join("running.lock")).unwrap();
    lock.try_lock().unwrap();
    let locked = query(&["--tsv"]);
    assert!(
        !locked.status.success() && locked.stdout.is_empty(),
        "{locked:?}"
    );
    assert!(String::from_utf8_lossy(&locked.stderr).contains("running lock is held"));
    lock.unlock().unwrap();

    let keep_running = root.join("work/keep-running");
    fs::write(&keep_running, "").unwrap();
    let launch = detached(&root, &["-c", "stdin"]);
    assert!(launch.status.success(), "{launch:?}");
    let running = query(&["--tsv"]);
    assert_eq!(running.status.code(), Some(0), "{running:?}");
    let running = String::from_utf8(running.stdout).unwrap();
    let running: Vec<_> = running.trim_end_matches('\n').split('\t').collect();
    assert_eq!(running[0], root.to_str().unwrap());
    assert_eq!(running[1], "running");
    assert!(!running[3].is_empty());
    assert!(running[4].parse::<u32>().unwrap() > 0);

    let running_json = query(&["--json"]);
    assert_eq!(running_json.status.code(), Some(0), "{running_json:?}");
    assert!(running_json.stderr.is_empty());
    let running_parsed: serde_json::Value = serde_json::from_slice(&running_json.stdout).unwrap();
    assert_eq!(running_parsed["mode"], "single");
    assert_eq!(running_parsed["domain"], "server");
    assert_eq!(running_parsed["managed"], true);
    assert_eq!(running_parsed["state"], "running");
    assert_eq!(running_parsed["run_id"], running[3]);

    fs::remove_file(keep_running).unwrap();
    let receipt = directory.join("finished.json");
    wait_for(&receipt);
    let exited = query(&["--tsv"]);
    assert_eq!(exited.status.code(), Some(0), "{exited:?}");
    let exited = String::from_utf8(exited.stdout).unwrap();
    let row: Vec<_> = exited.trim_end_matches('\n').split('\t').collect();
    assert_eq!(row.len(), 15);
    assert_eq!(
        (row[0], row[1], row[3], row[13], row[14]),
        (
            root.to_str().unwrap(),
            "exited",
            running[3],
            "direct",
            "crashed;code=23"
        )
    );
    assert!(row[4..13].iter().all(|field| field.is_empty()));

    let exited_json = query(&["--json"]);
    assert_eq!(exited_json.status.code(), Some(0), "{exited_json:?}");
    assert!(exited_json.stderr.is_empty());
    let exited_parsed: serde_json::Value = serde_json::from_slice(&exited_json.stdout).unwrap();
    assert_eq!(exited_parsed["state"], "exited");
    assert_eq!(exited_parsed["exit"]["kind"], "crashed");
    assert_eq!(exited_parsed["exit"]["exit_code"], 23);
    assert_eq!(exited_parsed["exit"]["shell_code"], 23);

    let started = Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => break,
            Err(std::fs::TryLockError::WouldBlock)
                if started.elapsed() < Duration::from_secs(5) =>
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(error) => panic!("finished shim did not release its lock: {error}"),
        }
    }
    fs::remove_file(receipt).unwrap();
    let unreachable = query(&["--tsv"]);
    assert!(
        !unreachable.status.success() && unreachable.stdout.is_empty(),
        "{unreachable:?}"
    );
    let error = String::from_utf8_lossy(&unreachable.stderr);
    assert!(
        error.contains("shim unreachable") && error.contains("caused by: failed to connect"),
        "{error}"
    );
}

#[test]
fn cli_automation_covers_wait_logs_exec_stop_and_kill_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    initialize(
        &root,
        r#"
        case " $* " in *' -XX:+PrintFlagsFinal '*) printf 'bool UseG1GC = true\n'; printf 'openjdk version "26"\n' >&2; exit 0;; esac
        printf '[12:00:00] [Server thread/INFO]: Starting minecraft server\n'
        printf 'early stderr line\n' >&2
        while [ ! -f release-done ]; do sleep 0.05; done
        printf '[12:00:01] [Server thread/INFO]: Done (1.0s)! For help, type "help"\n'
        while IFS= read -r line; do
            printf '%s\n' "$line" >> received.log
            printf '[12:00:02] [Server thread/INFO]: echo:%s\n' "$line"
            if [ "$line" = "stop" ] && [ ! -f ignore-stop ]; then
                printf '[12:00:03] [Server thread/INFO]: Stopping the server\n'
                exit 0
            fi
        done
        "#,
    );

    let mcpm = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_mcpm"))
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    };
    let root_arg = root.to_str().unwrap();

    // Idempotent stop and wait --until exited before any managed run exists (default Plain Console + JSON).
    let idle_stop = mcpm(&["stop", root_arg]);
    assert!(idle_stop.status.success(), "{idle_stop:?}");
    assert!(idle_stop.stderr.is_empty(), "{idle_stop:?}");
    assert_eq!(
        String::from_utf8_lossy(&idle_stop.stdout).trim(),
        "Already stopped (domain=server, state=no_managed_run)"
    );
    let idle_stop_json = mcpm(&["stop", root_arg, "--json"]);
    assert!(idle_stop_json.status.success(), "{idle_stop_json:?}");
    assert!(idle_stop_json.stderr.is_empty());
    let idle_stop_val: serde_json::Value = serde_json::from_slice(&idle_stop_json.stdout).unwrap();
    assert_eq!(idle_stop_val["action"], "already_stopped");
    assert_eq!(idle_stop_val["state"], "no_managed_run");
    assert!(idle_stop_val["run_id"].is_null());

    let idle_wait = mcpm(&["wait", root_arg, "-u", "exited"]);
    assert!(idle_wait.status.success(), "{idle_wait:?}");
    assert!(idle_wait.stderr.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&idle_wait.stdout).trim(),
        "Reached exited (domain=server, state=no_managed_run)"
    );

    // Detached launch; server stays Starting until `release-done` appears.
    let launched = detached(&root, &["-c", "stdin"]);
    assert!(launched.status.success(), "{launched:?}");

    // exec refuses commands before Done unless --force is passed.
    let blocked = mcpm(&["exec", "-s", root_arg, "say early"]);
    assert!(!blocked.status.success(), "{blocked:?}");
    assert!(
        String::from_utf8_lossy(&blocked.stderr).contains("not Done yet"),
        "{blocked:?}"
    );
    let forced = mcpm(&["exec", "-s", root_arg, "-f", "say early"]);
    assert!(forced.status.success(), "{forced:?}");

    // Release Done and wait until done (`--json`).
    fs::write(root.join("work/release-done"), "").unwrap();
    let waited = mcpm(&["wait", root_arg, "-u", "done", "-t", "10s", "--json"]);
    assert!(waited.status.success(), "{waited:?}");
    assert!(waited.stderr.is_empty(), "{waited:?}");
    let waited_val: serde_json::Value = serde_json::from_slice(&waited.stdout).unwrap();
    assert_eq!(waited_val["target"], "done");
    assert_eq!(waited_val["domain"], "server");
    assert_eq!(waited_val["state"], "running");
    assert_eq!(waited_val["stage"], "done");
    assert!(waited_val["run_id"].is_string());

    // --require-rcon fails without falling back to stdin (command must never reach received.log).
    let rcon_fail = mcpm(&["exec", "-s", root_arg, "-r", "secret-rcon-only"]);
    assert!(!rcon_fail.status.success(), "{rcon_fail:?}");
    assert!(
        String::from_utf8_lossy(&rcon_fail.stderr).contains("RCON is required"),
        "{rcon_fail:?}"
    );

    // Waiting for rcon when RCON is unavailable fails immediately instead of hanging.
    let wait_rcon_fail = mcpm(&["wait", root_arg, "-u", "rcon"]);
    assert!(!wait_rcon_fail.status.success(), "{wait_rcon_fail:?}");
    assert!(
        String::from_utf8_lossy(&wait_rcon_fail.stderr).contains("RCON is unavailable"),
        "{wait_rcon_fail:?}"
    );

    // Explicit --command-id deduplicates across invocations and rejects text mismatch.
    let idem_1 = mcpm(&[
        "exec",
        "-s",
        root_arg,
        "--command-id",
        "deploy-step-1",
        "say idempotent-once",
    ]);
    assert!(idem_1.status.success(), "{idem_1:?}");
    let idem_2 = mcpm(&[
        "exec",
        "-s",
        root_arg,
        "--command-id",
        "deploy-step-1",
        "say idempotent-once",
    ]);
    assert!(idem_2.status.success(), "{idem_2:?}");
    let idem_conflict = mcpm(&[
        "exec",
        "-s",
        root_arg,
        "--command-id",
        "deploy-step-1",
        "say different-command",
    ]);
    assert!(!idem_conflict.status.success(), "{idem_conflict:?}");
    assert!(
        String::from_utf8_lossy(&idem_conflict.stderr).contains("different command text"),
        "{idem_conflict:?}"
    );

    // Negative coordinates pass cleanly after `--`.
    let tp = mcpm(&[
        "exec", "-s", root_arg, "--", "tp", "Steve", "-10", "64", "-20",
    ]);
    assert!(tp.status.success(), "{tp:?}");

    // Wait briefly for the fake server to echo the tp command, then test logs + cursor resume.
    let started = Instant::now();
    while !fs::read_to_string(root.join("work/received.log"))
        .unwrap_or_default()
        .contains("tp Steve -10 64 -20")
    {
        assert!(started.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(20));
    }
    let received = fs::read_to_string(root.join("work/received.log")).unwrap();
    assert!(received.contains("say early"));
    assert!(received.contains("tp Steve -10 64 -20"));
    assert!(!received.contains("secret-rcon-only"));
    assert_eq!(
        received
            .lines()
            .filter(|line| *line == "say idempotent-once")
            .count(),
        1,
        "idempotent --command-id must execute at most once: {received}"
    );

    let tail = mcpm(&["logs", root_arg, "-n", "2", "--print-cursor"]);
    assert!(tail.status.success(), "{tail:?}");
    let stderr_text = String::from_utf8_lossy(&tail.stderr);
    let cursor = stderr_text
        .lines()
        .find_map(|line| line.strip_prefix("cursor="))
        .and_then(|rest| rest.split('\t').next())
        .and_then(|value| value.parse::<u64>().ok())
        .expect("cursor line on stderr");

    let ping = mcpm(&["exec", "-s", root_arg, "--json", "say after-cursor"]);
    assert!(ping.status.success(), "{ping:?}");
    assert!(ping.stderr.is_empty(), "{ping:?}");
    let ping_json: serde_json::Value = serde_json::from_slice(&ping.stdout).unwrap();
    assert_eq!(ping_json["domain"], "server");
    assert_eq!(ping_json["command"], "say after-cursor");
    assert_eq!(ping_json["status"], "accepted");
    assert_eq!(ping_json["channel"], "stdin");
    assert_eq!(ping_json["outcome"], "sent");
    assert!(ping_json["output"].is_null());
    assert!(ping_json["diagnostic"].is_null());

    // Batch `exec --stdin --json` streams one NDJSON line per command with 0-byte stderr.
    let mut batch_child = Command::new(env!("CARGO_BIN_EXE_mcpm"))
        .args(["exec", "-s", root_arg, "--stdin", "--json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    batch_child
        .stdin
        .take()
        .unwrap()
        .write_all(b"say batch-1\nsay batch-2\n")
        .unwrap();
    let batch_out = batch_child.wait_with_output().unwrap();
    assert!(batch_out.status.success(), "{batch_out:?}");
    assert!(batch_out.stderr.is_empty(), "{batch_out:?}");
    let batch_lines: Vec<serde_json::Value> = String::from_utf8(batch_out.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(batch_lines.len(), 2, "{batch_lines:?}");
    assert_eq!(batch_lines[0]["command"], "say batch-1");
    assert_eq!(batch_lines[0]["status"], "accepted");
    assert_eq!(batch_lines[1]["command"], "say batch-2");
    assert_eq!(batch_lines[1]["status"], "accepted");

    let started = Instant::now();
    loop {
        let delta = mcpm(&[
            "logs",
            root_arg,
            "--since-cursor",
            &cursor.to_string(),
        ]);
        assert!(delta.status.success(), "{delta:?}");
        let text = String::from_utf8_lossy(&delta.stdout);
        if text.contains("echo:say after-cursor") {
            assert!(!text.contains("Starting minecraft server"));
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "delta logs never arrived: {text}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }

    // Snapshot `logs --json` outputs one JSON Object with 0-byte stderr even with `--print-cursor`.
    let logs_snap = mcpm(&["logs", root_arg, "-n", "5", "--print-cursor", "--json"]);
    assert!(logs_snap.status.success(), "{logs_snap:?}");
    assert!(logs_snap.stderr.is_empty(), "{logs_snap:?}");
    let snap_json: serde_json::Value = serde_json::from_slice(&logs_snap.stdout).unwrap();
    assert_eq!(snap_json["domain"], "server");
    assert_eq!(snap_json["source_filter"], "all");
    assert!(snap_json["run_id"].is_string());
    assert!(snap_json["cursor"].is_u64());
    assert!(snap_json["entries"].is_array());

    // `attach --json` emits NDJSON (`focus`, `history_meta`, `status`, `detached`) with 0-byte stderr.
    let mut attach_child = Command::new(env!("CARGO_BIN_EXE_mcpm"))
        .args(["attach", root_arg, "--json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut attach_in = attach_child.stdin.take().unwrap();
    let mut attach_reader = std::io::BufReader::new(attach_child.stdout.take().unwrap());
    let mut attach_events = Vec::new();
    let mut line = String::new();
    let mut saw_history = false;
    let mut saw_status = false;
    while {
        line.clear();
        std::io::BufRead::read_line(&mut attach_reader, &mut line).unwrap() > 0
    } {
        let ev: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
        let kind = ev["event"].as_str().unwrap_or("");
        if kind == "history_meta" && !saw_history {
            saw_history = true;
            attach_in.write_all(b"@status\n").unwrap();
            attach_in.flush().unwrap();
        } else if kind == "status" && !saw_status {
            saw_status = true;
            attach_in.write_all(b"@detach\n").unwrap();
            attach_in.flush().unwrap();
        }
        attach_events.push(ev);
    }
    drop(attach_in);
    let attach_out = attach_child.wait_with_output().unwrap();
    assert!(attach_out.status.success(), "{attach_out:?}");
    assert!(attach_out.stderr.is_empty(), "{attach_out:?}");
    assert!(
        attach_events.iter().any(|ev| ev["event"] == "focus"),
        "{attach_events:?}"
    );
    assert!(saw_history, "{attach_events:?}");
    assert!(saw_status, "{attach_events:?}");
    assert_eq!(
        attach_events.last().and_then(|ev| ev["event"].as_str()),
        Some("detached"),
        "{attach_events:?}"
    );

    // Graceful stop waits until exit; retained logs remain readable afterward.
    let stopped = mcpm(&["stop", root_arg, "-t", "10s"]);
    assert!(stopped.status.success(), "{stopped:?}");
    assert!(stopped.stderr.is_empty(), "{stopped:?}");
    let stopped_stdout = String::from_utf8_lossy(&stopped.stdout);
    assert!(
        stopped_stdout.starts_with("Stopped server (exit=EXITED(0), run_id="),
        "{stopped_stdout}"
    );

    let retained = mcpm(&["logs", root_arg, "-a", "-f"]);
    assert!(retained.status.success(), "{retained:?}");
    let retained_text = String::from_utf8_lossy(&retained.stdout);
    assert!(retained_text.contains("Stopping the server"));

    // Follow `logs -a -f --json` emits NDJSON ending with a trailing `end` event and 0-byte stderr.
    let retained_json = mcpm(&["logs", root_arg, "-a", "-f", "--json"]);
    assert!(retained_json.status.success(), "{retained_json:?}");
    assert!(retained_json.stderr.is_empty(), "{retained_json:?}");
    let follow_events: Vec<serde_json::Value> = String::from_utf8(retained_json.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert!(
        follow_events.iter().any(|ev| ev["event"] == "log"),
        "{follow_events:?}"
    );
    let end_ev = follow_events.last().expect("trailing end event");
    assert_eq!(end_ev["event"], "end");
    assert_eq!(end_ev["domain"], "server");
    assert_eq!(end_ev["finished"], true);
    assert_eq!(end_ev["interrupted"], false);

    // Reject `--tsv` on all Group 02 runtime commands with exit code 2.
    for tsv_args in [
        vec!["launch", root_arg, "--tsv"],
        vec!["launch", root_arg, "-D", "--tsv"],
        vec!["attach", root_arg, "--tsv"],
        vec!["logs", root_arg, "--tsv"],
        vec!["exec", "-s", root_arg, "--tsv", "list"],
    ] {
        let rejected = mcpm(&tsv_args);
        assert_eq!(rejected.status.code(), Some(2), "{tsv_args:?}: {rejected:?}");
    }

    let repeat_stop = mcpm(&["stop", root_arg]);
    assert!(repeat_stop.status.success(), "{repeat_stop:?}");
    assert!(repeat_stop.stderr.is_empty(), "{repeat_stop:?}");
    let repeat_stdout = String::from_utf8_lossy(&repeat_stop.stdout);
    assert!(
        repeat_stdout.starts_with("Already stopped (domain=server, state=exited, exit=EXITED(0),"),
        "{repeat_stdout}"
    );

    // Launch with -D -w done --json returns stable Object with 0-byte stderr, then stop --kill-on-timeout escalates.
    fs::write(root.join("work/ignore-stop"), "").unwrap();
    let launch_wait = mcpm(&[
        "launch", root_arg, "--json", "-c", "stdin", "-D", "-w", "done",
    ]);
    assert!(launch_wait.status.success(), "{launch_wait:?}");
    assert!(launch_wait.stderr.is_empty(), "{launch_wait:?}");
    let launch_json: serde_json::Value = serde_json::from_slice(&launch_wait.stdout).unwrap();
    assert!(launch_json["run_id"].is_string());
    assert_eq!(launch_json["domain"], "server");
    assert!(launch_json["route"].is_null());
    assert_eq!(launch_json["waited"], "done");
    assert_eq!(launch_json["channel"], "stdin");
    assert_eq!(launch_json["actual_channel"], "stdin");
    assert_eq!(launch_json["state"]["state"], "running");
    assert_eq!(launch_json["state"]["stage"], "done");
    assert_eq!(launch_json["warnings"], serde_json::json!([]));
    assert_eq!(launch_json["cluster_issues"], serde_json::json!([]));

    let escalated = mcpm(&["stop", root_arg, "-t", "300ms", "--kill-on-timeout"]);
    assert!(escalated.status.success(), "{escalated:?}");
    let escalated_stdout = String::from_utf8_lossy(&escalated.stdout);
    assert!(
        escalated_stdout.starts_with("Killed server (")
            && escalated_stdout.contains("root_killed_on_timeout=true"),
        "{escalated_stdout}"
    );
    let escalated_stderr = String::from_utf8_lossy(&escalated.stderr);
    assert!(
        escalated_stderr.contains("warning: stop timed out")
            && escalated_stderr.contains("escalating to force kill"),
        "{escalated_stderr}"
    );

    // Launch again in Plain Console mode, then verify explicit `mcpm kill --json` keeps stderr 0 bytes.
    let launch_wait_2 = mcpm(&[
        "launch", root_arg, "-c", "stdin", "-D", "-w", "done",
    ]);
    assert!(launch_wait_2.status.success(), "{launch_wait_2:?}");
    let launch_plain = String::from_utf8_lossy(&launch_wait_2.stdout);
    assert!(
        launch_plain.starts_with("Launched server · Running · Done · waited for done (run "),
        "{launch_plain}"
    );
    let killed = mcpm(&["kill", root_arg, "--json"]);
    assert!(killed.status.success(), "{killed:?}");
    assert!(killed.stderr.is_empty(), "{killed:?}");
    let killed_val: serde_json::Value = serde_json::from_slice(&killed.stdout).unwrap();
    assert_eq!(killed_val["action"], "killed");
    assert_eq!(killed_val["state"], "exited");
    assert_eq!(killed_val["domain"], "server");
    assert!(killed_val["server"].is_string());
    assert_eq!(killed_val["exit"]["kind"], "killed_by_kacco");

    // Foreground `launch --json` streams preparation + attach NDJSON with 0-byte stderr.
    let _ = fs::remove_file(root.join("work/ignore-stop"));
    let mut fg_child = Command::new(env!("CARGO_BIN_EXE_mcpm"))
        .args(["launch", root_arg, "-c", "stdin", "--json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut fg_in = fg_child.stdin.take().unwrap();
    let mut fg_reader = std::io::BufReader::new(fg_child.stdout.take().unwrap());
    let mut fg_events = Vec::new();
    let mut sent_stop = false;
    while {
        line.clear();
        std::io::BufRead::read_line(&mut fg_reader, &mut line).unwrap() > 0
    } {
        let ev: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
        if ev["event"] == "focus" && !sent_stop {
            sent_stop = true;
            fg_in.write_all(b"stop\n").unwrap();
            fg_in.flush().unwrap();
        }
        fg_events.push(ev);
    }
    drop(fg_in);
    let fg_out = fg_child.wait_with_output().unwrap();
    assert!(fg_out.status.success(), "{fg_out:?}");
    assert!(fg_out.stderr.is_empty(), "{fg_out:?}");
    assert!(
        fg_events.iter().any(|ev| ev["event"] == "launch_starting"),
        "{fg_events:?}"
    );
    assert!(
        fg_events.iter().any(|ev| ev["event"] == "launched"),
        "{fg_events:?}"
    );
    assert!(
        fg_events.iter().any(|ev| ev["event"] == "focus"),
        "{fg_events:?}"
    );
    assert!(
        fg_events.iter().any(|ev| ev["event"] == "log"),
        "{fg_events:?}"
    );
    assert!(
        fg_events.iter().any(|ev| ev["event"] == "exit"),
        "{fg_events:?}"
    );
}
