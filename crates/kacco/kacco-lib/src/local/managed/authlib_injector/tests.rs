//! Managed installation state transitions, fixed-release verification, failed refresh and lease cleanup.

use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use super::*;
use crate::download::{
    DownloadOptions,
    sources::{MappedSource, UrlMapping},
};

#[test]
fn managed_policy_repairs_missing_and_corrupt_pairs_without_checking_valid_versions() {
    let server = FixtureServer::new();
    let root = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let jar = prepare(root.path(), JarPolicy::Auto, || server.downloader())
            .await
            .unwrap();
        let meta = jar.with_file_name("meta.json");
        assert_eq!(fs::read(&jar).unwrap(), b"agent");
        assert_eq!(server.requests.lock().unwrap().len(), 2);
        for policy in [JarPolicy::Auto, JarPolicy::Local] {
            prepare(root.path(), policy, || {
                panic!("valid local pair must not create a downloader")
            })
            .await
            .unwrap();
        }
        for corruption in 0..4 {
            match corruption {
                0 => fs::remove_file(&meta).unwrap(),
                1 => fs::write(&meta, b"corrupt JSON").unwrap(),
                2 => fs::write(&jar, b"tampered").unwrap(),
                _ => fs::remove_file(&jar).unwrap(),
            }
            assert!(
                prepare(root.path(), JarPolicy::Local, || panic!(
                    "local policy must not download"
                ))
                .await
                .is_err()
            );
            prepare(root.path(), JarPolicy::Auto, || server.downloader())
                .await
                .unwrap();
            assert_eq!(fs::read(&jar).unwrap(), b"agent");
        }
        assert_eq!(server.requests.lock().unwrap().len(), 10);
        prepare(root.path(), JarPolicy::Refresh, || server.downloader())
            .await
            .unwrap();
        assert_eq!(server.requests.lock().unwrap().len(), 12);

        fs::write(&meta, br#"{"formatVersion":2}"#).unwrap();
        for policy in [JarPolicy::Auto, JarPolicy::Refresh] {
            let error = prepare(root.path(), policy, || {
                panic!("unknown format must not be replaced")
            })
            .await
            .unwrap_err();
            assert!(error.is::<metadata::UnsupportedFormat>());
        }
        assert_eq!(fs::read(&meta).unwrap(), br#"{"formatVersion":2}"#);
    });
}

#[test]
fn failed_refresh_preserves_pair_and_releases_preparation_lock() {
    let server = FixtureServer::new();
    let root = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let jar = prepare(root.path(), JarPolicy::Auto, || server.downloader())
            .await
            .unwrap();
        let meta = jar.with_file_name("meta.json");
        let original_meta = fs::read(&meta).unwrap();
        server.corrupt.store(true, Ordering::SeqCst);
        assert!(
            prepare(root.path(), JarPolicy::Refresh, || server.downloader())
                .await
                .unwrap_err()
                .is::<crate::download::ChecksumMismatch>()
        );
        assert_eq!(fs::read(&jar).unwrap(), b"agent");
        assert_eq!(fs::read(&meta).unwrap(), original_meta);
        assert_eq!(fs::read_dir(jar.parent().unwrap()).unwrap().count(), 3);

        let storage = storage::Storage::new(root.path());
        let lease = storage.lock().unwrap();
        assert!(
            prepare(root.path(), JarPolicy::Auto, || panic!(
                "busy must not download"
            ))
            .await
            .is_err()
        );
        drop(lease);
        prepare(root.path(), JarPolicy::Local, || {
            panic!("lock must be released")
        })
        .await
        .unwrap();

        fs::remove_file(&meta).unwrap();
        fs::create_dir(&meta).unwrap();
        assert!(
            prepare(root.path(), JarPolicy::Auto, || panic!(
                "directory is not repairable corruption"
            ))
            .await
            .is_err()
        );
        assert!(meta.is_dir());
    });
}

