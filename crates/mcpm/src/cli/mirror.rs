//! Shared mirror-order and second-based network timeout CLI arguments.

use std::str::FromStr;

use anyhow::{Result, anyhow, ensure};
use clap::Args;
use mcpm_backend::config::MirrorOverrides;

/// Per-invocation mirror routing and timeout overrides layered on top of Host `backend/download.toml`.
#[derive(Args, Debug, Default, Clone)]
pub(crate) struct MirrorArgs {
    /// Ordered mirrors/sources, comma-separated; replaces Host backend/download.toml when set.
    #[arg(
        long = "mirrors",
        value_delimiter = ',',
        value_name = "MIRROR1,MIRROR2,...",
        help_heading = "Mirror options"
    )]
    mirrors: Option<Vec<String>>,
    /// Positive seconds: CONNECT or CONNECT:READ. With CONNECT alone, READ is three times CONNECT.
    #[arg(
        long = "mirror-timeout",
        value_name = "CONNECT[:READ]",
        help_heading = "Mirror options"
    )]
    timeout: Option<MirrorTimeout>,
}

impl MirrorArgs {
    /// Converts explicit CLI flags into pure [`MirrorOverrides`] data for Host execution.
    pub(crate) fn mirror_overrides(&self) -> Result<MirrorOverrides> {
        let mirrors = self.mirrors.as_ref().map(|values| {
            values
                .iter()
                .map(|value| value.trim().to_owned())
                .collect::<Vec<_>>()
        });
        if let Some(list) = &mirrors {
            ensure!(!list.is_empty(), "--mirrors must not be empty");
            ensure!(
                list.iter().all(|item| !item.is_empty()),
                "--mirrors entries must not be empty"
            );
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
        Ok(MirrorOverrides {
            mirrors,
            connect_timeout_ms,
            read_timeout_ms,
        })
    }
}

#[derive(Debug, Clone)]
struct MirrorTimeout {
    connect: u64,
    read: u64,
}

impl FromStr for MirrorTimeout {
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
