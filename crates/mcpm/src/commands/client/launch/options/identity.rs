//! CLI player identity options and redacted debug formatting.

use clap::Args;
use kacco_lib::{local::mc::client::launch::Identity, secret::Secret};
use kacco_rich::rich;

use crate::help;

#[derive(Args)]
#[command(next_help_heading = "Identity")]
pub(super) struct IdentityArgs {
    #[arg(
        long,
        help = help::inline(&rich!(
            "Player name (default: [Player](primary) from `client.toml`); uses offline identity unless `--access-token` is supplied"
        ))
    )]
    username: Option<String>,
    /// Override the offline UUID, or supply the online account UUID.
    #[arg(long)]
    uuid: Option<String>,
    #[arg(
        long,
        env = "MCPM_ACCESS_TOKEN",
        hide_env_values = true,
        requires = "uuid",
        help = help::inline(&rich!(
            "Online access token (also read from `MCPM_ACCESS_TOKEN`); requires `--uuid` and switches user type to `msa`"
        ))
    )]
    access_token: Option<String>,
    #[arg(
        long,
        help = help::inline(&rich!(
            "Override `legacy` (offline) or `msa` (online) user type"
        ))
    )]
    user_type: Option<String>,
    #[arg(
        long,
        requires = "access_token",
        help = help::inline(&rich!(
            "Xbox user identifier; requires `--access-token`"
        ))
    )]
    xuid: Option<String>,
    #[arg(
        long,
        requires = "access_token",
        help = help::inline(&rich!(
            "Authentication client identifier; requires `--access-token`"
        ))
    )]
    client_id: Option<String>,
}

impl std::fmt::Debug for IdentityArgs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IdentityArgs")
            .field("username", &self.username)
            .field("uuid", &self.uuid)
            .field(
                "access_token",
                &self.access_token.as_ref().map(|_| "[REDACTED]"),
            )
            .field("user_type", &self.user_type)
            .field("xuid", &self.xuid.as_ref().map(|_| "[REDACTED]"))
            .field("client_id", &self.client_id.as_ref().map(|_| "[REDACTED]"))
            .finish()
    }
}

impl IdentityArgs {
    pub(super) fn build(&self) -> Identity {
        let username = self
            .username
            .as_deref()
            .unwrap_or(&crate::config::get().client.launch.username);
        let mut identity = Identity::offline(username);
        if let Some(uuid) = &self.uuid {
            identity.uuid = uuid.clone();
        }
        if let Some(token) = &self.access_token {
            identity.access_token = Secret::new(token);
            identity.user_type = "msa".into();
        }
        if let Some(kind) = &self.user_type {
            identity.user_type = kind.clone();
        }
        identity.xuid = self.xuid.clone();
        identity.client_id = self.client_id.clone();
        identity
    }
}
