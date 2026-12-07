//! Single codec for `<meta_dir>/run/cluster-state.json` and best-effort non-blocking
//! graceful shutdown delivery to direct cluster children on parent Velocity Node stop.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use tokio::task::JoinSet;

use super::{
    Request, is_valid_run_id, publish, read_optional as read_json_optional, run_directory,
};
use crate::operations::shim::{
    CommandInput, CommandPayload, CommandResult, CommandVisibility, FullStatusInput,
    FullStatusOutput, ShimRef, State,
};

pub(crate) const CLUSTER_STATE_VERSION: u32 = 1;
pub(crate) const CLUSTER_STATE_FILE: &str = "cluster-state.json";

/// Bounded timeout for delivering one non-blocking graceful stop command to a child shim.
const CHILD_STOP_TIMEOUT: Duration = Duration::from_secs(3);

/// Direct managed child shutdown ledger stored at `<meta_dir>/run/cluster-state.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ClusterRunState {
    pub version: u32,
    pub run_id: String,
    #[serde(default)]
    pub children: Vec<ManagedChildStop>,
}

impl ClusterRunState {
    pub(crate) fn new(run_id: String, children: Vec<ManagedChildStop>) -> Self {
        Self {
            version: CLUSTER_STATE_VERSION,
            run_id,
            children,
        }
    }
}

/// Shutdown policy entry for one direct managed child workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ManagedChildStop {
    /// Canonical absolute path to the direct child workspace root.
    pub path: PathBuf,
    pub action: ChildStopAction,
}

/// Per-child action evaluated when the owning parent Velocity Node stops gracefully.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum ChildStopAction {
    Keep,
    Owned { spawned_run_id: String },
    Always,
}

/// Atomically writes `<meta_dir>/run/cluster-state.json` for `server_root`.
pub(crate) fn write(server_root: &Path, state: &ClusterRunState) -> Result<()> {
    ensure!(
        state.version == CLUSTER_STATE_VERSION,
        "unsupported cluster state version {}",
        state.version
    );
    ensure!(
        is_valid_run_id(&state.run_id),
        "invalid cluster state run id"
    );
    let directory = run_directory(server_root)?;
    publish(&directory.join(CLUSTER_STATE_FILE), state)
}

/// Read-only lookup of `<meta_dir>/run/cluster-state.json` for `server_root` matching
/// `expected_run_id` without creating `<meta_dir>/run`.
pub(crate) fn read_for_workspace(
    server_root: &Path,
    expected_run_id: &str,
) -> Result<Option<ClusterRunState>> {
    let Some(directory) = super::existing_run_directory(server_root)? else {
        return Ok(None);
    };
    read_for_run(&directory, expected_run_id)
}

/// Reads `<run_dir>/cluster-state.json` if present and matching [`CLUSTER_STATE_VERSION`].
///
/// Unsupported versions are treated as stale leftover records and ignored (`Ok(None)`).
pub(crate) fn read_optional(run_dir: &Path) -> Result<Option<ClusterRunState>> {
    let Some(state) = read_json_optional::<ClusterRunState>(&run_dir.join(CLUSTER_STATE_FILE))?
    else {
        return Ok(None);
    };
    if state.version != CLUSTER_STATE_VERSION {
        tracing::warn!(
            version = state.version,
            "ignoring {CLUSTER_STATE_FILE} with unsupported version"
        );
        return Ok(None);
    }
    Ok(Some(state))
}

/// Reads `<run_dir>/cluster-state.json` only when its `version` and `run_id` match the active run.
pub(crate) fn read_for_run(
    run_dir: &Path,
    expected_run_id: &str,
) -> Result<Option<ClusterRunState>> {
    let Some(state) = read_optional(run_dir)? else {
        return Ok(None);
    };
    if state.run_id != expected_run_id {
        tracing::debug!(
            expected_run_id,
            found_run_id = %state.run_id,
            "ignoring stale {CLUSTER_STATE_FILE} from a previous run"
        );
        return Ok(None);
    }
    Ok(Some(state))
}

