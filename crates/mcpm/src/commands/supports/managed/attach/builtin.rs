//! Attach `@` built-in command registry, hint metadata, and command-head dispatcher.

use crate::display::server::attach::{BuiltinHint, BuiltinSyntax, ValidityPolicy};
use kacco::workspace::HostDomain;

/// Parsed frontend `@` built-in command ready for execution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Builtin<'a> {
    Detach,
    Stop,
    Kill,
    Speed,
    Debug(&'a str),
}

impl Builtin<'_> {
    fn kind(self) -> BuiltinKind {
        match self {
            Self::Detach => BuiltinKind::Detach,
            Self::Stop => BuiltinKind::Stop,
            Self::Kill => BuiltinKind::Kill,
            Self::Speed => BuiltinKind::Speed,
            Self::Debug(_) => BuiltinKind::Debug,
        }
    }

    /// Lifecycle readiness policy derived from the authoritative [`SPECS`] registry.
    pub fn validity(self) -> ValidityPolicy {
        spec_for(self.kind()).validity
    }
}

/// Outcome of command-head dispatch on a submitted attach input line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Dispatch<'a> {
    /// Recognized `@` built-in command with valid arguments.
    Builtin(Builtin<'a>),
    /// Recognized `@` built-in command with invalid arguments, or unknown single-`@` head;
    /// rejected locally without forwarding to Java.
    Invalid {
        source: &'static str,
        message: String,
    },
    /// `@@...` escape: strip one leading `@` and send the remainder literally to Java.
    EscapedLiteral(&'a str),
    /// Normal host console line to send literally to Java.
    Console(&'a str),
}

impl Dispatch<'_> {
    /// Readiness policy governing whether submission should request double-Enter confirmation.
    pub fn validity(&self) -> ValidityPolicy {
        match self {
            Self::Builtin(builtin) => builtin.validity(),
            Self::Invalid { .. } => ValidityPolicy::Always,
            Self::EscapedLiteral(_) | Self::Console(_) => ValidityPolicy::RequiresDone,
        }
    }
}

/// Returns hint registration metadata for all frontend `@` built-ins in `domain`.
pub(super) fn hints(domain: HostDomain) -> impl Iterator<Item = BuiltinHint> {
    SPECS.iter().map(move |spec| BuiltinHint {
        name: spec.name,
        description: match domain {
            HostDomain::Server => spec.server_desc,
            HostDomain::Node => spec.node_desc,
        },
        validity: spec.validity,
        syntax: spec.syntax,
    })
}

/// Dispatches a submitted attach line by command head, passing raw tail strings to command parsers.
pub(super) fn dispatch(text: &str) -> Dispatch<'_> {
    if !text.starts_with('@') {
        return Dispatch::Console(text);
    }
    if text.starts_with("@@") {
        return Dispatch::EscapedLiteral(&text[1..]);
    }
    let head_end = text.find(char::is_whitespace).unwrap_or(text.len());
    let head = &text[..head_end];
    let tail = &text[head_end..];
    let Some(spec) = SPECS.iter().find(|entry| entry.name == head) else {
        return Dispatch::Invalid {
            source: "builtin",
            message: format!("unknown built-in command {head:?}; use @{head} to send literally"),
        };
    };
    let trimmed = tail.trim();
    match spec.syntax {
        BuiltinSyntax::NoArgs => {
            if trimmed.is_empty() {
                Dispatch::Builtin(match spec.kind {
                    BuiltinKind::Detach => Builtin::Detach,
                    BuiltinKind::Stop => Builtin::Stop,
                    BuiltinKind::Kill => Builtin::Kill,
                    BuiltinKind::Speed => Builtin::Speed,
                    BuiltinKind::Debug => unreachable!(),
                })
            } else {
                Dispatch::Invalid {
                    source: spec.source,
                    message: format!("unexpected argument {trimmed:?}; usage: {}", spec.name),
                }
            }
        }
        BuiltinSyntax::Debug => Dispatch::Builtin(Builtin::Debug(trimmed)),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BuiltinKind {
    Detach,
    Stop,
    Kill,
    Speed,
    Debug,
}

struct BuiltinSpec {
    kind: BuiltinKind,
    name: &'static str,
    source: &'static str,
    server_desc: &'static str,
    node_desc: &'static str,
    validity: ValidityPolicy,
    syntax: BuiltinSyntax,
}

const SPECS: &[BuiltinSpec] = &[
    BuiltinSpec {
        kind: BuiltinKind::Detach,
        name: "@detach",
        source: "detach",
        server_desc: "detach without stopping Java",
        node_desc: "detach without stopping Java",
        validity: ValidityPolicy::Always,
        syntax: BuiltinSyntax::NoArgs,
    },
    BuiltinSpec {
        kind: BuiltinKind::Stop,
        name: "@stop",
        source: "stop",
        server_desc: "send stop; never force-kill",
        node_desc: "send graceful shutdown; never force-kill",
        validity: ValidityPolicy::RequiresDone,
        syntax: BuiltinSyntax::NoArgs,
    },
    BuiltinSpec {
        kind: BuiltinKind::Kill,
        name: "@kill",
        source: "kill",
        server_desc: "force-kill Java",
        node_desc: "force-kill Java",
        validity: ValidityPolicy::Always,
        syntax: BuiltinSyntax::NoArgs,
    },
    BuiltinSpec {
        kind: BuiltinKind::Speed,
        name: "@speed",
        source: "speed",
        server_desc: "toggle compact 100ms AVG / full traffic rates",
        node_desc: "toggle compact 100ms AVG / full traffic rates",
        validity: ValidityPolicy::Always,
        syntax: BuiltinSyntax::NoArgs,
    },
    BuiltinSpec {
        kind: BuiltinKind::Debug,
        name: "@debug",
        source: "debug",
        server_desc: "set a frontend debug variable",
        node_desc: "set a frontend debug variable",
        validity: ValidityPolicy::Always,
        syntax: BuiltinSyntax::Debug,
    },
];

fn spec_for(kind: BuiltinKind) -> &'static BuiltinSpec {
    SPECS
        .iter()
        .find(|spec| spec.kind == kind)
        .expect("every BuiltinKind must be registered in SPECS")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatches_by_command_head_rejects_extra_args_and_unescapes_double_at() {
        assert_eq!(dispatch("@stop"), Dispatch::Builtin(Builtin::Stop));
        assert_eq!(dispatch("@stop   "), Dispatch::Builtin(Builtin::Stop));
        assert!(matches!(
            dispatch("@stop now"),
            Dispatch::Invalid {
                source: "stop",
                ..
            }
        ));
        assert!(matches!(
            dispatch("@detach now"),
            Dispatch::Invalid {
                source: "detach",
                ..
            }
        ));
        assert_eq!(
            dispatch("@debug display_content_range true"),
            Dispatch::Builtin(Builtin::Debug("display_content_range true"))
        );
        assert_eq!(
            dispatch("@debug\tflag"),
            Dispatch::Builtin(Builtin::Debug("flag"))
        );
        assert!(matches!(
            dispatch("@debugging"),
            Dispatch::Invalid {
                source: "builtin",
                ..
            }
        ));
        assert_eq!(dispatch("@@stop"), Dispatch::EscapedLiteral("@stop"));
        assert_eq!(
            dispatch("@@stop now"),
            Dispatch::EscapedLiteral("@stop now")
        );
        assert_eq!(dispatch("  @stop"), Dispatch::Console("  @stop"));
    }
}
