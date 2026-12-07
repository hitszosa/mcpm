//! Attach `@` built-in command registry, domain-scoped hint metadata, and command-head dispatcher.

use kacco::{operations::cluster::parse_route_segments, workspace::HostDomain};

use crate::display::attach::{BuiltinHint, BuiltinSyntax, RoutePreference, ValidityPolicy};

/// Explicit target selector for cluster-aware attach commands (`root`, `/`, or a subserver route).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum TargetArg {
    /// The cluster root Velocity Node (`/` or reserved keyword `root`, ASCII case-insensitive).
    Root,
    /// A managed cluster child route path relative to `Root` (e.g. `lobby`, `minigames/bed`).
    Subserver(Vec<String>),
}

impl TargetArg {
    /// Human-readable label used in notices before Host resolution (`"Root"` or `"@route/..."`).
    pub(super) fn display_label(&self) -> String {
        match self {
            Self::Root => "Root".to_owned(),
            Self::Subserver(segments) => format!("@{}", segments.join("/")),
        }
    }
}

/// Parsed frontend `@` built-in command ready for execution.
///
/// Leaving the optional target empty on `@status`, `@stop`, or `@kill` always targets the
/// currently monitored focus; targeting `Root` explicitly uses `root` or `/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Builtin<'a> {
    Detach,
    Status(Option<TargetArg>),
    Launch(TargetArg),
    Stop(Option<TargetArg>),
    Kill(Option<TargetArg>),
    Switch(TargetArg),
    Speed,
    Debug(&'a str),
}

impl Builtin<'_> {
    /// Lifecycle readiness policy derived from the authoritative [`SPECS`] registry.
    pub fn validity(&self) -> ValidityPolicy {
        match self {
            // Targeting an explicit server (`root`, `/`, or subserver) must never be gated by the
            // currently focused instance's readiness.
            Self::Stop(Some(_)) => ValidityPolicy::Always,
            Self::Stop(None) => ValidityPolicy::RequiresDoneOrRestarting,
            Self::Detach
            | Self::Status(_)
            | Self::Launch(_)
            | Self::Kill(_)
            | Self::Switch(_)
            | Self::Speed
            | Self::Debug(_) => ValidityPolicy::Always,
        }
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

/// Returns hint registration metadata for all frontend `@` built-ins available for `root_domain`.
pub(super) fn hints(root_domain: HostDomain) -> impl Iterator<Item = BuiltinHint> {
    SPECS.iter().filter_map(move |spec| {
        if spec.node_only && root_domain != HostDomain::Node {
            return None;
        }
        let (description, syntax) = match root_domain {
            HostDomain::Server => (spec.server_desc, spec.server_syntax),
            HostDomain::Node => (spec.node_desc, spec.node_syntax),
        };
        Some(BuiltinHint {
            name: spec.name,
            description,
            validity: spec.validity,
            syntax,
        })
    })
}

/// Dispatches a submitted attach line by command head against the session's `root_domain`.
pub(super) fn dispatch<'a>(text: &'a str, root_domain: HostDomain) -> Dispatch<'a> {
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
    if spec.node_only && root_domain != HostDomain::Node {
        return Dispatch::Invalid {
            source: spec.source,
            message: format!(
                "{} is only available when attached to a Velocity Node",
                spec.name
            ),
        };
    }

    let trimmed = tail.trim();
    let syntax = match root_domain {
        HostDomain::Server => spec.server_syntax,
        HostDomain::Node => spec.node_syntax,
    };

    match syntax {
        BuiltinSyntax::NoArgs => {
            if trimmed.is_empty() {
                Dispatch::Builtin(match spec.kind {
                    BuiltinKind::Detach => Builtin::Detach,
                    BuiltinKind::Status => Builtin::Status(None),
                    BuiltinKind::Stop => Builtin::Stop(None),
                    BuiltinKind::Kill => Builtin::Kill(None),
                    BuiltinKind::Speed => Builtin::Speed,
                    BuiltinKind::Launch | BuiltinKind::Switch | BuiltinKind::Debug => {
                        unreachable!()
                    }
                })
            } else {
                let message = if matches!(spec.node_syntax, BuiltinSyntax::OptionalTarget(_)) {
                    format!(
                        "{} does not accept a target argument in a standalone Server session; usage: {}",
                        spec.name, spec.name
                    )
                } else {
                    format!("unexpected argument {trimmed:?}; usage: {}", spec.name)
                };
                Dispatch::Invalid {
                    source: spec.source,
                    message,
                }
            }
        }
        BuiltinSyntax::Debug => Dispatch::Builtin(Builtin::Debug(trimmed)),
        BuiltinSyntax::OptionalTarget(_) => {
            let target = if trimmed.is_empty() {
                None
            } else {
                match parse_single_target(trimmed, spec) {
                    Ok(target) => Some(target),
                    Err(invalid) => return invalid,
                }
            };
            Dispatch::Builtin(match spec.kind {
                BuiltinKind::Status => Builtin::Status(target),
                BuiltinKind::Stop => Builtin::Stop(target),
                BuiltinKind::Kill => Builtin::Kill(target),
                BuiltinKind::Detach
                | BuiltinKind::Launch
                | BuiltinKind::Switch
                | BuiltinKind::Speed
                | BuiltinKind::Debug => unreachable!(),
            })
        }
        BuiltinSyntax::RequiredTarget(_) => {
            if trimmed.is_empty() {
                return Dispatch::Invalid {
                    source: spec.source,
                    message: format!("missing target; usage: {} <root|/|subserver>", spec.name),
                };
            }
            let target = match parse_single_target(trimmed, spec) {
                Ok(target) => target,
                Err(invalid) => return invalid,
            };
            Dispatch::Builtin(match spec.kind {
                BuiltinKind::Launch => Builtin::Launch(target),
                BuiltinKind::Switch => Builtin::Switch(target),
                _ => unreachable!(),
            })
        }
    }
}

