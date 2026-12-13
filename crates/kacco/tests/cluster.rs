//! End-to-end integration tests for Velocity cluster recursive orchestration (`kacco::cluster`),
//! single-layer `node.reload`, on-demand DFS `status.query`, `node.info` static `[cluster]`
//! summary, cycle interception, partial failure bubbling, and first-boot `velocity.toml` extraction.

#![cfg(unix)]

use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Write,
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU16, Ordering},
    },
    time::Duration,
};

use kacco::{
    config::{BackendConfig, MirrorOverrides},
    operations::{
        self,
        cluster::{
            ResolveChild, ResolveChildInput, parse_child_selector, parse_route_segments,
        },
        node::{
            info::{
                Info as NodeInfoOp, InfoInput as NodeInfoInput, NodeClusterServerTarget,
            },
            reload::{Reload, ReloadInput, ReloadRouteAction},
        },
        shim::{
            AuthLaunchOptions, Command as ShimCommand, CommandInput, CommandPayload,
            CommandVisibility, ControlInput, FullStatus, FullStatusInput, FullStatusOutput, Kill,
            Launch, LaunchEvent, LaunchInput, LaunchOrigin, LaunchOverrides, LaunchTarget,
            LaunchWarning, Launched, ServerLaunchOptions, ShimRef, ShortcutOverride, Stop,
            StopEvent, StopInput, StopOutcome, StopWaitMode,
        },
        status::{
            ClusterTargetKind, GraphNodeFlag, Query as StatusQuery, StatusQueryInput,
            StatusQueryOutput,
        },
    },
    workspace::{self, HostDomain},
};
use kacco_exec::{
    messaging::Session,
    operation::{self, Connection},
};
use kacco_lib::local::{
    mc::server::{MinecraftServer, MinecraftServerMetadata},
    node::{
        NodeIdentity, NodeMetadata, NodeWorkspace,
        config::{ClusterPortPolicy, JarPolicy, OnStopPolicy},
        velocity_toml::{self, VelocityTomlStatus},
    },
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const SAMPLE_DEFAULT_VELOCITY_TOML: &str = r#"# Velocity default config header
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

const SERVER_HOLD_SCRIPT: &str = r#"
printf '%s\n' "$@" > args.log
printf '[00:00:01 INFO]: Done (0.10s)! For help, type "help"\n'
while IFS= read -r line; do
  printf '%s\n' "$line" >> stdin.log
  if [ "$line" = "stop" ]; then
    printf '[00:00:02 INFO]: Stopping server\n'
    exit 0
  fi
done
exit 0
"#;

const NODE_HOLD_SCRIPT: &str = r#"
printf '%s\n' "$@" > args.log
printf '[00:00:01 INFO]: Done (0.10s)!\n'
while IFS= read -r line; do
  printf '%s\n' "$line" >> stdin.log
  if [ "$line" = "shutdown" ]; then
    printf '[00:00:02 INFO]: Shutting down the proxy...\n'
    exit 0
  fi
done
exit 0
"#;

#[ignore = "Shim subprocess fixture, invoked by cluster integration tests"]
#[test]
fn shim_serve_fixture() {
    // Restore the parent's readiness stdout pipe (saved on fd 3 by wrapper) before running serve().
    unsafe {
        assert!(libc::dup2(3, 1) >= 0, "dup2(3, 1) failed");
        libc::close(3);
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let code = match runtime.block_on(kacco::shim::serve()) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("shim fixture failed: {error:#}");
            1
        }
    };
    std::process::exit(code);
}

fn ensure_test_backend() {
    static FIXTURE: OnceLock<tempfile::TempDir> = OnceLock::new();
    FIXTURE.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap();
        let exe = std::env::current_exe().unwrap();
        let quoted = exe.to_string_lossy().replace('\'', "'\\''");
        let wrapper = dir.path().join("shim-host");
        fs::write(
            &wrapper,
            format!(
                "#!/bin/sh\nexec 3>&1 1>&2\nexec '{quoted}' --ignored --exact shim_serve_fixture --nocapture\n"
            ),
        )
        .unwrap();
        fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
        kacco::config::init(BackendConfig::default().with_daemon_executable(wrapper)).unwrap();
        dir
    });
}

async fn client() -> Session {
    ensure_test_backend();
    let (a, b) = tokio::io::duplex(64 * 1024);
    let mut server = Session::new(b);
    tokio::spawn(async move {
        let _ = operation::serve(&mut server, Arc::new(operations::registry().unwrap())).await;
    });
    Session::new(a)
}

/// Allocates a contiguous block of `count` locally unused TCP ports disjoint across tests.
fn free_port_block(count: u16) -> u16 {
    static CURSOR: AtomicU16 = AtomicU16::new(43_000);
    loop {
        let base = CURSOR.fetch_add(count + 20, Ordering::Relaxed);
        assert!(base < 60_000, "exhausted test port pool");
        let listeners: Vec<_> = (base..base + count)
            .filter_map(|port| TcpListener::bind(("127.0.0.1", port)).ok())
            .collect();
        if listeners.len() == usize::from(count) {
            return base;
        }
    }
}

fn write_script(path: &Path, body: &str) {
    fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

fn write_velocity_jar(path: &Path) {
    let file = File::create(path).unwrap();
    let mut writer = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    writer
        .start_file("default-velocity.toml", options)
        .unwrap();
    writer
        .write_all(SAMPLE_DEFAULT_VELOCITY_TOML.as_bytes())
        .unwrap();
    writer.finish().unwrap();
}

fn create_node(parent: &Path, name: &str, extra_toml: &str) -> PathBuf {
    let dir = parent.join(name);
    fs::create_dir(&dir).unwrap();
    let root = dir.canonicalize().unwrap();
    let meta = NodeMetadata::new(NodeIdentity::Velocity {
        version: "4.3.1".into(),
        build: Some("500".into()),
    });
    NodeWorkspace::create(&root, meta).unwrap();
    workspace::Writer::acquire(&root)
        .unwrap()
        .mark_node()
        .unwrap();
    write_script(&root.join("runner"), NODE_HOLD_SCRIPT);
    write_velocity_jar(&root.join("velocity.jar"));
    fs::write(
        root.join("node.toml"),
        format!(
            "version = 1\n[java]\nexecutable = \"./runner\"\n[entry]\ntype = \"jar\"\npath = \"velocity.jar\"\n{extra_toml}"
        ),
    )
    .unwrap();
    root
}

fn create_server(parent: &Path, name: &str, loader_json: serde_json::Value) -> PathBuf {
    let dir = parent.join(name);
    fs::create_dir(&dir).unwrap();
    let root = dir.canonicalize().unwrap();
    let meta: MinecraftServerMetadata = serde_json::from_value(serde_json::json!({
        "version": 5,
        "minecraft_version": "1.21.1",
        "loader": loader_json,
    }))
    .unwrap();
    MinecraftServer::create(&root, meta).unwrap();
    workspace::Writer::acquire(&root)
        .unwrap()
        .mark_server()
        .unwrap();
    write_script(&root.join("runner"), SERVER_HOLD_SCRIPT);
    fs::write(root.join("conf.toml"), "[java]\nexecutable = './runner'\n").unwrap();
    fs::write(
        root.join("launch.toml"),
        "[entry]\ntype = 'class'\nmainClass = 'example.Main'\n",
    )
    .unwrap();
    root
}

async fn run_launch_full(
    session: &Session,
    input: LaunchInput,
) -> anyhow::Result<(
    Launched,
    Vec<kacco::operations::shim::ClusterIssue>,
    Vec<LaunchWarning>,
)> {
    let mut stream = operation::call::<Launch>(session, &input).await?;
    let mut launched = None;
    let mut issues = Vec::new();
    let mut warnings = Vec::new();
    while let Some(event) = stream.next().await {
        match event? {
            LaunchEvent::ClusterIssue(issue) => issues.push(issue),
            LaunchEvent::Warning(warning) => warnings.push(warning),
            LaunchEvent::Launched(value) => launched = Some(value),
            LaunchEvent::Progress { .. } | LaunchEvent::Starting => {}
        }
    }
    Ok((
        launched.expect("launch stream must emit Launched"),
        issues,
        warnings,
    ))
}

async fn run_launch(
    session: &Session,
    input: LaunchInput,
) -> anyhow::Result<(Launched, Vec<kacco::operations::shim::ClusterIssue>)> {
    let (launched, issues, _warnings) = run_launch_full(session, input).await?;
    Ok((launched, issues))
}

async fn stop_and_wait(session: &Session, root: &Path) {
    let Ok(FullStatusOutput::Managed(full)) = operation::call::<FullStatus>(
        session,
        &FullStatusInput {
            server: root.to_path_buf(),
            expected_domain: None,
        },
    )
    .await
    else {
        return;
    };
    if full.snapshot.state.is_exited() {
        return;
    }
    let _ = operation::call::<ShimCommand>(
        session,
        &CommandInput {
            reference: ShimRef {
                server: root.to_path_buf(),
                run_id: full.snapshot.reference.run_id,
            },
            expected_domain: None,
            listener_id: uuid::Uuid::new_v4().to_string(),
            visibility: CommandVisibility::Internal,
            command_id: uuid::Uuid::new_v4().to_string(),
            payload: CommandPayload::GracefulStop,
            require_rcon: false,
        },
    )
    .await;
    wait_exited(session, root).await;
}

async fn wait_exited(session: &Session, root: &Path) {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(FullStatusOutput::Managed(full)) = operation::call::<FullStatus>(
                session,
                &FullStatusInput {
                    server: root.to_path_buf(),
                    expected_domain: None,
                },
            )
            .await
                && full.live.is_none()
                && full.snapshot.state.is_exited()
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    })
    .await
    .expect("timed out waiting for workspace to exit");
}

