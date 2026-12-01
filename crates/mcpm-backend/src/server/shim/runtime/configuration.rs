//! Per-generation properties snapshot and communication selection, without credential diagnostics.

use super::state::{PlannedGamePort, PlannedPortSource};
use crate::operations::server::shim::Communication;
use anyhow::{Result, ensure};
use mcpm_lib::local::mc::server::{
    config::ArgumentPort,
    launch::rcon,
    properties::{self, PortField, Properties, RconEndpointConfig},
};
use std::path::Path;

#[derive(Clone, Copy)]
pub(super) enum Startup {
    Initial,
    Restart,
}

pub(super) struct GenerationConfiguration {
    pub(super) planned_game_port: PlannedGamePort,
    pub(super) rcon_config: RconEndpointConfig,
    pub(super) rcon_settings: Option<rcon::Settings>,
    pub(super) configuration_error: Option<String>,
}

impl GenerationConfiguration {
    pub(super) fn read(
        directory: &Path,
        argument_port: ArgumentPort,
        communication: Communication,
        startup: Startup,
    ) -> Result<Self> {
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
        let planned_game_port = match argument_port {
            ArgumentPort::Specified(port) => PlannedGamePort::Known {
                port,
                source: PlannedPortSource::Argument,
            },
            ArgumentPort::NotSpecified => match document
                .as_ref()
                .ok()
                .and_then(Option::as_ref)
                .and_then(|properties| properties.server_port().ok())
            {
                Some(PortField::Valid(port)) => PlannedGamePort::Known {
                    port,
                    source: PlannedPortSource::Properties,
                },
                _ => PlannedGamePort::Unknown,
            },
            ArgumentPort::Unknown => PlannedGamePort::Unknown,
        };
        let rcon_config = match &document {
            Ok(Some(properties)) => properties.rcon().endpoint_config(),
            Ok(None) => RconEndpointConfig::Disabled,
            Err(_) => RconEndpointConfig::Invalid,
        };
        if communication == Communication::Stdin {
            return Ok(Self {
                planned_game_port,
                rcon_config,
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
        Ok(Self {
            planned_game_port,
            rcon_config,
            rcon_settings,
            configuration_error,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, num::NonZeroU16};

    fn load(
        root: &Path,
        argument: ArgumentPort,
        mode: Communication,
        startup: Startup,
    ) -> Result<GenerationConfiguration> {
        GenerationConfiguration::read(root, argument, mode, startup)
    }

    #[test]
    fn argument_precedence_and_no_guessed_port() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("server.properties");

        fs::write(&path, "server-port=0\n")?;
        let zero = load(
            root.path(),
            ArgumentPort::NotSpecified,
            Communication::Stdin,
            Startup::Initial,
        )?;
        assert!(matches!(zero.planned_game_port, PlannedGamePort::Unknown));

        fs::write(&path, "server-port=\\uZZZZ\n")?;
        let explicit = load(
            root.path(),
            ArgumentPort::Specified(NonZeroU16::new(25566).unwrap()),
            Communication::Stdin,
            Startup::Initial,
        )?;
        assert!(
            matches!(explicit.planned_game_port, PlannedGamePort::Known { port, source: PlannedPortSource::Argument } if port.get() == 25566)
        );

        fs::write(&path, "server-port=25567\n")?;
        let configured = load(
            root.path(),
            ArgumentPort::NotSpecified,
            Communication::Stdin,
            Startup::Initial,
        )?;
        assert!(
            matches!(configured.planned_game_port, PlannedGamePort::Known { port, source: PlannedPortSource::Properties } if port.get() == 25567)
        );
        let ambiguous = load(
            root.path(),
            ArgumentPort::Unknown,
            Communication::Stdin,
            Startup::Initial,
        )?;
        assert!(matches!(
            ambiguous.planned_game_port,
            PlannedGamePort::Unknown
        ));
        Ok(())
    }

    #[test]
    fn missing_and_unreadable_properties_obey_mode() -> Result<()> {
        let root = tempfile::tempdir()?;
        let missing = load(
            root.path(),
            ArgumentPort::NotSpecified,
            Communication::Auto,
            Startup::Initial,
        )?;
        assert!(matches!(missing.rcon_config, RconEndpointConfig::Disabled));
        assert!(matches!(
            missing.planned_game_port,
            PlannedGamePort::Unknown
        ));
        assert!(missing.rcon_settings.is_none());
        assert!(missing.configuration_error.is_none());
        let error = load(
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
        // A directory is deterministically unreadable as a properties file, even as root.
        fs::create_dir(root.path().join("server.properties"))?;
        assert!(
            load(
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
            let config = load(root.path(), ArgumentPort::Unknown, mode, Startup::Restart)?;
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
                let config = load(root.path(), ArgumentPort::NotSpecified, mode, startup)?;
                assert!(
                    matches!(config.planned_game_port, PlannedGamePort::Known { port: actual, source: PlannedPortSource::Properties } if actual.get() == port + 1)
                );
                assert!(
                    matches!(&config.rcon_config, RconEndpointConfig::Configured { port: actual, default_port: false, .. } if *actual == port)
                );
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
            let config = load(root.path(), ArgumentPort::Unknown, mode, Startup::Restart)?;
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
