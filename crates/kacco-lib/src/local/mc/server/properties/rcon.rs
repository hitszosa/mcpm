//! Minecraft `server.properties` domain semantics: `server-port` / RCON projection, secret
//! redaction (`rcon.password`), working-directory path resolution, and init RCON provisioning.

// Imports

use std::{
    borrow::Cow,
    fs::{self, OpenOptions},
    io::{self, Cursor, Write},
    num::{IntErrorKind, NonZeroU16, ParseIntError},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};

use crate::local::{managed::journal, mc::server::config::LaunchConfig};

use super::codec::{
    LogicalLines, Properties, decode, decode_key, decode_raw_bytes_lossy_latin1, encode_entry,
    encode_key, key_boundary, parse_document, raw_key_and_separator_len, upsert_key,
    value_start_after_key,
};

/// Placeholder substituted for redacted secret properties (such as `rcon.password`).
pub const REDACTED_PLACEHOLDER: &str = "<redacted>";

/// Minecraft's conventional RCON port.
pub const DEFAULT_RCON_PORT: u16 = 25575;

/// Fields needed to interpret RCON, suitable for a selective document read.
pub const RCON_KEYS: &[&str] = &["enable-rcon", "rcon.port", "rcon.password", "server-ip"];

/// Returns `true` when `key` carries a secret value that must be redacted unless `--show-secrets`
/// or an explicit `get <key>` is requested.
pub fn is_secret_key(key: &str) -> bool {
    key == "rcon.password"
}

/// Parses a strict RCON port value (`1..=65535`, no surrounding whitespace).
pub fn parse_rcon_port(raw: &str) -> Result<u16> {
    raw.parse::<NonZeroU16>()
        .map(NonZeroU16::get)
        .map_err(|error| rcon_port_error(raw, error))
}

/// An unmodified port field. No default or caller policy is applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortField<'a> {
    Missing,
    Empty,
    Invalid {
        raw: Cow<'a, str>,
        error: ParseIntError,
    },
    Valid(NonZeroU16),
}

impl<'a> PortField<'a> {
    fn parse(value: Option<Cow<'a, str>>) -> Self {
        match value {
            None => Self::Missing,
            Some(raw) if raw.is_empty() => Self::Empty,
            Some(raw) => match raw.parse() {
                Ok(port) => Self::Valid(port),
                Err(error) => Self::Invalid { raw, error },
            },
        }
    }
}

/// Configured RCON endpoint, without credentials or a password preview.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum RconEndpointConfig {
    Disabled,
    Invalid,
    Configured {
        host: String,
        port: u16,
        default_port: bool,
    },
}

impl Properties {
    /// Interprets `server-port` without guessing a default. Zero is not a planned port.
    pub fn server_port(&self) -> Result<PortField<'_>> {
        Ok(PortField::parse(self.value("server-port")?))
    }

    /// Lazily interprets the RCON fields from this document snapshot.
    pub fn rcon(&self) -> RconProperties<'_> {
        RconProperties(self)
    }
}

/// Raw RCON field access. Unused values are not decoded by selective reads.
pub struct RconProperties<'a>(&'a Properties);

impl<'a> RconProperties<'a> {
    pub fn enabled(&self) -> Result<bool> {
        Ok(self
            .0
            .value("enable-rcon")?
            .is_some_and(|value| value.eq_ignore_ascii_case("true")))
    }

