//! Per-generation runtime configuration snapshot (`server.properties` + RCON for Minecraft
//! Server, or `velocity.toml` bind port for Velocity Node) and read-only first-boot port refresh.

use std::path::Path;

use anyhow::{Result, ensure};
use kacco_lib::local::{
    managed::process::ArgumentPort,
    mc::server::{
        launch::rcon,
        properties::{self, PortField, Properties, RconEndpointConfig},
    },
    node::velocity_toml,
};

use crate::operations::shim::{
    Communication, NodePortSource, PlannedPort, RuntimeProfile, ServerPortSource,
};

#[derive(Clone, Copy)]
pub(super) enum Startup {
    Initial,
    Restart,
}

#[derive(Clone, Copy)]
pub(super) enum ConfigurationTarget {
    Server {
        communication: Communication,
        startup: Startup,
    },
    Node,
}

#[derive(Debug, Clone)]
pub(super) enum GenerationEndpoints {
    Server {
        game_port: Option<PlannedPort<ServerPortSource>>,
        rcon_config: RconEndpointConfig,
    },
    Node {
        proxy_port: Option<PlannedPort<NodePortSource>>,
    },
}

impl GenerationEndpoints {
    pub(super) fn needs_port_refresh(&self, argument_port: ArgumentPort) -> bool {
        if argument_port != ArgumentPort::NotSpecified {
            return false;
        }
        match self {
            Self::Server { game_port, .. } => game_port.is_none(),
            Self::Node { proxy_port } => proxy_port.is_none(),
        }
    }

    pub(super) fn apply_refreshed_port(&mut self, refreshed: RefreshedPort) {
        match (self, refreshed) {
            (Self::Server { game_port, .. }, RefreshedPort::Server(port))
                if game_port.is_none() =>
            {
                *game_port = Some(port);
            }
            (Self::Node { proxy_port }, RefreshedPort::Node(port)) if proxy_port.is_none() => {
                *proxy_port = Some(port);
            }
            _ => {}
        }
    }

