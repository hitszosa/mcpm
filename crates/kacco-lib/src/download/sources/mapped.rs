//! Boundary-aware URL-prefix mappings for compatible mirrors and custom endpoints.

use std::{collections::HashMap, fmt, sync::Arc};

use anyhow::{Result, ensure};
use url::Url;

use crate::download::{Catalog, DownloadSource, MappingTable, StaticForwarding, UrlMapping};

/// A named source with ordered mappings; equally specific mappings may provide
/// multiple addresses. Only mappings with the longest matching path apply.
#[derive(Clone)]
pub struct MappedSource {
    id: String,
    display_name: Option<String>,
    copyright: Option<kacco_rich::Rich>,
    mappings: Vec<UrlMapping>,
    catalog: Option<Arc<dyn Catalog>>,
}

impl MappedSource {
    pub fn new(id: impl Into<String>, mappings: Vec<UrlMapping>) -> Result<Self> {
        let id = id.into();
        ensure!(!id.trim().is_empty(), "download source ID cannot be empty");
        Ok(Self {
            id,
            display_name: None,
            copyright: None,
            mappings,
            catalog: None,
        })
    }

    /// Attaches optional display name and rich attribution notice to this mirror source.
    pub fn with_metadata(
        mut self,
        display_name: Option<String>,
        copyright: Option<kacco_rich::Rich>,
    ) -> Self {
        self.display_name = display_name.and_then(|name| {
            let trimmed = name.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        });
        self.copyright = copyright;
        self
    }

    /// Attaches a mirror-specific catalog protocol to this source.
    pub fn with_catalog(mut self, catalog: Arc<dyn Catalog>) -> Self {
        self.catalog = Some(catalog);
        self
    }

    fn mapped(&self, url: &Url, reverse: bool) -> Vec<Url> {
        let matching: Vec<_> = self
            .mappings
            .iter()
            .filter_map(|mapping| {
                let (from, to) = if reverse {
                    (mapping.mirror(), mapping.original())
                } else {
                    (mapping.original(), mapping.mirror())
                };
                translate(url, from, to).map(|translated| (from.path().len(), translated))
            })
            .collect();
        let longest = matching.iter().map(|(length, _)| *length).max();
        let mut urls = Vec::new();
        for (length, url) in matching {
            if Some(length) == longest && !urls.contains(&url) {
                urls.push(url);
            }
        }
        urls
    }
}

impl fmt::Debug for MappedSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MappedSource")
            .field("id", &self.id)
            .field("display_name", &self.display_name)
            .field("has_copyright", &self.copyright.is_some())
            .field("mappings", &self.mappings)
            .field("has_catalog", &self.catalog.is_some())
            .finish()
    }
}

impl DownloadSource for MappedSource {
    fn id(&self) -> &str {
        &self.id
    }

    fn display_name(&self) -> Option<&str> {
        self.display_name.as_deref()
    }

    fn copyright(&self) -> Option<&kacco_rich::Rich> {
        self.copyright.as_ref()
    }

    fn translate(&self, original: &Url) -> Result<Vec<Url>> {
        Ok(self.mapped(original, false))
    }

    fn original_url(&self, url: &Url) -> Result<Option<Url>> {
        let mut originals = self.mapped(url, true);
        Ok((originals.len() == 1).then(|| originals.remove(0)))
    }

    fn static_forwarding(&self) -> Result<Option<StaticForwarding>> {
        if self.mappings.is_empty() {
            return Ok(None);
        }

        // Group ordered deduplicated mirror targets per unique original prefix so every
        // target declared for a prefix is preserved in `translate()` order.
        let mut prefix_order: Vec<&Url> = Vec::new();
        let mut grouped: HashMap<&Url, Vec<&UrlMapping>> = HashMap::new();
        for mapping in &self.mappings {
            let group = grouped.entry(mapping.original()).or_insert_with(|| {
                prefix_order.push(mapping.original());
                Vec::new()
            });
            if !group.iter().any(|existing| existing.mirror() == mapping.mirror()) {
                group.push(mapping);
            }
        }

        // Emit `layer_count` complete tables so longer prefixes shadow shorter multi-target
        // prefixes identically across every layer (matching `translate()`'s longest-prefix rule).
        let layer_count = grouped.values().map(Vec::len).max().unwrap_or(0);
        let mut tables = Vec::with_capacity(layer_count);
        for layer in 0..layer_count {
            let entries = prefix_order
                .iter()
                .map(|prefix| {
                    let group = &grouped[prefix];
                    group[layer.min(group.len() - 1)].clone()
                })
                .collect();
            tables.push(MappingTable::new(entries)?);
        }

        Ok(Some(StaticForwarding::tables(tables)?))
    }

    fn catalog(&self) -> Option<&dyn Catalog> {
        self.catalog.as_deref()
    }
}

fn translate(url: &Url, from: &Url, to: &Url) -> Option<Url> {
    if url.origin() != from.origin() || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let suffix = url.path().strip_prefix(from.path())?;
    let mut translated = to.clone();
    translated.set_path(&format!("{}{suffix}", to.path()));
    translated.set_query(url.query());
    translated.set_fragment(url.fragment());
    Some(translated)
}
