//! Single outbound HTTP exit shared by downloads and remote Mod APIs.
//!
//! Owns the sole [`reqwest::Client`] instance in `kacco-lib`, enforces hard privacy isolation
//! for sensitive headers on non-direct mirrors, emits per-instance mirror attribution notices,
//! and provides shared URL validation and attempt-error aggregation.

use std::{
    collections::HashSet,
    fmt,
    sync::{Arc, Mutex},
};

use anyhow::{Context, Result, anyhow, ensure};
use kacco_exec::error::CombinedError;
use reqwest::{
    Client, Method, Response,
    header::{HeaderName, HeaderValue, USER_AGENT},
};
use serde::Serialize;
use thiserror::Error;
use url::Url;

use super::{DownloadOptions, DownloadSource, StaticForwarding};

/// Attribution notice emitted the first time a mirror with a copyright declaration is contacted.
#[derive(Debug, Clone, Copy)]
pub struct MirrorUsage<'a> {
    pub source_id: &'a str,
    pub display_name: Option<&'a str>,
    pub copyright: &'a kacco_rich::Rich,
}

/// Callback invoked at most once per mirror ID on a [`MirrorHttp`] instance when that mirror is hit.
pub type MirrorObserver = Arc<dyn Fn(MirrorUsage<'_>) + Send + Sync>;

/// Outbound HTTP request routed through [`MirrorHttp::send`].
pub struct OutboundRequest<'a, Q: Serialize + ?Sized = (), B: Serialize + ?Sized = ()> {
    pub method: Method,
    pub url: &'a Url,
    pub query: Option<&'a Q>,
    pub json_body: Option<&'a B>,
    pub headers: &'a [(HeaderName, HeaderValue)],
    pub sensitive_headers: &'a [(HeaderName, HeaderValue)],
}

impl<'a> OutboundRequest<'a, (), ()> {
    /// Constructs a plain `GET` request without query parameters, JSON body, or custom headers.
    pub fn get(url: &'a Url) -> Self {
        Self {
            method: Method::GET,
            url,
            query: None,
            json_body: None,
            headers: &[],
            sensitive_headers: &[],
        }
    }
}

/// Raised when building an outbound HTTP client without an explicit `User-Agent`.
#[derive(Debug, Error)]
#[error("HTTP User-Agent is not specified")]
pub struct UserAgentNotSpecified;

/// Single outbound HTTP dispatcher enforcing mirror attribution and sensitive-header isolation.
pub struct MirrorHttp {
    client: Client,
    user_agent: Option<String>,
    observer: Option<MirrorObserver>,
    notified_sources: Mutex<HashSet<String>>,
}

impl fmt::Debug for MirrorHttp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MirrorHttp")
            .field("user_agent", &self.user_agent)
            .field("has_observer", &self.observer.is_some())
            .finish()
    }
}

impl MirrorHttp {
    /// Builds a new HTTP dispatcher using validated timeout limits and a required non-empty User-Agent.
    pub fn new(
        options: DownloadOptions,
        user_agent: Option<&str>,
        observer: Option<MirrorObserver>,
    ) -> Result<Self> {
        options.validate()?;
        let ua = user_agent
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or(UserAgentNotSpecified)?;
        let client = Client::builder()
            .connect_timeout(options.connect_timeout)
            .read_timeout(options.read_timeout)
            .user_agent(ua)
            .build()
            .context("failed to build download HTTP client")?;
        Ok(Self {
            client,
            user_agent: None,
            observer,
            notified_sources: Mutex::new(HashSet::new()),
        })
    }

    /// Wraps a caller-configured [`reqwest::Client`] into a [`MirrorHttp`] dispatcher.
    pub fn from_client(
        client: Client,
        user_agent: Option<&str>,
        observer: Option<MirrorObserver>,
    ) -> Self {
        let user_agent = user_agent
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        Self {
            client,
            user_agent,
            observer,
            notified_sources: Mutex::new(HashSet::new()),
        }
    }