    /// Re-reads only a missing config-file port when no launch-argument port was specified.
    ///
    /// Never overrides [`ArgumentPort::Specified`], never guesses when [`ArgumentPort::Unknown`],
    /// and never mutates `rcon_config` mid-generation.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn refresh_missing_port(&mut self, directory: &Path, argument_port: ArgumentPort) {
        if !self.needs_port_refresh(argument_port) {
            return;
        }
        let profile = match self {
            Self::Server { .. } => RuntimeProfile::MinecraftServer,
            Self::Node { .. } => RuntimeProfile::Velocity,
        };
        if let Some(refreshed) = read_configured_port(profile, directory) {
            self.apply_refreshed_port(refreshed);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RefreshedPort {
    Server(PlannedPort<ServerPortSource>),
    Node(PlannedPort<NodePortSource>),
}

/// Read-only probe for a first-boot config-file port (`server.properties` or `velocity.toml`).
pub(super) fn read_configured_port(
    profile: RuntimeProfile,
    directory: &Path,
) -> Option<RefreshedPort> {
    match profile {
        RuntimeProfile::MinecraftServer => read_server_port(directory).map(RefreshedPort::Server),
        RuntimeProfile::Velocity => read_node_port(directory).map(RefreshedPort::Node),
    }
}

pub(super) enum GenerationConfiguration {
    Server {
        endpoints: GenerationEndpoints,
        rcon_settings: Option<rcon::Settings>,
        configuration_error: Option<String>,
    },
    Node {
        endpoints: GenerationEndpoints,
    },
}

impl GenerationConfiguration {
    pub(super) fn read(
        target: ConfigurationTarget,
        directory: &Path,
        argument_port: ArgumentPort,
    ) -> Result<Self> {
        match target {
            ConfigurationTarget::Server {
                communication,
                startup,
            } => read_server(directory, argument_port, communication, startup),
            ConfigurationTarget::Node => Ok(read_node(directory, argument_port)),
        }
    }
}

fn read_node(directory: &Path, argument_port: ArgumentPort) -> GenerationConfiguration {
    let proxy_port = match argument_port {
        ArgumentPort::Specified(port) => Some(PlannedPort {
            port,
            source: NodePortSource::Argument,
        }),
        ArgumentPort::NotSpecified => read_node_port(directory),
        ArgumentPort::Unknown => None,
    };
    GenerationConfiguration::Node {
        endpoints: GenerationEndpoints::Node { proxy_port },
    }
}

fn read_server(
    directory: &Path,
    argument_port: ArgumentPort,
    communication: Communication,
    startup: Startup,
) -> Result<GenerationConfiguration> {
    // Select server-port only when there is no argument-side answer.
    let mut combined;
    let keys = match argument_port {
        ArgumentPort::NotSpecified => {
            combined = ["server-port"; properties::RCON_KEYS.len() + 1];
            combined[1..].copy_from_slice(properties::RCON_KEYS);
            &combined
        }
        _ => properties::RCON_KEYS,
    };
    let document = properties::properties_path_in_working_directory(directory)
        .and_then(|path| Properties::read_selected(&path, keys));
    let game_port = match argument_port {
        ArgumentPort::Specified(port) => Some(PlannedPort {
            port,
            source: ServerPortSource::Argument,
        }),
        ArgumentPort::NotSpecified => document
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
            .and_then(extract_server_port),
        ArgumentPort::Unknown => None,
    };
    let rcon_config = match &document {
        Ok(Some(properties)) => properties.rcon().endpoint_config(),
        Ok(None) => RconEndpointConfig::Disabled,
        Err(_) => RconEndpointConfig::Invalid,
    };
    let endpoints = GenerationEndpoints::Server {
        game_port,
        rcon_config,
    };
    if communication == Communication::Stdin {
        return Ok(GenerationConfiguration::Server {
            endpoints,
            rcon_settings: None,
            configuration_error: None,
        });
    }
    let settings = document.and_then(|document| {
        document
            .as_ref()
            .map(rcon::Settings::from_properties)
            .transpose()
            .map(Option::flatten)
    });
    let strict = communication == Communication::Rcon && matches!(startup, Startup::Initial);
    let (rcon_settings, configuration_error) = match settings {
        Ok(settings) => (settings, None),
        Err(error) if strict => return Err(error),
        Err(error) => (
            None,
            Some(format!(
                "RCON configuration unavailable; using stdin: {error:#}"
            )),
        ),
    };
    ensure!(
        !strict || rcon_settings.is_some(),
        "rcon mode requires enabled RCON and credentials in Minecraft properties"
    );
    Ok(GenerationConfiguration::Server {
        endpoints,
        rcon_settings,
        configuration_error,
    })
}

fn read_node_port(directory: &Path) -> Option<PlannedPort<NodePortSource>> {
    velocity_toml::read_bind_port(directory).map(|port| PlannedPort {
        port,
        source: NodePortSource::VelocityToml,
    })
}

fn read_server_port(directory: &Path) -> Option<PlannedPort<ServerPortSource>> {
    let document = properties::properties_path_in_working_directory(directory)
        .and_then(|path| Properties::read_selected(&path, &["server-port"]))
        .ok()
        .flatten()?;
    extract_server_port(&document)
}

fn extract_server_port(properties: &Properties) -> Option<PlannedPort<ServerPortSource>> {
    match properties.server_port().ok()? {
        PortField::Valid(port) => Some(PlannedPort {
            port,
            source: ServerPortSource::Properties,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, num::NonZeroU16};

    use super::*;

    struct LoadedServer {
        game_port: Option<PlannedPort<ServerPortSource>>,
        rcon_config: RconEndpointConfig,
        rcon_settings: Option<rcon::Settings>,
        configuration_error: Option<String>,
    }

    fn load_server(
        root: &Path,
        argument: ArgumentPort,
        communication: Communication,
        startup: Startup,
    ) -> Result<LoadedServer> {
        let config = GenerationConfiguration::read(
            ConfigurationTarget::Server {
                communication,
                startup,
            },
            root,
            argument,
        )?;
        let GenerationConfiguration::Server {
            endpoints:
                GenerationEndpoints::Server {
                    game_port,
                    rcon_config,
                },
            rcon_settings,
            configuration_error,
        } = config
        else {
            panic!("expected Server generation configuration");
        };
        Ok(LoadedServer {
            game_port,
            rcon_config,
            rcon_settings,
            configuration_error,
        })
    }

    fn load_node(root: &Path, argument: ArgumentPort) -> Result<GenerationEndpoints> {
        let config = GenerationConfiguration::read(ConfigurationTarget::Node, root, argument)?;
        let GenerationConfiguration::Node { endpoints } = config else {
            panic!("expected Node generation configuration");
        };
        Ok(endpoints)
    }

    #[test]
    fn node_reads_velocity_toml_bind_port_and_respects_argument_precedence() -> Result<()> {
        let root = tempfile::tempdir()?;
        // Absent velocity.toml yields no guessed port.
        let GenerationEndpoints::Node { proxy_port } =
            load_node(root.path(), ArgumentPort::NotSpecified)?
        else {
            panic!("expected Node endpoints");
        };
        assert!(proxy_port.is_none());

        // velocity.toml bind port is read when argument port is not specified.
        fs::write(root.path().join("velocity.toml"), "bind = \"[::]:25577\"\n")?;
        let GenerationEndpoints::Node { proxy_port } =
            load_node(root.path(), ArgumentPort::NotSpecified)?
        else {
            panic!("expected Node endpoints");
        };
        assert_eq!(
            proxy_port,
            Some(PlannedPort {
                port: NonZeroU16::new(25577).unwrap(),
                source: NodePortSource::VelocityToml,
            })
        );

        // Argument port overrides velocity.toml.
        let GenerationEndpoints::Node { proxy_port } = load_node(
            root.path(),
            ArgumentPort::Specified(NonZeroU16::new(25599).unwrap()),
        )?
        else {
            panic!("expected Node endpoints");
        };
        assert_eq!(
            proxy_port,
            Some(PlannedPort {
                port: NonZeroU16::new(25599).unwrap(),
                source: NodePortSource::Argument,
            })
        );
        Ok(())
    }

    #[test]
    fn first_boot_lazy_port_refresh_fills_missing_ports_without_overriding_arguments_or_rcon()
    -> Result<()> {
        // Node: velocity.toml missing at spawn -> written later -> populated on refresh.
        let node_dir = tempfile::tempdir()?;
        let mut node_endpoints = load_node(node_dir.path(), ArgumentPort::NotSpecified)?;
        assert!(matches!(
            node_endpoints,
            GenerationEndpoints::Node { proxy_port: None }
        ));
        fs::write(
            node_dir.path().join("velocity.toml"),
            "bind = \"[::]:25565\"\n",
        )?;
        // Fail-closed ArgumentPort::Unknown must stay None even when velocity.toml exists.
        node_endpoints.refresh_missing_port(node_dir.path(), ArgumentPort::Unknown);
        assert!(matches!(
            node_endpoints,
            GenerationEndpoints::Node { proxy_port: None }
        ));
        // ArgumentPort::NotSpecified refreshes from velocity.toml.
        node_endpoints.refresh_missing_port(node_dir.path(), ArgumentPort::NotSpecified);
        assert!(matches!(
            node_endpoints,
            GenerationEndpoints::Node {
                proxy_port: Some(PlannedPort {
                    port,
                    source: NodePortSource::VelocityToml,
                }),
            } if port.get() == 25565
        ));
        // Subsequent edits do not mutate an already-populated generation port.
        fs::write(
            node_dir.path().join("velocity.toml"),
            "bind = \"[::]:25599\"\n",
        )?;
        node_endpoints.refresh_missing_port(node_dir.path(), ArgumentPort::NotSpecified);
        assert!(matches!(
            node_endpoints,
            GenerationEndpoints::Node {
                proxy_port: Some(PlannedPort {
                    port,
                    source: NodePortSource::VelocityToml,
                }),
            } if port.get() == 25565
        ));

        // Server: server.properties missing at spawn -> written later -> refreshes only game_port,
        // never mutating rcon_config mid-generation.
        let server_dir = tempfile::tempdir()?;
        let GenerationConfiguration::Server {
            mut endpoints, ..
        } = GenerationConfiguration::read(
            ConfigurationTarget::Server {
                communication: Communication::Auto,
                startup: Startup::Initial,
            },
            server_dir.path(),
            ArgumentPort::NotSpecified,
        )?
        else {
            panic!("expected Server configuration");
        };
        assert!(matches!(
            endpoints,
            GenerationEndpoints::Server {
                game_port: None,
                rcon_config: RconEndpointConfig::Disabled,
            }
        ));
        fs::write(
            server_dir.path().join("server.properties"),
            "server-port=25568\nenable-rcon=true\nrcon.password=secret\n",
        )?;
        endpoints.refresh_missing_port(server_dir.path(), ArgumentPort::NotSpecified);
        assert!(matches!(
            endpoints,
            GenerationEndpoints::Server {
                game_port: Some(PlannedPort {
                    port,
                    source: ServerPortSource::Properties,
                }),
                rcon_config: RconEndpointConfig::Disabled,
            } if port.get() == 25568
        ));
        Ok(())
    }

    #[test]
    fn argument_precedence_and_no_guessed_port() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("server.properties");

        fs::write(&path, "server-port=0\n")?;
        let zero = load_server(
            root.path(),
            ArgumentPort::NotSpecified,
            Communication::Stdin,
            Startup::Initial,
        )?;
        assert!(zero.game_port.is_none());

        fs::write(&path, "server-port=\\uZZZZ\n")?;
        let explicit = load_server(
            root.path(),
            ArgumentPort::Specified(NonZeroU16::new(25566).unwrap()),
            Communication::Stdin,
            Startup::Initial,
        )?;
        assert!(matches!(
            explicit.game_port,
            Some(PlannedPort {
                port,
                source: ServerPortSource::Argument
            }) if port.get() == 25566
        ));

        fs::write(&path, "server-port=25567\n")?;
        let configured = load_server(
            root.path(),
            ArgumentPort::NotSpecified,
            Communication::Stdin,
            Startup::Initial,
        )?;
        assert!(matches!(
            configured.game_port,
            Some(PlannedPort {
                port,
                source: ServerPortSource::Properties
            }) if port.get() == 25567
        ));
        let ambiguous = load_server(
            root.path(),
            ArgumentPort::Unknown,
            Communication::Stdin,
            Startup::Initial,
        )?;
        assert!(ambiguous.game_port.is_none());
        Ok(())
    }

    #[test]
    fn missing_and_unreadable_properties_obey_mode() -> Result<()> {
        let root = tempfile::tempdir()?;
        let missing = load_server(
            root.path(),
            ArgumentPort::NotSpecified,
            Communication::Auto,
            Startup::Initial,
        )?;
        assert!(matches!(missing.rcon_config, RconEndpointConfig::Disabled));
        assert!(missing.game_port.is_none());
        assert!(missing.rcon_settings.is_none());
        assert!(missing.configuration_error.is_none());
        let error = load_server(
            root.path(),
            ArgumentPort::Unknown,
            Communication::Rcon,
            Startup::Initial,
        )
        .err()
        .unwrap();
        assert_eq!(
            error.to_string(),
            "rcon mode requires enabled RCON and credentials in Minecraft properties"
        );
        fs::create_dir(root.path().join("server.properties"))?;
        assert!(
            load_server(
                root.path(),
                ArgumentPort::Unknown,
                Communication::Rcon,
                Startup::Initial
            )
            .is_err()
        );
        for mode in [
            Communication::Auto,
            Communication::Rcon,
            Communication::Stdin,
        ] {
            let config = load_server(
                root.path(),
                ArgumentPort::Unknown,
                mode,
                Startup::Restart,
            )?;
            assert!(matches!(config.rcon_config, RconEndpointConfig::Invalid));
            assert!(config.rcon_settings.is_none());
            assert_eq!(
                config.configuration_error.is_some(),
                mode != Communication::Stdin
            );
        }
        Ok(())
    }

    #[test]
    fn refreshes_ports_and_rcon_settings_across_restarts() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("server.properties");
        for (startup, port) in [(Startup::Initial, 25575), (Startup::Restart, 25576)] {
            fs::write(
                &path,
                format!(
                    "server-port={}\nenable-rcon=true\nrcon.port={port}\nrcon.password=private-secret\n",
                    port + 1
                ),
            )?;
            for mode in [
                Communication::Auto,
                Communication::Rcon,
                Communication::Stdin,
            ] {
                let config =
                    load_server(root.path(), ArgumentPort::NotSpecified, mode, startup)?;
                assert!(matches!(
                    config.game_port,
                    Some(PlannedPort {
                        port: actual,
                        source: ServerPortSource::Properties
                    }) if actual.get() == port + 1
                ));
                assert!(matches!(
                    &config.rcon_config,
                    RconEndpointConfig::Configured {
                        port: actual,
                        default_port: false,
                        ..
                    } if *actual == port
                ));
                assert_eq!(config.rcon_settings.is_some(), mode != Communication::Stdin);
                assert!(config.configuration_error.is_none());
            }
        }
        fs::write(
            &path,
            "enable-rcon=true\nrcon.password=private-secret\nrcon.port=0\n",
        )?;
        for mode in [
            Communication::Auto,
            Communication::Rcon,
            Communication::Stdin,
        ] {
            let config = load_server(
                root.path(),
                ArgumentPort::Unknown,
                mode,
                Startup::Restart,
            )?;
            assert!(matches!(config.rcon_config, RconEndpointConfig::Invalid));
            assert!(config.rcon_settings.is_none());
            if mode == Communication::Stdin {
                assert!(config.configuration_error.is_none());
            } else {
                let diagnostic = config.configuration_error.unwrap();
                assert!(diagnostic.starts_with("RCON configuration unavailable; using stdin: "));
                assert!(!diagnostic.contains("private-secret"));
            }
        }
        Ok(())
    }
}