async fn wait_done(session: &Session, root: &Path) -> FullStatusOutput {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(FullStatusOutput::Managed(full)) = operation::call::<FullStatus>(
                session,
                &FullStatusInput {
                    server: root.to_path_buf(),
                    expected_domain: None,
                },
            )
            .await
                && full.snapshot.state.is_done()
            {
                return FullStatusOutput::Managed(full);
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    })
    .await
    .expect("timed out waiting for workspace to reach Done")
}

#[tokio::test]
async fn nested_diamond_launch_enforces_4_tier_priority_port_deduction_info_and_cascade_stop() {
    let session = client().await;
    let tmp = tempfile::tempdir().unwrap();
    let base = free_port_block(10);
    let p_v1 = base;
    let p_v2 = base + 1;
    let p_s1_fixed = base + 2;
    let p_s2_auto = base + 3;

    // S1 is shared by V1 (port = "auto") and V2 (port = p_s1_fixed).
    // 4-tier priority orders V1's children as: V2 (Node auto, tier 2) -> S1 (Server auto, tier 3) -> S2 (Server auto, tier 3).
    // Thus V2 starts first on p_v2 (skipping p_v1 already reserved by V1), starts S1 on p_s1_fixed,
    // and when V1 arrives at S1 it sees Running(p_s1_fixed) and reuses it without double-starting.
    let s1 = create_server(
        tmp.path(),
        "s1",
        serde_json::json!({ "type": "paper", "version": "1.21.1-1" }),
    );
    let s2 = create_server(
        tmp.path(),
        "s2",
        serde_json::json!({ "type": "fabric", "version": "0.16.0" }),
    );

    let v2 = create_node(
        tmp.path(),
        "v2",
        &format!(
            r#"
[cluster]
onStop = "owned"
try = ["shared"]

[cluster.servers]
shared = {{ path = "../s1", port = {p_s1_fixed} }}
"#
        ),
    );
    let v1 = create_node(
        tmp.path(),
        "v1",
        &format!(
            r#"
[proxy]
port = {p_v1}

[cluster]
portRange = "{p_v1}-{p_s2_auto}"
autoStart = true
onStop = "owned"
try = ["lobby", "sub", "survival"]

[cluster.servers]
lobby = {{ path = "../s1", port = "auto" }}
sub = {{ path = "../v2", port = "auto" }}
survival = {{ path = "../s2", port = "auto" }}
legacy = {{ address = "192.168.1.20:25565" }}
"#
        ),
    );

    // Static node.info reports [cluster] summary without probing processes.
    let info = operation::call::<NodeInfoOp>(
        &session,
        &NodeInfoInput {
            path: v1.clone(),
            full_command: false,
        },
    )
    .await
    .unwrap();
    let cluster_summary = info.cluster.expect("node.info must include static [cluster] summary");
    assert_eq!(
        cluster_summary.port_range.as_ref().map(ToString::to_string).as_deref(),
        Some(format!("{p_v1}-{p_s2_auto}").as_str())
    );
    assert!(cluster_summary.auto_start);
    assert_eq!(cluster_summary.on_stop, OnStopPolicy::Owned);
    assert_eq!(cluster_summary.host, "127.0.0.1");
    assert_eq!(
        cluster_summary.try_order.as_deref(),
        Some(&["lobby".to_owned(), "sub".to_owned(), "survival".to_owned()][..])
    );
    assert_eq!(cluster_summary.servers.len(), 4);
    assert!(matches!(
        &cluster_summary.servers.iter().find(|s| s.route == "legacy").unwrap().target,
        NodeClusterServerTarget::External { address } if address == "192.168.1.20:25565"
    ));
    assert!(matches!(
        &cluster_summary.servers.iter().find(|s| s.route == "lobby").unwrap().target,
        NodeClusterServerTarget::Managed { port: ClusterPortPolicy::Auto, .. }
    ));

    // Launch V1: extracts missing velocity.toml from JAR on both V1 & V2, starts V2 -> S1 -> S2 -> V1.
    let (v1_launched, issues) = run_launch(
        &session,
        LaunchInput {
            server: v1.clone(),
            target: LaunchTarget::Auto {
                server_options: ServerLaunchOptions::default(),
            },
            overrides: LaunchOverrides::default(),
            auth: Default::default(),
            launch_request_id: "cluster-diamond-1".into(),
            no_cluster: false,
            cluster_child: None,
        },
    )
    .await
    .unwrap();
    assert!(issues.is_empty(), "expected zero cluster issues, got {issues:?}");

    wait_done(&session, &v1).await;
    wait_done(&session, &v2).await;
    wait_done(&session, &s1).await;
    wait_done(&session, &s2).await;

    // Verify velocity.toml routes on V1 and V2 (and bundled example servers/forced-hosts cleared).
    let v1_toml = fs::read_to_string(v1.join("velocity.toml")).unwrap();
    assert!(!v1_toml.contains("factions"));
    assert!(!v1_toml.contains("lobby.example.com"));
    let VelocityTomlStatus::Loaded(v1_summary) = velocity_toml::read_summary(&v1, None) else {
        panic!("expected loaded V1 velocity.toml");
    };
    assert_eq!(
        v1_summary.server_addresses,
        BTreeMap::from([
            ("legacy".to_owned(), "192.168.1.20:25565".to_owned()),
            ("lobby".to_owned(), format!("127.0.0.1:{p_s1_fixed}")),
            ("sub".to_owned(), format!("127.0.0.1:{p_v2}")),
            ("survival".to_owned(), format!("127.0.0.1:{p_s2_auto}")),
        ])
    );
    let VelocityTomlStatus::Loaded(v2_summary) = velocity_toml::read_summary(&v2, None) else {
        panic!("expected loaded V2 velocity.toml");
    };
    assert_eq!(
        v2_summary.server_addresses,
        BTreeMap::from([("shared".to_owned(), format!("127.0.0.1:{p_s1_fixed}"))])
    );

    // Verify LaunchOrigin on V2 (spawned by V1) and S1 (spawned by V2 because V2 ran first!).
    let FullStatusOutput::Managed(v2_full) = operation::call::<FullStatus>(
        &session,
        &FullStatusInput {
            server: v2.clone(),
            expected_domain: Some(HostDomain::Node),
        },
    )
    .await
    .unwrap()
    else {
        panic!("V2 must be managed");
    };
    assert_eq!(
        v2_full.snapshot.origin,
        LaunchOrigin::Cluster {
            parent: v1.clone(),
            parent_run_id: Some(v1_launched.reference.run_id.clone()),
            route: "sub".into(),
        }
    );
    let FullStatusOutput::Managed(s1_full) = operation::call::<FullStatus>(
        &session,
        &FullStatusInput {
            server: s1.clone(),
            expected_domain: Some(HostDomain::Server),
        },
    )
    .await
    .unwrap()
    else {
        panic!("S1 must be managed");
    };
    assert_eq!(
        s1_full.snapshot.origin,
        LaunchOrigin::Cluster {
            parent: v2.clone(),
            parent_run_id: Some(v2_full.snapshot.reference.run_id.clone()),
            route: "shared".into(),
        }
    );

    // Re-launching an already-running cluster node fails immediately at ensure_inactive_readonly.
    let mut dup_stream = operation::call::<Launch>(
        &session,
        &LaunchInput {
            server: v1.clone(),
            target: LaunchTarget::Node,
            overrides: LaunchOverrides::default(),
            auth: Default::default(),
            launch_request_id: "cluster-diamond-dup".into(),
            no_cluster: false,
            cluster_child: None,
        },
    )
    .await
    .unwrap();
    let dup_err = dup_stream
        .next()
        .await
        .unwrap()
        .err()
        .expect("relaunching running cluster node must fail");
    assert!(format!("{dup_err:#}").contains("currently running"));

    // status.query returns full recursive ClusterStatusGraph with shared target folding!
    let StatusQueryOutput::Cluster(cluster_status) = operation::call::<StatusQuery>(
        &session,
        &StatusQueryInput {
            server: v1.clone(),
            expected_domain: None,
            no_graph: false,
        },
    )
    .await
    .unwrap()
    else {
        panic!("expected Cluster status output");
    };
    assert_eq!(cluster_status.graph.root_loader, "velocity");
    assert!(cluster_status.graph.shared_targets.contains(&s1));
    let lobby_edge = cluster_status
        .graph
        .children
        .iter()
        .find(|n| n.route == "lobby")
        .unwrap();
    assert_eq!(lobby_edge.flag, GraphNodeFlag::Ok);
    assert_eq!(lobby_edge.loader.as_deref(), Some("paper"));
    assert_eq!(lobby_edge.planned_addr.as_deref(), Some(format!("127.0.0.1:{p_s1_fixed}").as_str()));
    assert!(!lobby_edge.spawned_by_parent);
    let sub_edge = cluster_status
        .graph
        .children
        .iter()
        .find(|n| n.route == "sub")
        .unwrap();
    assert_eq!(sub_edge.flag, GraphNodeFlag::Ok);
    assert!(sub_edge.spawned_by_parent);
    let nested_shared = sub_edge
        .children
        .iter()
        .find(|n| n.route == "shared")
        .unwrap();
    assert_eq!(nested_shared.flag, GraphNodeFlag::Shared);
    assert!(nested_shared.spawned_by_parent);
    let legacy_edge = cluster_status
        .graph
        .children
        .iter()
        .find(|n| n.route == "legacy")
        .unwrap();
    assert_eq!(legacy_edge.target_kind, ClusterTargetKind::External);
    assert_eq!(legacy_edge.flag, GraphNodeFlag::Ok);

    // status.query with no_graph=true returns Single(FullStatusOutput).
    let single = operation::call::<StatusQuery>(
        &session,
        &StatusQueryInput {
            server: v1.clone(),
            expected_domain: Some(HostDomain::Node),
            no_graph: true,
        },
    )
    .await
    .unwrap();
    assert!(matches!(single, StatusQueryOutput::Single(_)));

    // Graceful stop of V1 stops V2 (owned) and S2 (owned); V2's graceful stop stops S1 (owned by V2)!
    stop_and_wait(&session, &v1).await;
    wait_exited(&session, &v2).await;
    wait_exited(&session, &s1).await;
    wait_exited(&session, &s2).await;
}

