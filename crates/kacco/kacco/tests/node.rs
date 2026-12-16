//! End-to-end Host operation tests for Velocity Node initialization, inspection, unified info
//! routing, domain gates, and shim option rejection.

use std::{fs, path::Path, sync::Arc};

use kacco::{
    config::{BackendConfig, MirrorOverrides},
    operations::{
        self,
        info::{Info as UnifiedInfo, WorkspaceInfoInput, WorkspaceInfoOutput},
        mods::{
            list::{Input as ModsListInput, List as ModsList, Selection as ModsListSelection},
            loading::ScopeInput,
            source::{
                Configuration as SourceConfiguration,
                search::{Input as ModSourceSearchInput, Search as ModSourceSearch},
                server::Context as ModSourceServerContext,
            },
        },
        node::{
            info::{Info as NodeInfoOp, InfoInput as NodeInfoInput},
            init::{
                Init as NodeInit, InitEvent as NodeInitEvent, Initialize as NodeInitialize,
                NodeConfigInit, PrepareRemote as NodePrepareRemote,
                PrepareRemoteInput as NodePrepareRemoteInput,
            },
            new::{New as NodeNew, NewEvent as NodeNewEvent, NewInput as NodeNewInput},
        },
        server::{
            info::{Info as ServerInfoOp, InfoInput as ServerInfoInput},
            init::{
                Init as ServerInit, Initialize as ServerInitialize,
                prepare_remote::{
                    PrepareRemote as ServerPrepareRemote,
                    PrepareRemoteInput as ServerPrepareRemoteInput,
                },
            },
            stash::{List as StashList, ListInput as StashListInput},
            upgrade::{PrepareUpgrade, PrepareUpgradeInput},
        },
        shim::{
            AuthLaunchOptions, Command as ShimCommand, CommandInput, CommandPayload,
            CommandVisibility, Communication, FullStatus, FullStatusInput, FullStatusOutput,
            Launch, LaunchInput, LaunchOverrides, LaunchTarget, ServerLaunchOptions, ShimRef,
            ShortcutOverride,
        },
        workspace::{RegisterRemote, RegisterRemoteInput},
    },
    workspace::{self, HostDomain, Kind},
};
use kacco_exec::{
    messaging::Session,
    operation::{self, Connection, Operation},
};
use kacco_lib::local::{
    mc::server::{MinecraftServer, MinecraftServerMetadata, authlib_injector::JarPolicy},
    node::{
        NodeIdentity, NodeMetadata, VELOCITY_JAR,
        config::{JavaEntry, NodeOverrides, Process},
        velocity_toml::{ForwardingSecretStatus, VelocityTomlStatus},
    },
};

async fn client() -> Session {
    let (a, b) = tokio::io::duplex(4096);
    let mut server = Session::new(b);
    tokio::spawn(async move {
        operation::serve(&mut server, Arc::new(operations::registry().unwrap()))
            .await
            .unwrap();
    });
    Session::new(a)
}

fn server_identity(version: &str) -> MinecraftServerMetadata {
    serde_json::from_value(
        serde_json::json!({"version":5,"minecraft_version":version,"loader":{"type":"vanilla"}}),
    )
    .unwrap()
}

async fn run_node_init(session: &Session, input: &NodeInitialize) -> anyhow::Result<kacco::operations::node::init::Initialized> {
    let mut stream = operation::call::<NodeInit>(session, input).await?;
    let mut out = None;
    while let Some(event) = stream.next().await {
        if let NodeInitEvent::Initialized(initialized) = event? {
            out = Some(*initialized);
        }
    }
    Ok(out.expect("node.init must emit Initialized"))
}

