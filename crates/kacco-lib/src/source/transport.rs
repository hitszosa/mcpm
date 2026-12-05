//! Mirror-aware JSON HTTP transport shared by remote Mod platform sources.
//!
//! Operates strictly against the abstract [`DownloadSource`] and [`MirrorHttp`] contracts without
//! referencing concrete mirror implementations. All requests flow through [`MirrorHttp::send`],
//! which enforces hard privacy isolation for sensitive headers on non-direct mirrors.

use std::{collections::HashSet, fmt, sync::Arc};

use anyhow::{Context, Result};
use reqwest::{
    Method, StatusCode,
    header::{HeaderName, HeaderValue},
};
use serde::{Serialize, de::DeserializeOwned};
use url::Url;

use crate::download::{
    DownloadSource, MirrorHttp, OutboundRequest, StaticForwarding,
    http::{finish_attempts, validate_http_url},
};

/// Mirror-aware JSON HTTP transport bound to a shared [`MirrorHttp`] exit.
#[derive(Clone)]
pub(super) struct ApiMirrors {
    http: Arc<MirrorHttp>,
    chain: MirrorChain,
}

impl fmt::Debug for ApiMirrors {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ApiMirrors")
            .field("http", &self.http)
            .field("chain", &self.chain)
            .finish()
    }
}

impl ApiMirrors {
    /// Routes requests directly through [`MirrorHttp::direct_source`] without mirror translation.
    pub(super) fn direct(http: Arc<MirrorHttp>) -> Self {
        Self {
            http,
            chain: MirrorChain::Direct,
        }
    }

    /// Routes requests through an ordered download-source chain (empty list disables outbound requests).
    pub(super) fn chain(http: Arc<MirrorHttp>, sources: Vec<Arc<dyn DownloadSource>>) -> Self {
        Self {
            http,
            chain: MirrorChain::Chain(sources),
        }
    }

    /// Replaces the routing chain while retaining the shared [`MirrorHttp`] instance.
    pub(super) fn set_sources(&mut self, sources: Vec<Arc<dyn DownloadSource>>) {
        self.chain = MirrorChain::Chain(sources);
    }

    /// Executes an HTTP request across configured mirrors in order, decoding JSON inside each
    /// attempt so network errors, non-2xx statuses, and malformed mirror bodies fall back cleanly.
    pub(super) async fn send_json<T, Q, B>(
        &self,
        request: ApiRequest<'_, Q, B>,
        context: RequestContext<'_>,
    ) -> Result<T>
    where
        T: DeserializeOwned,
        Q: Serialize + ?Sized,
        B: Serialize + ?Sized,
    {
        match self.execute(request, context, false).await? {
            Some(value) => Ok(value),
            None => unreachable!("send_json does not allow 404 short-circuit"),
        }
    }

    /// Variant of [`Self::send_json`] where `404 Not Found` represents an authoritative miss
    /// (`Ok(None)`) rather than a transport failure.
    pub(super) async fn send_json_or_not_found<T, Q, B>(
        &self,
        request: ApiRequest<'_, Q, B>,
        context: RequestContext<'_>,
    ) -> Result<Option<T>>
    where
        T: DeserializeOwned,
        Q: Serialize + ?Sized,
        B: Serialize + ?Sized,
    {
        self.execute(request, context, true).await
    }