    /// Direct upstream [`DownloadSource`] for single-endpoint callers without a mirror chain.
    pub fn direct_source() -> &'static dyn DownloadSource {
        direct_source()
    }

    /// Sends one outbound HTTP request attributed to `source`.
    ///
    /// - Validates that `request.url` is HTTP(S).
    /// - Hard-strips `request.sensitive_headers` unless `source.static_forwarding()` is
    ///   `Some(StaticForwarding::Direct)`.
    /// - Invokes the configured [`MirrorObserver`] once per `source.id()` when `source.copyright()`
    ///   is present.
    pub async fn send<Q, B>(
        &self,
        source: &dyn DownloadSource,
        request: OutboundRequest<'_, Q, B>,
    ) -> Result<Response>
    where
        Q: Serialize + ?Sized,
        B: Serialize + ?Sized,
    {
        validate_http_url(request.url)?;
        let is_direct = matches!(
            source.static_forwarding().with_context(|| {
                format!(
                    "failed to inspect forwarding mode for download source {:?}",
                    source.id()
                )
            })?,
            Some(StaticForwarding::Direct)
        );

        let mut builder = self
            .client
            .request(request.method.clone(), request.url.clone());
        if let Some(ua) = &self.user_agent {
            builder = builder.header(USER_AGENT, ua);
        }
        for (name, value) in request.headers {
            builder = builder.header(name, value.clone());
        }
        if is_direct {
            for (name, value) in request.sensitive_headers {
                let mut sensitive = value.clone();
                sensitive.set_sensitive(true);
                builder = builder.header(name, sensitive);
            }
        }
        if let Some(query) = request.query {
            builder = builder.query(query);
        }
        if let Some(body) = request.json_body {
            builder = builder.json(body);
        }

        self.notify_mirror(source);
        tracing::debug!(
            source = source.id(),
            method = %request.method,
            url = %request.url,
            "sending outbound HTTP request"
        );
        builder
            .send()
            .await
            .context("outbound HTTP request failed")
    }

    fn notify_mirror(&self, source: &dyn DownloadSource) {
        let Some(observer) = &self.observer else {
            return;
        };
        let Some(copyright) = source.copyright() else {
            return;
        };
        let first_hit = {
            let mut notified = self
                .notified_sources
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            notified.insert(source.id().to_owned())
        };
        if first_hit {
            observer(MirrorUsage {
                source_id: source.id(),
                display_name: source.display_name(),
                copyright,
            });
        }
    }
}

/// Returns the static direct upstream [`DownloadSource`] (`id = "official"`, `Direct`, no copyright).
pub fn direct_source() -> &'static dyn DownloadSource {
    &DirectSource
}

/// Validates that an outbound request URL uses HTTP(S) and has a host.
pub fn validate_http_url(url: &Url) -> Result<()> {
    ensure!(
        matches!(url.scheme(), "http" | "https") && url.host_str().is_some(),
        "outbound URL must use HTTP(S): {url}"
    );
    Ok(())
}

/// Aggregates ordered attempt errors using [`CombinedError`].
///
/// - 0 errors: reports that no configured download source supports `original`.
/// - 1 error: preserves the single attempt's error without redundant outer wrapping.
/// - 2+ errors: combines all attempt errors into [`CombinedError`] with `{label} {original}`.
pub fn finish_attempts(
    original: &Url,
    errors: Vec<anyhow::Error>,
    label: &str,
) -> anyhow::Error {
    let mut errors = errors.into_iter();
    let Some(first) = errors.next() else {
        return anyhow!("no configured download source supports {original}");
    };
    if let Some(second) = errors.next() {
        let mut combined = CombinedError::new(first, second);
        for error in errors {
            combined.push(error);
        }
        anyhow::Error::new(combined).context(format!("{label} {original}"))
    } else {
        first
    }
}

struct DirectSource;

impl DownloadSource for DirectSource {
    fn id(&self) -> &str {
        "official"
    }

    fn translate(&self, original: &Url) -> Result<Vec<Url>> {
        Ok(vec![original.clone()])
    }

    fn static_forwarding(&self) -> Result<Option<StaticForwarding>> {
        Ok(Some(StaticForwarding::Direct))
    }
}