/// Removes `<run_dir>/cluster-state.json` if it belongs to a different run or cannot be decoded.
pub(crate) fn remove_stale(run_dir: &Path, active_run_id: &str) -> Result<()> {
    let path = run_dir.join(CLUSTER_STATE_FILE);
    match std::fs::symlink_metadata(&path) {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(error).with_context(|| format!("failed to inspect {CLUSTER_STATE_FILE}"));
        }
    }
    if matches!(read_for_run(run_dir, active_run_id), Ok(Some(_))) {
        return Ok(());
    }
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("failed to remove stale {CLUSTER_STATE_FILE}")),
    }
}

/// Concurrently delivers bounded, non-blocking `GracefulStop` IPC commands to direct children
/// listed in `<run_dir>/cluster-state.json` for `run_id`.
///
/// Errors are logged and swallowed so parent shim teardown and receipt publication never fail.
pub(super) async fn shutdown_children(run_dir: &Path, run_id: &str) {
    let state = match read_for_run(run_dir, run_id) {
        Ok(Some(state)) => state,
        Ok(None) => return,
        Err(error) => {
            tracing::warn!(
                "failed to read {CLUSTER_STATE_FILE} during graceful shutdown: {error:#}"
            );
            return;
        }
    };

    let mut tasks = JoinSet::new();
    for child in state.children {
        if matches!(child.action, ChildStopAction::Keep) {
            continue;
        }
        if !child.path.is_absolute() {
            tracing::warn!(
                path = ?child.path,
                "skipping cluster child shutdown with non-absolute workspace path"
            );
            continue;
        }
        tasks.spawn(stop_child(child));
    }

    while let Some(result) = tasks.join_next().await {
        if let Err(error) = result {
            tracing::warn!("cluster child shutdown task failed: {error}");
        }
    }
}

async fn stop_child(child: ManagedChildStop) {
    let path = child.path;
    let outcome = tokio::time::timeout(CHILD_STOP_TIMEOUT, async {
        match child.action {
            ChildStopAction::Keep => Ok(()),
            ChildStopAction::Owned { spawned_run_id } => {
                send_graceful_stop(path.clone(), spawned_run_id).await
            }
            ChildStopAction::Always => {
                let status = super::full_status(FullStatusInput {
                    server: path.clone(),
                    expected_domain: None,
                })
                .await?;
                let FullStatusOutput::Managed(full) = status else {
                    return Ok(());
                };
                if matches!(
                    full.snapshot.state,
                    State::Running { .. } | State::Restarting { .. }
                ) {
                    send_graceful_stop(path.clone(), full.snapshot.reference.run_id).await?;
                }
                Ok(())
            }
        }
    })
    .await;

    match outcome {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            tracing::debug!(path = ?path, "skipped cluster child graceful stop: {error:#}");
        }
        Err(_) => {
            tracing::warn!(
                path = ?path,
                timeout_ms = CHILD_STOP_TIMEOUT.as_millis() as u64,
                "timed out delivering graceful stop to cluster child"
            );
        }
    }
}