    async fn execute<T, Q, B>(
        &self,
        request: ApiRequest<'_, Q, B>,
        context: RequestContext<'_>,
        allow_not_found: bool,
    ) -> Result<Option<T>>
    where
        T: DeserializeOwned,
        Q: Serialize + ?Sized,
        B: Serialize + ?Sized,
    {
        let candidates = self.candidates(request.canonical_url, request.direct_url)?;
        let multi_candidate = candidates.len() > 1;
        let mut errors = Vec::new();

        for candidate in candidates {
            let source = candidate.source.as_dyn();
            let attempt: Result<Option<T>> = async {
                let response = self
                    .http
                    .send(
                        source,
                        OutboundRequest {
                            method: request.method.clone(),
                            url: &candidate.url,
                            query: request.query,
                            json_body: request.json_body,
                            headers: &[],
                            sensitive_headers: request.sensitive_headers,
                        },
                    )
                    .await
                    .with_context(|| context.request_failed.to_owned())?;
                if allow_not_found && response.status() == StatusCode::NOT_FOUND {
                    return Ok(None);
                }
                let response = response
                    .error_for_status()
                    .with_context(|| context.http_error.to_owned())?;
                let bytes = response
                    .bytes()
                    .await
                    .with_context(|| context.request_failed.to_owned())?;
                let parsed: T = serde_json::from_slice(&bytes)
                    .with_context(|| context.invalid_response.to_owned())?;
                Ok(Some(parsed))
            }
            .await;

            match attempt {
                Ok(value) => return Ok(value),
                Err(error) => {
                    tracing::debug!(
                        source = source.id(),
                        url = %candidate.url,
                        error = %format!("{error:#}"),
                        "Mod source API request attempt failed"
                    );
                    let error = if multi_candidate || !candidate.is_direct {
                        error.context(format!(
                            "download source {:?} failed for {}",
                            source.id(),
                            candidate.url
                        ))
                    } else {
                        error
                    };
                    errors.push(error);
                }
            }
        }

        Err(finish_attempts(
            request.canonical_url,
            errors,
            "API request failed for",
        ))
    }

    fn candidates(
        &self,
        canonical_url: &Url,
        direct_url: Option<&Url>,
    ) -> Result<Vec<Candidate>> {
        match &self.chain {
            MirrorChain::Direct => {
                let url = direct_url.unwrap_or(canonical_url).clone();
                validate_http_url(&url)?;
                Ok(vec![Candidate {
                    source: CandidateSource::Static(MirrorHttp::direct_source()),
                    url,
                    is_direct: true,
                }])
            }
            MirrorChain::Chain(sources) => {
                let mut seen = HashSet::new();
                let mut candidates = Vec::new();
                for source in sources {
                    let is_direct = matches!(
                        source.static_forwarding().with_context(|| {
                            format!(
                                "failed to inspect forwarding mode for download source {:?}",
                                source.id()
                            )
                        })?,
                        Some(StaticForwarding::Direct)
                    );
                    let translated = source.translate(canonical_url).with_context(|| {
                        format!(
                            "failed to translate {canonical_url} using download source {:?}",
                            source.id()
                        )
                    })?;
                    for url in translated {
                        validate_http_url(&url)?;
                        let effective_url = if is_direct {
                            let direct = direct_url.unwrap_or(canonical_url).clone();
                            validate_http_url(&direct)?;
                            direct
                        } else {
                            url
                        };
                        if !seen.insert(effective_url.clone()) {
                            continue;
                        }
                        candidates.push(Candidate {
                            source: CandidateSource::Owned(Arc::clone(source)),
                            url: effective_url,
                            is_direct,
                        });
                    }
                }
                Ok(candidates)
            }
        }
    }
}

/// Request parameters rebuilt per mirror attempt.
pub(super) struct ApiRequest<'a, Q: Serialize + ?Sized = (), B: Serialize + ?Sized = ()> {
    pub method: Method,
    pub canonical_url: &'a Url,
    pub direct_url: Option<&'a Url>,
    pub query: Option<&'a Q>,
    pub json_body: Option<&'a B>,
    pub sensitive_headers: &'a [(HeaderName, HeaderValue)],
}

/// Provider-specific error contexts attached to transport, status, and JSON failures.
#[derive(Clone, Copy)]
pub(super) struct RequestContext<'a> {
    pub request_failed: &'a str,
    pub http_error: &'a str,
    pub invalid_response: &'a str,
}

#[derive(Clone)]
enum MirrorChain {
    Direct,
    Chain(Vec<Arc<dyn DownloadSource>>),
}

