//! Download-source contract and static URL-forwarding types without transport behavior.

use std::collections::HashSet;

use anyhow::{Result, ensure};
use url::Url;

use super::Catalog;

/// A configured website's URL mapping rules. Implementations perform no I/O.
pub trait DownloadSource: Send + Sync {
    /// Stable identity used in configuration and diagnostics.
    fn id(&self) -> &str;

    /// Optional human-readable name for notices and diagnostics.
    fn display_name(&self) -> Option<&str> {
        None
    }

    /// Optional rich attribution notice reported the first time this source is contacted.
    fn copyright(&self) -> Option<&kacco_rich::Rich> {
        None
    }

    /// Translates an original URL into this source's addresses, in attempt order.
    /// An empty list means unsupported. Errors indicate invalid rules or input.
    fn translate(&self, original: &Url) -> Result<Vec<Url>>;

    /// Restores a known mirror URL only when its original address is unambiguous.
    /// This lets target wrappers route URLs embedded in mirror metadata again.
    fn original_url(&self, _url: &Url) -> Result<Option<Url>> {
        Ok(None)
    }

    /// Expresses this source's static URL-forwarding capability when possible.
    ///
    /// - `Ok(None)`: dynamic or unmapped source; cannot be exported as static rules.
    /// - `Ok(Some(StaticForwarding::Direct))`: forwards original URLs unmodified.
    /// - `Ok(Some(StaticForwarding::Tables(tables)))`: ordered non-empty prefix-rewrite tables.
    fn static_forwarding(&self) -> Result<Option<StaticForwarding>> {
        Ok(None)
    }

    /// Optional mirror-specific version catalog protocol. Returning `None` uses
    /// the official catalog protocol translated through [`DownloadSource::translate`].
    fn catalog(&self) -> Option<&dyn Catalog> {
        None
    }
}

/// Pure static URL-forwarding capability exported by a [`DownloadSource`].
///
/// Expresses direct pass-through vs. static prefix rewriting explicitly so callers never
/// overload an empty mapping table to guess whether a source represents direct upstream access.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaticForwarding {
    /// Passes every HTTP(S) URL unmodified to its original upstream address.
    Direct,
    /// Rewrites matching directory prefixes using one or more ordered non-empty
    /// longest-prefix-first tables, preserving multi-target priority of
    /// [`DownloadSource::translate`].
    Tables(Vec<MappingTable>),
}

impl StaticForwarding {
    /// Constructs a validated multi-layer static table descriptor (guaranteed non-empty).
    pub fn tables(tables: Vec<MappingTable>) -> Result<Self> {
        ensure!(
            !tables.is_empty(),
            "static forwarding tables must contain at least one mapping table"
        );
        Ok(Self::Tables(tables))
    }
}

/// Non-empty ordered static URL-prefix rewrite rules with unique original prefixes, sorted
/// stably by original path length descending (longest path prefix first).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MappingTable {
    entries: Vec<UrlMapping>,
}

impl MappingTable {
    /// Creates a validated, non-empty mapping table sorted longest-prefix-first.
    pub fn new(mut entries: Vec<UrlMapping>) -> Result<Self> {
        ensure!(
            !entries.is_empty(),
            "mapping table must contain at least one URL prefix rule"
        );
        {
            let mut seen = HashSet::with_capacity(entries.len());
            for entry in &entries {
                ensure!(
                    seen.insert(entry.original()),
                    "duplicate original URL prefix in mapping table: {}",
                    entry.original()
                );
            }
        }
        entries.sort_by_key(|entry| std::cmp::Reverse(entry.original().path().len()));
        Ok(Self { entries })
    }

    pub fn entries(&self) -> &[UrlMapping] {
        &self.entries
    }
}

/// Original and mirror directory prefixes. Query strings and fragments belong
/// to the requested URL, never the mapping configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UrlMapping {
    original: Url,
    mirror: Url,
}

impl UrlMapping {
    pub fn new(original: Url, mirror: Url) -> Result<Self> {
        for prefix in [&original, &mirror] {
            ensure!(
                matches!(prefix.scheme(), "http" | "https")
                    && prefix.host_str().is_some()
                    && prefix.username().is_empty()
                    && prefix.password().is_none()
                    && prefix.query().is_none()
                    && prefix.fragment().is_none()
                    && prefix.path().ends_with('/'),
                "URL mapping requires an HTTP(S) directory prefix without credentials, query, or fragment: {prefix}"
            );
        }
        Ok(Self { original, mirror })
    }

    pub fn original(&self) -> &Url {
        &self.original
    }

    pub fn mirror(&self) -> &Url {
        &self.mirror
    }
}