fn parse_single_target<'a>(trimmed: &str, spec: &BuiltinSpec) -> Result<TargetArg, Dispatch<'a>> {
    let mut parts = trimmed.split_whitespace();
    let token = parts.next().unwrap_or_default();
    if let Some(extra) = parts.next() {
        let usage = match spec.node_syntax {
            BuiltinSyntax::RequiredTarget(_) => format!("{} <root|/|subserver>", spec.name),
            BuiltinSyntax::OptionalTarget(_) => format!("{} [root|/|subserver]", spec.name),
            _ => spec.name.to_owned(),
        };
        return Err(Dispatch::Invalid {
            source: spec.source,
            message: format!("unexpected argument {extra:?}; usage: {usage}"),
        });
    }
    if token == "/" || token.eq_ignore_ascii_case("root") {
        return Ok(TargetArg::Root);
    }
    parse_route_segments(token)
        .map(TargetArg::Subserver)
        .map_err(|error| Dispatch::Invalid {
            source: spec.source,
            message: error.to_string(),
        })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BuiltinKind {
    Detach,
    Status,
    Launch,
    Stop,
    Kill,
    Switch,
    Speed,
    Debug,
}

struct BuiltinSpec {
    kind: BuiltinKind,
    name: &'static str,
    source: &'static str,
    node_only: bool,
    server_desc: &'static str,
    node_desc: &'static str,
    validity: ValidityPolicy,
    server_syntax: BuiltinSyntax,
    node_syntax: BuiltinSyntax,
}

const SPECS: &[BuiltinSpec] = &[
    BuiltinSpec {
        kind: BuiltinKind::Detach,
        name: "@detach",
        source: "detach",
        node_only: false,
        server_desc: "detach without stopping Java",
        node_desc: "detach without stopping Java",
        validity: ValidityPolicy::Always,
        server_syntax: BuiltinSyntax::NoArgs,
        node_syntax: BuiltinSyntax::NoArgs,
    },
    BuiltinSpec {
        kind: BuiltinKind::Status,
        name: "@status",
        source: "status",
        node_only: false,
        server_desc: "show current server status",
        node_desc: "show current focus, root (/), or subserver status",
        validity: ValidityPolicy::Always,
        server_syntax: BuiltinSyntax::NoArgs,
        node_syntax: BuiltinSyntax::OptionalTarget(RoutePreference::Any),
    },
    BuiltinSpec {
        kind: BuiltinKind::Launch,
        name: "@launch",
        source: "launch",
        node_only: true,
        server_desc: "",
        node_desc: "launch root (/) or a cluster subserver in background",
        validity: ValidityPolicy::Always,
        server_syntax: BuiltinSyntax::NoArgs,
        node_syntax: BuiltinSyntax::RequiredTarget(RoutePreference::InactiveFirst),
    },
    BuiltinSpec {
        kind: BuiltinKind::Stop,
        name: "@stop",
        source: "stop",
        node_only: false,
        server_desc: "send stop; never force-kill",
        node_desc: "gracefully stop current focus, root (/), or subserver",
        validity: ValidityPolicy::RequiresDoneOrRestarting,
        server_syntax: BuiltinSyntax::NoArgs,
        node_syntax: BuiltinSyntax::OptionalTarget(RoutePreference::ActiveFirst),
    },
    BuiltinSpec {
        kind: BuiltinKind::Kill,
        name: "@kill",
        source: "kill",
        node_only: false,
        server_desc: "force-kill Java",
        node_desc: "force-kill current focus, root (/), or subserver",
        validity: ValidityPolicy::Always,
        server_syntax: BuiltinSyntax::NoArgs,
        node_syntax: BuiltinSyntax::OptionalTarget(RoutePreference::ActiveFirst),
    },
    BuiltinSpec {
        kind: BuiltinKind::Switch,
        name: "@switch",
        source: "switch",
        node_only: true,
        server_desc: "",
        node_desc: "switch active focus to root (/) or a subserver",
        validity: ValidityPolicy::Always,
        server_syntax: BuiltinSyntax::NoArgs,
        node_syntax: BuiltinSyntax::RequiredTarget(RoutePreference::ActiveFirst),
    },
    BuiltinSpec {
        kind: BuiltinKind::Speed,
        name: "@speed",
        source: "speed",
        node_only: false,
        server_desc: "toggle compact 100ms AVG / full traffic rates",
        node_desc: "toggle compact 100ms AVG / full traffic rates",
        validity: ValidityPolicy::Always,
        server_syntax: BuiltinSyntax::NoArgs,
        node_syntax: BuiltinSyntax::NoArgs,
    },
    BuiltinSpec {
        kind: BuiltinKind::Debug,
        name: "@debug",
        source: "debug",
        node_only: false,
        server_desc: "set a frontend debug variable",
        node_desc: "set a frontend debug variable",
        validity: ValidityPolicy::Always,
        server_syntax: BuiltinSyntax::Debug,
        node_syntax: BuiltinSyntax::Debug,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatches_by_domain_parses_root_and_routes_and_enforces_required_targets() {
        // Standalone Server rejects Node-only commands and target arguments.
        assert_eq!(
            dispatch("@status", HostDomain::Server),
            Dispatch::Builtin(Builtin::Status(None))
        );
        assert!(matches!(
            dispatch("@status lobby", HostDomain::Server),
            Dispatch::Invalid {
                source: "status",
                ..
            }
        ));
        assert!(matches!(
            dispatch("@launch root", HostDomain::Server),
            Dispatch::Invalid {
                source: "launch",
                ..
            }
        ));
        assert!(matches!(
            dispatch("@switch /", HostDomain::Server),
            Dispatch::Invalid {
                source: "switch",
                ..
            }
        ));

        // `/` and `root` (case-insensitive) both address TargetArg::Root.
        assert_eq!(
            dispatch("@status /", HostDomain::Node),
            Dispatch::Builtin(Builtin::Status(Some(TargetArg::Root)))
        );
        assert_eq!(
            dispatch("@stop ROOT", HostDomain::Node),
            Dispatch::Builtin(Builtin::Stop(Some(TargetArg::Root)))
        );
        assert_eq!(
            dispatch("@kill root", HostDomain::Node),
            Dispatch::Builtin(Builtin::Kill(Some(TargetArg::Root)))
        );
        assert_eq!(
            dispatch("@launch /", HostDomain::Node),
            Dispatch::Builtin(Builtin::Launch(TargetArg::Root))
        );
        assert_eq!(
            dispatch("@switch root", HostDomain::Node),
            Dispatch::Builtin(Builtin::Switch(TargetArg::Root))
        );
        assert_eq!(
            dispatch("@status minigames/bed", HostDomain::Node),
            Dispatch::Builtin(Builtin::Status(Some(TargetArg::Subserver(vec![
                "minigames".into(),
                "bed".into()
            ]))))
        );

        // `@launch` and `@switch` require an explicit target (no ambiguous blank = Root).
        assert!(matches!(
            dispatch("@launch", HostDomain::Node),
            Dispatch::Invalid {
                source: "launch",
                ..
            }
        ));
        assert!(matches!(
            dispatch("@switch", HostDomain::Node),
            Dispatch::Invalid {
                source: "switch",
                ..
            }
        ));
        assert!(matches!(
            dispatch("@switch lobby extra", HostDomain::Node),
            Dispatch::Invalid {
                source: "switch",
                ..
            }
        ));
        assert!(matches!(
            dispatch("@switch /bad/", HostDomain::Node),
            Dispatch::Invalid {
                source: "switch",
                ..
            }
        ));

        // Confirmation policy: blank `@stop` checks active focus; targeted `@stop` is Always.
        assert_eq!(
            dispatch("@stop", HostDomain::Node).validity(),
            ValidityPolicy::RequiresDoneOrRestarting
        );
        assert_eq!(
            dispatch("@stop /", HostDomain::Node).validity(),
            ValidityPolicy::Always
        );
        assert_eq!(
            dispatch("@stop lobby", HostDomain::Node).validity(),
            ValidityPolicy::Always
        );

        assert_eq!(
            dispatch("@@stop", HostDomain::Node),
            Dispatch::EscapedLiteral("@stop")
        );
        assert_eq!(dispatch("list", HostDomain::Server), Dispatch::Console("list"));
        assert!(matches!(
            dispatch("@unknown", HostDomain::Node),
            Dispatch::Invalid {
                source: "builtin",
                ..
            }
        ));

        let server_names: Vec<_> = hints(HostDomain::Server).map(|h| h.name).collect();
        assert!(!server_names.contains(&"@launch"));
        assert!(!server_names.contains(&"@switch"));
        let node_names: Vec<_> = hints(HostDomain::Node).map(|h| h.name).collect();
        assert!(node_names.contains(&"@launch"));
        assert!(node_names.contains(&"@switch"));
    }
}
