//! Complete Host cache-write policy; no cross-machine publication tokens or staged RPC inputs.

use super::super::{
    loading::{ScopeInput, selection::SelectionInput},
    source::Configuration,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct Input {
    pub scope: ScopeInput,
    pub selection: SelectionInput,
    pub options: StoreOptions,
    pub identification: Option<IdentificationOptions>,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct StoreOptions {
    /// `None` resolves to Host `backend/cache.toml` `[transfer].mods_cache`.
    #[serde(default)]
    pub mode: Option<crate::operations::cache::TransferPreference>,
    pub force: bool,
    /// `None` resolves to Host `backend/runtime.toml` `[execution].parallelism`.
    #[serde(default)]
    pub parallelism: Option<usize>,
    pub metadata: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdentificationOptions {
    pub sources: Vec<Configuration>,
    pub force: bool,
    #[serde(default)]
    pub mirror_overrides: crate::config::MirrorOverrides,
}