#[tokio::test]
async fn cycle_interception_partial_failure_non_rollback_and_static_rejections() {
    let session = client().await;
    let tmp = tempfile::tempdir().unwrap();
    let base = free_port_block(10);
    let p_v1 = base;
    let p_v2 = base + 1;
    let p_good = base + 2;

    let good = create_server(
        tmp.path(),
        "good",
        serde_json::json!({ "type": "vanilla" }),
    );
    let v2 = create_node(
        tmp.path(),
        "v2",
        &format!(
            r#"
[proxy]
port = {p_v2}

[cluster]
[cluster.servers]
back = {{ path = "../v1", port = "inherit" }}
missing = {{ path = "../does-not-exist", port = 35555 }}
"#
        ),
    );
    let v1 = create_node(
        tmp.path(),
        "v1",
        &format!(
            r#"
[proxy]
port = {p_v1}

[cluster]
[cluster.servers]
good = {{ path = "../good", port = {p_good} }}
sub = {{ path = "../v2", port = {p_v2} }}
"#
        ),
    );

    // Launch V1: V2 hits cycle `back -> V1` and missing path `missing`, bubbles both issues up,
    // does NOT roll back `good`, and starts V2 and V1 cleanly.
    let (_launched, issues) = run_launch(
        &session,
        LaunchInput {
            server: v1.clone(),
            target: LaunchTarget::Node,
            overrides: LaunchOverrides::default(),
            auth: Default::default(),
            launch_request_id: "cluster-cycle-1".into(),
            no_cluster: false,
            cluster_child: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(issues.len(), 2, "expected cycle + missing issues, got {issues:?}");
    assert!(issues.iter().any(|i| i.parent == v2 && i.route == "back" && i.message.contains("cycle")));
    assert!(issues.iter().any(|i| i.parent == v2 && i.route == "missing"));

    wait_done(&session, &v1).await;
    wait_done(&session, &v2).await;
    wait_done(&session, &good).await;

    // status.query reports the cycle edge with GraphNodeFlag::Cycle and missing edge with Error!
    let StatusQueryOutput::Cluster(status) = operation::call::<StatusQuery>(
        &session,
        &StatusQueryInput {
            server: v1.clone(),
            expected_domain: None,
            no_graph: false,
        },
    )
    .await
    .unwrap()
    else {
        panic!("expected Cluster status");
    };
    let sub_node = status.graph.children.iter().find(|n| n.route == "sub").unwrap();
    let back_edge = sub_node.children.iter().find(|n| n.route == "back").unwrap();
    assert_eq!(back_edge.flag, GraphNodeFlag::Cycle);
    let missing_edge = sub_node.children.iter().find(|n| n.route == "missing").unwrap();
    assert_eq!(missing_edge.flag, GraphNodeFlag::Error);

    // Stop V1 (V2 stays running if we keep it — wait, V1 owned V2, so stop V1 then test V2 already running).
    stop_and_wait(&session, &v1).await;
    wait_exited(&session, &v2).await;
    wait_exited(&session, &good).await;

    // Also verify running-node cycle guard: start V2 alone (--no-cluster), then launch V1 -> V1 sees V2 Running
    // and rejects attaching V2 because V2's node.toml points back to V1!
    let (_, no_cluster_issues) = run_launch(
        &session,
        LaunchInput {
            server: v2.clone(),
            target: LaunchTarget::Node,
            overrides: LaunchOverrides::default(),
            auth: Default::default(),
            launch_request_id: "v2-solo".into(),
            no_cluster: true,
            cluster_child: None,
        },
    )
    .await
    .unwrap();
    assert!(no_cluster_issues.is_empty());
    wait_done(&session, &v2).await;

    let (_, running_cycle_issues) = run_launch(
        &session,
        LaunchInput {
            server: v1.clone(),
            target: LaunchTarget::Node,
            overrides: LaunchOverrides::default(),
            auth: Default::default(),
            launch_request_id: "v1-running-cycle".into(),
            no_cluster: false,
            cluster_child: None,
        },
    )
    .await
    .unwrap();
    assert!(
        running_cycle_issues
            .iter()
            .any(|i| i.parent == v1 && i.route == "sub" && i.message.contains("cycle")),
        "expected cycle issue attaching running V2, got {running_cycle_issues:?}"
    );
    stop_and_wait(&session, &v1).await;
    stop_and_wait(&session, &v2).await;
    wait_exited(&session, &good).await;

    // Verify Kind::Remote child is rejected immediately before starting any child.
    let remote_dir = tmp.path().join("remote-child");
    fs::create_dir(&remote_dir).unwrap();
    let remote_stub = workspace::Remote::new(
        Connection::new("ssh example.invalid", None),
        "/srv/remote".into(),
    )
    .unwrap();
    workspace::Writer::acquire(&remote_dir)
        .unwrap()
        .remote(&remote_stub, false)
        .unwrap();
    let v_remote = create_node(
        tmp.path(),
        "v-remote",
        &format!(
            r#"
[cluster]
[cluster.servers]
good = {{ path = "../good", port = {p_good} }}
bad = {{ path = "../remote-child", port = 35556 }}
"#
        ),
    );
    let remote_err = run_launch(
        &session,
        LaunchInput {
            server: v_remote,
            target: LaunchTarget::Node,
            overrides: LaunchOverrides::default(),
            auth: Default::default(),
            launch_request_id: "v-remote-1".into(),
            no_cluster: false,
            cluster_child: None,
        },
    )
    .await
    .unwrap_err();
    assert!(format!("{remote_err:#}").contains("Remote workspace"));

    // Verify same-layer same-path conflicting port policy is rejected immediately.
    let v_conflict = create_node(
        tmp.path(),
        "v-conflict",
        &format!(
            r#"
[cluster]
[cluster.servers]
a = {{ path = "../good", port = {p_good} }}
b = {{ path = "../good", port = {} }}
"#,
            p_good + 1
        ),
    );
    let conflict_err = run_launch(
        &session,
        LaunchInput {
            server: v_conflict,
            target: LaunchTarget::Node,
            overrides: LaunchOverrides::default(),
            auth: Default::default(),
            launch_request_id: "v-conflict-1".into(),
            no_cluster: false,
            cluster_child: None,
        },
    )
    .await
    .unwrap_err();
    assert!(format!("{conflict_err:#}").contains("conflicting port policies"));

    // Verify invalid auth/mirror options on a cluster node fail with zero side effects before
    // starting any child, writing velocity.toml, or writing cluster-state.json.
    let preflight_child = create_server(
        tmp.path(),
        "preflight-child",
        serde_json::json!({ "type": "vanilla" }),
    );
    let v_preflight = create_node(
        tmp.path(),
        "v-preflight",
        &format!(
            r#"
[cluster]
[cluster.servers]
child = {{ path = "../preflight-child", port = {p_good} }}
"#
        ),
    );
    let policy_err = run_launch(
        &session,
        LaunchInput {
            server: v_preflight.clone(),
            target: LaunchTarget::Node,
            overrides: LaunchOverrides::default(),
            auth: AuthLaunchOptions {
                auth_jar_policy: Some(JarPolicy::Local),
                mirror_overrides: MirrorOverrides::default(),
            },
            launch_request_id: "v-preflight-policy".into(),
            no_cluster: false,
            cluster_child: None,
        },
    )
    .await
    .unwrap_err();
    assert!(
        format!("{policy_err:#}").contains("--auth-jar-policy"),
        "expected --auth-jar-policy preflight error, got: {policy_err:#}"
    );
    let mirror_err = run_launch(
        &session,
        LaunchInput {
            server: v_preflight.clone(),
            target: LaunchTarget::Node,
            overrides: LaunchOverrides::default(),
            auth: AuthLaunchOptions {
                auth_jar_policy: None,
                mirror_overrides: MirrorOverrides {
                    mirrors: Some(vec!["official".into(), "official".into()]),
                    ..MirrorOverrides::default()
                },
            },
            launch_request_id: "v-preflight-mirror".into(),
            no_cluster: false,
            cluster_child: None,
        },
    )
    .await
    .unwrap_err();
    assert!(
        format!("{mirror_err:#}").contains("duplicate download source"),
        "expected invalid mirror preflight error, got: {mirror_err:#}"
    );
    let child_status = operation::call::<FullStatus>(
        &session,
        &FullStatusInput {
            server: preflight_child,
            expected_domain: Some(HostDomain::Server),
        },
    )
    .await
    .unwrap();
    assert!(
        matches!(child_status, FullStatusOutput::NoManagedRun { .. }),
        "cluster preflight failure must not start children: {child_status:?}"
    );
    assert!(
        !v_preflight.join("velocity.toml").exists(),
        "cluster preflight failure must not write velocity.toml"
    );
    assert!(
        !kacco_lib::config::layout::current()
            .meta_path(&v_preflight, "run/cluster-state.json")
            .exists(),
        "cluster preflight failure must not write cluster-state.json"
    );

    // Verify --no-cluster and --no-graph are rejected on Minecraft Server workspaces.
    let server_no_cluster = run_launch(
        &session,
        LaunchInput {
            server: good.clone(),
            target: LaunchTarget::Auto {
                server_options: ServerLaunchOptions::default(),
            },
            overrides: LaunchOverrides::default(),
            auth: Default::default(),
            launch_request_id: "server-no-cluster".into(),
            no_cluster: true,
            cluster_child: None,
        },
    )
    .await
    .unwrap_err();
    assert!(format!("{server_no_cluster:#}").contains("--no-cluster"));

    let server_no_graph = operation::call::<StatusQuery>(
        &session,
        &StatusQueryInput {
            server: good,
            expected_domain: None,
            no_graph: true,
        },
    )
    .await
    .unwrap_err();
    assert!(format!("{server_no_graph:#}").contains("--no-graph"));
}

#[tokio::test]
async fn reload_updates_routes_preserves_unmanaged_respects_no_start_and_status_detects_drift_and_offline()
{
    let session = client().await;
    let tmp = tempfile::tempdir().unwrap();
    let base = free_port_block(10);
    let p_v1 = base;
    let p_lobby = base + 1;
    let p_range_start = base + 2;
    let p_range_end = base + 5;

    let lobby = create_server(
        tmp.path(),
        "lobby",
        serde_json::json!({ "type": "paper", "version": "1.21.1-1" }),
    );
    let survival = create_server(
        tmp.path(),
        "survival",
        serde_json::json!({ "type": "fabric", "version": "0.16.0" }),
    );
    let event = create_server(
        tmp.path(),
        "event",
        serde_json::json!({ "type": "vanilla" }),
    );

    let v1 = create_node(
        tmp.path(),
        "v1",
        &format!(
            r#"
[proxy]
port = {p_v1}

[cluster]
portRange = "{p_range_start}-{p_range_end}"
onStop = "owned"

[cluster.servers]
lobby = {{ path = "../lobby", port = {p_lobby} }}
"#
        ),
    );
    // Pre-populate velocity.toml with an unmanaged hand-written route to verify preservation.
    fs::write(
        v1.join("velocity.toml"),
        format!(
            r#"bind = "0.0.0.0:{p_v1}"

[servers]
Manual = "10.0.0.5:25565"
try = ["Manual", "lobby"]
"#
        ),
    )
    .unwrap();

    // Reject node.reload on a Minecraft Server workspace with DomainMismatch.
    let reload_server_err = operation::call::<Reload>(
        &session,
        &ReloadInput {
            server: lobby.clone(),
            expected_domain: None,
            no_start: false,
        },
    )
    .await
    .unwrap_err();
    assert!(format!("{reload_server_err:#}").contains("requires a Velocity Node workspace"));

    // Launch V1 (starts lobby on p_lobby).
    let (_, issues) = run_launch(
        &session,
        LaunchInput {
            server: v1.clone(),
            target: LaunchTarget::Node,
            overrides: LaunchOverrides::default(),
            auth: Default::default(),
            launch_request_id: "reload-v1-1".into(),
            no_cluster: false,
            cluster_child: None,
        },
    )
    .await
    .unwrap();
    assert!(issues.is_empty());
    wait_done(&session, &v1).await;
    wait_done(&session, &lobby).await;

    // Update node.toml: keep lobby, add survival (autoStart=true) and event (autoStart=false).
    fs::write(
        v1.join("node.toml"),
        format!(
            r#"version = 1
[java]
executable = "./runner"
[entry]
type = "jar"
path = "velocity.jar"
[proxy]
port = {p_v1}

[cluster]
portRange = "{p_range_start}-{p_range_end}"
onStop = "owned"

[cluster.servers]
lobby = {{ path = "../lobby", port = {p_lobby} }}
survival = {{ path = "../survival", port = "auto" }}
event = {{ path = "../event", port = "auto", autoStart = false }}
"#
        ),
    )
    .unwrap();

    // 1. Reload with --no-start: lobby reused, survival & event skipped, Manual preserved, velocity reload delivered.
    let reload_no_start = operation::call::<Reload>(
        &session,
        &ReloadInput {
            server: v1.clone(),
            expected_domain: Some(HostDomain::Node),
            no_start: true,
        },
    )
    .await
    .unwrap();
    assert!(reload_no_start.cluster_configured);
    assert!(reload_no_start.proxy_running);
    assert!(reload_no_start.reloaded_proxy);
    assert!(reload_no_start.issues.is_empty());
    assert!(matches!(
        reload_no_start.routes.iter().find(|r| r.route == "lobby").unwrap().action,
        ReloadRouteAction::Reused { port, .. } if port.get() == p_lobby
    ));
    assert!(matches!(
        reload_no_start.routes.iter().find(|r| r.route == "survival").unwrap().action,
        ReloadRouteAction::Skipped { .. }
    ));
    assert!(matches!(
        reload_no_start.routes.iter().find(|r| r.route == "event").unwrap().action,
        ReloadRouteAction::Skipped { .. }
    ));

    // 2. Reload without --no-start: survival starts, event stays skipped (autoStart=false), Manual preserved.
    let reload_full = operation::call::<Reload>(
        &session,
        &ReloadInput {
            server: v1.clone(),
            expected_domain: None,
            no_start: false,
        },
    )
    .await
    .unwrap();
    assert!(reload_full.reloaded_proxy);
    assert!(reload_full.issues.is_empty());
    let survival_port = match &reload_full.routes.iter().find(|r| r.route == "survival").unwrap().action {
        ReloadRouteAction::Started { port, .. } => port.get(),
        other => panic!("expected survival Started, got {other:?}"),
    };
    assert!((p_range_start..=p_range_end).contains(&survival_port));
    wait_done(&session, &survival).await;

    let VelocityTomlStatus::Loaded(summary) = velocity_toml::read_summary(&v1, None) else {
        panic!("expected loaded velocity.toml");
    };
    assert_eq!(summary.server_addresses.get("Manual").map(String::as_str), Some("10.0.0.5:25565"));
    assert_eq!(
        summary.server_addresses.get("survival").map(String::as_str),
        Some(format!("127.0.0.1:{survival_port}").as_str())
    );
    assert!(!summary.server_addresses.contains_key("event"));

    // Verify `velocity reload` actually arrived at V1's stdin twice.
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(log) = fs::read_to_string(v1.join("stdin.log"))
                && log.lines().filter(|line| *line == "velocity reload").count() >= 2
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    })
    .await
    .expect("V1 stdin must receive velocity reload commands");

    // 3. Induce drift on `survival` by manually editing velocity.toml and verify status.query detects Drift & Offline.
    let drifted_toml = fs::read_to_string(v1.join("velocity.toml"))
        .unwrap()
        .replace(
            &format!("127.0.0.1:{survival_port}"),
            "127.0.0.1:39999",
        );
    fs::write(v1.join("velocity.toml"), drifted_toml).unwrap();

    let StatusQueryOutput::Cluster(graph_status) = operation::call::<StatusQuery>(
        &session,
        &StatusQueryInput {
            server: v1.clone(),
            expected_domain: None,
            no_graph: false,
        },
    )
    .await
    .unwrap()
    else {
        panic!("expected Cluster status");
    };
    let survival_node = graph_status
        .graph
        .children
        .iter()
        .find(|n| n.route == "survival")
        .unwrap();
    assert_eq!(survival_node.flag, GraphNodeFlag::Drift);
    assert_eq!(survival_node.drift_detail.as_deref(), Some("route=127.0.0.1:39999"));
    assert!(survival_node.spawned_by_parent);

    let event_node = graph_status
        .graph
        .children
        .iter()
        .find(|n| n.route == "event")
        .unwrap();
    assert_eq!(event_node.flag, GraphNodeFlag::Offline);

    // 4. Stop V1: BOTH lobby (originally spawned by V1, preserved across reloads!) and survival
    // (spawned during reload) must be stopped automatically by V1's cluster-state.json!
    stop_and_wait(&session, &v1).await;
    wait_exited(&session, &lobby).await;
    wait_exited(&session, &survival).await;
    let _ = event;
}

