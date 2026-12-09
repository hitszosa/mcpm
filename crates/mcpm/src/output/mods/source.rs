//! Output contract mirror for `mcpm-tools mods source` (`search`, `files`, `download`, `identify`).

#[allow(unused_imports)] // Mirror re-exports for 1:1 command contract discoverability
pub(crate) use crate::output::shared::source::{
    download::{
        MODE as DOWNLOAD_MODE, Output as DownloadOutput, json::DownloadReport as DownloadJson,
    },
    files::{
        FilesColumn, MULTI_MODE as FILES_MULTI_MODE, Output as FilesOutput,
        SINGLE_COLUMNS_MODE as FILES_SINGLE_COLUMNS_MODE, SINGLE_MODE as FILES_SINGLE_MODE,
        json::FilesReport as FilesJson, mode as files_mode,
    },
    identify::{
        IdentifyColumn, MODE as IDENTIFY_MODE, Output as IdentifyOutput,
        json::IdentifyReport as IdentifyJson,
    },
    search::{
        COLUMNS_MODE as SEARCH_COLUMNS_MODE, MODE as SEARCH_MODE, Output as SearchOutput,
        SearchColumn, json::SearchReport as SearchJson, mode as search_mode,
    },
};
