//! Attach `@` built-in command registry, domain-scoped hint metadata, and command-head dispatcher.

use kacco::{operations::cluster::parse_route_segments, workspace::HostDomain};

use crate::display::attach::{BuiltinHint, BuiltinSyntax, RoutePreference, ValidityPolicy};

/// Parsed frontend `@` built-in command ready for execution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Builtin<'a> {
    Detach,
    Status(Option<Vec<String>>),
    Launch(Vec<String>),
    Stop(Option<Vec<String>>),
    Kill(Option<Vec<String>>),
    Switch(Option<Vec<String>>),
    Speed,
    Debug(&'a str),
}

impl Builtin<'_> {
    /// Lifecycle readiness policy derived from the authoritative [`SPECS`] registry.
    pub fn validity(&self) -> ValidityPolicy {
        match self {
            // Targeting another subserver must never be gated by the currently focused instance.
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
                let message = if matches!(spec.node_syntax, BuiltinSyntax::OptionalSubserver(_)) {
                    format!(
                        "{} does not accept a subserver argument in a standalone Server session; usage: {}",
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
        BuiltinSyntax::OptionalSubserver(_) => {
            let route = if trimmed.is_empty() {
                None
            } else {
                match parse_single_route(trimmed, spec) {
                    Ok(segments) => Some(segments),
                    Err(invalid) => return invalid,
                }
            };
            Dispatch::Builtin(match spec.kind {
                BuiltinKind::Status => Builtin::Status(route),
                BuiltinKind::Stop => Builtin::Stop(route),
                BuiltinKind::Kill => Builtin::Kill(route),
                BuiltinKind::Switch => Builtin::Switch(route),
                BuiltinKind::Detach
                | BuiltinKind::Launch
                | BuiltinKind::Speed
                | BuiltinKind::Debug => unreachable!(),
            })
        }
        BuiltinSyntax::RequiredSubserver(_) => {
            if trimmed.is_empty() {
                return Dispatch::Invalid {
                    source: spec.source,
                    message: format!("missing subserver route; usage: {} <subserver>", spec.name),
                };
            }
            let segments = match parse_single_route(trimmed, spec) {
                Ok(segments) => segments,
                Err(invalid) => return invalid,
            };
            Dispatch::Builtin(match spec.kind {
                BuiltinKind::Launch => Builtin::Launch(segments),
                _ => unreachable!(),
            })
        }
    }
}

fn parse_single_route<'a>(
    trimmed: &str,
    spec: &BuiltinSpec,
) -> Result<Vec<String>, Dispatch<'a>> {
    let mut parts = trimmed.split_whitespace();
    let route = parts.next().unwrap_or_default();
    if let Some(extra) = parts.next() {
        let usage = match spec.node_syntax {
            BuiltinSyntax::RequiredSubserver(_) => format!("{} <subserver>", spec.name),
            BuiltinSyntax::OptionalSubserver(_) => format!("{} [subserver]", spec.name),
            _ => spec.name.to_owned(),
        };
        return Err(Dispatch::Invalid {
            source: spec.source,
            message: format!("unexpected argument {extra:?}; usage: {usage}"),
        });
    }
    parse_route_segments(route).map_err(|error| Dispatch::Invalid {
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
        node_desc: "show current focus or subserver status",
        validity: ValidityPolicy::Always,
        server_syntax: BuiltinSyntax::NoArgs,
        node_syntax: BuiltinSyntax::OptionalSubserver(RoutePreference::Any),
    },
    BuiltinSpec {
        kind: BuiltinKind::Launch,
        name: "@launch",
        source: "launch",
        node_only: true,
        server_desc: "",
        node_desc: "launch a cluster subserver in background",
        validity: ValidityPolicy::Always,
        server_syntax: BuiltinSyntax::NoArgs,
        node_syntax: BuiltinSyntax::RequiredSubserver(RoutePreference::InactiveFirst),
    },
    BuiltinSpec {
        kind: BuiltinKind::Stop,
        name: "@stop",
        source: "stop",
        node_only: false,
        server_desc: "send stop; never force-kill",
        node_desc: "gracefully stop current focus or subserver",
        validity: ValidityPolicy::RequiresDoneOrRestarting,
        server_syntax: BuiltinSyntax::NoArgs,
        node_syntax: BuiltinSyntax::OptionalSubserver(RoutePreference::ActiveFirst),
    },
    BuiltinSpec {
        kind: BuiltinKind::Kill,
        name: "@kill",
        source: "kill",
        node_only: false,
        server_desc: "force-kill Java",
        node_desc: "force-kill current focus or subserver",
        validity: ValidityPolicy::Always,
        server_syntax: BuiltinSyntax::NoArgs,
        node_syntax: BuiltinSyntax::OptionalSubserver(RoutePreference::ActiveFirst),
    },
    BuiltinSpec {
        kind: BuiltinKind::Switch,
        name: "@switch",
        source: "switch",
        node_only: true,
        server_desc: "",
        node_desc: "switch active focus to a subserver or back to Root",
        validity: ValidityPolicy::Always,
        server_syntax: BuiltinSyntax::NoArgs,
        node_syntax: BuiltinSyntax::OptionalSubserver(RoutePreference::ActiveFirst),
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
    fn dispatches_by_domain_validates_routes_and_unescapes_double_at() {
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
            dispatch("@launch lobby", HostDomain::Server),
            Dispatch::Invalid {
                source: "launch",
                ..
            }
        ));
        assert!(matches!(
            dispatch("@switch", HostDomain::Server),
            Dispatch::Invalid {
                source: "switch",
                ..
            }
        ));

        assert_eq!(
            dispatch("@status minigames/bed", HostDomain::Node),
            Dispatch::Builtin(Builtin::Status(Some(vec![
                "minigames".into(),
                "bed".into()
            ])))
        );
        assert_eq!(
            dispatch("@launch lobby", HostDomain::Node),
            Dispatch::Builtin(Builtin::Launch(vec!["lobby".into()]))
        );
        assert!(matches!(
            dispatch("@launch", HostDomain::Node),
            Dispatch::Invalid {
                source: "launch",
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

        let stop_self = dispatch("@stop", HostDomain::Node);
        let stop_child = dispatch("@stop lobby", HostDomain::Node);
        assert_eq!(stop_self.validity(), ValidityPolicy::RequiresDoneOrRestarting);
        assert_eq!(stop_child.validity(), ValidityPolicy::Always);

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
