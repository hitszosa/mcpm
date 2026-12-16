//! Focused tests for `node.toml` template rendering, `ConfigFields` overrides, JVM/proxy
//! argument generation, Velocity restart matcher restrictions, and 2-file atomic publication.

use std::{collections::BTreeMap, fs, num::NonZeroU16};

use super::*;
use crate::local::{
    managed::journal::{JournalChange, JournalTarget, install, journal_path, write_test_journal},
    node::{NodeIdentity, NodeMetadata, VELOCITY_JAR},
};

#[test]
fn node_template_self_validates_and_renders_defaults_and_configured_entries() {
    // Embedded uncommented template must be a complete, valid NodeConfig.
    let full = decode_node(template::NODE_TEMPLATE).unwrap();
    assert_eq!(full.version, 1);
    assert_eq!(full.java.executable.as_deref(), Some("java"));
    assert_eq!(full.jvm.initial_heap.as_deref(), Some("512M"));
    assert_eq!(full.jvm.maximum_heap.as_deref(), Some("1G"));
    assert_eq!(full.jvm.max_direct_memory.as_deref(), Some("512M"));
    assert_eq!(full.jvm.collector, Some(Collector::G1));
    assert_eq!(full.jvm.always_pre_touch, Some(true));
    assert_eq!(full.proxy.port, Some(25577));
    assert_eq!(
        full.authlib_injector
            .as_ref()
            .map(|auth| auth.api_url.as_str()),
        Some("https://example.com/api/yggdrasil/")
    );
    assert_eq!(full.restart_on.rules.len(), 1);
    assert!(full.cluster.is_none());

    // Default rendered template activates only version, [entry], and empty extraArguments arrays,
    // emitting zero implicit JVM/proxy flags and disabling authlib-injector and auto-restart.
    let rendered_default = default_template(VELOCITY_JAR).unwrap();
    assert!(rendered_default.contains("# PaperMC recommended Velocity G1GC flags"));
    assert!(rendered_default.contains("# [authlib-injector]"));
    assert!(rendered_default.contains("# [[restart_on]]"));
    assert!(rendered_default.contains("# [cluster]"));
    assert!(!rendered_default.contains("# # "));
    let parsed_default = decode_node(&rendered_default).unwrap();
    assert!(parsed_default.authlib_injector.is_none());
    assert!(parsed_default.cluster.is_none());
    assert_eq!(
        parsed_default.entry,
        JavaEntry::Jar {
            path: VELOCITY_JAR.into()
        }
    );
    assert!(parsed_default.java.executable.is_none());
    assert!(parsed_default.jvm_arguments().is_empty());
    assert!(parsed_default.proxy_arguments().is_empty());
    assert!(parsed_default.restart_on.is_empty());

    // Render with custom Class entry, process cwd/env, initial args, and overrides.
    let mut env = BTreeMap::new();
    env.insert("TZ".to_owned(), "UTC".to_owned());
    let process = Process {
        working_directory: Some("proxy".to_owned()),
        environment: env,
    };
    let mut overrides = NodeOverrides::default();
    overrides.parse_with_aliases("j=/opt/jdk21/bin/java").unwrap();
    overrides.parse("jvm.initialHeap=512M").unwrap();
    overrides.parse("jvm.maximumHeap=1G").unwrap();
    overrides.parse("jvm.maxDirectMemory=256M").unwrap();
    overrides.parse_with_aliases("gc=g1").unwrap();
    overrides.parse("jvm.alwaysPreTouch=true").unwrap();
    overrides
        .parse("jvm.extraArguments+=-XX:+ParallelRefProcEnabled")
        .unwrap();
    overrides.parse_with_aliases("p=25577").unwrap();

    let (rendered, cfg) = render_template(&NodeTemplateInput {
        entry: &JavaEntry::Class {
            main_class: "com.velocitypowered.proxy.Velocity".into(),
        },
        process: &process,
        overrides: &overrides,
        initial_jvm_args: &["-XX:G1HeapRegionSize=4M".into()],
        initial_proxy_args: &["--haproxy".into()],
    })
    .unwrap();
    assert_eq!(decode_node(&rendered).unwrap().entry, cfg.entry);
    assert_eq!(cfg.java.executable.as_deref(), Some("/opt/jdk21/bin/java"));
    assert_eq!(cfg.process.working_directory.as_deref(), Some("proxy"));
    assert_eq!(
        cfg.process.environment.get("TZ").map(String::as_str),
        Some("UTC")
    );
    assert_eq!(
        cfg.jvm_arguments(),
        vec![
            "-Xms512M",
            "-Xmx1G",
            "-XX:MaxDirectMemorySize=256M",
            "-XX:+UseG1GC",
            "-XX:+AlwaysPreTouch",
            "-XX:G1HeapRegionSize=4M",
            "-XX:+ParallelRefProcEnabled",
        ]
    );
    assert_eq!(cfg.proxy_arguments(), vec!["--port", "25577", "--haproxy"]);

    // Module entry round-trips cleanly.
    let (_, module_cfg) = render_template(&NodeTemplateInput {
        entry: &JavaEntry::Module {
            module: "velocity.proxy".into(),
            main_class: Some("com.velocitypowered.proxy.Velocity".into()),
        },
        process: &Process::default(),
        overrides: &NodeOverrides::default(),
        initial_jvm_args: &[],
        initial_proxy_args: &[],
    })
    .unwrap();
    assert_eq!(
        module_cfg.entry,
        JavaEntry::Module {
            module: "velocity.proxy".into(),
            main_class: Some("com.velocitypowered.proxy.Velocity".into()),
        }
    );
}