async fn send_graceful_stop(server: PathBuf, run_id: String) -> Result<()> {
    let input = CommandInput {
        reference: ShimRef { server, run_id },
        expected_domain: None,
        listener_id: uuid::Uuid::new_v4().to_string(),
        visibility: CommandVisibility::Internal,
        command_id: uuid::Uuid::new_v4().to_string(),
        payload: CommandPayload::GracefulStop,
        require_rcon: false,
    };
    let _ = super::call::<CommandResult>(Request::Command(input)).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_cluster_state_ignores_mismatched_version_or_run_and_cleans_stale_files() {
        let root = tempfile::tempdir().unwrap();
        let run_dir = super::run_directory(root.path()).unwrap();
        assert_eq!(read_optional(&run_dir).unwrap(), None);

        let state = ClusterRunState::new(
            "run-alpha".into(),
            vec![
                ManagedChildStop {
                    path: PathBuf::from("/srv/lobby"),
                    action: ChildStopAction::Keep,
                },
                ManagedChildStop {
                    path: PathBuf::from("/srv/survival"),
                    action: ChildStopAction::Owned {
                        spawned_run_id: "child-run-1".into(),
                    },
                },
                ManagedChildStop {
                    path: PathBuf::from("/srv/event"),
                    action: ChildStopAction::Always,
                },
            ],
        );
        write(root.path(), &state).unwrap();
        assert_eq!(read_optional(&run_dir).unwrap(), Some(state.clone()));
        assert_eq!(read_for_run(&run_dir, "run-alpha").unwrap(), Some(state));
        assert_eq!(read_for_run(&run_dir, "run-other").unwrap(), None);

        // Matching run_id is preserved by remove_stale; mismatched run_id is removed.
        remove_stale(&run_dir, "run-alpha").unwrap();
        assert!(run_dir.join(CLUSTER_STATE_FILE).is_file());
        remove_stale(&run_dir, "run-beta").unwrap();
        assert!(!run_dir.join(CLUSTER_STATE_FILE).exists());

        // Unsupported version is ignored and cleaned up by remove_stale.
        std::fs::write(
            run_dir.join(CLUSTER_STATE_FILE),
            r#"{"version": 99, "run_id": "run-beta", "children": []}"#,
        )
        .unwrap();
        assert_eq!(read_optional(&run_dir).unwrap(), None);
        remove_stale(&run_dir, "run-beta").unwrap();
        assert!(!run_dir.join(CLUSTER_STATE_FILE).exists());
    }

    #[cfg(unix)]
    #[ignore = "Shim subprocess fixture, invoked by cluster_state integration tests"]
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
        let code = match runtime.block_on(crate::shim::serve()) {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("shim fixture failed: {error:#}");
                1
            }
        };
        std::process::exit(code);
    }

    #[cfg(unix)]
    mod integration {
        use std::os::unix::fs::PermissionsExt;

        use kacco_lib::local::{
            managed::restart::{
                ExitMatcher, ExitMatchers, RestartAction, RestartMode, RestartPolicy, RestartRule,
                SimpleRule,
            },
            mc::server::{MinecraftServer, MinecraftServerMetadata, launch as server_launch},
            node::{NodeIdentity, NodeMetadata, NodeWorkspace, config as node_config},
        };

        use super::*;
        use crate::{
            config::BackendConfig,
            operations::shim::{Communication, ControlInput, KillResult, LaunchOrigin},
            shim::{LaunchMode, PreparedLaunch},
        };

        fn shim_wrapper(dir: &Path) -> BackendConfig {
            let exe = std::env::current_exe().unwrap();
            let quoted = exe.to_string_lossy().replace('\'', "'\\''");
            let wrapper = dir.join("shim-host");
            std::fs::write(
                &wrapper,
                format!(
                    "#!/bin/sh\nexec 3>&1 1>&2\nexec '{quoted}' --ignored --exact shim::cluster_state::tests::shim_serve_fixture --nocapture\n"
                ),
            )
            .unwrap();
            std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o700)).unwrap();
            BackendConfig::default().with_daemon_executable(wrapper)
        }

        fn write_script(path: &Path, body: &str) {
            std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
        }

        fn init_node_workspace(root: &Path, runner_body: &str) -> PathBuf {
            let root = root.canonicalize().unwrap();
            let meta = NodeMetadata::new(NodeIdentity::Velocity {
                version: "4.3.1".into(),
                build: None,
            });
            NodeWorkspace::create(&root, meta).unwrap();
            crate::workspace::Writer::acquire(&root)
                .unwrap()
                .mark_node()
                .unwrap();
            write_script(&root.join("runner"), runner_body);
            std::fs::write(root.join("velocity.jar"), b"stub").unwrap();
            std::fs::write(
                root.join("node.toml"),
                "version = 1\n[java]\nexecutable = \"./runner\"\n[entry]\ntype = \"jar\"\npath = \"velocity.jar\"\n",
            )
            .unwrap();
            root
        }

        fn init_server_workspace(root: &Path, runner_body: &str) -> PathBuf {
            let root = root.canonicalize().unwrap();
            let meta: MinecraftServerMetadata = serde_json::from_value(serde_json::json!({
                "version": 5,
                "minecraft_version": "1.21.1",
                "loader": { "type": "vanilla" }
            }))
            .unwrap();
            MinecraftServer::create(&root, meta).unwrap();
            crate::workspace::Writer::acquire(&root)
                .unwrap()
                .mark_server()
                .unwrap();
            write_script(&root.join("runner"), runner_body);
            std::fs::write(
                root.join("conf.toml"),
                "[java]\nexecutable = './runner'\n",
            )
            .unwrap();
            std::fs::write(
                root.join("launch.toml"),
                "[entry]\ntype = 'class'\nmainClass = 'example.Main'\n",
            )
            .unwrap();
            root
        }

        async fn spawn_node(
            root: &Path,
            backend: &BackendConfig,
            run_id: Option<String>,
            origin: LaunchOrigin,
            restart: RestartPolicy,
        ) -> crate::operations::shim::Launched {
            let prepared = node_config::prepare_launch_with_defaults(
                root,
                &Default::default(),
                &backend.server.java,
                &|_| Ok(()),
            )
            .await
            .unwrap();
            crate::shim::spawn_prepared(
                PreparedLaunch {
                    server: root.to_path_buf(),
                    mode: LaunchMode::Node,
                    plan: prepared.plan,
                    restart,
                    argument_port: prepared.argument_port,
                    launch_request_id: uuid::Uuid::new_v4().to_string(),
                    run_id,
                    origin,
                },
                backend,
            )
            .await
            .unwrap()
        }

        async fn spawn_server(
            root: &Path,
            backend: &BackendConfig,
            run_id: Option<String>,
            origin: LaunchOrigin,
            restart: RestartPolicy,
        ) -> crate::operations::shim::Launched {
            let download_config = backend.download_config(&Default::default()).unwrap();
            let prepared = server_launch::prepare_launch_with_defaults(
                root,
                &Default::default(),
                None,
                &backend.server.java,
                || BackendConfig::build_downloader_from_config(&download_config),
                &|_| Ok(()),
            )
            .await
            .unwrap();
            crate::shim::spawn_prepared(
                PreparedLaunch {
                    server: root.to_path_buf(),
                    mode: LaunchMode::Server {
                        communication: Communication::Stdin,
                    },
                    plan: prepared.plan,
                    restart,
                    argument_port: prepared.argument_port,
                    launch_request_id: uuid::Uuid::new_v4().to_string(),
                    run_id,
                    origin,
                },
                backend,
            )
            .await
            .unwrap()
        }

        fn crash_restart_policy(name: &str, delay: &str, max_runs: u32) -> RestartPolicy {
            RestartPolicy {
                rules: vec![RestartRule {
                    name: Some(name.into()),
                    action: RestartAction::Restart,
                    mode: RestartMode::Simple(SimpleRule {
                        exit_type: ExitMatchers(vec![ExitMatcher::Crash]),
                        exit_codes: vec![],
                        max_runs: Some(max_runs),
                        window: None,
                        delay: Some(delay.into()),
                    }),
                }],
            }
        }

        async fn wait_status(
            root: &Path,
            predicate: impl Fn(&crate::operations::shim::FullStatusSnapshot) -> bool,
        ) -> crate::operations::shim::FullStatusSnapshot {
            tokio::time::timeout(Duration::from_secs(10), async {
                loop {
                    if let Ok(FullStatusOutput::Managed(full)) =
                        crate::shim::full_status(FullStatusInput {
                            server: root.to_path_buf(),
                            expected_domain: None,
                        })
                        .await
                        && predicate(&full)
                    {
                        return full;
                    }
                    tokio::time::sleep(Duration::from_millis(30)).await;
                }
            })
            .await
            .expect("timed out waiting for expected shim state")
        }

        async fn stop_workspace(root: &Path, run_id: &str) {
            let _ = crate::shim::call::<CommandResult>(Request::Command(CommandInput {
                reference: ShimRef {
                    server: root.to_path_buf(),
                    run_id: run_id.to_owned(),
                },
                expected_domain: None,
                listener_id: uuid::Uuid::new_v4().to_string(),
                visibility: CommandVisibility::Internal,
                command_id: uuid::Uuid::new_v4().to_string(),
                payload: CommandPayload::GracefulStop,
                require_rcon: false,
            }))
            .await
            .unwrap();
        }

        async fn kill_workspace(root: &Path, run_id: &str) {
            let _ = crate::shim::call::<KillResult>(Request::Kill(ControlInput {
                reference: ShimRef {
                    server: root.to_path_buf(),
                    run_id: run_id.to_owned(),
                },
                expected_domain: None,
                listener_id: uuid::Uuid::new_v4().to_string(),
                command_id: uuid::Uuid::new_v4().to_string(),
            }))
            .await
            .unwrap();
        }

        const SERVER_HOLD_SCRIPT: &str = r#"
