//! Attach builtin command identities and their shared hint descriptions.

use kacco::workspace::HostDomain;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Builtin<'a> {
    Detach,
    Stop,
    Kill,
    Speed,
    Debug(&'a str),
}

pub(super) struct Definition {
    pub name: &'static str,
    pub description: &'static str,
}

const SERVER_DEFINITIONS: &[Definition] = &[
    Definition {
        name: "@detach",
        description: "detach without stopping Java",
    },
    Definition {
        name: "@stop",
        description: "send stop; never force-kill",
    },
    Definition {
        name: "@kill",
        description: "force-kill Java",
    },
    Definition {
        name: "@speed",
        description: "toggle compact 100ms AVG / full traffic rates",
    },
    Definition {
        name: "@debug",
        description: "set a frontend debug variable",
    },
];

const NODE_DEFINITIONS: &[Definition] = &[
    Definition {
        name: "@detach",
        description: "detach without stopping Java",
    },
    Definition {
        name: "@stop",
        description: "send graceful shutdown; never force-kill",
    },
    Definition {
        name: "@kill",
        description: "force-kill Java",
    },
    Definition {
        name: "@speed",
        description: "toggle compact 100ms AVG / full traffic rates",
    },
    Definition {
        name: "@debug",
        description: "set a frontend debug variable",
    },
];

pub(super) fn definitions(domain: HostDomain) -> &'static [Definition] {
    match domain {
        HostDomain::Server => SERVER_DEFINITIONS,
        HostDomain::Node => NODE_DEFINITIONS,
    }
}

pub(super) fn parse(text: &str) -> Option<Builtin<'_>> {
    match text {
        "@detach" => Some(Builtin::Detach),
        "@stop" => Some(Builtin::Stop),
        "@kill" => Some(Builtin::Kill),
        "@speed" => Some(Builtin::Speed),
        "@debug" => Some(Builtin::Debug("")),
        _ => {
            let rest = text.strip_prefix("@debug")?;
            let first = rest.as_bytes().first().copied()?;
            if first == b' ' || first == b'\t' {
                Some(Builtin::Debug(rest.trim()))
            } else {
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_debug_with_arguments_and_rejects_trailing_text_on_other_builtins() {
        assert_eq!(
            parse("@debug display_content_range true"),
            Some(Builtin::Debug("display_content_range true"))
        );
        assert_eq!(parse("@debug\tflag"), Some(Builtin::Debug("flag")));
        assert_eq!(parse("@debugging"), None);
        assert_eq!(parse("@detach now"), None);
    }
}