#[test]
fn node_overrides_shortcuts_wire_codec_and_port_evidence() {
    let shortcuts = NodeOverrides::shortcuts();
    let names: Vec<(&str, Option<&str>, Option<char>)> = shortcuts
        .iter()
        .map(|s| (s.path.as_str(), s.command, s.command_short))
        .collect();
    assert!(names.contains(&("java.executable", Some("java"), Some('j'))));
    assert!(names.contains(&("jvm.collector", Some("gc"), Some('G'))));
    assert!(names.contains(&("jvm.extraArguments", Some("extra"), Some('E'))));
    assert!(names.contains(&("proxy.port", Some("port"), Some('p'))));
    assert!(names.contains(&("authlib-injector.apiUrl", Some("auth"), Some('A'))));

    let mut overrides = NodeOverrides::default();
    overrides.set_shortcut("java.executable", "java21").unwrap();
    overrides.set("jvm.initialHeap", "256M").unwrap();
    overrides.set("jvm.maximumHeap", "1G").unwrap();
    overrides.parse("jvm.alwaysPreTouch=false").unwrap();
    overrides.parse("proxy.port=25580").unwrap();
    overrides.parse("jvm.extraArguments:=['-DFOO=1']").unwrap();
    overrides.parse("jvm.extraArguments+=-DBAR=2").unwrap();

    let wire = serde_json::to_vec(&overrides).unwrap();
    let transmitted: NodeOverrides = serde_json::from_slice(&wire).unwrap();
    let base = default_template(VELOCITY_JAR).unwrap();
    let effective = decode_node_with_overrides(&base, &transmitted).unwrap();
    assert_eq!(effective.java.executable.as_deref(), Some("java21"));
    assert_eq!(
        effective.jvm_arguments(),
        vec![
            "-Xms256M",
            "-Xmx1G",
            "-XX:-AlwaysPreTouch",
            "-DFOO=1",
            "-DBAR=2"
        ]
    );
    assert_eq!(effective.proxy_arguments(), vec!["--port", "25580"]);

    // Server-only fields and invalid types/ports are rejected.
    for invalid in [
        "server.nogui=true",
        "server.world=world",
        "jvm.heap.maximum=4G",
        "proxy.port=70000",
        "jvm.collector=unknown",
    ] {
        let mut bad = NodeOverrides::default();
        assert!(bad.parse(invalid).is_err(), "{invalid}");
    }
    let mut zero_port = NodeOverrides::default();
    zero_port.parse("proxy.port=0").unwrap();
    assert!(decode_node_with_overrides(&base, &zero_port).is_err());

    // Velocity CLI argument port parsing: scans proxy.port + extra together and fails closed on
    // duplicate -p/--port or unknown options (matching Velocity joptsimple).
    let args = |values: &[&str]| values.iter().map(|v| (*v).to_owned()).collect::<Vec<_>>();
    let p = |port: u16| ArgumentPort::Specified(NonZeroU16::new(port).unwrap());
    assert_eq!(velocity_argument_port(None, &[]), ArgumentPort::NotSpecified);
    assert_eq!(velocity_argument_port(Some(25577), &[]), p(25577));
    assert_eq!(
        velocity_argument_port(Some(25577), &args(&["--haproxy"])),
        p(25577)
    );
    assert_eq!(
        velocity_argument_port(Some(25577), &args(&["-p", "25588"])),
        ArgumentPort::Unknown
    );
    assert_eq!(
        velocity_argument_port(Some(25577), &args(&["--unknown"])),
        ArgumentPort::Unknown
    );
    assert_eq!(
        velocity_argument_port(None, &args(&["-p", "25577"])),
        p(25577)
    );
    assert_eq!(
        velocity_argument_port(None, &args(&["--port=25577"])),
        p(25577)
    );
    assert_eq!(
        velocity_argument_port(None, &args(&["-p=25577", "--port", "25588"])),
        ArgumentPort::Unknown
    );
    assert_eq!(
        velocity_argument_port(None, &args(&["--add-server", "-p", "--haproxy"])),
        ArgumentPort::NotSpecified
    );
    assert_eq!(
        velocity_argument_port(None, &args(&["-p", "0"])),
        ArgumentPort::Unknown
    );
    assert_eq!(
        velocity_argument_port(None, &args(&["--port"])),
        ArgumentPort::Unknown
    );
    assert_eq!(
        velocity_argument_port(None, &args(&["--unknown-flag", "-p", "25577"])),
        ArgumentPort::Unknown
    );
}

