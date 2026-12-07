//! Velocity Node console dialect and fixed built-in console command catalog.
//!
//! Covers console-usable commands from PaperMC's Velocity built-in commands reference, excluding
//! player-only `server` and internal `velocity:callback`. Velocity console commands do not use a
//! leading `/`.

use super::{
    CatalogNotice, CatalogState, CommandSpec, HostDialect, SlashRule, ValidityPolicy,
    syntax::{Choice, Syntax},
};
use kacco::operations::shim::RuntimeState;
use std::borrow::Cow;

const LEADING_SLASH_DIAGNOSTIC: &str = "Velocity does not support leading '/'";
const LEADING_SLASH_NOTICE: &str = "Velocity does not support leading '/' · Tab removes '/'";

/// Host console dialect for Velocity Node attach sessions.
pub(in super::super) struct VelocityDialect;

impl HostDialect for VelocityDialect {
    fn input_heading(&self) -> &'static str {
        "Velocity Command Input"
    }

    fn leading_ws_warning(&self) -> &'static str {
        "Leading spaces: Velocity may not recognize this command"
    }

    fn disallowed_slash(&self) -> Option<SlashRule> {
        Some(SlashRule {
            diagnostic: LEADING_SLASH_DIAGNOSTIC,
            command_notice: LEADING_SLASH_NOTICE,
        })
    }

    fn initial_catalog(&self) -> (CatalogState, Vec<CommandSpec>) {
        (CatalogState::Static, commands())
    }

    fn catalog_notice(&self, _state: CatalogState, _runtime: RuntimeState) -> Option<CatalogNotice> {
        None
    }
}

fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            name: Cow::Borrowed("velocity"),
            display_prefix: "",
            description: Some("manage the Velocity proxy"),
            syntax: Syntax::enum_hints(
                "(plugins|info|reload|dump|heap)",
                vec![
                    Choice::primary("plugins").desc("list active plugins"),
                    Choice::primary("info").desc("show Velocity version and instance info"),
                    Choice::primary("reload").desc("reload configuration from velocity.toml"),
                    Choice::primary("dump").desc("generate an anonymized proxy dump for support"),
                    Choice::primary("heap")
                        .desc("generate a JVM heap dump in the dumps folder"),
                ],
            ),
            validity: ValidityPolicy::RequiresDone,
            alias: None,
        },
        CommandSpec {
            name: Cow::Borrowed("shutdown"),
            display_prefix: "",
            description: Some("gracefully shut down the proxy"),
            syntax: Syntax::free("[reason]"),
            validity: ValidityPolicy::RequiresDone,
            alias: None,
        },
        CommandSpec {
            name: Cow::Borrowed("glist"),
            display_prefix: "",
            description: Some("view online players on the proxy"),
            syntax: Syntax::enum_hints(
                "[all]",
                vec![Choice::primary("all").desc("list players per server")],
            ),
            validity: ValidityPolicy::RequiresDone,
            alias: None,
        },
        CommandSpec {
            name: Cow::Borrowed("send"),
            display_prefix: "",
            description: Some("send players to another server"),
            syntax: Syntax::free("<player|all> <server>"),
            validity: ValidityPolicy::RequiresDone,
            alias: None,
        },
    ]
}
