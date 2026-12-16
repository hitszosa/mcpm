//! Full status projection, lazy first-boot port refresh, and typed on-demand TCP listener
//! observations.

use kacco_lib::local::{
    managed::process::{ProcessTree, network::TcpListeners},
    mc::server::properties::RconEndpointConfig,
};

use super::{configuration::GenerationEndpoints, *};

impl Runtime {
    pub(super) async fn full_status(&self) -> FullStatusSnapshot {
        let refresh_target = {
            let shared = self.shared.lock().unwrap();
            shared.machine.generation().and_then(|generation| {
                generation
                    .endpoints()
                    .needs_port_refresh(self.argument_port)
                    .then_some(generation.id())
            })
        };
        if let Some(generation_id) = refresh_target {
            let profile = self.mode.profile();
            let directory = self.working_dir.clone();
            if let Ok(Some(refreshed)) = tokio::task::spawn_blocking(move || {
                configuration::read_configured_port(profile, &directory)
            })
            .await
            {
                let mut shared = self.shared.lock().unwrap();
                if let Some(generation) = shared.machine.generation_mut()
                    && generation.id() == generation_id
                {
                    generation.endpoints_mut().apply_refreshed_port(refreshed);
                }
            }
        }

        let (snapshot, listeners, live_process) = {
            let shared = self.shared.lock().unwrap();
            let snapshot = self.snapshot_from(&shared);
            let listeners = self.listeners.load(Ordering::Relaxed);
            let live_process = shared.machine.generation().map(|generation| {
                let tree = generation.process().clone();
                let pid = tree.root_pid();
                let uptime_ms = generation.uptime_ms(Instant::now());
                let endpoints = generation.endpoints().clone();
                (pid, uptime_ms, endpoints, tree)
            });
            (snapshot, listeners, live_process)
        };

        let process = match live_process {
            Some((pid, uptime_ms, endpoints, tree)) => {
                let live_endpoints = tokio::time::timeout(
                    self.shim_config.timeouts.network_inspect,
                    observe_endpoints(&endpoints, tree),
                )
                .await
                .unwrap_or_else(|_| unavailable_endpoints(&endpoints));
                Some(LiveProcessStatus {
                    pid,
                    uptime_ms,
                    endpoints: live_endpoints,
                })
            }
            None => None,
        };

        FullStatusSnapshot {
            snapshot,
            live: Some(LiveRuntimeStatus { listeners, process }),
        }
    }
}

fn unavailable_endpoints(endpoints: &GenerationEndpoints) -> LiveEndpoints {
    match endpoints {
        GenerationEndpoints::Server {
            game_port,
            rcon_config,
        } => LiveEndpoints::Server {
            game_port: *game_port,
            rcon_config: rcon_config.clone(),
            network: NetworkStatus::Unavailable,
        },
        GenerationEndpoints::Node { proxy_port } => LiveEndpoints::Node {
            proxy_port: *proxy_port,
            network: NetworkStatus::Unavailable,
        },
    }
}

async fn observe_endpoints(endpoints: &GenerationEndpoints, tree: ProcessTree) -> LiveEndpoints {
    match endpoints {
        GenerationEndpoints::Server {
            game_port,
            rcon_config,
        } => {
            let rcon_targets = match rcon_config {
                RconEndpointConfig::Configured { host, port, .. } => {
                    tokio::net::lookup_host((host.as_str(), *port))
                        .await
                        .ok()
                        .map(|targets| targets.collect::<Vec<_>>())
                }
                RconEndpointConfig::Disabled | RconEndpointConfig::Invalid => None,
            };
            let planned_port = game_port.map(|planned| planned.port.get());
            let network = tokio::task::spawn_blocking(move || {
                let Ok(listeners) = TcpListeners::read() else {
                    return NetworkStatus::Unavailable;
                };
                let Ok(ownership) = tree.snapshot() else {
                    return NetworkStatus::Unavailable;
                };
                let is_owned = |pid| ownership.contains(pid);
                NetworkStatus::Observed {
                    endpoints: ServerObservedEndpoints {
                        game_listen: planned_port.map_or_else(Vec::new, |port| {
                            listeners.owned_on_port(port, is_owned).collect()
                        }),
                        rcon_listen: rcon_targets
                            .as_deref()
                            .map(|targets| listeners.owned_matching(targets, is_owned).collect()),
                    },
                    java_listen: listeners.owned_by(is_owned).collect(),
                }
            })
            .await
            .unwrap_or(NetworkStatus::Unavailable);
            LiveEndpoints::Server {
                game_port: *game_port,
                rcon_config: rcon_config.clone(),
                network,
            }
        }
        GenerationEndpoints::Node { proxy_port } => {
            let planned_port = proxy_port.map(|planned| planned.port.get());
            let network = tokio::task::spawn_blocking(move || {
                let Ok(listeners) = TcpListeners::read() else {
                    return NetworkStatus::Unavailable;
                };
                let Ok(ownership) = tree.snapshot() else {
                    return NetworkStatus::Unavailable;
                };
                let is_owned = |pid| ownership.contains(pid);
                NetworkStatus::Observed {
                    endpoints: NodeObservedEndpoints {
                        proxy_listen: planned_port.map_or_else(Vec::new, |port| {
                            listeners.owned_on_port(port, is_owned).collect()
                        }),
                    },
                    java_listen: listeners.owned_by(is_owned).collect(),
                }
            })
            .await
            .unwrap_or(NetworkStatus::Unavailable);
            LiveEndpoints::Node {
                proxy_port: *proxy_port,
                network,
            }
        }
    }
}
