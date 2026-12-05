//! RCON configuration selection and bounded exchanges; properties grammar has one shared codec.

use super::super::{DEFAULT_RCON_TIMEOUT, properties};
use super::{LaunchPlan, ProcessTree, network::TcpListeners};
use anyhow::{Context, Result, bail, ensure};
use bytes::BytesMut;
use kacco_exec::error::CombinedError;
use std::{
    io,
    net::SocketAddr,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context as TaskContext, Poll},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, ReadBuf},
    net::TcpStream,
    time::timeout,
};
use tokio_util::{
    codec::{Decoder, FramedRead, LengthDelimitedCodec},
    io::StreamReader,
};

const DEADLINE: Duration = DEFAULT_RCON_TIMEOUT;
const MAX_PACKET: usize = 4 * 1024 * 1024;
const MAX_OUTPUT: usize = 8 * 1024 * 1024;

/// Host-only credentials; deliberately neither serializable nor Debug.
pub struct Settings {
    host: String,
    port: u16,
    password: String,
}
impl Settings {
    /// Loads only the fixed properties file in the plan's Java working directory.
    pub fn from_plan(plan: &LaunchPlan) -> Result<Option<Self>> {
        let path = properties::properties_path_in_working_directory(plan.directory())?;
        let Some(properties) = properties::Properties::read_selected(&path, properties::RCON_KEYS)?
        else {
            return Ok(None);
        };
        Self::from_properties(&properties)
    }

    /// Interprets only RCON settings from the shared Java-properties codec.
    pub fn from_properties(properties: &properties::Properties) -> Result<Option<Self>> {
        Ok(properties.rcon().connection()?.map(|connection| Self {
            host: connection.host.into_owned(),
            port: connection.port,
            password: connection.password.into_owned(),
        }))
    }
}

/// One authenticated connection. Any execution error makes its outcome unknown to the caller.
pub struct Connection {
    inner: rcon::Connection<BoundedIo>,
    observer: std::net::TcpStream,
    reset_budget: Arc<AtomicBool>,
    deadline: Duration,
}
impl Connection {
    /// Refuse configured ports belonging to another process tree, even if credentials happen to match.
    pub async fn connect_owned(settings: &Settings, process: &ProcessTree) -> Result<Self> {
        Self::connect_owned_with_timeout(settings, process, DEADLINE).await
    }

    /// Connects with an explicit timeout for handshake and subsequent RCON commands.
    pub async fn connect_owned_with_timeout(
        settings: &Settings,
        process: &ProcessTree,
        deadline: Duration,
    ) -> Result<Self> {
        timeout(deadline, async {
            let addresses = tokio::net::lookup_host((settings.host.as_str(), settings.port))
                .await
                .context("failed to resolve RCON address")?;
            let mut failures = Vec::new();
            for address in addresses {
                let attempt = async {
                    let before = process.clone();
                    tokio::task::spawn_blocking(move || verify_owner(address, &before)).await??;
                    let stream = TcpStream::connect(address)
                        .await
                        .context("RCON connect failed")?;
                    let stream = stream.into_std()?;
                    let observer = stream.try_clone()?;
                    let stream = TcpStream::from_std(stream)?;
                    let reset_budget = Arc::new(AtomicBool::new(false));
                    let inner = rcon::Connection::builder()
                        .enable_minecraft_quirks(true)
                        .handshake(
                            BoundedIo::new(stream, reset_budget.clone()),
                            &settings.password,
                        )
                        .await
                        .context("RCON authentication failed")?;
                    let connection = Self {
                        inner,
                        observer,
                        reset_budget,
                        deadline,
                    };
                    let after = process.clone();
                    tokio::task::spawn_blocking(move || verify_owner(address, &after)).await??;
                    Ok::<_, anyhow::Error>(connection)
                }
                .await;
                match attempt {
                    Ok(connection) => return Ok(connection),
                    Err(error) => {
                        failures.push(
                            error.context(format!("failed to connect to RCON endpoint {address}")),
                        );
                    }
                }
            }
            let mut failures = failures.into_iter();
            let Some(first) = failures.next() else {
                bail!("RCON address resolved to no endpoints");
            };
            let error = if let Some(second) = failures.next() {
                let mut combined = CombinedError::new(first, second);
                for error in failures {
                    combined.push(error);
                }
                anyhow::Error::new(combined)
            } else {
                first
            };
            Err(error)
        })
        .await
        .context("RCON ownership/authentication timed out")?
    }
    /// Observe EOF/errors without sending a command or consuming protocol bytes.
    pub fn is_connected(&self) -> bool {
        let mut byte = [0];
        match self.observer.peek(&mut byte) {
            Ok(0) => false,
            Ok(_) => true,
            Err(error) => error.kind() == io::ErrorKind::WouldBlock,
        }
    }
    /// The crate owns authentication, framing and multipart completion; only a deadline is added.
    pub async fn execute(&mut self, text: &str) -> Result<String> {
        ensure!(!text.contains('\0'), "NUL in RCON command");
        self.reset_budget.store(true, Ordering::Relaxed);
        timeout(self.deadline, self.inner.cmd(text))
            .await
            .context("RCON command timed out after possible execution")?
            .context("RCON command exchange failed")
    }
}
fn verify_owner(address: SocketAddr, process: &ProcessTree) -> Result<()> {
    let listeners = TcpListeners::read().context("cannot establish RCON listener ownership")?;
    let ownership = process
        .snapshot()
        .context("cannot establish RCON listener ownership")?;
    listeners
        .verify_owner(address, |pid| ownership.contains(pid))
        .context("cannot establish RCON listener ownership")
}

/// Bounds the standard codec before rcon allocates a frame from the peer-provided length.
/// No authentication or command-response protocol is implemented here.
struct Frames(LengthDelimitedCodec);
impl Decoder for Frames {
    type Item = BytesMut;
    type Error = io::Error;
    fn decode(&mut self, input: &mut BytesMut) -> io::Result<Option<BytesMut>> {
        let frame = self.0.decode(input)?;
        if frame.as_ref().is_some_and(|frame| frame.len() < 14) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "RCON frame shorter than its header",
            ));
        }
        Ok(frame)
    }
}
struct BoundedIo {
    reader:
        tokio::io::Take<StreamReader<FramedRead<tokio::net::tcp::OwnedReadHalf, Frames>, BytesMut>>,
    writer: tokio::net::tcp::OwnedWriteHalf,
    reset_budget: Arc<AtomicBool>,
}
impl BoundedIo {
    fn new(stream: TcpStream, reset_budget: Arc<AtomicBool>) -> Self {
        let (reader, writer) = stream.into_split();
        let codec = LengthDelimitedCodec::builder()
            .little_endian()
            .length_field_length(4)
            .length_adjustment(4)
            .num_skip(0)
            .max_frame_length(MAX_PACKET)
            .new_codec();
        Self {
            reader: StreamReader::new(FramedRead::new(reader, Frames(codec)))
                .take(MAX_OUTPUT as u64),
            writer,
            reset_budget,
        }
    }
}
impl AsyncRead for BoundedIo {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if self.reset_budget.swap(false, Ordering::Relaxed) {
            self.reader.set_limit(MAX_OUTPUT as u64);
        }
        Pin::new(&mut self.reader).poll_read(cx, buffer)
    }
}
impl AsyncWrite for BoundedIo {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.writer).poll_write(cx, bytes)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.writer).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.writer).poll_shutdown(cx)
    }
}