    pub fn port(&self) -> Result<PortField<'a>> {
        Ok(PortField::parse(self.0.value("rcon.port")?))
    }

    pub fn has_password(&self) -> Result<bool> {
        Ok(self.password()?.is_some())
    }

    /// Raw `server-ip` as decoded from the document, without bind-address normalization.
    pub fn server_ip(&self) -> Result<Option<Cow<'a, str>>> {
        self.0.value("server-ip")
    }

    /// Projects the same configuration used for a connection, omitting credentials.
    pub fn endpoint_config(&self) -> RconEndpointConfig {
        match self.connection() {
            Ok(None) => RconEndpointConfig::Disabled,
            Err(_) => RconEndpointConfig::Invalid,
            Ok(Some(connection)) => RconEndpointConfig::Configured {
                host: connection.host.into_owned(),
                port: connection.port,
                default_port: connection.default_port,
            },
        }
    }

    fn password(&self) -> Result<Option<Cow<'a, str>>> {
        Ok(self
            .0
            .value("rcon.password")?
            .filter(|value| !value.is_empty()))
    }

    /// Validates the enabled endpoint and returns host-only credentials for a connection.
    pub fn connection(&self) -> Result<Option<RconConnectionProperties<'a>>> {
        if !self.enabled()? {
            return Ok(None);
        }
        let password = self
            .password()?
            .context("RCON enabled but rcon.password is empty")?;
        let (port, default_port) = match self.port()? {
            PortField::Missing => (DEFAULT_RCON_PORT, true),
            PortField::Valid(port) => (port.get(), false),
            PortField::Empty => bail!("invalid rcon.port: empty value"),
            PortField::Invalid { raw, error } => {
                return Err(rcon_port_error(&raw, error)).context("invalid rcon.port");
            }
        };
        let host = match self.server_ip()? {
            None => Cow::Borrowed("localhost"),
            Some(raw) if raw.is_empty() || raw == "0.0.0.0" => Cow::Borrowed("localhost"),
            Some(raw) if raw == "::" => Cow::Borrowed("::1"),
            Some(raw) => raw,
        };
        Ok(Some(RconConnectionProperties {
            host,
            port,
            default_port,
            password,
        }))
    }
}

/// Validated host-only RCON configuration. Use [`RconEndpointConfig`] for reporting;
/// this type contains a plaintext password and is neither `Debug` nor serializable.
pub struct RconConnectionProperties<'a> {
    pub host: Cow<'a, str>,
    pub port: u16,
    default_port: bool,
    pub password: Cow<'a, str>,
}

/// Replaces non-empty secret property values (e.g. `rcon.password`) in raw `server.properties`
/// bytes with `<redacted>` using logical-line spans without disturbing comments, blank lines,
/// or unrelated entries.
pub fn redact_raw_file(bytes: &[u8]) -> Result<(String, Vec<String>)> {
    let spans = find_secret_declaration_spans(bytes)?;
    if spans.is_empty() {
        return Ok((decode_raw_bytes_lossy_latin1(bytes), Vec::new()));
    }

    let mut redacted_keys: Vec<String> = Vec::new();
    let mut out = Vec::with_capacity(bytes.len());
    let mut cursor = 0usize;
    for span in spans {
        if !redacted_keys.contains(&span.key) {
            redacted_keys.push(span.key.clone());
        }
        out.extend_from_slice(&bytes[cursor..span.start]);
        let content_end = span.end - span.eol.len();
        let raw_span = &bytes[span.start..content_end];
        if let Some(prefix_len) = raw_key_and_separator_len(raw_span) {
            out.extend_from_slice(&raw_span[..prefix_len]);
        } else {
            encode_key(&mut out, &span.key);
            out.push(b'=');
        }
        out.extend_from_slice(REDACTED_PLACEHOLDER.as_bytes());
        out.extend_from_slice(span.eol);
        cursor = span.end;
    }
    out.extend_from_slice(&bytes[cursor..]);
    Ok((decode_raw_bytes_lossy_latin1(&out), redacted_keys))
}

/// Returns `true` if `bytes` retains ANY non-empty or undecodable secret declaration (including
/// shadowed earlier duplicates such as `rcon.password=secret\nrcon.password=\n`), sharing the
/// single declaration scanner with [`redact_raw_file`].
pub(super) fn contains_secret_declaration(bytes: &[u8]) -> Result<bool> {
    Ok(!find_secret_declaration_spans(bytes)?.is_empty())
}

struct SecretDeclarationSpan {
    key: String,
    start: usize,
    end: usize,
    eol: &'static [u8],
}

fn find_secret_declaration_spans(bytes: &[u8]) -> Result<Vec<SecretDeclarationSpan>> {
    let mut lines = LogicalLines::new(Cursor::new(bytes));
    let mut spans = Vec::new();

    while let Some(line) = lines.next()? {
        let boundary = key_boundary(line.content);
        let Ok(decoded_key) = decode_key(&line.content[..boundary]) else {
            continue;
        };
        if !is_secret_key(decoded_key.as_ref()) {
            continue;
        }
        let value_start = value_start_after_key(line.content, boundary);
        let raw_value = &line.content[value_start..];
        let is_non_empty = match decode(raw_value) {
            Ok(decoded) => !decoded.is_empty(),
            // Never leak or leave unprotected a malformed secret value.
            Err(_) => !raw_value.is_empty(),
        };
        if !is_non_empty {
            continue;
        }
        spans.push(SecretDeclarationSpan {
            key: decoded_key.into_owned(),
            start: line.start,
            end: line.end,
            eol: line.eol,
        });
    }

    Ok(spans)
}