#[test]
fn cancelling_download_preserves_current_pair_and_discards_staging() {
    let server = FixtureServer::new();
    let root = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let original = runtime.block_on(async {
        let jar = prepare(root.path(), JarPolicy::Auto, || server.downloader())
            .await
            .unwrap();
        let meta = jar.with_file_name("meta.json");
        let original = fs::read(&meta).unwrap();
        server.stall.store(true, Ordering::SeqCst);
        let mut download =
            std::pin::pin!(prepare(root.path(), JarPolicy::Refresh, || server.downloader()));
        // Poll until the fixture has received the JAR request, not just until a timer expires.
        let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
        std::future::poll_fn(|cx| {
            use std::{future::Future, task::Poll};
            assert!(download.as_mut().poll(cx).is_pending());
            if server.requests.lock().unwrap().len() == 4 {
                return Poll::Ready(());
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "fixture did not receive the download"
            );
            cx.waker().wake_by_ref();
            Poll::Pending
        })
        .await;
        original
    }); // Dropping the preparation future must release the lock and remove staged files.
    let directory = root.path().join(".kacco/authlib-injector");
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 3);
    assert_eq!(
        fs::read(directory.join("authlib-injector.jar")).unwrap(),
        b"agent"
    );
    assert_eq!(fs::read(directory.join("meta.json")).unwrap(), original);
    runtime
        .block_on(prepare(root.path(), JarPolicy::Local, || {
            panic!("cancelled refresh must leave a usable pair")
        }))
        .unwrap();
}

/// Acquires the authlib-injector storage lease for tests verifying lease release.
pub(crate) fn lock_storage(root: &Path) -> Result<fs::File> {
    storage::Storage::new(root).lock()
}

/// Local protocol fixture; request paths reveal accidental latest re-resolution or network checks.
pub(crate) struct FixtureServer {
    address: std::net::SocketAddr,
    requests: Arc<Mutex<Vec<String>>>,
    corrupt: Arc<AtomicBool>,
    stall: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl FixtureServer {
    pub(crate) fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let corrupt = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let stall = Arc::new(AtomicBool::new(false));
        let (seen, broken, stopping, stalled) = (
            requests.clone(),
            corrupt.clone(),
            stop.clone(),
            stall.clone(),
        );
        let thread = thread::spawn(move || {
            while !stopping.load(Ordering::SeqCst) {
                let (mut stream, _) = match listener.accept() {
                    Ok(value) => value,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                        continue;
                    }
                    Err(error) => panic!("fixture accept: {error}"),
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut request = Vec::new();
                let mut buffer = [0; 1024];
                while !request.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
                    let Ok(count) = stream.read(&mut buffer) else {
                        break;
                    };
                    if count == 0 {
                        break;
                    }
                    request.extend_from_slice(&buffer[..count]);
                }
                let request = String::from_utf8(request).unwrap();
                let Some(path) = request.split_whitespace().nth(1) else {
                    continue;
                };
                seen.lock().unwrap().push(path.to_owned());
                let body = if path == "/artifact/latest.json" {
                    br#"{"build_number":56,"version":"fixture","release_time":"2026-07-11T17:14:13Z","download_url":"https://authlib-injector.yushi.moe/artifact/56/agent.jar","checksums":{"sha256":"d4f0bc5a29de06b510f9aa428f1eedba926012b591fef7a518e776a7c9bd1824"}}"#.to_vec()
                } else if broken.load(Ordering::SeqCst) {
                    b"broken".to_vec()
                } else {
                    b"agent".to_vec()
                };
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                while path != "/artifact/latest.json"
                    && stalled.load(Ordering::SeqCst)
                    && !stopping.load(Ordering::SeqCst)
                {
                    thread::sleep(Duration::from_millis(5));
                }
                let _ = stream.write_all(&body);
            }
        });
        Self {
            address,
            requests,
            corrupt,
            stall,
            stop,
            thread: Some(thread),
        }
    }

    pub(crate) fn downloader(&self) -> Result<Downloader> {
        let source = MappedSource::new(
            "fixture",
            vec![UrlMapping::new(
                "https://authlib-injector.yushi.moe/".parse()?,
                format!("http://{}/", self.address).parse()?,
            )?],
        )?;
        Downloader::new(
            vec![Arc::new(source)],
            DownloadOptions::default(),
            "kacco-test/1.0",
        )
    }
}

impl Drop for FixtureServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.thread.take().unwrap().join();
    }
}
