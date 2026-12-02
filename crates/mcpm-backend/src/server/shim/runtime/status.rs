//! Full status projection and on-demand TCP listener observations.

use super::*;
use mcpm_lib::local::mc::server::{launch::network::TcpListeners, properties::RconEndpointConfig};

impl Runtime {
    pub(super) async fn full_status(&self) -> FullStatusSnapshot {
        let (snapshot, mut live) = {
            let shared = self.shared.lock().unwrap();
            let snapshot = self.snapshot_from(&shared);
            let live = LiveRuntimeStatus {
                listeners: self.listeners.load(Ordering::Relaxed),
                process: shared.machine.generation().map(|generation| {
                    let (planned_game_port, rcon_config) = generation.endpoints();
                    LiveProcessStatus {
                        pid: generation.pid(),
                        uptime_ms: generation.uptime_ms(Instant::now()),
                        planned_game_port,
                        rcon_config: rcon_config.clone(),
                        network: NetworkObservation::Unavailable,
                    }
                }),
            };
            (snapshot, live)
        };
        if let Some(process) = &mut live.process {
            process.network = tokio::time::timeout(
                self.shim_config.timeouts.network_inspect,
                observe_network(process),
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

async fn observe_network(process: &LiveProcessStatus) -> NetworkObservation {
    let Ok(Ok(listeners)) = tokio::task::spawn_blocking(TcpListeners::read).await else {
        return NetworkObservation::Unavailable;
    };
    let pid = process.pid;
    let rcon_listen = match &process.rcon_config {
        RconEndpointConfig::Configured { host, port, .. } => {
            match tokio::net::lookup_host((host.as_str(), *port)).await {
                Ok(targets) => Some(
                    listeners
                        .owned_matching(pid, &targets.collect::<Vec<_>>())
                        .collect(),
                ),
                Err(_) => None,
            }
        }
        RconEndpointConfig::Disabled | RconEndpointConfig::Invalid => None,
    };
    NetworkObservation::Observed {
        game_listen: process.planned_game_port.map_or_else(Vec::new, |planned| {
            listeners.owned_on_port(pid, planned.port.get()).collect()
        }),
        rcon_listen,
        java_listen: listeners.owned_by(pid).collect(),
    }
}