/// Creates only the three RCON properties without replacing an existing configuration.
/// Passwords are encoded with Java Properties escaping, including Unicode and line breaks.
pub fn create_rcon(path: &Path, port: u16, password: &str) -> Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .with_context(|| format!("failed to create RCON properties {path:?}"))?;
    let mut content = Vec::new();
    let _ = writeln!(content, "enable-rcon=true\nrcon.port={port}");
    encode_entry(&mut content, "rcon.password", password, b"\n");
    file.write_all(&content)
        .with_context(|| format!("failed to write RCON properties {path:?}"))
}

/// Returns `true` when a Minecraft version string is known to be at or after `1.9-pre4`
/// (supports classic `1.x[.y][-preN|-rcN]`, modern year-based `26.x`, and weekly snapshots `YYwWWa`).
pub fn supports_rcon_properties(version: &str) -> bool {
    let version = version.trim();
    if version.is_empty() {
        return false;
    }
    if let Some((year, week)) = parse_weekly_snapshot(version) {
        return year > 16 || (year == 16 && week >= 14);
    }
    let prefix_len = version
        .find(|ch: char| !ch.is_ascii_digit() && ch != '.')
        .unwrap_or(version.len());
    let numeric = &version[..prefix_len];
    if numeric.is_empty() {
        return false;
    }
    let mut parts = Vec::new();
    for segment in numeric.split('.') {
        if segment.is_empty() {
            return false;
        }
        let Ok(value) = segment.parse::<u32>() else {
            return false;
        };
        parts.push(value);
    }
    let major = parts[0];
    if major >= 2 {
        return true;
    }
    if major != 1 || parts.len() < 2 {
        return false;
    }
    let minor = parts[1];
    if minor >= 10 {
        return true;
    }
    if minor < 9 {
        return false;
    }
    if parts.len() >= 3 {
        return true;
    }
    let suffix = version[prefix_len..].trim();
    if suffix.is_empty() {
        return true;
    }
    let lower = suffix.to_ascii_lowercase();
    if let Some(rest) = lower
        .strip_prefix("-rc")
        .or_else(|| lower.strip_prefix(" rc"))
    {
        let rest = rest.trim_start_matches(['-', ' ']);
        return !rest.is_empty()
            && rest.bytes().all(|b| b.is_ascii_digit())
            && rest.parse::<u32>().is_ok_and(|n| n >= 1);
    }
    if let Some(rest) = lower
        .strip_prefix("-pre-release-")
        .or_else(|| lower.strip_prefix(" pre-release "))
        .or_else(|| lower.strip_prefix("-pre"))
    {
        let rest = rest.trim_start_matches(['-', ' ']);
        return !rest.is_empty()
            && rest.bytes().all(|b| b.is_ascii_digit())
            && rest.parse::<u32>().is_ok_and(|n| n >= 4);
    }
    false
}

/// Locates `<working_dir>/server.properties` strictly inside `root`, allowing a missing file for
/// init and rejecting traversal, symlink escapes, reserved `.mcpm` paths, and non-regular targets.
pub fn properties_path_from_working_dir(
    root: &Path,
    working_dir: Option<&str>,
) -> Result<PathBuf> {
    crate::local::managed::process::resolve_working_dir_file(root, working_dir, "server.properties")
}

/// Locates `<Java working directory>/server.properties`, allowing a missing file for init.
/// The configured directory must stay under the server root and outside MCPM reserved paths.
pub fn properties_path_from_launch(root: &Path, launch: Option<&LaunchConfig>) -> Result<PathBuf> {
    properties_path_from_working_dir(
        root,
        launch.and_then(|launch| launch.process.working_directory.as_deref()),
    )
}

/// Locates the fixed properties file in a caller-validated, normalized Java working directory.
/// A missing file is allowed; symlinks and all other non-regular targets are rejected.
pub fn properties_path_in_working_directory(directory: &Path) -> Result<PathBuf> {
    crate::local::managed::process::validate_target_regular_file(directory, "server.properties")
}