impl fmt::Debug for MirrorChain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Direct => f.write_str("Direct"),
            Self::Chain(sources) => {
                let ids: Vec<&str> = sources.iter().map(|source| source.id()).collect();
                f.debug_tuple("Chain").field(&ids).finish()
            }
        }
    }
}

enum CandidateSource {
    Static(&'static dyn DownloadSource),
    Owned(Arc<dyn DownloadSource>),
}

impl CandidateSource {
    fn as_dyn(&self) -> &dyn DownloadSource {
        match self {
            Self::Static(source) => *source,
            Self::Owned(source) => source.as_ref(),
        }
    }
}

struct Candidate {
    source: CandidateSource,
    url: Url,
    is_direct: bool,
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::{Arc, Mutex},
        thread,
        time::{Duration, Instant},
    };

    use serde_json::json;

    use crate::{
        download::{
            DownloadOptions, DownloadSource, MirrorHttp, OfficialEndpoints, UrlMapping,
            sources::{MappedSource, OfficialSource},
        },
        source::{
            FileSummary, Source, SourceId, curseforge::CurseForgeSource, modrinth::ModrinthSource,
        },
    };

    fn spawn_scripted_server(
        exchanges: Vec<(&'static str, Option<&'static str>, &'static str, String)>,
    ) -> (std::net::SocketAddr, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            for (expected_path, expected_key, status, body) in exchanges {
                let deadline = Instant::now() + Duration::from_secs(5);
                let mut stream = loop {
                    match listener.accept() {
                        Ok((stream, _)) => break stream,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            assert!(Instant::now() < deadline, "test HTTP server timed out");
                            thread::sleep(Duration::from_millis(2));
                        }
                        Err(error) => panic!("accept failed: {error}"),
                    }
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut raw = Vec::new();
                let mut buf = [0u8; 1024];
                while !raw.windows(4).any(|window| window == b"\r\n\r\n") {
                    let read = stream.read(&mut buf).unwrap();
                    assert_ne!(read, 0);
                    raw.extend_from_slice(&buf[..read]);
                }
                let head = String::from_utf8(raw).unwrap();
                let mut lines = head.lines();
                let path = lines
                    .next()
                    .unwrap()
                    .split_whitespace()
                    .nth(1)
                    .unwrap();
                assert_eq!(path, expected_path);
                let actual_key = lines.find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("x-api-key")
                        .then(|| value.trim().to_owned())
                });
                assert_eq!(
                    actual_key.as_deref(),
                    expected_key,
                    "unexpected x-api-key header for {expected_path}"
                );
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                )
                .unwrap();
            }
        });
        (addr, handle)
    }

    #[tokio::test]
    async fn mirror_chain_falls_back_isolates_api_key_and_reports_hit_mirror_once() {
        let sha1 = "a9993e364706816aba3e25717850c26c9cd0d89d";
        let (addr, server) = spawn_scripted_server(vec![
            // 1. Keyed CurseForge: mirror fails (must NOT receive x-api-key), falls back to official (receives x-api-key)
            (
                "/mcim/curseforge/v1/minecraft/version",
                None,
                "502 Bad Gateway",
                "{}".into(),
            ),
            (
                "/official-cf/v1/minecraft/version",
                Some("secret-key"),
                "200 OK",
                json!({"data": [{"versionString": "1.21.1"}]}).to_string(),
            ),
            // 2. Keyless CurseForge: mirror returns invalid JSON, falls back to proxy_endpoint (no x-api-key)
            (
                "/mcim/curseforge/v1/minecraft/version",
                None,
                "200 OK",
                "not-json".into(),
            ),
            (
                "/proxy-cf/v1/minecraft/version",
                None,
                "200 OK",
                json!({"data": [{"versionString": "1.20.4"}]}).to_string(),
            ),
            // 3. Modrinth identify: 404 on mirror short-circuits to Ok(None) without hitting official
            (
                "/mcim/modrinth/v2/version_file/a9993e364706816aba3e25717850c26c9cd0d89d?algorithm=sha1",
                None,
                "404 Not Found",
                "{}".into(),
            ),
            // 4. Modrinth identify: 502 on mirror falls back to official
            (
                "/mcim/modrinth/v2/version_file/a9993e364706816aba3e25717850c26c9cd0d89d?algorithm=sha1",
                None,
                "502 Bad Gateway",
                "{}".into(),
            ),
            (
                "/official-mr/v2/version_file/a9993e364706816aba3e25717850c26c9cd0d89d?algorithm=sha1",
                None,
                "404 Not Found",
                "{}".into(),
            ),
        ]);

        let bmclapi_unmatched = MappedSource::new(
            "bmclapi",
            vec![
                UrlMapping::new(
                    "https://launchermeta.mojang.com/".parse().unwrap(),
                    format!("http://{addr}/bmclapi/").parse().unwrap(),
                )
                .unwrap(),
            ],
        )
        .unwrap()
        .with_metadata(
            Some("BMCLAPI".into()),
            Some(kacco_rich::rich!("> BMCLAPI notice")),
        );
        let mcim_mock = MappedSource::new(
            "mcim",
            vec![
                UrlMapping::new(
                    format!("http://{addr}/official-cf/").parse().unwrap(),
                    format!("http://{addr}/mcim/curseforge/").parse().unwrap(),
                )
                .unwrap(),
                UrlMapping::new(
                    format!("http://{addr}/official-mr/").parse().unwrap(),
                    format!("http://{addr}/mcim/modrinth/").parse().unwrap(),
                )
                .unwrap(),
            ],
        )
        .unwrap()
        .with_metadata(
            Some("MCIM".into()),
            Some(kacco_rich::rich!("> MCIM notice")),
        );
        let chain: Vec<Arc<dyn DownloadSource>> = vec![
            Arc::new(bmclapi_unmatched),
            Arc::new(mcim_mock),
            Arc::new(OfficialSource::default()),
        ];

        let noticed = Arc::new(Mutex::new(Vec::<String>::new()));
        let noticed_clone = Arc::clone(&noticed);
        let http = Arc::new(
            MirrorHttp::new(
                DownloadOptions::default(),
                Some("kacco-test/1.0"),
                Some(Arc::new(move |usage| {
                    noticed_clone.lock().unwrap().push(usage.source_id.to_owned());
                })),
            )
            .unwrap(),
        );

        let mut endpoints = OfficialEndpoints::default();
        endpoints.curseforge_api = format!("http://{addr}/official-cf/v1/");
        endpoints.curseforge_proxy_api = format!("http://{addr}/proxy-cf/v1/");
        endpoints.modrinth_api = format!("http://{addr}/official-mr/v2/");

        let keyed_cf = CurseForgeSource::from_endpoints(
            SourceId("curseforge".into()),
            &endpoints,
            Arc::clone(&http),
            chain.clone(),
            Some("secret-key"),
        )
        .unwrap();
        assert_eq!(keyed_cf.game_versions().await.unwrap(), vec!["1.21.1"]);

        let keyless_cf = CurseForgeSource::from_endpoints(
            SourceId("curseforge".into()),
            &endpoints,
            Arc::clone(&http),
            chain.clone(),
            None,
        )
        .unwrap();
        assert_eq!(keyless_cf.game_versions().await.unwrap(), vec!["1.20.4"]);

        let modrinth = ModrinthSource::from_endpoints(
            SourceId("modrinth".into()),
            &endpoints,
            Arc::clone(&http),
            chain,
        )
        .unwrap();
        let summary = FileSummary {
            size: 3,
            sha1: sha1.to_owned(),
            sha256: None,
            murmur2: None,
        };
        assert_eq!(modrinth.identify_summary(&summary).await.unwrap(), None);
        assert_eq!(modrinth.identify_summary(&summary).await.unwrap(), None);

        // Shared MirrorHttp notified only the actually contacted mirror ("mcim"), exactly once.
        assert_eq!(*noticed.lock().unwrap(), vec!["mcim".to_owned()]);
        server.join().unwrap();
    }
}
