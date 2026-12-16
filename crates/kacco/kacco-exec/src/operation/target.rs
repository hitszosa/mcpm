//! Transport-neutral target data shared by operation inputs and the execution service.

use serde::{Deserialize, Serialize};

/// An SSH command, optional remote daemon executable, and optional remote host identity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Connection {
    pub ssh: String,
    #[serde(default, alias = "mcpmd")]
    pub daemon: Option<String>,
    /// Application directory namespace forwarded to remote `kaccod serve --app-name`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_name: Option<String>,
    /// Caller-provided default HTTP User-Agent forwarded to remote `kaccod serve --user-agent`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
}

impl Connection {
    pub fn new(ssh: impl Into<String>, daemon: Option<String>) -> Self {
        Self {
            ssh: ssh.into(),
            daemon,
            app_name: None,
            user_agent: None,
        }
    }

    pub fn with_app_name(mut self, app_name: impl Into<String>) -> Self {
        self.app_name = Some(app_name.into());
        self
    }

    pub fn with_user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.user_agent = Some(user_agent.into());
        self
    }

    /// Stable endpoint key; operation paths deliberately do not participate.
    /// The default `"kacco"` namespace hashes identically whether omitted (`None`) or explicit.
    pub fn key(&self) -> anyhow::Result<String> {
        let normalized_app_name = self
            .app_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty() && *name != "kacco")
            .map(str::to_owned);
        let normalized_user_agent = self
            .user_agent
            .as_deref()
            .map(str::trim)
            .filter(|ua| !ua.is_empty())
            .map(str::to_owned);
        let canonical = Self {
            ssh: self.ssh.clone(),
            daemon: self.daemon.clone(),
            app_name: normalized_app_name,
            user_agent: normalized_user_agent,
        };
        let bytes = serde_json::to_vec(&canonical)?;
        Ok(blake3::hash(&bytes).to_hex()[..16].to_owned())
    }

    /// A redacted description suitable for state files and user-visible diagnostics.
    pub fn summary(&self) -> String {
        let mut chars = self.ssh.chars();
        let prefix: String = chars.by_ref().take(3).collect();
        format!("{prefix}***")
    }
}

/// Execution host selected from workspace registration or explicit connection arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Local,
    Remote(Connection),
}
