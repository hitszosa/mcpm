//! Full status projection and on-demand TCP listener observations.

use super::*;
use kacco_lib::local::mc::server::{
    launch::{ProcessTree, network::TcpListeners},
    properties::RconEndpointConfig,
};

impl Runtime {
    pub(super) async fn full_status(&self) -> FullStatusSnapshot {
        let (snapshot, mut live, process_tree) = {
            let shared = self.shared.lock().unwrap();
            let snapshot = self.snapshot_from(&shared);
            let mut process_tree = None;
            let live = LiveRuntimeStatus {
                listeners: self.listeners.load(Ordering::Relaxed),
                process: shared.machine.generation().map(|generation| {
                    let (planned_game_port, rcon_config) = generation.endpoints();
                    let tree = generation.process().clone();
                    let pid = tree.root_pid();
                    process_tree = Some(tree);
                    LiveProcessStatus {
                        pid,
                        uptime_ms: generation.uptime_ms(Instant::now()),
                        planned_game_port,
                        rcon_config: rcon_config.clone(),
                        network: NetworkObservation::Unavailable,
                    }
                }),
            };
            (snapshot, live, process_tree)
        };
        if let (Some(process), Some(tree)) = (&mut live.process, process_tree) {
            process.network = tokio::time::timeout(
                self.shim_config.timeouts.network_inspect,
                observe_network(process, tree),
            )
            .await
            .unwrap_or(NetworkObservation::Unavailable);
        }
        FullStatusSnapshot {
            snapshot,
            live: Some(live),
        }
    }
}

async fn observe_network(process: &LiveProcessStatus, tree: ProcessTree) -> NetworkObservation {
    let rcon_targets = match &process.rcon_config {
        RconEndpointConfig::Configured { host, port, .. } => {
            tokio::net::lookup_host((host.as_str(), *port))
                .await
                .ok()
                .map(|targets| targets.collect::<Vec<_>>())
        }
        RconEndpointConfig::Disabled | RconEndpointConfig::Invalid => None,
    };
    let planned_game_port = process.planned_game_port.map(|planned| planned.port.get());
    tokio::task::spawn_blocking(move || {
        let Ok(listeners) = TcpListeners::read() else {
            return NetworkObservation::Unavailable;
        };
        let Ok(ownership) = tree.snapshot() else {
            return NetworkObservation::Unavailable;
        };
        let is_owned = |pid| ownership.contains(pid);
        NetworkObservation::Observed {
            game_listen: planned_game_port.map_or_else(Vec::new, |port| {
                listeners.owned_on_port(port, is_owned).collect()
            }),
            rcon_listen: rcon_targets
                .as_deref()
                .map(|targets| listeners.owned_matching(targets, is_owned).collect()),
            java_listen: listeners.owned_by(is_owned).collect(),
        }
    })
    .await
    .unwrap_or(NetworkObservation::Unavailable)
}