#[tokio::test]
async fn stop_wait_modes_cascade_across_nested_subnodes_and_report_timeout_targets() {
    let session = client().await;
    let tmp = tempfile::tempdir().unwrap();
    let base_port = free_port_block(10);
    let p_root = base_port;
    let p_range_start = base_port + 1;
    let p_range_end = base_port + 8;

    let fast = create_server(tmp.path(), "fast", serde_json::json!({ "type": "vanilla" }));
    let slow = create_server(tmp.path(), "slow", serde_json::json!({ "type": "vanilla" }));
    let kept = create_server(tmp.path(), "kept", serde_json::json!({ "type": "vanilla" }));

    // `slow` acknowledges `stop` by logging Stopping, then blocks until force-killed.
    write_script(
        &slow.join("runner"),
        r#"
printf '[00:00:01 INFO]: Done (0.10s)! For help, type "help"\n'
while IFS= read -r line; do
  if [ "$line" = "stop" ]; then
    printf '[00:00:02 INFO]: Stopping server\n'
    while true; do sleep 1; done
  fi
done
"#,
    );

    let sub = create_node(
        tmp.path(),
        "sub-proxy",
        &format!(
            r#"
[cluster]
portRange = "{p_range_start}-{p_range_end}"

[cluster.servers]
fast = {{ path = "../fast", port = "auto", onStop = "owned" }}
slow = {{ path = "../slow", port = "auto", onStop = "owned" }}
kept = {{ path = "../kept", port = "auto", onStop = "keep" }}
"#
        ),
    );
    let root = create_node(
        tmp.path(),
        "root-proxy",
        &format!(
            r#"
[proxy]
port = {p_root}

[cluster]
portRange = "{p_range_start}-{p_range_end}"

[cluster.servers]
minigames = {{ path = "../sub-proxy", port = "auto", onStop = "owned" }}
"#
        ),
    );

    let (_, issues) = run_launch(
        &session,
        LaunchInput {
            server: root.clone(),
            target: LaunchTarget::Node,
            overrides: LaunchOverrides::default(),
            auth: Default::default(),
            launch_request_id: uuid::Uuid::new_v4().to_string(),
            no_cluster: false,
            cluster_child: None,
        },
    )
    .await
    .unwrap();
    assert!(issues.is_empty(), "unexpected launch issues: {issues:?}");
    for ws in [&root, &sub, &fast, &slow, &kept] {
        wait_done(&session, ws).await;
    }

    // 1. Minecraft Server workspaces must reject `--wait all`.
    let mut server_all = operation::call::<Stop>(
        &session,
        &StopInput {
            server: kept.clone(),
            expected_domain: None,
            wait: Some(StopWaitMode::All),
            timeout_ms: None,
            kill_on_timeout: false,
        },
    )
    .await
    .unwrap();
    let server_err = format!("{:#}", server_all.next().await.unwrap().unwrap_err());
    assert!(
        server_err.contains("--wait all is only supported for Velocity Node workspaces"),
        "unexpected error: {server_err}"
    );

    // 2. Stop `root` with `StopWaitMode::SelfOnly`: root exits while `slow` stays active.
    let mut self_stream = operation::call::<Stop>(
        &session,
        &StopInput {
            server: root.clone(),
            expected_domain: Some(HostDomain::Node),
            wait: Some(StopWaitMode::SelfOnly),
            timeout_ms: Some(5_000),
            kill_on_timeout: false,
        },
    )
    .await
    .unwrap();
    let mut self_outcome = None;
    while let Some(item) = self_stream.next().await {
        if let StopEvent::Finished { outcome } = item.unwrap() {
            self_outcome = Some(outcome);
        }
    }
    match self_outcome.expect("self stop must emit Finished") {
        StopOutcome::Exited {
            subnodes_stopped,
            root_killed_on_timeout,
            ..
        } => {
            assert_eq!(subnodes_stopped, 0);
            assert!(!root_killed_on_timeout);
        }
        other => panic!("expected Exited outcome, got {other:?}"),
    }

    // Wait until `sub` and `fast` finish cascading so `slow` is the remaining unexited grandchild.
    wait_exited(&session, &sub).await;
    wait_exited(&session, &fast).await;

    // 3. Re-entering `StopWaitMode::All` on the already-exited `root` resumes waiting on `slow`
    // and, on timeout without `kill_on_timeout`, lists `@minigames/slow` in the diagnostic branches.
    let mut timeout_stream = operation::call::<Stop>(
        &session,
        &StopInput {
            server: root.clone(),
            expected_domain: Some(HostDomain::Node),
            wait: Some(StopWaitMode::All),
            timeout_ms: Some(350),
            kill_on_timeout: false,
        },
    )
    .await
    .unwrap();
    let mut waiting_routes = Vec::new();
    let mut timeout_err = None;
    while let Some(item) = timeout_stream.next().await {
        match item {
            Ok(StopEvent::Waiting { target }) => waiting_routes.push(target.route),
            Ok(_) => {}
            Err(err) => {
                timeout_err = Some(err);
                break;
            }
        }
    }
    assert_eq!(waiting_routes, vec![Some("@minigames/slow".to_owned())]);
    let timeout_err = timeout_err.expect("must time out waiting for slow");
    let report = kacco_exec::error::ErrorReport::capture(&timeout_err);
    let rendered_causes = std::iter::once(report.message.as_str())
        .chain(report.causes.iter().map(String::as_str))
        .chain(report.branches.iter().map(|b| b.message.as_str()))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        rendered_causes.contains("timed out waiting for 1 subnode to exit")
            && rendered_causes.contains("@minigames/slow"),
        "expected timeout error tree to list @minigames/slow, got: {rendered_causes}"
    );

    // 4. Re-entering `StopWaitMode::All` with `kill_on_timeout = true` escalates `@minigames/slow`
    // to force-kill while leaving `kept` (`onStop = "keep"`) untouched and running.
    let mut kill_stream = operation::call::<Stop>(
        &session,
        &StopInput {
            server: root.clone(),
            expected_domain: Some(HostDomain::Node),
            wait: Some(StopWaitMode::All),
            timeout_ms: Some(250),
            kill_on_timeout: true,
        },
    )
    .await
    .unwrap();
    let mut escalated_routes = Vec::new();
    let mut final_outcome = None;
    while let Some(item) = kill_stream.next().await {
        match item.unwrap() {
            StopEvent::EscalatingKill {
                root_timed_out,
                targets,
                ..
            } => {
                assert!(!root_timed_out);
                escalated_routes = targets.into_iter().map(|t| t.route).collect();
            }
            StopEvent::Finished { outcome } => final_outcome = Some(outcome),
            StopEvent::Waiting { .. } | StopEvent::TargetExited { .. } => {}
        }
    }
    assert_eq!(escalated_routes, vec![Some("@minigames/slow".to_owned())]);
    match final_outcome.expect("escalated stop must emit Finished") {
        StopOutcome::Exited {
            subnodes_stopped,
            killed_subnodes,
            ..
        } => {
            assert_eq!(subnodes_stopped, 3); // sub-proxy + fast + slow
            assert_eq!(killed_subnodes.len(), 1);
            assert_eq!(killed_subnodes[0].route.as_deref(), Some("@minigames/slow"));
        }
        other => panic!("expected Exited outcome, got {other:?}"),
    }

    // 5. Relaunch `fast` standalone under a new `run_id` and repeat `StopWaitMode::All` on the
    // already-exited `root`: must still return `AlreadyStopped` idempotently without failing on
    // the new `run_id` or stopping the newly launched `fast` instance (and `kept` stays Running).
    let (relaunched_fast, _) = run_launch(
        &session,
        LaunchInput {
            server: fast.clone(),
            target: LaunchTarget::Server {
                options: ServerLaunchOptions::default(),
            },
            overrides: LaunchOverrides::default(),
            auth: Default::default(),
            launch_request_id: uuid::Uuid::new_v4().to_string(),
            no_cluster: false,
            cluster_child: None,
        },
    )
    .await
    .unwrap();
    wait_done(&session, &fast).await;

    let mut idempotent_stream = operation::call::<Stop>(
        &session,
        &StopInput {
            server: root.clone(),
            expected_domain: Some(HostDomain::Node),
            wait: Some(StopWaitMode::All),
            timeout_ms: None,
            kill_on_timeout: false,
        },
    )
    .await
    .unwrap();
    match idempotent_stream.next().await.unwrap().unwrap() {
        StopEvent::Finished {
            outcome: StopOutcome::AlreadyStopped { .. },
        } => {}
        other => panic!("expected AlreadyStopped, got {other:?}"),
    }

    let fast_after = wait_done(&session, &fast).await;
    assert!(matches!(
        fast_after,
        FullStatusOutput::Managed(full)
            if full.snapshot.reference.run_id == relaunched_fast.reference.run_id
                && full.snapshot.state.is_done()
    ));

    let kept_status = wait_done(&session, &kept).await;
    assert!(matches!(
        kept_status,
        FullStatusOutput::Managed(full) if full.snapshot.state.is_done()
    ));

    for srv in [&kept, &fast] {
        let mut none_stream = operation::call::<Stop>(
            &session,
            &StopInput {
                server: srv.clone(),
                expected_domain: None,
                wait: Some(StopWaitMode::None),
                timeout_ms: None,
                kill_on_timeout: false,
            },
        )
        .await
        .unwrap();
        match none_stream.next().await.unwrap().unwrap() {
            StopEvent::Finished {
                outcome: StopOutcome::Dispatched { .. },
            } => {}
            other => panic!("expected Dispatched, got {other:?}"),
        }
        wait_exited(&session, srv).await;
    }
}

