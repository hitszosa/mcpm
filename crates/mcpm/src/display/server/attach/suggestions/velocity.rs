//! Fixed built-in Velocity console command catalog and static first-argument completion.
//!
//! Covers console-usable commands from PaperMC's Velocity built-in commands reference, excluding
//! player-only `server` and internal `velocity:callback`. Velocity console commands do not use a
//! leading `/`.

use super::{
    Command, CommandKind,
    syntax::{Candidate, CandidateEmphasis, Syntax, SyntaxChecker, SyntaxQuery, next_token},
};
use std::borrow::Cow;

const VELOCITY_SUBCOMMANDS: &[StaticArg] = &[
    StaticArg {
        name: "plugins",
        description: "list active plugins",
    },
    StaticArg {
        name: "info",
        description: "show Velocity version and instance info",
    },
    StaticArg {
        name: "reload",
        description: "reload configuration from velocity.toml",
    },
    StaticArg {
        name: "dump",
        description: "generate an anonymized proxy dump for support",
    },
    StaticArg {
        name: "heap",
        description: "generate a JVM heap dump in the dumps folder",
    },
];

const GLIST_ARGS: &[StaticArg] = &[StaticArg {
    name: "all",
    description: "list players per server",
}];

/// Returns the fixed built-in Velocity console commands.
pub(super) fn commands() -> Vec<Command> {
    vec![
        Command {
            kind: CommandKind::Velocity,
            name: Cow::Borrowed("velocity"),
            description: Some("manage the Velocity proxy"),
            syntax: Syntax::checked(StaticFirstArgSyntax {
                summary: "(plugins|info|reload|dump|heap)",
                choices: VELOCITY_SUBCOMMANDS,
            }),
            validity: super::ValidityPolicy::RequiresDone,
            alias: None,
        },
        Command {
            kind: CommandKind::Velocity,
            name: Cow::Borrowed("shutdown"),
            description: Some("gracefully shut down the proxy"),
            syntax: Syntax::plain("[reason]"),
            validity: super::ValidityPolicy::RequiresDone,
            alias: None,
        },
        Command {
            kind: CommandKind::Velocity,
            name: Cow::Borrowed("glist"),
            description: Some("view online players on the proxy"),
            syntax: Syntax::checked(StaticFirstArgSyntax {
                summary: "[all]",
                choices: GLIST_ARGS,
            }),
            validity: super::ValidityPolicy::RequiresDone,
            alias: None,
        },
        Command {
            kind: CommandKind::Velocity,
            name: Cow::Borrowed("send"),
            description: Some("send players to another server"),
            syntax: Syntax::plain("<player|all> <server>"),
            validity: super::ValidityPolicy::RequiresDone,
            alias: None,
        },
    ]
}

struct StaticArg {
    name: &'static str,
    description: &'static str,
}

/// Non-validating first-argument completer for fixed Velocity subcommands/options.
struct StaticFirstArgSyntax {
    summary: &'static str,
    choices: &'static [StaticArg],
}

impl StaticFirstArgSyntax {
    fn candidates(&self) -> Vec<Candidate<'static>> {
        self.choices
            .iter()
            .map(|entry| Candidate {
                text: entry.name,
                description: Some(entry.description),
                emphasis: CandidateEmphasis::Primary,
                append_space: false,
            })
            .collect()
    }
}

impl SyntaxChecker for StaticFirstArgSyntax {
    fn summary(&self) -> &str {
        self.summary
    }

    fn query<'a, 'input>(&'a self, arguments: &'input str) -> SyntaxQuery<'a, 'input> {
        let Some(first) = next_token(arguments, 0) else {
            return SyntaxQuery {
                candidates: self.candidates(),
                prefix: "",
                replacement: 0..0,
                diagnostic: None,
            };
        };

        let known = self.choices.iter().any(|entry| entry.name == first.text);
        if known && first.complete {
            let end = arguments.len();
            return SyntaxQuery {
                candidates: Vec::new(),
                prefix: "",
                replacement: end..end,
                diagnostic: None,
            };
        }

        SyntaxQuery {
            candidates: self.candidates(),
            prefix: first.text,
            replacement: first.range,
            diagnostic: None,
        }
    }
}
