//! Minecraft Server console dialect: RCON-backed dynamic catalog status mapping, `help` parser,
//! and specialized `gamerule` argument grammar.

use super::{CatalogNotice, CatalogState, CommandSpec, EmptyMessage, HostDialect, SlashRule};
use kacco::operations::shim::{RconStatus, RuntimeState};

// Private Modules

mod gamerule;
mod help_parser;

pub(crate) use help_parser::help_page_count;
pub(in super::super) use help_parser::parse_pages;

/// Host console dialect for Minecraft Server attach sessions.
pub(in super::super) struct MinecraftDialect;

impl HostDialect for MinecraftDialect {
    fn input_heading(&self) -> &'static str {
        "Command Input"
    }

    fn leading_ws_warning(&self) -> &'static str {
        "Leading spaces: Minecraft may not recognize this command"
    }

    fn disallowed_slash(&self) -> Option<SlashRule> {
        None
    }

    fn initial_catalog(&self) -> (CatalogState, Vec<CommandSpec>) {
        (CatalogState::Pending, Vec::new())
    }

    fn catalog_notice(&self, state: CatalogState, runtime: RuntimeState) -> Option<CatalogNotice> {
        match state {
            CatalogState::Static | CatalogState::Ready => None,
            CatalogState::Failed => Some(CatalogNotice::Message(EmptyMessage {
                text: "Failed to fetch server help",
                is_error: true,
            })),
            CatalogState::Pending => {
                if runtime.is_stopping() || runtime.is_exited() {
                    return Some(CatalogNotice::Fold);
                }
                match runtime.rcon() {
                    Some(RconStatus::Unavailable) | None => Some(CatalogNotice::Fold),
                    Some(RconStatus::Unknown) => Some(CatalogNotice::Message(EmptyMessage {
                        text: "Waiting for RCON to fetch server commands",
                        is_error: false,
                    })),
                    Some(RconStatus::Connected) => Some(CatalogNotice::Message(EmptyMessage {
                        text: "Fetching server commands via RCON...",
                        is_error: false,
                    })),
                }
            }
        }
    }
}