#[tokio::test]
async fn resolve_child_traverses_stopped_ancestors_returns_full_metadata_and_shares_segment_parser() {
    let session = client().await;
    let tmp = tempfile::tempdir().unwrap();

    // Shared segment parser validates route[/subroute...] and parse_child_selector keeps TippedError.
    assert_eq!(parse_route_segments("lobby").unwrap(), vec!["lobby"]);
    assert_eq!(
        parse_route_segments("minigames/bed").unwrap(),
        vec!["minigames", "bed"]
    );
    for invalid in ["", "/a", "a/", "a//b", "a b", "a\\b"] {
        assert!(
            parse_route_segments(invalid).is_err(),
            "expected parse_route_segments to reject {invalid:?}"
        );
    }
    assert!(parse_child_selector(Path::new("./@local")).unwrap().is_none());
    let selector = parse_child_selector(Path::new("@Sub/Leaf"))
        .unwrap()
        .expect("leading @ must parse as selector");
    assert_eq!(selector.raw, "@Sub/Leaf");
    assert_eq!(selector.segments, vec!["Sub", "Leaf"]);
    let bad_selector_err = parse_child_selector(Path::new("@a//b")).unwrap_err();
    let bad_report = kacco_exec::error::ErrorReport::capture(&bad_selector_err);
    assert!(
        !bad_report.tips.is_empty(),
        "invalid @ selector must retain TippedError guidance"
    );

    let lobby = create_server(
        tmp.path(),
        "lobby",
        serde_json::json!({ "type": "paper", "version": "1.21.1-1" }),
    );
    let leaf = create_server(
        tmp.path(),
        "leaf",
        serde_json::json!({ "type": "vanilla" }),
    );
    let remote_dir = tmp.path().join("remote-leaf");
    fs::create_dir(&remote_dir).unwrap();
    let remote_stub = workspace::Remote::new(
        Connection::new("ssh example.invalid", None),
        "/srv/remote".into(),
    )
    .unwrap();
    workspace::Writer::acquire(&remote_dir)
        .unwrap()
        .remote(&remote_stub, false)
        .unwrap();

    let sub = create_node(
        tmp.path(),
        "sub",
        r#"
[cluster]
portRange = "35000-35010"

[cluster.servers]
leaf = { path = "../leaf", port = "auto" }
back = { path = "../root", port = "inherit" }
"#,
    );
    let root = create_node(
        tmp.path(),
        "root",
        r#"
[cluster]
portRange = "35000-35010"

[cluster.servers]
lobby = { path = "../lobby", port = "auto" }
sub = { path = "../sub", port = "auto" }
ext = { address = "192.168.1.20:25565" }
rem = { path = "../remote-leaf", port = "auto" }
"#,
    );

    // Neither `root` nor `sub` is running: single-hop and multi-hop resolution still succeed
    // and return canonical root, route_path, target, domain, direct parent, and route.
    let single = operation::call::<ResolveChild>(
        &session,
        &ResolveChildInput {
            root: root.clone(),
            raw: "@LOBBY".into(),
            segments: vec!["LOBBY".into()],
        },
    )
    .await
    .unwrap();
    assert_eq!(single.root, root);
    assert_eq!(single.route_path, vec!["lobby"]);
    assert_eq!(single.target, lobby);
    assert_eq!(single.domain, HostDomain::Server);
    assert_eq!(single.parent, root);
    assert_eq!(single.route, "lobby");

    let nested_node = operation::call::<ResolveChild>(
        &session,
        &ResolveChildInput {
            root: root.clone(),
            raw: "@SUB".into(),
            segments: vec!["SUB".into()],
        },
    )
    .await
    .unwrap();
    assert_eq!(nested_node.root, root);
    assert_eq!(nested_node.route_path, vec!["sub"]);
    assert_eq!(nested_node.target, sub);
    assert_eq!(nested_node.domain, HostDomain::Node);
    assert_eq!(nested_node.parent, root);
    assert_eq!(nested_node.route, "sub");

    let multi = operation::call::<ResolveChild>(
        &session,
        &ResolveChildInput {
            root: root.clone(),
            raw: "@Sub/Leaf".into(),
            segments: vec!["Sub".into(), "Leaf".into()],
        },
    )
    .await
    .unwrap();
    assert_eq!(multi.root, root);
    assert_eq!(multi.route_path, vec!["sub", "leaf"]);
    assert_eq!(multi.target, leaf);
    assert_eq!(multi.domain, HostDomain::Server);
    assert_eq!(multi.parent, sub);
    assert_eq!(multi.route, "leaf");

    // External, cycle, and Kind::Remote rejections remain intact.
    let ext_err = operation::call::<ResolveChild>(
        &session,
        &ResolveChildInput {
            root: root.clone(),
            raw: "@ext".into(),
            segments: vec!["ext".into()],
        },
    )
    .await
    .unwrap_err();
    assert!(format!("{ext_err:#}").contains("external server"));

    let cycle_err = operation::call::<ResolveChild>(
        &session,
        &ResolveChildInput {
            root: root.clone(),
            raw: "@sub/back".into(),
            segments: vec!["sub".into(), "back".into()],
        },
    )
    .await
    .unwrap_err();
    assert!(format!("{cycle_err:#}").contains("cycle"));

    let remote_err = operation::call::<ResolveChild>(
        &session,
        &ResolveChildInput {
            root: root.clone(),
            raw: "@rem".into(),
            segments: vec!["rem".into()],
        },
    )
    .await
    .unwrap_err();
    assert!(format!("{remote_err:#}").contains("Remote workspace"));
}