/// Read-only inspection of `server.properties` RCON state for `init` Console prompting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InitRconProbe {
    /// `enable-rcon=true`, valid `rcon.port` (`1..=65535`), and non-empty `rcon.password`.
    AlreadyComplete,
    /// RCON is disabled, absent, or enabled with missing/invalid port or password.
    NeedsPrompt {
        currently_enabled: bool,
        existing_port: Option<u16>,
        has_password: bool,
        invalid_port: Option<String>,
    },
    /// `server.properties` exists but failed to read or parse.
    ParseFailed { reason: String },
}

/// Inspects `server.properties` RCON readiness without exposing any existing plaintext password.
pub fn inspect_rcon_for_init(path: &Path) -> InitRconProbe {
    let inspect = || {
        let properties = Properties::read(path)?;
        let (currently_enabled, existing_port, has_password, invalid_port) =
            if let Some(properties) = &properties {
                let rcon = properties.rcon();
                let (existing_port, invalid_port) = match rcon.port()? {
                    PortField::Valid(port) => (Some(port.get()), None),
                    PortField::Invalid { raw, .. } => (None, Some(raw.into_owned())),
                    PortField::Missing | PortField::Empty => (None, None),
                };
                (
                    rcon.enabled()?,
                    existing_port,
                    rcon.has_password()?,
                    invalid_port,
                )
            } else {
                (false, None, false, None)
            };
        Ok(if currently_enabled && existing_port.is_some() && has_password {
            InitRconProbe::AlreadyComplete
        } else {
            InitRconProbe::NeedsPrompt {
                currently_enabled,
                existing_port,
                has_password,
                invalid_port,
            }
        })
    };
    inspect().unwrap_or_else(|error: anyhow::Error| InitRconProbe::ParseFailed {
        reason: format!("{error:#}"),
    })
}

/// Validated write plan for explicit `--rcon` / `--rcon-port` / `--rcon-password` requests.
/// Captures the exact serialized output from the validated snapshot to avoid read/write TOCTOU.
/// Deliberately omits `Debug` to avoid leaking plaintext passwords.
pub enum PreparedRconWrite {
    Create { port: u16, password: String },
    Update { final_port: u16, bytes: Vec<u8> },
}

/// Validates and merges explicit CLI RCON options against a single snapshot of `server.properties`.
///
/// Fails if `server.properties` is unreadable/malformed or if either `rcon.port` or
/// `rcon.password` remains unspecified after applying explicit overrides.
pub fn prepare_explicit_rcon(
    path: &Path,
    port_override: Option<u16>,
    password_override: Option<String>,
) -> Result<PreparedRconWrite> {
    if let Some(port) = port_override {
        ensure!(port > 0, "RCON port must be between 1 and 65535");
    }
    if let Some(password) = &password_override {
        ensure!(!password.is_empty(), "RCON password must not be empty");
    }
    let raw = match fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => {
            return Err(error)
                .with_context(|| format!("failed to read RCON properties from {path:?}"));
        }
    };
    let Some(raw) = raw else {
        let Some(port) = port_override else {
            bail!("server.properties does not exist at {path:?} and --rcon-port was not provided");
        };
        let Some(password) = password_override else {
            bail!(
                "server.properties does not exist at {path:?} and --rcon-password was not provided"
            );
        };
        return Ok(PreparedRconWrite::Create { port, password });
    };

    let properties = parse_document(&raw)
        .with_context(|| format!("failed to parse RCON properties from {path:?}"))?;
    let rcon = properties.rcon();

    let (final_port, write_port) = match port_override {
        Some(port) => (port, Some(port)),
        None => match rcon.port()? {
            PortField::Valid(port) => (port.get(), None),
            PortField::Missing | PortField::Empty => {
                bail!(
                    "rcon.port is not set in {path:?}; pass --rcon-port or configure it in server.properties"
                )
            }
            PortField::Invalid { raw, error } => {
                return Err(rcon_port_error(&raw, error)).with_context(|| {
                    format!(
                        "rcon.port in {path:?} is invalid ({raw:?}); pass --rcon-port or fix server.properties"
                    )
                });
            }
        },
    };

    let write_password = match password_override {
        Some(password) => Some(password),
        None => {
            ensure!(
                rcon.has_password()?,
                "rcon.password is not set in {path:?}; pass --rcon-password or configure it in server.properties"
            );
            None
        }
    };

    let mut updated = upsert_key(Some(&raw), "enable-rcon", "true")?;
    if let Some(port) = write_port {
        updated = upsert_key(Some(&updated), "rcon.port", &port.to_string())?;
    }
    if let Some(password) = write_password {
        updated = upsert_key(Some(&updated), "rcon.password", &password)?;
    }

    Ok(PreparedRconWrite::Update {
        final_port,
        bytes: updated,
    })
}