#[tokio::test]
async fn node_init_info_unified_routing_and_prepare_remote_enforce_contracts() {
    let session = client().await;
    let node_dir = tempfile::tempdir().unwrap();

    // 0. Invalid metadata fails during pre-write validation without creating the metadata dir or .git/.
    let invalid_dir = tempfile::tempdir().unwrap();
    let invalid_err = run_node_init(
        &session,
        &NodeInitialize {
            path: invalid_dir.path().into(),
            metadata: NodeMetadata::new(NodeIdentity::Velocity {
                version: " 4.3.1 ".into(),
                build: None,
            }),
            force: false,
            no_git: false,
            git: true,
            full_command: false,
            config: None,
        },
    )
    .await
    .unwrap_err();
    assert!(
        format!("{invalid_err:#}").contains("whitespace")
            || format!("{invalid_err:#}").contains("nonempty"),
        "unexpected error: {invalid_err:#}"
    );
    let layout = kacco_lib::config::layout::current();
    assert!(
        !layout.meta_dir(invalid_dir.path()).exists() && !invalid_dir.path().join(".git").exists(),
        "failed pre-write validation must not leave {} or .git behind",
        layout.meta_dir_name()
    );

    // 1. Register with -e (generates node.toml) and overrides.
    let mut overrides = NodeOverrides::default();
    overrides.parse_with_aliases("port=25577").unwrap();
    overrides.parse("jvm.maxDirectMemory=512M").unwrap();

    let initialized = run_node_init(
        &session,
        &NodeInitialize {
            path: node_dir.path().into(),
            metadata: NodeMetadata::new(NodeIdentity::Velocity {
                version: "4.3.1".into(),
                build: Some("45".into()),
            }),
            force: false,
            no_git: true,
            git: false,
            full_command: true,
            config: Some(NodeConfigInit {
                entry: JavaEntry::Jar {
                    path: VELOCITY_JAR.into(),
                },
                process: Process::default(),
                jvm_args: vec!["-XX:+UseG1GC".into()],
                proxy_args: vec![],
                overrides,
                replace_node_toml: false,
                preserve_node_toml: false,
            }),
        },
    )
    .await
    .unwrap();

    assert_eq!(workspace::kind(node_dir.path()).unwrap(), Kind::Node);
    assert!(initialized.publication.as_ref().unwrap().entry_configured);
    assert_eq!(
        initialized.node.identity,
        NodeIdentity::Velocity {
            version: "4.3.1".into(),
            build: Some("45".into()),
        }
    );
    assert!(initialized.node.configuration.node_toml);
    assert_eq!(initialized.node.velocity_toml, VelocityTomlStatus::Missing);
    let start = initialized.node.start.as_ref().unwrap();
    assert!(start.arguments.contains(&"--port".to_owned()));
    assert!(start.arguments.contains(&"25577".to_owned()));
    assert!(start.arguments.contains(&"-XX:MaxDirectMemorySize=512M".to_owned()));

    // Verify mcpm.json v2 written and no velocity.toml / forwarding.secret synthesized.
    let manifest: serde_json::Value = serde_json::from_slice(
        &fs::read(node_dir.path().join(".kacco/kacco.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(manifest, serde_json::json!({"version": 2, "type": "node"}));
    assert!(!node_dir.path().join("velocity.toml").exists());
    assert!(!node_dir.path().join("forwarding.secret").exists());
    assert!(!node_dir.path().join(".gitignore").exists());

    // 2. Re-init without --force fails; with --force and config=None preserves node.toml.
    let original_toml = fs::read_to_string(node_dir.path().join("node.toml")).unwrap();
    assert!(
        run_node_init(
            &session,
            &NodeInitialize {
                path: node_dir.path().into(),
                metadata: NodeMetadata::new(NodeIdentity::Unrecognized),
                force: false,
                no_git: true,
                git: false,
                full_command: false,
                config: None,
            },
        )
        .await
        .is_err()
    );
    let preserved = run_node_init(
        &session,
        &NodeInitialize {
            path: node_dir.path().into(),
            metadata: NodeMetadata::new(NodeIdentity::Unrecognized),
            force: true,
            no_git: true,
            git: false,
            full_command: false,
            config: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(preserved.node.identity, NodeIdentity::Unrecognized);
    assert_eq!(
        fs::read_to_string(node_dir.path().join("node.toml")).unwrap(),
        original_toml
    );

    // 3. Re-init with config=Some when node.toml exists:
    //    - neither replace nor preserve -> error
    //    - preserve_node_toml=true -> keeps original node.toml
    //    - replace_node_toml=true -> overwrites node.toml
    let make_cfg = |replace_node_toml, preserve_node_toml, jar: &str| {
        Some(NodeConfigInit {
            entry: JavaEntry::Jar { path: jar.into() },
            process: Process::default(),
            jvm_args: vec![],
            proxy_args: vec![],
            overrides: NodeOverrides::default(),
            replace_node_toml,
            preserve_node_toml,
        })
    };
    assert!(
        run_node_init(
            &session,
            &NodeInitialize {
                path: node_dir.path().into(),
                metadata: NodeMetadata::new(NodeIdentity::Velocity {
                    version: "4.3.1".into(),
                    build: None,
                }),
                force: true,
                no_git: true,
                git: false,
                full_command: false,
                config: make_cfg(false, false, "other.jar"),
            },
        )
        .await
        .is_err()
    );
    run_node_init(
        &session,
        &NodeInitialize {
            path: node_dir.path().into(),
            metadata: NodeMetadata::new(NodeIdentity::Velocity {
                version: "4.3.1".into(),
                build: None,
            }),
            force: true,
            no_git: true,
            git: false,
            full_command: false,
            config: make_cfg(false, true, "other.jar"),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        fs::read_to_string(node_dir.path().join("node.toml")).unwrap(),
        original_toml
    );
    run_node_init(
        &session,
        &NodeInitialize {
            path: node_dir.path().into(),
            metadata: NodeMetadata::new(NodeIdentity::Velocity {
                version: "4.3.1".into(),
                build: Some("45".into()),
            }),
            force: true,
            no_git: true,
            git: false,
            full_command: false,
            config: make_cfg(true, false, "velocity-custom.jar"),
        },
    )
    .await
    .unwrap();
    assert!(
        fs::read_to_string(node_dir.path().join("node.toml"))
            .unwrap()
            .contains("velocity-custom.jar")
    );

    // 4. Write velocity.toml + forwarding.secret and verify node.info and unified info.
    fs::write(node_dir.path().join("forwarding.secret"), "secret-value").unwrap();
    fs::write(
        node_dir.path().join("velocity.toml"),
        "bind = \"0.0.0.0:25577\"\nplayer-info-forwarding-mode = \"modern\"\n[servers]\nlobby = \"127.0.0.1:25566\"\ntry = [\"lobby\"]\n",
    )
    .unwrap();

    let direct_node = operation::call::<NodeInfoOp>(
        &session,
        &NodeInfoInput {
            path: node_dir.path().into(),
            full_command: true,
        },
    )
    .await
    .unwrap();
    let VelocityTomlStatus::Loaded(summary) = direct_node.velocity_toml else {
        panic!("expected Loaded velocity.toml summary");
    };
    assert_eq!(summary.bind.as_deref(), Some("0.0.0.0:25577"));
    assert_eq!(summary.secret_status, ForwardingSecretStatus::Present);
    assert_eq!(summary.servers, vec!["lobby"]);

    // Unified info auto-routes Node, allows allow_legacy=true (TTY mode), rejects upgrade_requested=true and expected_domain=Server.
    let unified = operation::call::<UnifiedInfo>(
        &session,
        &WorkspaceInfoInput {
            path: node_dir.path().into(),
            expected_domain: None,
            full_command: false,
            allow_legacy: true,
            upgrade_requested: false,
        },
    )
    .await
    .unwrap();
    assert_eq!(unified.domain(), HostDomain::Node);
    assert!(matches!(unified, WorkspaceInfoOutput::Node(_)));

    assert!(
        operation::call::<UnifiedInfo>(
            &session,
            &WorkspaceInfoInput {
                path: node_dir.path().into(),
                expected_domain: None,
                full_command: false,
                allow_legacy: false,
                upgrade_requested: true,
            },
        )
        .await
        .is_err()
    );
    assert!(
        operation::call::<UnifiedInfo>(
            &session,
            &WorkspaceInfoInput {
                path: node_dir.path().into(),
                expected_domain: Some(HostDomain::Server),
                full_command: false,
                allow_legacy: false,
                upgrade_requested: false,
            },
        )
        .await
        .is_err()
    );

    // 5. node.init.prepare_remote validates Node, normalizes path, rejects Server / Remote / empty dir.
    let prepared_remote = operation::call::<NodePrepareRemote>(
        &session,
        &NodePrepareRemoteInput {
            path: node_dir.path().into(),
            no_git: true,
            git: false,
            full_command: false,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        prepared_remote.node.path,
        fs::canonicalize(node_dir.path()).unwrap().display().to_string()
    );

    let server_dir = tempfile::tempdir().unwrap();
    MinecraftServer::create(server_dir.path(), server_identity("1.21.4")).unwrap();
    assert!(
        operation::call::<NodePrepareRemote>(
            &session,
            &NodePrepareRemoteInput {
                path: server_dir.path().into(),
                no_git: true,
                git: false,
                full_command: false,
            },
        )
        .await
        .is_err()
    );
    let empty_dir = tempfile::tempdir().unwrap();
    assert!(
        operation::call::<NodePrepareRemote>(
            &session,
            &NodePrepareRemoteInput {
                path: empty_dir.path().into(),
                no_git: true,
                git: false,
                full_command: false,
            },
        )
        .await
        .is_err()
    );

    // Unified info auto-routes Server and rejects expected_domain=Node.
    let unified_server = operation::call::<UnifiedInfo>(
        &session,
        &WorkspaceInfoInput {
            path: server_dir.path().into(),
            expected_domain: None,
            full_command: false,
            allow_legacy: false,
            upgrade_requested: false,
        },
    )
    .await
    .unwrap();
    assert_eq!(unified_server.domain(), HostDomain::Server);
    assert!(matches!(unified_server, WorkspaceInfoOutput::Server(_)));
    assert!(
        operation::call::<NodeInfoOp>(
            &session,
            &NodeInfoInput {
                path: server_dir.path().into(),
                full_command: false,
            },
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn server_only_operations_and_server_only_shim_flags_reject_node_workspaces() {
    let session = client().await;
    let node_dir = tempfile::tempdir().unwrap();
    run_node_init(
        &session,
        &NodeInitialize {
            path: node_dir.path().into(),
            metadata: NodeMetadata::new(NodeIdentity::Velocity {
                version: "4.3.1".into(),
                build: Some("45".into()),
            }),
            force: false,
            no_git: true,
            git: false,
            full_command: false,
            config: Some(NodeConfigInit {
                entry: JavaEntry::Jar {
                    path: VELOCITY_JAR.into(),
                },
                process: Process::default(),
                jvm_args: vec![],
                proxy_args: vec![],
                overrides: NodeOverrides::default(),
                replace_node_toml: false,
                preserve_node_toml: false,
            }),
        },
    )
    .await
    .unwrap();

    // Server-only operations reject HostDomain::Node.
    assert!(
        operation::call::<ServerInfoOp>(
            &session,
            &ServerInfoInput {
                path: node_dir.path().into(),
                full_command: false,
                allow_legacy: false,
            },
        )
        .await
        .is_err()
    );
    assert!(
        operation::call::<ServerPrepareRemote>(
            &session,
            &ServerPrepareRemoteInput {
                path: node_dir.path().into(),
                no_git: true,
                git: false,
            },
        )
        .await
        .is_err()
    );
    assert!(
        operation::call::<PrepareUpgrade>(
            &session,
            &PrepareUpgradeInput {
                path: node_dir.path().into(),
            },
        )
        .await
        .is_err()
    );
    assert!(
        operation::call::<StashList>(
            &session,
            &StashListInput {
                path: node_dir.path().into(),
            },
        )
        .await
        .is_err()
    );
    assert!(
        operation::call::<ModsList>(
            &session,
            &ModsListInput {
                scope: ScopeInput::Server {
                    path: node_dir.path().into(),
                    no_cache: true,
                },
                selection: ModsListSelection::Paths(vec![]),
                parallelism: None,
            },
        )
        .await
        .is_err()
    );
    // `mods source` must reject Node workspaces even when both default filters are disabled.
    assert!(
        operation::call::<ModSourceSearch>(
            &session,
            &ModSourceSearchInput::Search {
                sources: vec!["modrinth".parse::<SourceConfiguration>().unwrap()],
                query: kacco_lib::source::SearchQuery::default(),
                server: Some(ModSourceServerContext {
                    path: node_dir.path().into(),
                    default_version: false,
                    default_loader: false,
                }),
                mirror_overrides: Default::default(),
            },
        )
        .await
        .is_err()
    );
    // Server init (even with force=true) cannot convert Node to Server.
    let mut init_stream = operation::call::<ServerInit>(
        &session,
        &ServerInitialize {
            path: node_dir.path().into(),
            metadata: server_identity("1.21.4"),
            force: true,
            no_git: true,
            git: false,
            local: None,
        },
    )
    .await
    .unwrap();
    let mut init_failed = false;
    while let Some(event) = init_stream.next().await {
        if event.is_err() {
            init_failed = true;
            break;
        }
    }
    assert!(init_failed, "server.init must reject Node workspaces even with --force");
    assert_eq!(workspace::kind(node_dir.path()).unwrap(), Kind::Node);

    // RegisterRemote (even with force=true) cannot convert Node to Remote.
    assert!(
        RegisterRemote::run(RegisterRemoteInput {
            path: node_dir.path().into(),
            connection: Connection::new("ssh host", None),
            remote_path: "/srv/other".into(),
            force: true,
        })
        .await
        .is_err()
    );

    // Shim FullStatus auto-detects Node domain and rejects expected_domain=Server.
    let full = operation::call::<FullStatus>(
        &session,
        &FullStatusInput {
            server: node_dir.path().into(),
            expected_domain: None,
        },
    )
    .await
    .unwrap();
    assert!(matches!(
        full,
        FullStatusOutput::NoManagedRun {
            domain: HostDomain::Node,
            ..
        }
    ));
    assert!(
        operation::call::<FullStatus>(
            &session,
            &FullStatusInput {
                server: node_dir.path().into(),
                expected_domain: Some(HostDomain::Server),
            },
        )
        .await
        .is_err()
    );

    // Shim Launch rejects Server-only options on Node before spawning Java.
    let bad_launches = [
        LaunchInput {
            server: node_dir.path().into(),
            target: LaunchTarget::Auto {
                server_options: ServerLaunchOptions {
                    communication: Some(Communication::Rcon),
                    ..Default::default()
                },
            },
            overrides: LaunchOverrides::default(),
            auth: AuthLaunchOptions::default(),
            launch_request_id: "req-rcon".into(),
            no_cluster: false,
            cluster_child: None,
        },
        LaunchInput {
            server: node_dir.path().into(),
            target: LaunchTarget::Auto {
                server_options: ServerLaunchOptions {
                    communication: Some(Communication::Auto),
                    ..Default::default()
                },
            },
            overrides: LaunchOverrides::default(),
            auth: AuthLaunchOptions::default(),
            launch_request_id: "req-comm-auto".into(),
            no_cluster: false,
            cluster_child: None,
        },
        LaunchInput {
            server: node_dir.path().into(),
            target: LaunchTarget::Auto {
                server_options: ServerLaunchOptions {
                    communication: Some(Communication::Stdin),
                    ..Default::default()
                },
            },
            overrides: LaunchOverrides::default(),
            auth: AuthLaunchOptions::default(),
            launch_request_id: "req-comm-stdin".into(),
            no_cluster: false,
            cluster_child: None,
        },
        LaunchInput {
            server: node_dir.path().into(),
            target: LaunchTarget::Auto {
                server_options: ServerLaunchOptions {
                    require_rcon_support: true,
                    ..Default::default()
                },
            },
            overrides: LaunchOverrides::default(),
            auth: AuthLaunchOptions::default(),
            launch_request_id: "req-wait-rcon".into(),
            no_cluster: false,
            cluster_child: None,
        },
        LaunchInput {
            server: node_dir.path().into(),
            target: LaunchTarget::Node,
            overrides: LaunchOverrides {
                shortcuts: vec![ShortcutOverride {
                    key: "world".into(),
                    value: "overworld".into(),
                }],
                ..LaunchOverrides::default()
            },
            auth: AuthLaunchOptions::default(),
            launch_request_id: "req-world".into(),
            no_cluster: false,
            cluster_child: None,
        },
        LaunchInput {
            server: node_dir.path().into(),
            target: LaunchTarget::Server {
                options: ServerLaunchOptions::default(),
            },
            overrides: LaunchOverrides::default(),
            auth: AuthLaunchOptions::default(),
            launch_request_id: "req-domain".into(),
            no_cluster: false,
            cluster_child: None,
        },
    ];
    for input in bad_launches {
        let mut stream = operation::call::<Launch>(&session, &input).await.unwrap();
        let err = stream.next().await.unwrap().err().expect("launch must fail");
        assert!(!format!("{err:#}").is_empty());
    }
    assert!(!node_dir.path().join(".kacco/run").exists());

    // Auth options (-A/--auth, --auth-jar-policy, --mirrors) are supported on Velocity Nodes and
    // reach authlib-injector preparation rather than failing as Server-only options.
    let self_exe = std::env::current_exe().unwrap();
    let mut auth_stream = operation::call::<Launch>(
        &session,
        &LaunchInput {
            server: node_dir.path().into(),
            target: LaunchTarget::Auto {
                server_options: ServerLaunchOptions::default(),
            },
            overrides: LaunchOverrides {
                shortcuts: vec![
                    ShortcutOverride {
                        key: "java".into(),
                        value: self_exe.to_str().unwrap().into(),
                    },
                    ShortcutOverride {
                        key: "auth".into(),
                        value: "https://auth.example/api/yggdrasil/".into(),
                    },
                ],
                ..LaunchOverrides::default()
            },
            auth: AuthLaunchOptions {
                auth_jar_policy: Some(JarPolicy::Local),
                mirror_overrides: MirrorOverrides {
                    mirrors: Some(vec!["official".into()]),
                    connect_timeout_ms: Some(5_000),
                    ..Default::default()
                },
            },
            launch_request_id: "req-node-auth-local".into(),
            no_cluster: false,
            cluster_child: None,
        },
    )
    .await
    .unwrap();
    let mut auth_err = None;
    while let Some(event) = auth_stream.next().await {
        if let Err(err) = event {
            auth_err = Some(err);
            break;
        }
    }
    let auth_err = format!("{:#}", auth_err.expect("local policy with missing JAR must fail"));
    assert!(
        auth_err.contains("local JAR policy forbids downloading"),
        "expected authlib-injector local policy error, got: {auth_err}"
    );
    assert!(!node_dir.path().join(".kacco/run").exists());

    // Shim Command rejects require_rcon on Node immediately.
    let err = operation::call::<ShimCommand>(
        &session,
        &CommandInput {
            reference: ShimRef {
                server: node_dir.path().into(),
                run_id: "00000000-0000-0000-0000-000000000001".into(),
            },
            expected_domain: None,
            listener_id: "00000000-0000-0000-0000-000000000002".into(),
            visibility: CommandVisibility::User,
            command_id: "cmd-1".into(),
            payload: CommandPayload::GracefulStop,
            require_rcon: true,
        },
    )
    .await
    .unwrap_err();
    assert!(format!("{err:#}").contains("RCON"), "{err:#}");
}

#[tokio::test]
async fn node_new_two_phase_prepare_and_install_publishes_only_managed_files() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let jar_bytes = b"PK\x03\x04fake-velocity-jar-payload".to_vec();
    let sha256 = "6b93c73d56854d7f3063cdf6fad87576252a18276297a0bf5d4582122db5407c".to_owned();
    let base = format!("http://{addr}/v3");
    let base_for_server = base.clone();
    let sha_for_server = sha256.clone();
    let jar_for_server = jar_bytes.clone();

    let server = thread::spawn(move || {
        for _ in 0..3 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]);
            let path = req
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap_or("");
            match path {
                "/v3/projects/velocity" => {
                    let body = r#"{"versions":{"4.0.0":["4.3.2-SNAPSHOT","4.3.1"]}}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    stream.write_all(resp.as_bytes()).unwrap();
                }
                "/v3/projects/velocity/versions/4.3.1/builds" => {
                    let body = format!(
                        r#"[{{"id":45,"channel":"STABLE","downloads":{{"server:default":{{"name":"velocity-4.3.1-45.jar","checksums":{{"sha256":"{sha_for_server}"}},"size":{},"url":"{base_for_server}/objects/45/velocity.jar"}}}}}}]"#,
                        jar_for_server.len()
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    stream.write_all(resp.as_bytes()).unwrap();
                }
                "/v3/objects/45/velocity.jar" => {
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/java-archive\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        jar_for_server.len()
                    );
                    stream.write_all(head.as_bytes()).unwrap();
                    stream.write_all(&jar_for_server).unwrap();
                }
                _ => {
                    stream
                        .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .unwrap();
                }
            }
        }
    });

    let mut cfg = BackendConfig::default().with_default_user_agent("kacco-test/1.0");
    cfg.mirrors.official.papermc_fill_api = base;
    let target_parent = tempfile::tempdir().unwrap();
    let target = target_parent.path().join("edge-proxy");

    kacco::config::scope(Arc::new(cfg), async {
        let mut prepare_stream = NodeNew::run(NodeNewInput::Prepare {
            path: target.clone(),
            version: None,
            build: None,
            mirror_overrides: Default::default(),
        })
        .await
        .unwrap();
        let mut prepared = None;
        let mut summary = None;
        while let Some(event) = prepare_stream.next().await {
            if let NodeNewEvent::Prepared {
                prepared: p,
                summary: s,
            } = event.unwrap()
            {
                prepared = Some(*p);
                summary = Some(s);
            }
        }
        assert!(!target.exists(), "Prepare must not write to disk");
        let summary = summary.unwrap();
        assert_eq!(summary.velocity_version, "4.3.1");
        assert_eq!(summary.build, "45");
        assert_eq!(summary.target_jar, VELOCITY_JAR);
        assert_eq!(summary.sha256, sha256);

        let mut install_stream = NodeNew::run(NodeNewInput::Install {
            prepared: prepared.unwrap(),
            no_git: true,
            git: false,
            full_command: true,
        })
        .await
        .unwrap();
        let mut installed = None;
        while let Some(event) = install_stream.next().await {
            if let NodeNewEvent::Installed(out) = event.unwrap() {
                installed = Some(*out);
            }
        }
        let installed = installed.unwrap();
        assert_eq!(
            installed.node.identity,
            NodeIdentity::Velocity {
                version: "4.3.1".into(),
                build: Some("45".into()),
            }
        );
        assert!(installed.node.configuration.node_toml);
        assert_eq!(installed.node.velocity_toml, VelocityTomlStatus::Missing);
        assert!(installed.node.start.is_some());
        assert_eq!(fs::read(target.join(VELOCITY_JAR)).unwrap(), jar_bytes);
        assert!(target.join("node.toml").is_file());
        assert!(target.join(".kacco/node.json").is_file());
        assert!(target.join(".kacco/kacco.json").is_file());
        assert!(target.join(".kacco/.gitignore").is_file());
        assert!(!target.join("velocity.toml").exists());
        assert!(!target.join("forwarding.secret").exists());
        assert!(!target.join(".gitignore").exists());
        assert!(!Path::new(&target).join("eula.txt").exists());
        assert!(!Path::new(&target).join("server.properties").exists());
    })
    .await;

    server.join().unwrap();
}