#[tokio::test]
async fn launch_cluster_child_supports_stopped_parent_reserves_static_port_and_rejects_transitional_parent() {
    let session = client().await;
    let tmp = tempfile::tempdir().unwrap();
    let base = free_port_block(6);
    let p_parent = base;
    let p_first_child = base + 1;
    let p_second_child = base + 2;

    let lobby = create_server(
        tmp.path(),
        "lobby",
        serde_json::json!({ "type": "paper", "version": "1.21.1-1" }),
    );
    let event = create_server(
        tmp.path(),
        "event",
        serde_json::json!({ "type": "vanilla" }),
    );
    let root = create_node(
        tmp.path(),
        "root",
        &format!(
            r#"
[proxy]
port = {p_parent}

[cluster]
portRange = "{p_parent}-{p_second_child}"
onStop = "owned"

[cluster.servers]
lobby = {{ path = "../lobby", port = "auto" }}
event = {{ path = "../event", port = "auto", autoStart = false }}
"#
        ),
    );

    let resolved_lobby = operation::call::<ResolveChild>(
        &session,
        &ResolveChildInput {
            root: root.clone(),
            raw: "@lobby".into(),
            segments: vec!["lobby".into()],
        },
    )
    .await
    .unwrap();

    // 1. Launch `@lobby` while direct parent `root` is stopped (NoManagedRun):
    //    - avoids parent's static port `p_parent` and picks `p_first_child`,
    //    - records LaunchOrigin::Cluster { parent_run_id: None, .. },
    //    - syncs `root/velocity.toml` on disk,
    //    - emits zero ClusterIssues (no false `velocity reload` warning).
    let (launched_lobby, issues) = run_launch(
        &session,
        LaunchInput {
            server: resolved_lobby.target.clone(),
            target: LaunchTarget::Auto {
                server_options: ServerLaunchOptions::default(),
            },
            overrides: LaunchOverrides::default(),
            auth: Default::default(),
            launch_request_id: "offline-child-lobby".into(),
            no_cluster: false,
            cluster_child: Some(resolved_lobby.child_ref()),
        },
    )
    .await
    .unwrap();
    assert!(
        issues.is_empty(),
        "launching child while parent is stopped must not emit velocity reload issues: {issues:?}"
    );
    let FullStatusOutput::Managed(lobby_full) = wait_done(&session, &lobby).await else {
        panic!("lobby must be managed");
    };
    assert_eq!(lobby_full.snapshot.reference.run_id, launched_lobby.reference.run_id);
    assert_eq!(
        lobby_full.snapshot.origin,
        LaunchOrigin::Cluster {
            parent: root.clone(),
            parent_run_id: None,
            route: "lobby".into(),
        }
    );

    let VelocityTomlStatus::Loaded(summary) = velocity_toml::read_summary(&root, None) else {
        panic!("expected synced root velocity.toml");
    };
    assert_eq!(
        summary.server_addresses.get("lobby").map(String::as_str),
        Some(format!("127.0.0.1:{p_first_child}").as_str())
    );

    // 2. Put parent into transitional `State::Stopping` and verify launching `@event` is rejected
    //    upfront before spawning the child.
    write_script(
        &root.join("runner"),
        r#"
printf '[00:00:01 INFO]: Done (0.10s)!\n'
while IFS= read -r line; do
  if [ "$line" = "shutdown" ]; then
    while true; do sleep 1; done
  fi
done
"#,
    );
    let (_, root_issues) = run_launch(
        &session,
        LaunchInput {
            server: root.clone(),
            target: LaunchTarget::Node,
            overrides: LaunchOverrides::default(),
            auth: Default::default(),
            launch_request_id: "offline-child-root-start".into(),
            no_cluster: true,
            cluster_child: None,
        },
    )
    .await
    .unwrap();
    assert!(root_issues.is_empty());
    let FullStatusOutput::Managed(root_running) = wait_done(&session, &root).await else {
        panic!("root must be managed");
    };
    let root_run_id = root_running.snapshot.reference.run_id;
    let _ = operation::call::<ShimCommand>(
        &session,
        &CommandInput {
            reference: ShimRef {
                server: root.clone(),
                run_id: root_run_id.clone(),
            },
            expected_domain: Some(HostDomain::Node),
            listener_id: uuid::Uuid::new_v4().to_string(),
            visibility: CommandVisibility::Internal,
            command_id: uuid::Uuid::new_v4().to_string(),
            payload: CommandPayload::GracefulStop,
            require_rcon: false,
        },
    )
    .await
    .unwrap();

    let resolved_event = operation::call::<ResolveChild>(
        &session,
        &ResolveChildInput {
            root: root.clone(),
            raw: "@event".into(),
            segments: vec!["event".into()],
        },
    )
    .await
    .unwrap();
    let transitional_err = run_launch(
        &session,
        LaunchInput {
            server: resolved_event.target.clone(),
            target: LaunchTarget::Server {
                options: ServerLaunchOptions::default(),
            },
            overrides: LaunchOverrides::default(),
            auth: Default::default(),
            launch_request_id: "offline-child-transitional".into(),
            no_cluster: false,
            cluster_child: Some(resolved_event.child_ref()),
        },
    )
    .await
    .unwrap_err();
    assert!(
        format!("{transitional_err:#}").contains("currently stopping"),
        "expected transitional stopping rejection, got: {transitional_err:#}"
    );
    let event_status = operation::call::<FullStatus>(
        &session,
        &FullStatusInput {
            server: event.clone(),
            expected_domain: Some(HostDomain::Server),
        },
    )
    .await
    .unwrap();
    assert!(
        matches!(event_status, FullStatusOutput::NoManagedRun { .. }),
        "child must not be spawned when parent is transitional: {event_status:?}"
    );

    // Force-kill the slow-stopping parent so it reaches State::Exited (`live.is_none()`), then
    // verify launching `@event` succeeds while parent is Exited and avoids both `p_parent` and
    // running sibling `lobby`'s `p_first_child`.
    let _ = operation::call::<Kill>(
        &session,
        &ControlInput {
            reference: ShimRef {
                server: root.clone(),
                run_id: root_run_id,
            },
            expected_domain: Some(HostDomain::Node),
            listener_id: uuid::Uuid::new_v4().to_string(),
            command_id: uuid::Uuid::new_v4().to_string(),
        },
    )
    .await
    .unwrap();
    wait_exited(&session, &root).await;

    let (_launched_event, event_issues) = run_launch(
        &session,
        LaunchInput {
            server: resolved_event.target.clone(),
            target: LaunchTarget::Server {
                options: ServerLaunchOptions::default(),
            },
            overrides: LaunchOverrides::default(),
            auth: Default::default(),
            launch_request_id: "offline-child-event-exited-parent".into(),
            no_cluster: false,
            cluster_child: Some(resolved_event.child_ref()),
        },
    )
    .await
    .unwrap();
    assert!(event_issues.is_empty(), "unexpected issues: {event_issues:?}");
    let FullStatusOutput::Managed(event_full) = wait_done(&session, &event).await else {
        panic!("event must be managed");
    };
    assert_eq!(
        event_full.snapshot.origin,
        LaunchOrigin::Cluster {
            parent: root.clone(),
            parent_run_id: None,
            route: "event".into(),
        }
    );
    let VelocityTomlStatus::Loaded(summary_after) = velocity_toml::read_summary(&root, None) else {
        panic!("expected synced root velocity.toml");
    };
    assert_eq!(
        summary_after.server_addresses.get("event").map(String::as_str),
        Some(format!("127.0.0.1:{p_second_child}").as_str())
    );

    stop_and_wait(&session, &lobby).await;
    stop_and_wait(&session, &event).await;
}