/// Applies a validated [`PreparedRconWrite`] losslessly, returning the effective RCON port.
pub fn apply_prepared_rcon(path: &Path, plan: PreparedRconWrite) -> Result<u16> {
    match plan {
        PreparedRconWrite::Create { port, password } => {
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                fs::create_dir_all(parent)
                    .with_context(|| format!("failed to create directory {parent:?}"))?;
            }
            create_rcon(path, port, &password)?;
            Ok(port)
        }
        PreparedRconWrite::Update { final_port, bytes } => {
            journal::atomic_replace_preserving_permissions(path, &bytes, true)?;
            Ok(final_port)
        }
    }
}

/// Outcome of enabling RCON from the Console interactive prompt.
pub struct InteractiveRconEnabled {
    pub port: u16,
    pub generated_password: Option<String>,
}

/// Enables RCON from an interactive Console confirmation, creating `server.properties` if absent
/// or losslessly upserting only the needed keys from a single parsed snapshot if present.
pub fn apply_interactive_enable(
    path: &Path,
    port: Option<u16>,
    generate_password: bool,
) -> Result<InteractiveRconEnabled> {
    if let Some(port) = port {
        ensure!(port > 0, "RCON port must be between 1 and 65535");
    }
    let raw = match fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => {
            return Err(error)
                .with_context(|| format!("failed to read existing properties {path:?}"));
        }
    };
    let Some(raw) = raw else {
        let port = port.unwrap_or(DEFAULT_RCON_PORT);
        let password = uuid::Uuid::new_v4().to_string();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create directory {parent:?}"))?;
        }
        create_rcon(path, port, &password)?;
        return Ok(InteractiveRconEnabled {
            port,
            generated_password: Some(password),
        });
    };

    let properties =
        parse_document(&raw).with_context(|| format!("failed to parse properties {path:?}"))?;
    let rcon = properties.rcon();

    let (effective_port, write_port) = match port {
        Some(port) => (port, Some(port)),
        None => match rcon.port()? {
            PortField::Valid(port) => (port.get(), None),
            _ => (DEFAULT_RCON_PORT, Some(DEFAULT_RCON_PORT)),
        },
    };
    let generated_password =
        (generate_password || !rcon.has_password()?).then(|| uuid::Uuid::new_v4().to_string());

    let mut updated = upsert_key(Some(&raw), "enable-rcon", "true")?;
    if let Some(port) = write_port {
        updated = upsert_key(Some(&updated), "rcon.port", &port.to_string())?;
    }
    if let Some(password) = &generated_password {
        updated = upsert_key(Some(&updated), "rcon.password", password)?;
    }
    journal::atomic_replace_preserving_permissions(path, &updated, true)?;
    Ok(InteractiveRconEnabled {
        port: effective_port,
        generated_password,
    })
}

/// Losslessly sets `enable-rcon=false` on an existing readable `server.properties`.
pub fn apply_disable_rcon(path: &Path) -> Result<()> {
    let raw = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(error)
                .with_context(|| format!("failed to read existing properties {path:?}"));
        }
    };
    parse_document(&raw).with_context(|| format!("failed to parse properties {path:?}"))?;
    let updated = upsert_key(Some(&raw), "enable-rcon", "false")?;
    journal::atomic_replace_preserving_permissions(path, &updated, false)
}

fn rcon_port_error(raw: &str, error: ParseIntError) -> anyhow::Error {
    if *error.kind() == IntErrorKind::Zero {
        anyhow::anyhow!("rcon.port must be between 1 and 65535")
    } else {
        anyhow::Error::new(error).context(format!("invalid rcon.port {raw:?}"))
    }
}

fn parse_weekly_snapshot(version: &str) -> Option<(u32, u32)> {
    let lower = version.to_ascii_lowercase();
    let (year_str, rest) = lower.split_once('w')?;
    if year_str.len() != 2 || !year_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let week_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if week_len == 0 {
        return None;
    }
    let tail = &rest[week_len..];
    if tail.is_empty() || !tail.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    Some((year_str.parse().ok()?, rest[..week_len].parse().ok()?))
}