printf '[00:00:01 INFO]: Done (0.10s)! For help, type "help"\n'
while IFS= read -r line; do
  if [ "$line" = "stop" ]; then
    printf '[00:00:02 INFO]: Stopping server\n'
    exit 0
  fi
done
exit 0
"#;

        const NODE_HOLD_SCRIPT: &str = r#"
printf '[00:00:01 INFO]: Done (0.10s)!\n'
while IFS= read -r line; do
  if [ "$line" = "shutdown" ]; then
    printf '[00:00:02 INFO]: Shutting down the proxy...\n'
    exit 0
  fi
done
exit 0
"#;

        #[tokio::test]
        async fn respawn_preserves_preassigned_run_id_and_cluster_origin() {
            let tmp = tempfile::tempdir().unwrap();
            let backend = shim_wrapper(tmp.path());
            let dir = tmp.path().join("child-node");
            std::fs::create_dir(&dir).unwrap();
            let root = init_node_workspace(
                &dir,
                r#"
if [ ! -f crashed-once ]; then
  touch crashed-once
  exit 1
fi
printf '[00:00:01 INFO]: Done (0.10s)!\n'
while IFS= read -r line; do
  if [ "$line" = "shutdown" ]; then
    exit 0
  fi
done
exit 0
"#,
            );

            let origin = LaunchOrigin::Cluster {
                parent: PathBuf::from("/srv/network/root-proxy"),
                parent_run_id: Some("parent-run-001".into()),
                route: "minigames".into(),
            };
            let restart = crash_restart_policy("once", "100ms", 1);

            let launched = spawn_node(
                &root,
                &backend,
                Some("preassigned-node-run-1".into()),
                origin.clone(),
                restart,
            )
            .await;
            assert_eq!(launched.reference.run_id, "preassigned-node-run-1");

            // Wait for generation 1 (post-respawn) to reach Done.
            let live = wait_status(&root, |full| full.snapshot.state.is_done()).await;
            assert_eq!(live.snapshot.reference.run_id, "preassigned-node-run-1");
            assert_eq!(live.snapshot.origin, origin);

            // Graceful stop and verify finished.json receipt preserves both run_id and origin.
            stop_workspace(&root, "preassigned-node-run-1").await;
            let exited = wait_status(&root, |full| {
                full.live.is_none() && full.snapshot.state.is_exited()
            })
            .await;
            assert_eq!(exited.snapshot.reference.run_id, "preassigned-node-run-1");
            assert_eq!(exited.snapshot.origin, origin);
        }

        #[tokio::test]
        async fn node_graceful_stop_applies_cluster_state_while_kill_and_crash_do_not() {
            let tmp = tempfile::tempdir().unwrap();
            let backend = shim_wrapper(tmp.path());

            let make_server = |name: &str, script: &str| {
                let d = tmp.path().join(name);
                std::fs::create_dir(&d).unwrap();
                init_server_workspace(&d, script)
            };
            let make_node = |name: &str, script: &str| {
                let d = tmp.path().join(name);
                std::fs::create_dir(&d).unwrap();
                init_node_workspace(&d, script)
            };

            // --- Scenario A: Parent Node graceful stop ---
            let parent = make_node("parent-stop", NODE_HOLD_SCRIPT);
            let child_keep = make_server("child-keep", SERVER_HOLD_SCRIPT);
            let child_owned_match = make_server("child-owned-match", SERVER_HOLD_SCRIPT);
            let child_owned_mismatch = make_server("child-owned-mismatch", SERVER_HOLD_SCRIPT);
            let child_always_running = make_server("child-always-running", SERVER_HOLD_SCRIPT);
            let child_always_restarting = make_server("child-always-restarting", "exit 1");

            let parent_run_id = "parent-stop-run-1".to_owned();
            let l_keep =
                spawn_server(&child_keep, &backend, None, LaunchOrigin::Direct, Default::default())
                    .await;
            let l_owned_match = spawn_server(
                &child_owned_match,
                &backend,
                None,
                LaunchOrigin::Cluster {
                    parent: parent.clone(),
                    parent_run_id: Some(parent_run_id.clone()),
                    route: "survival".into(),
                },
                Default::default(),
            )
            .await;
            let l_owned_mismatch = spawn_server(
                &child_owned_mismatch,
                &backend,
                None,
                LaunchOrigin::Direct,
                Default::default(),
            )
            .await;
            let _l_always_running = spawn_server(
                &child_always_running,
                &backend,
                None,
                LaunchOrigin::Direct,
                Default::default(),
            )
            .await;
            let l_always_restarting = spawn_server(
                &child_always_restarting,
                &backend,
                None,
                LaunchOrigin::Direct,
                crash_restart_policy("slow-retry", "60s", 3),
            )
            .await;

            for child in [
                &child_keep,
                &child_owned_match,
                &child_owned_mismatch,
                &child_always_running,
            ] {
                wait_status(child, |full| full.snapshot.state.is_done()).await;
            }
            wait_status(&child_always_restarting, |full| {
                matches!(full.snapshot.state, State::Restarting { .. })
            })
            .await;
            let _ = &l_always_restarting;

            // Leave a stale cluster-state.json before starting parent; spawn_prepared must clean it.
            write(
                &parent,
                &ClusterRunState::new(
                    "stale-previous-run".into(),
                    vec![ManagedChildStop {
                        path: child_keep.clone(),
                        action: ChildStopAction::Always,
                    }],
                ),
            )
            .unwrap();

            let l_parent = spawn_node(
                &parent,
                &backend,
                Some(parent_run_id.clone()),
                LaunchOrigin::Direct,
                Default::default(),
            )
            .await;
            assert_eq!(l_parent.reference.run_id, parent_run_id);
            wait_status(&parent, |full| full.snapshot.state.is_done()).await;
            assert!(
                !crate::shim::run_dir_path(&parent)
                    .join(CLUSTER_STATE_FILE)
                    .exists(),
                "spawn_prepared must clean stale cluster-state.json from previous run"
            );

            write(
                &parent,
                &ClusterRunState::new(
                    parent_run_id.clone(),
                    vec![
                        ManagedChildStop {
                            path: child_keep.clone(),
                            action: ChildStopAction::Keep,
                        },
                        ManagedChildStop {
                            path: child_owned_match.clone(),
                            action: ChildStopAction::Owned {
                                spawned_run_id: l_owned_match.reference.run_id.clone(),
                            },
                        },
                        ManagedChildStop {
                            path: child_owned_mismatch.clone(),
                            action: ChildStopAction::Owned {
                                spawned_run_id: "different-older-run-id".into(),
                            },
                        },
                        ManagedChildStop {
                            path: child_always_running.clone(),
                            action: ChildStopAction::Always,
                        },
                        ManagedChildStop {
                            path: child_always_restarting.clone(),
                            action: ChildStopAction::Always,
                        },
                    ],
                ),
            )
            .unwrap();

            // Stop parent gracefully: Owned(matching) and Always(running & restarting) must exit;
            // Keep and Owned(mismatched) must remain Running.
            stop_workspace(&parent, &parent_run_id).await;
            wait_status(&parent, |full| full.live.is_none() && full.snapshot.state.is_exited())
                .await;
            wait_status(&child_owned_match, |full| full.snapshot.state.is_exited()).await;
            wait_status(&child_always_running, |full| full.snapshot.state.is_exited()).await;
            wait_status(&child_always_restarting, |full| full.snapshot.state.is_exited()).await;

            tokio::time::sleep(Duration::from_millis(150)).await;
            let keep_status = wait_status(&child_keep, |_| true).await;
            assert!(
                matches!(keep_status.snapshot.state, State::Running { .. }),
                "Keep child must remain running, got {:?}",
                keep_status.snapshot.state
            );
            let mismatch_status = wait_status(&child_owned_mismatch, |_| true).await;
            assert!(
                matches!(mismatch_status.snapshot.state, State::Running { .. }),
                "Owned child with mismatched run_id must remain running, got {:?}",
                mismatch_status.snapshot.state
            );

            // --- Scenario B: Parent Node force-killed via Kill RPC must NOT stop children ---
            let parent_kill = make_node("parent-kill", NODE_HOLD_SCRIPT);
            let l_parent_kill = spawn_node(
                &parent_kill,
                &backend,
                Some("parent-kill-run".into()),
                LaunchOrigin::Direct,
                Default::default(),
            )
            .await;
            wait_status(&parent_kill, |full| full.snapshot.state.is_done()).await;
            write(
                &parent_kill,
                &ClusterRunState::new(
                    l_parent_kill.reference.run_id.clone(),
                    vec![
                        ManagedChildStop {
                            path: child_keep.clone(),
                            action: ChildStopAction::Owned {
                                spawned_run_id: l_keep.reference.run_id.clone(),
                            },
                        },
                        ManagedChildStop {
                            path: child_owned_mismatch.clone(),
                            action: ChildStopAction::Always,
                        },
                    ],
                ),
            )
            .unwrap();
            kill_workspace(&parent_kill, &l_parent_kill.reference.run_id).await;
            wait_status(&parent_kill, |full| {
                full.live.is_none() && full.snapshot.state.is_exited()
            })
            .await;

            // --- Scenario C: Parent Node unrequested crash must NOT stop children ---
            let parent_crash = make_node(
                "parent-crash",
                "printf '[00:00:01 INFO]: Done (0.10s)!\\n'\nwhile [ ! -f crash-now ]; do sleep 0.03; done\nexit 1\n",
            );
            let l_parent_crash = spawn_node(
                &parent_crash,
                &backend,
                Some("parent-crash-run".into()),
                LaunchOrigin::Direct,
                Default::default(),
            )
            .await;
            wait_status(&parent_crash, |full| full.snapshot.state.is_done()).await;
            write(
                &parent_crash,
                &ClusterRunState::new(
                    l_parent_crash.reference.run_id.clone(),
                    vec![
                        ManagedChildStop {
                            path: child_keep.clone(),
                            action: ChildStopAction::Owned {
                                spawned_run_id: l_keep.reference.run_id.clone(),
                            },
                        },
                        ManagedChildStop {
                            path: child_owned_mismatch.clone(),
                            action: ChildStopAction::Always,
                        },
                    ],
                ),
            )
            .unwrap();
            std::fs::write(parent_crash.join("crash-now"), "").unwrap();
            wait_status(&parent_crash, |full| {
                full.live.is_none() && full.snapshot.state.is_exited()
            })
            .await;

            tokio::time::sleep(Duration::from_millis(150)).await;
            assert!(matches!(
                wait_status(&child_keep, |_| true).await.snapshot.state,
                State::Running { .. }
            ));
            assert!(matches!(
                wait_status(&child_owned_mismatch, |_| true)
                    .await
                    .snapshot
                    .state,
                State::Running { .. }
            ));

            // Clean up remaining live children.
            stop_workspace(&child_keep, &l_keep.reference.run_id).await;
            stop_workspace(&child_owned_mismatch, &l_owned_mismatch.reference.run_id).await;
            wait_status(&child_keep, |full| full.snapshot.state.is_exited()).await;
            wait_status(&child_owned_mismatch, |full| full.snapshot.state.is_exited()).await;
        }
    }
}