#[test]
fn node_config_rejects_watchdog_and_other_crash_matchers_while_allowing_process_matchers() {
    let valid = r#"
[entry]
type = "jar"
path = "velocity.jar"

[[restart_on]]
name = "crash-rule"
type = "simple"
exit_type = ["crash", "exit", "killed_by_user", "killed_by_kacco", "any"]

[[restart_on]]
name = "backoff-rule"
type = "backoff"
exit_type = "crash"

[[restart_on]]
name = "cel-rule"
type = "custom"
condition = "exit.type == 'crash'"
"#;
    assert!(decode_node(valid).is_ok());

    for rejected in [
        r#"[entry]
type = "jar"
path = "velocity.jar"
[[restart_on]]
name = "bad-watchdog"
exit_type = "watchdog"
"#,
        r#"[entry]
type = "jar"
path = "velocity.jar"
[[restart_on]]
name = "bad-other"
type = "backoff"
exit_type = ["crash", "other_crash"]
"#,
    ] {
        let error = decode_node(rejected).unwrap_err();
        let message = format!("{error:#}");
        assert!(
            message.contains("not supported for Velocity nodes"),
            "unexpected error: {message}"
        );
    }
}

#[test]
fn two_file_publication_recovery_revision_describe_and_prepare_launch() {
    let root = tempfile::tempdir().unwrap();
    let identity = NodeMetadata::new(NodeIdentity::Velocity {
        version: "4.3.1".into(),
        build: Some("45".into()),
    });
    let template = default_template(VELOCITY_JAR).unwrap();

    // Missing node.toml -> describe returns Ok(None).
    assert!(describe(root.path()).unwrap().is_none());
    assert!(!configuration_files(root.path()).unwrap().node_toml);

    // 2-file atomic commit creates .mcpm/node.json and node.toml.
    {
        let lock = WorkspaceLock::acquire_write(root.path()).unwrap();
        let published = commit(
            root.path(),
            &lock,
            NodePublication {
                identity: &identity,
                config: NodeConfigAction::Write(&template),
                replace_existing: false,
                recover_pending: false,
            },
        )
        .unwrap();
        assert!(published.entry_configured);
        assert_eq!(published.created.len(), 2);
        assert!(published.replaced.is_empty());
        assert!(published.preserved.is_empty());
    }
    assert!(configuration_files(root.path()).unwrap().node_toml);

    // describe_with_java reflects configured Java fallback and entry argv.
    let described = describe_with_java(
        root.path(),
        &JavaConfig {
            executable: "/custom/java".into(),
            ..JavaConfig::default()
        },
    )
    .unwrap()
    .unwrap();
    assert_eq!(described.executable, "/custom/java");
    assert_eq!(described.arguments, vec!["-jar", VELOCITY_JAR]);

    // prepare_launch_with_defaults snapshots revision and applies CLI port override.
    let mut launch_overrides = NodeOverrides::default();
    let self_exe = std::env::current_exe().unwrap();
    launch_overrides
        .set("java.executable", self_exe.to_str().unwrap())
        .unwrap();
    launch_overrides.parse("proxy.port=25577").unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let prepared = rt
        .block_on(prepare_launch_with_defaults(
            root.path(),
            &launch_overrides,
            None,
            &JavaConfig::default(),
            || panic!("launch without authlib-injector must not download"),
            &|_| Ok(()),
        ))
        .unwrap();
    assert_eq!(
        prepared.argument_port,
        ArgumentPort::Specified(NonZeroU16::new(25577).unwrap())
    );
    assert_eq!(prepared.plan.revision(), &read_revision(root.path()).unwrap());

    // Keep action leaves an existing non-UTF-8 node.toml untouched.
    let raw_bytes = b"\xff# untouched user bytes";
    fs::write(root.path().join("node.toml"), raw_bytes).unwrap();
    {
        let lock = WorkspaceLock::acquire_write(root.path()).unwrap();
        let updated = commit(
            root.path(),
            &lock,
            NodePublication {
                identity: &NodeMetadata::new(NodeIdentity::Unrecognized),
                config: NodeConfigAction::Keep,
                replace_existing: true,
                recover_pending: false,
            },
        )
        .unwrap();
        assert!(!updated.entry_configured);
        assert_eq!(updated.preserved, vec![root.path().join("node.toml")]);
        assert_eq!(fs::read(root.path().join("node.toml")).unwrap(), raw_bytes);
    }

    // Simulate interrupted 2-file journal: readers reject it, and recovery restores both files.
    let old_meta = fs::read(JournalTarget::NodeMetadata.path(root.path())).unwrap();
    write_test_journal(
        root.path(),
        vec![
            JournalChange {
                target: JournalTarget::NodeMetadata,
                before: Some(old_meta.clone()),
                after: Some(b"partial-meta".to_vec()),
            },
            JournalChange {
                target: JournalTarget::NodeConfig,
                before: Some(raw_bytes.to_vec()),
                after: Some(b"partial-node-toml".to_vec()),
            },
        ],
    );
    install(
        &JournalTarget::NodeMetadata.path(root.path()),
        Some(b"partial-meta"),
    )
    .unwrap();
    install(
        &JournalTarget::NodeConfig.path(root.path()),
        Some(b"partial-node-toml"),
    )
    .unwrap();
    assert!(WorkspaceLock::acquire_read(root.path()).is_err());

    let lock = WorkspaceLock::acquire_write(root.path()).unwrap();
    assert!(recover_if_pending(root.path(), &lock).unwrap());
    assert_eq!(
        fs::read(JournalTarget::NodeMetadata.path(root.path())).unwrap(),
        old_meta
    );
    assert_eq!(
        fs::read(JournalTarget::NodeConfig.path(root.path())).unwrap(),
        raw_bytes
    );
    assert!(!journal_path(root.path()).exists());
}