fn plant_managed_authlib_jar(workspace_root: &Path) -> PathBuf {
    let dir = kacco_lib::config::layout::current().meta_path(workspace_root, "authlib-injector");
    fs::create_dir_all(&dir).unwrap();
    let jar = dir.join("authlib-injector.jar");
    fs::write(&jar, b"").unwrap();
    fs::write(
        dir.join("meta.json"),
        serde_json::json!({
            "formatVersion": 1,
            "buildNumber": 53,
            "version": "1.2.5",
            "sha256": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        })
        .to_string(),
    )
    .unwrap();
    jar
}

#[tokio::test]
async fn cluster_override_auth_propagates_recursively_persists_cli_auth_and_warns_on_explicit_child_auth() {
    let session = client().await;
    let tmp = tempfile::tempdir().unwrap();
    let base = free_port_block(10);
    let p_root = base;
    let p_sub = base + 1;
    let p_lobby = base + 2;
    let p_optout = base + 3;
    let p_grandchild = base + 4;
    let p_deferred = base + 5;
    let p_reloaded = base + 6;

    // 1. Lobby has a custom manual JAR + existing authlib-injector settings; overrideAuth must
    //    replace only apiUrl while preserving jar and noLogFile.
    let lobby = create_server(tmp.path(), "lobby", serde_json::json!({ "type": "vanilla" }));
    fs::write(lobby.join("custom-agent.jar"), b"manual-agent").unwrap();
    fs::write(
        lobby.join("conf.toml"),
        format!(
            "[java]\nexecutable = './runner'\n[server]\nport = {p_lobby}\n[authlib-injector]\napiUrl = 'https://old-lobby.example/api/'\njar = 'custom-agent.jar'\nnoLogFile = true\n"
        ),
    )
    .unwrap();

    // 2. Opt-out server disables overrideAuth per-server and has no authlib-injector.
    let optout = create_server(tmp.path(), "optout", serde_json::json!({ "type": "vanilla" }));
    fs::write(
        optout.join("conf.toml"),
        format!("[java]\nexecutable = './runner'\n[server]\nport = {p_optout}\n"),
    )
    .unwrap();

    // 3. Grandchild server under nested Velocity has NO [authlib-injector] table in conf.toml;
    //    plant a verified managed JAR so recursive propagation activates managed authlib-injector offline.
    let grandchild = create_server(
        tmp.path(),
        "grandchild",
        serde_json::json!({ "type": "vanilla" }),
    );
    let grandchild_managed_jar = plant_managed_authlib_jar(&grandchild);
    fs::write(
        grandchild.join("conf.toml"),
        format!("[java]\nexecutable = './runner'\n[server]\nport = {p_grandchild}\n"),
    )
    .unwrap();

    // 4. Nested Velocity sub-node enables overrideAuth = true and has a planted managed JAR.
    let sub_node = create_node(
        tmp.path(),
        "sub-node",
        &format!(
            "[proxy]\nport = {p_sub}\n[cluster]\noverrideAuth = true\n[cluster.servers]\ngrandchild = {{ path = '../grandchild', port = 'inherit' }}\n"
        ),
    );
    let sub_managed_jar = plant_managed_authlib_jar(&sub_node);

    // 5. Deferred server (autoStart = false) for testing `launch @deferred` and explicit `-A` warning.
    let deferred = create_server(
        tmp.path(),
        "deferred",
        serde_json::json!({ "type": "vanilla" }),
    );
    let deferred_managed_jar = plant_managed_authlib_jar(&deferred);
    fs::write(
        deferred.join("conf.toml"),
        format!("[java]\nexecutable = './runner'\n[server]\nport = {p_deferred}\n"),
    )
    .unwrap();

    // 6. Reloaded server (added after parent launch) for testing `reload` inheriting CLI `-A`.
    let reloaded = create_server(
        tmp.path(),
        "reloaded",
        serde_json::json!({ "type": "vanilla" }),
    );
    let reloaded_managed_jar = plant_managed_authlib_jar(&reloaded);
    fs::write(
        reloaded.join("conf.toml"),
        format!("[java]\nexecutable = './runner'\n[server]\nport = {p_reloaded}\n"),
    )
    .unwrap();

    // --- Phase A: Parent enables overrideAuth = true WITHOUT [authlib-injector] -> silent no-op ---
    let root = create_node(
        tmp.path(),
        "root",
        &format!(
            r#"[proxy]
port = {p_root}
[cluster]
overrideAuth = true
[cluster.servers]
lobby = {{ path = "../lobby", port = "inherit" }}
optout = {{ path = "../optout", port = "inherit", overrideAuth = false }}
sub = {{ path = "../sub-node", port = "inherit" }}
deferred = {{ path = "../deferred", port = "inherit", autoStart = false }}
"#
        ),
    );
    plant_managed_authlib_jar(&root);

    let (_launched_no_auth, issues) = run_launch(
        &session,
        LaunchInput {
            server: root.clone(),
            target: LaunchTarget::Node,
            overrides: LaunchOverrides::default(),
            auth: Default::default(),
            launch_request_id: "auth-noop".into(),
            no_cluster: false,
            cluster_child: None,
        },
    )
    .await
    .unwrap();
    assert!(issues.is_empty(), "unexpected issues: {issues:?}");
    wait_done(&session, &root).await;
    wait_done(&session, &lobby).await;
    wait_done(&session, &optout).await;
    wait_done(&session, &sub_node).await;
    wait_done(&session, &grandchild).await;

    let lobby_args_noop = fs::read_to_string(lobby.join("args.log")).unwrap();
    assert!(
        lobby_args_noop.contains("=https://old-lobby.example/api/"),
        "parent without auth must keep lobby's own apiUrl, got:\n{lobby_args_noop}"
    );
    let grandchild_args_noop = fs::read_to_string(grandchild.join("args.log")).unwrap();
    assert!(
        !grandchild_args_noop.contains("-javaagent:"),
        "parent without auth must not inject auth into grandchild, got:\n{grandchild_args_noop}"
    );

    stop_and_wait(&session, &root).await;
    wait_exited(&session, &lobby).await;
    wait_exited(&session, &optout).await;
    wait_exited(&session, &sub_node).await;
    wait_exited(&session, &grandchild).await;

    // --- Phase B: Parent launched with transient CLI `-A` (not written in node.toml) ---
    let cli_api_url = "https://cli-auth.example/api/";
    let (_launched_cli_auth, issues) = run_launch(
        &session,
        LaunchInput {
            server: root.clone(),
            target: LaunchTarget::Node,
            overrides: LaunchOverrides {
                shortcuts: vec![ShortcutOverride {
                    key: "auth".into(),
                    value: cli_api_url.into(),
                }],
                ..Default::default()
            },
            auth: Default::default(),
            launch_request_id: "auth-cli-propagate".into(),
            no_cluster: false,
            cluster_child: None,
        },
    )
    .await
    .unwrap();
    assert!(issues.is_empty(), "unexpected issues: {issues:?}");
    wait_done(&session, &root).await;
    wait_done(&session, &lobby).await;
    wait_done(&session, &optout).await;
    wait_done(&session, &sub_node).await;
    wait_done(&session, &grandchild).await;

    let lobby_args = fs::read_to_string(lobby.join("args.log")).unwrap();
    let expected_lobby_agent = format!(
        "-javaagent:{}={cli_api_url}",
        lobby.join("custom-agent.jar").display()
    );
    assert!(
        lobby_args.contains(&expected_lobby_agent)
            && lobby_args.contains("-Dauthlibinjector.noLogFile"),
        "lobby should override apiUrl while preserving manual jar & flags, got:\n{lobby_args}"
    );

    let optout_args = fs::read_to_string(optout.join("args.log")).unwrap();
    assert!(
        !optout_args.contains("-javaagent:"),
        "overrideAuth = false child must not receive parent auth, got:\n{optout_args}"
    );

    let sub_args = fs::read_to_string(sub_node.join("args.log")).unwrap();
    let expected_sub_agent = format!("-javaagent:{}={cli_api_url}", sub_managed_jar.display());
    assert!(
        sub_args.contains(&expected_sub_agent),
        "nested Velocity sub-node should inherit parent CLI auth, got:\n{sub_args}"
    );

    let grandchild_args = fs::read_to_string(grandchild.join("args.log")).unwrap();
    let expected_grandchild_agent = format!(
        "-javaagent:{}={cli_api_url}",
        grandchild_managed_jar.display()
    );
    assert!(
        grandchild_args.contains(&expected_grandchild_agent),
        "grandchild under nested Velocity should recursively receive parent CLI auth, got:\n{grandchild_args}"
    );

    // --- Phase C: `launch @deferred` inherits persisted CLI `-A` from running parent ---
    let resolved_deferred = operation::call::<ResolveChild>(
        &session,
        &ResolveChildInput {
            root: root.clone(),
            raw: "@deferred".into(),
            segments: vec!["deferred".into()],
        },
    )
    .await
    .unwrap();
    let (_launched_def, issues, warnings) = run_launch_full(
        &session,
        LaunchInput {
            server: resolved_deferred.target.clone(),
            target: LaunchTarget::Server {
                options: ServerLaunchOptions::default(),
            },
            overrides: LaunchOverrides::default(),
            auth: Default::default(),
            launch_request_id: "auth-child-inherit".into(),
            no_cluster: false,
            cluster_child: Some(resolved_deferred.child_ref()),
        },
    )
    .await
    .unwrap();
    assert!(issues.is_empty(), "unexpected issues: {issues:?}");
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
    wait_done(&session, &deferred).await;
    let deferred_args = fs::read_to_string(deferred.join("args.log")).unwrap();
    let expected_deferred_agent = format!(
        "-javaagent:{}={cli_api_url}",
        deferred_managed_jar.display()
    );
    assert!(
        deferred_args.contains(&expected_deferred_agent),
        "`launch @deferred` should inherit parent's persisted CLI auth, got:\n{deferred_args}"
    );

    // --- Phase D: `launch @deferred -A <explicit>` wins and emits ClusterAuthOverridden warning ---
    stop_and_wait(&session, &deferred).await;
    let explicit_api_url = "https://explicit-child.example/api/";
    let (_launched_def_explicit, issues, warnings) = run_launch_full(
        &session,
        LaunchInput {
            server: resolved_deferred.target.clone(),
            target: LaunchTarget::Server {
                options: ServerLaunchOptions::default(),
            },
            overrides: LaunchOverrides {
                shortcuts: vec![ShortcutOverride {
                    key: "auth".into(),
                    value: explicit_api_url.into(),
                }],
                ..Default::default()
            },
            auth: Default::default(),
            launch_request_id: "auth-child-explicit".into(),
            no_cluster: false,
            cluster_child: Some(resolved_deferred.child_ref()),
        },
    )
    .await
    .unwrap();
    assert!(issues.is_empty(), "unexpected issues: {issues:?}");
    assert_eq!(
        warnings,
        vec![LaunchWarning::ClusterAuthOverridden {
            route: "deferred".into(),
            parent_api_url: cli_api_url.into(),
        }]
    );
    wait_done(&session, &deferred).await;
    let deferred_explicit_args = fs::read_to_string(deferred.join("args.log")).unwrap();
    let expected_explicit_agent = format!(
        "-javaagent:{}={explicit_api_url}",
        deferred_managed_jar.display()
    );
    assert!(
        deferred_explicit_args.contains(&expected_explicit_agent),
        "explicit `-A` on child must win over parent overrideAuth, got:\n{deferred_explicit_args}"
    );

    // --- Phase E: `reload` starts newly added child using parent's persisted CLI `-A` ---
    fs::write(
        root.join("node.toml"),
        format!(
            r#"version = 1
[java]
executable = "./runner"
[entry]
type = "jar"
path = "velocity.jar"
[proxy]
port = {p_root}
[cluster]
overrideAuth = true
[cluster.servers]
lobby = {{ path = "../lobby", port = "inherit" }}
optout = {{ path = "../optout", port = "inherit", overrideAuth = false }}
sub = {{ path = "../sub-node", port = "inherit" }}
deferred = {{ path = "../deferred", port = "inherit", autoStart = false }}
reloaded = {{ path = "../reloaded", port = "inherit" }}
"#
        ),
    )
    .unwrap();
    let reload_out = operation::call::<Reload>(
        &session,
        &ReloadInput {
            server: root.clone(),
            expected_domain: Some(HostDomain::Node),
            no_start: false,
        },
    )
    .await
    .unwrap();
    assert!(
        reload_out.issues.is_empty(),
        "unexpected reload issues: {:?}",
        reload_out.issues
    );
    wait_done(&session, &reloaded).await;
    let reloaded_args = fs::read_to_string(reloaded.join("args.log")).unwrap();
    let expected_reloaded_agent = format!(
        "-javaagent:{}={cli_api_url}",
        reloaded_managed_jar.display()
    );
    assert!(
        reloaded_args.contains(&expected_reloaded_agent),
        "`reload` should keep and propagate parent's persisted CLI auth, got:\n{reloaded_args}"
    );

    stop_and_wait(&session, &root).await;
    wait_exited(&session, &lobby).await;
    wait_exited(&session, &optout).await;
    wait_exited(&session, &sub_node).await;
    wait_exited(&session, &grandchild).await;
    wait_exited(&session, &reloaded).await;
    stop_and_wait(&session, &deferred).await;

    // --- Phase F: Parent launched with `--no-cluster -A` still persists auth for `launch @deferred` ---
    let no_cluster_api_url = "https://no-cluster-auth.example/api/";
    let (_launched_no_cluster, issues) = run_launch(
        &session,
        LaunchInput {
            server: root.clone(),
            target: LaunchTarget::Node,
            overrides: LaunchOverrides {
                shortcuts: vec![ShortcutOverride {
                    key: "auth".into(),
                    value: no_cluster_api_url.into(),
                }],
                ..Default::default()
            },
            auth: Default::default(),
            launch_request_id: "auth-no-cluster-cli".into(),
            no_cluster: true,
            cluster_child: None,
        },
    )
    .await
    .unwrap();
    assert!(issues.is_empty(), "unexpected issues: {issues:?}");
    wait_done(&session, &root).await;

    let (_launched_def_nc, issues, warnings) = run_launch_full(
        &session,
        LaunchInput {
            server: resolved_deferred.target.clone(),
            target: LaunchTarget::Server {
                options: ServerLaunchOptions::default(),
            },
            overrides: LaunchOverrides::default(),
            auth: Default::default(),
            launch_request_id: "auth-no-cluster-child".into(),
            no_cluster: false,
            cluster_child: Some(resolved_deferred.child_ref()),
        },
    )
    .await
    .unwrap();
    assert!(issues.is_empty(), "unexpected issues: {issues:?}");
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
    wait_done(&session, &deferred).await;
    let deferred_nc_args = fs::read_to_string(deferred.join("args.log")).unwrap();
    let expected_nc_agent = format!(
        "-javaagent:{}={no_cluster_api_url}",
        deferred_managed_jar.display()
    );
    assert!(
        deferred_nc_args.contains(&expected_nc_agent),
        "`--no-cluster -A` parent must still persist CLI auth for `launch @deferred`, got:\n{deferred_nc_args}"
    );

    stop_and_wait(&session, &root).await;
    stop_and_wait(&session, &deferred).await;
}
