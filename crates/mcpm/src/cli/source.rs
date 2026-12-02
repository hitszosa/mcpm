//! Shared download-source selection and second-based timeout arguments.

use std::str::FromStr;

use anyhow::{Result, anyhow, ensure};
use clap::Args;
use mcpm_backend::config::DownloadOverrides;
use mcpm_lib::download::DownloadConfig;

#[derive(Args, Debug, Default)]
pub(crate) struct SourceArgs {
    /// Ordered download sources, comma-separated; overrides Host backend/download.toml when set.
    #[arg(
        long = "source",
        value_delimiter = ',',
        value_name = "SOURCE1,SOURCE2,..."
    )]
    sources: Option<Vec<String>>,
    /// Positive seconds: CONNECT or CONNECT:READ. With CONNECT alone, READ is three times CONNECT.
    #[arg(long = "source-timeout", value_name = "CONNECT[:READ]")]
    timeout: Option<SourceTimeout>,
}

impl SourceArgs {
    /// Explicit CLI overrides to layer on top of the Host's `backend/download.toml` and `mirrors.toml`.
    pub(crate) fn download_overrides(&self) -> Result<DownloadOverrides> {
        let sources = self.sources.as_ref().map(|values| {
            values
                .iter()
                .map(|value| value.trim().to_owned())
                .collect::<Vec<_>>()
        });
        if let Some(list) = &sources {
            ensure!(!list.is_empty(), "--source must not be empty");
        }
        let (connect_timeout_ms, read_timeout_ms) = match &self.timeout {
            Some(value) => (
                Some(
                    value
                        .connect
                        .checked_mul(1000)
                        .ok_or_else(|| anyhow!("connect timeout overflows milliseconds"))?,
                ),
                Some(
                    value
                        .read
                        .checked_mul(1000)
                        .ok_or_else(|| anyhow!("read timeout overflows milliseconds"))?,
                ),
            ),
            None => (None, None),
        };
        Ok(DownloadOverrides {
            sources,
            connect_timeout_ms,
            read_timeout_ms,
        })
    }

    /// Resolves a [`DownloadConfig`] for frontend-side requests (such as EULA preview).
    /// Local targets layer CLI overrides on top of local `backend/{download,mirrors}.toml`;
    /// remote targets stay isolated from local `backend/*.toml` and layer on defaults.
    pub(crate) fn download_config(&self, remote: bool) -> Result<DownloadConfig> {
        let overrides = self.download_overrides()?;
        if remote {
            mcpm_backend::config::BackendConfig::default().download_config(&overrides)
        } else {
            crate::config::load_local_backend()?.download_config(&overrides)
        }
    }
}

#[derive(Debug, Clone)]
struct SourceTimeout {
    connect: u64,
    read: u64,
}

impl FromStr for SourceTimeout {
    type Err = String;

    fn from_str(input: &str) -> std::result::Result<Self, Self::Err> {
        fn seconds(value: &str) -> Result<u64> {
            ensure!(
                !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()),
                "timeouts must be positive integer seconds"
            );
            let seconds = value.parse::<u64>()?;
            ensure!(seconds > 0, "timeouts must be positive integer seconds");
            Ok(seconds)
        }
        let parse = || -> Result<Self> {
            let (connect, read) = match input.split_once(':') {
                Some((connect, read)) => (seconds(connect)?, seconds(read)?),
                None => {
                    let connect = seconds(input)?;
                    (
                        connect,
                        connect
                            .checked_mul(3)
                            .ok_or_else(|| anyhow!("read timeout (3 * CONNECT) overflows"))?,
                    )
                }
            };
            Ok(Self { connect, read })
        };
        parse().map_err(|error| error.to_string())
    }
}