#[test]
fn cluster_config_parses_valid_schema_and_enforces_validation_invariants() {
    let valid = r#"
[entry]
type = "jar"
path = "velocity.jar"

[cluster]
portRange = "30000,30001,30000-30005"
autoStart = false
overrideAuth = true
onStop = "keep"
host = "::1"
try = ["lobby", "event"]

[cluster.servers]
lobby     = { path = "../lobby", port = "inherit" }
survival  = { path = "../survival", port = "auto", autoStart = true, overrideAuth = false, onStop = "owned", host = "127.0.0.1" }
minigames = { path = "../sub-velocity", port = "auto", portRange = "31000-31010" }
event     = { path = "../event", port = 30088, onStop = "always" }
legacy    = { address = "192.168.1.20:25565" }
ipv6ext   = { address = "[2001:db8::1]:25566" }
"#;
    let cfg = decode_node(valid).unwrap();
    let cluster = cfg.cluster.as_ref().unwrap();
    assert_eq!(cluster.port_range.as_ref().unwrap().to_string(), "30000-30005");
    assert!(!cluster.default_auto_start());
    assert!(cluster.default_override_auth());
    assert_eq!(cluster.default_on_stop(), OnStopPolicy::Keep);
    assert_eq!(cluster.default_host(), "::1");
    assert_eq!(
        cluster.try_order.as_deref(),
        Some(&["lobby".to_owned(), "event".to_owned()][..])
    );

    let ClusterServerEntry::Managed(lobby) = &cluster.servers["lobby"] else {
        panic!("expected managed lobby");
    };
    assert_eq!(lobby.port, ClusterPortPolicy::Inherit);
    assert!(!cluster.effective_auto_start(lobby));
    assert!(cluster.effective_override_auth(lobby));
    assert_eq!(cluster.effective_on_stop(lobby), OnStopPolicy::Keep);
    assert_eq!(cluster.effective_host(lobby), "::1");

    let ClusterServerEntry::Managed(survival) = &cluster.servers["survival"] else {
        panic!("expected managed survival");
    };
    assert_eq!(survival.port, ClusterPortPolicy::Auto);
    assert!(cluster.effective_auto_start(survival));
    assert!(!cluster.effective_override_auth(survival));
    assert_eq!(cluster.effective_on_stop(survival), OnStopPolicy::Owned);
    assert_eq!(cluster.effective_host(survival), "127.0.0.1");

    let ClusterServerEntry::Managed(minigames) = &cluster.servers["minigames"] else {
        panic!("expected managed minigames");
    };
    assert_eq!(
        cluster.effective_port_range(minigames).unwrap().to_string(),
        "31000-31010"
    );

    let ClusterServerEntry::Managed(event) = &cluster.servers["event"] else {
        panic!("expected managed event");
    };
    assert_eq!(
        event.port,
        ClusterPortPolicy::Fixed(NonZeroU16::new(30088).unwrap())
    );
    assert_eq!(cluster.effective_on_stop(event), OnStopPolicy::Always);

    assert_eq!(
        cluster.servers["legacy"],
        ClusterServerEntry::External(ExternalClusterServer {
            address: "192.168.1.20:25565".to_owned()
        })
    );

    // Server-level portRange satisfies `port = "auto"` even without global cluster.portRange.
    let server_scoped_auto = r#"
[entry]
type = "jar"
path = "velocity.jar"
[cluster.servers]
game = { path = "../game", port = "auto", portRange = "32000-32010" }
"#;
    let scoped = decode_node(server_scoped_auto).unwrap();
    let scoped_cluster = scoped.cluster.as_ref().unwrap();
    assert!(scoped_cluster.default_auto_start());
    assert!(!scoped_cluster.default_override_auth());
    assert_eq!(scoped_cluster.default_on_stop(), OnStopPolicy::Owned);
    assert_eq!(scoped_cluster.default_host(), DEFAULT_CLUSTER_HOST);

    // Mandatory validation failures.
    for (label, bad_toml, expected_substr) in [
        (
            "missing required port",
            "[entry]\ntype='jar'\npath='v.jar'\n[cluster.servers]\nlobby = { path = '../lobby' }\n",
            "explicit `port`",
        ),
        (
            "zero port",
            "[entry]\ntype='jar'\npath='v.jar'\n[cluster.servers]\nlobby = { path = '../lobby', port = 0 }\n",
            "1..=65535",
        ),
        (
            "unknown port string",
            "[entry]\ntype='jar'\npath='v.jar'\n[cluster.servers]\nlobby = { path = '../lobby', port = 'dynamic' }\n",
            "invalid cluster server port",
        ),
        (
            "auto without portRange",
            "[entry]\ntype='jar'\npath='v.jar'\n[cluster.servers]\nlobby = { path = '../lobby', port = 'auto' }\n",
            "portRange",
        ),
        (
            "reserved try key",
            "[entry]\ntype='jar'\npath='v.jar'\n[cluster.servers]\nTRY = { address = '127.0.0.1:25565' }\n",
            "reserved",
        ),
        (
            "reserved root key",
            "[entry]\ntype='jar'\npath='v.jar'\n[cluster.servers]\nRoot = { address = '127.0.0.1:25565' }\n",
            "reserved",
        ),
        (
            "ascii case collision",
            "[entry]\ntype='jar'\npath='v.jar'\n[cluster.servers]\nlobby = { address = '127.0.0.1:25565' }\nLobby = { address = '127.0.0.1:25566' }\n",
            "ASCII case",
        ),
        (
            "try references unknown server",
            "[entry]\ntype='jar'\npath='v.jar'\n[cluster]\ntry = ['missing']\n[cluster.servers]\nlobby = { address = '127.0.0.1:25565' }\n",
            "unknown server",
        ),
        (
            "host with port suffix",
            "[entry]\ntype='jar'\npath='v.jar'\n[cluster]\nhost = '127.0.0.1:25565'\n",
            "without a port suffix",
        ),
        (
            "bracketed host",
            "[entry]\ntype='jar'\npath='v.jar'\n[cluster]\nhost = '[::1]'\n",
            "brackets",
        ),
        (
            "external invalid port 0",
            "[entry]\ntype='jar'\npath='v.jar'\n[cluster.servers]\next = { address = '192.168.1.2:0' }\n",
            "1..=65535",
        ),
        (
            "external mixed with managed fields",
            "[entry]\ntype='jar'\npath='v.jar'\n[cluster.servers]\next = { address = '192.168.1.2:25565', onStop = 'keep' }\n",
            "cannot also set managed server fields",
        ),
        (
            "external mixed with overrideAuth",
            "[entry]\ntype='jar'\npath='v.jar'\n[cluster.servers]\next = { address = '192.168.1.2:25565', overrideAuth = true }\n",
            "cannot also set managed server fields",
        ),
    ] {
        let err = decode_node(bad_toml).expect_err(label);
        let msg = format!("{err:#}");
        assert!(
            msg.contains(expected_substr),
            "{label}: expected {expected_substr:?} in {msg:?}"
        );
    }
}

#[test]
fn node_read_configured_port_resolves_cli_and_velocity_toml_deterministically() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("run")).unwrap();

    // No CLI port and missing velocity.toml -> Missing.
    fs::write(
        root.path().join("node.toml"),
        "[entry]\ntype = 'jar'\npath = 'velocity.jar'\n[process]\nworkingDirectory = 'run'\n",
    )
    .unwrap();
    assert_eq!(
        read_configured_port(root.path()).unwrap(),
        ConfiguredPort::Missing
    );

    // Falls back to <workingDirectory>/velocity.toml bind port.
    fs::write(
        root.path().join("run/velocity.toml"),
        "bind = \"0.0.0.0:25577\"\n",
    )
    .unwrap();
    assert_eq!(
        read_configured_port(root.path()).unwrap(),
        ConfiguredPort::Port(NonZeroU16::new(25577).unwrap())
    );

    // Explicit proxy.port in node.toml takes precedence over velocity.toml.
    fs::write(
        root.path().join("node.toml"),
        "[entry]\ntype = 'jar'\npath = 'velocity.jar'\n[process]\nworkingDirectory = 'run'\n[proxy]\nport = 25588\n",
    )
    .unwrap();
    assert_eq!(
        read_configured_port(root.path()).unwrap(),
        ConfiguredPort::Port(NonZeroU16::new(25588).unwrap())
    );

    // Unknown CLI option fails closed to ConfiguredPort::Unknown.
    fs::write(
        root.path().join("node.toml"),
        "[entry]\ntype = 'jar'\npath = 'velocity.jar'\n[proxy]\nextraArguments = ['--unknown-flag']\n",
    )
    .unwrap();
    assert_eq!(
        read_configured_port(root.path()).unwrap(),
        ConfiguredPort::Unknown
    );
}

#[test]
fn node_authlib_injector_template_validation_describe_and_prepare() {
    use crate::local::managed::authlib_injector::tests as auth_tests;

    // Template rendering activates [authlib-injector] header and round-trips cleanly.
    let mut auth_overrides = NodeOverrides::default();
    auth_overrides
        .parse_with_aliases("auth=https://auth.example/api/yggdrasil/")
        .unwrap();
    auth_overrides
        .parse("authlib-injector.jar=custom-agent.jar")
        .unwrap();
    auth_overrides
        .parse("authlib-injector.noLogFile=true")
        .unwrap();
    auth_overrides
        .parse("authlib-injector.mojangNamespace=enabled")
        .unwrap();
    auth_overrides
        .parse("authlib-injector.httpdPort=8080")
        .unwrap();
    auth_overrides
        .parse("authlib-injector.debug+=['verbose', 'authlib']")
        .unwrap();
    let (rendered, cfg) = render_template(&NodeTemplateInput {
        entry: &JavaEntry::Jar {
            path: VELOCITY_JAR.into(),
        },
        process: &Process::default(),
        overrides: &auth_overrides,
        initial_jvm_args: &[],
        initial_proxy_args: &[],
    })
    .unwrap();
    assert!(rendered.contains("\n[authlib-injector]"));
    assert!(!rendered.contains("# [authlib-injector]"));
    let auth = cfg.authlib_injector.as_ref().unwrap();
    assert_eq!(auth.api_url, "https://auth.example/api/yggdrasil/");
    assert_eq!(auth.jar.as_deref(), Some("custom-agent.jar"));
    assert_eq!(auth.no_log_file, Some(true));
    assert_eq!(auth.mojang_namespace, Some(FeatureOption::Enabled));
    assert_eq!(auth.httpd_port, Some(8080));
    assert_eq!(auth.debug, vec!["verbose", "authlib"]);

    // Validation rejects empty apiUrl and duplicate -Dauthlibinjector.* properties.
    assert!(
        decode_node(
            "[entry]\ntype = 'jar'\npath = 'velocity.jar'\n[authlib-injector]\n"
        )
        .is_err()
    );
    assert!(
        decode_node(
            "[entry]\ntype = 'jar'\npath = 'velocity.jar'\n[jvm]\nextraArguments = ['-Dauthlibinjector.noLogFile']\n[authlib-injector]\napiUrl = 'https://auth.example/'\nnoLogFile = true\n"
        )
        .is_err()
    );

    let root = tempfile::tempdir().unwrap();
    let identity = NodeMetadata::new(NodeIdentity::Velocity {
        version: "4.3.1".into(),
        build: Some("45".into()),
    });
    fs::create_dir(root.path().join("work")).unwrap();
    fs::write(root.path().join("custom-agent.jar"), b"manual-agent").unwrap();
    let self_exe = std::env::current_exe().unwrap();
    let self_exe_str = self_exe.to_str().unwrap();

    // Publish node with manual JAR and verify describe + prepare_launch order & policy check.
    let manual_toml = format!(
        "version = 1\n[java]\nexecutable = {self_exe_str:?}\n[entry]\ntype = 'jar'\npath = 'velocity.jar'\n[process]\nworkingDirectory = 'work'\n[jvm]\nextraArguments = ['-DFOO=1']\n[authlib-injector]\napiUrl = 'https://auth.example/'\njar = 'custom-agent.jar'\nnoLogFile = true\n[proxy]\nport = 25577\n"
    );
    {
        let lock = WorkspaceLock::acquire_write(root.path()).unwrap();
        commit(
            root.path(),
            &lock,
            NodePublication {
                identity: &identity,
                config: NodeConfigAction::Write(&manual_toml),
                replace_existing: false,
                recover_pending: false,
            },
        )
        .unwrap();
    }
    let canonical_root = fs::canonicalize(root.path()).unwrap();
    let manual_jar_path = canonical_root.join("custom-agent.jar");
    let described = describe(root.path()).unwrap().unwrap();
    let expected_argv = vec![
        "-DFOO=1".to_owned(),
        format!("-javaagent:{}=https://auth.example/", manual_jar_path.display()),
        "-Dauthlibinjector.noLogFile".to_owned(),
        "-jar".to_owned(),
        "velocity.jar".to_owned(),
        "--port".to_owned(),
        "25577".to_owned(),
    ];
    assert_eq!(described.arguments, expected_argv);

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        // --auth-jar-policy fails on manual JAR.
        assert!(
            prepare_launch_with_defaults(
                root.path(),
                &NodeOverrides::default(),
                Some(JarPolicy::Local),
                &JavaConfig::default(),
                || panic!("manual JAR must not download"),
                &|_| Ok(()),
            )
            .await
            .is_err()
        );

        // Manual JAR prepares without downloader and matches describe argv exactly.
        let prepared = prepare_launch_with_defaults(
            root.path(),
            &NodeOverrides::default(),
            None,
            &JavaConfig::default(),
            || panic!("manual JAR must not download"),
            &|_| Ok(()),
        )
        .await
        .unwrap();
        assert_eq!(prepared.plan.arguments(), expected_argv);

        // Managed JAR mode: test --auth-jar-policy when auth disabled, duplicate -javaagent
        // conflict before download, managed download, and JarPolicy::Local reuse.
        let base_toml = format!(
            "version = 1\n[java]\nexecutable = {self_exe_str:?}\n[entry]\ntype = 'jar'\npath = 'velocity.jar'\n[process]\nworkingDirectory = 'work'\n"
        );
        fs::write(root.path().join("node.toml"), &base_toml).unwrap();

        // --auth-jar-policy fails when authlib-injector is disabled.
        assert!(
            prepare_launch_with_defaults(
                root.path(),
                &NodeOverrides::default(),
                Some(JarPolicy::Auto),
                &JavaConfig::default(),
                || panic!("disabled auth must not download"),
                &|_| Ok(()),
            )
            .await
            .is_err()
        );

        // Duplicate -javaagent pointing to managed path fails before download.
        let mut duplicate = NodeOverrides::default();
        duplicate
            .set("authlib-injector.apiUrl", "https://auth.example/")
            .unwrap();
        duplicate
            .set(
                "jvm.extraArguments",
                vec!["-javaagent:../.kacco/./authlib-injector/authlib-injector.jar=https://other.example/"],
            )
            .unwrap();
        assert!(
            prepare_launch_with_defaults(
                root.path(),
                &duplicate,
                None,
                &JavaConfig::default(),
                || panic!("duplicate agent must fail before download"),
                &|_| Ok(()),
            )
            .await
            .is_err()
        );
        assert!(!root.path().join(".kacco/authlib-injector").exists());

        // Managed download via FixtureServer succeeds, then JarPolicy::Local reuses it offline.
        let fixture = auth_tests::FixtureServer::new();
        let mut managed_overrides = NodeOverrides::default();
        managed_overrides
            .set("authlib-injector.apiUrl", "https://auth.example/")
            .unwrap();
        let prepared = prepare_launch_with_defaults(
            root.path(),
            &managed_overrides,
            Some(JarPolicy::Auto),
            &JavaConfig::default(),
            || fixture.downloader(),
            &|_| Ok(()),
        )
        .await
        .unwrap();
        let managed_jar = canonical_root.join(".kacco/authlib-injector/authlib-injector.jar");
        assert!(managed_jar.is_file());
        assert!(prepared.plan.arguments().contains(&format!(
            "-javaagent:{}=https://auth.example/",
            managed_jar.display()
        )));

        let local_prepared = prepare_launch_with_defaults(
            root.path(),
            &managed_overrides,
            Some(JarPolicy::Local),
            &JavaConfig::default(),
            || panic!("verified local managed JAR must not download"),
            &|_| Ok(()),
        )
        .await
        .unwrap();
        assert_eq!(local_prepared.plan.arguments(), prepared.plan.arguments());
    });
}
