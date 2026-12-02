//! `@debug` syntax checker backed by `attach::debug::VARIABLES` as the single source of truth.

use super::{
    super::debug::VARIABLES,
    syntax::{
        Candidate, CandidateEmphasis, Diagnostic, SyntaxChecker, SyntaxQuery,
        boolean_argument_query, next_token,
    },
};
use std::borrow::Cow;

/// Argument completer and advisory validator for `@debug <var_name> <true|false>`.
pub(super) struct DebugSyntax;

impl DebugSyntax {
    fn variable_candidates() -> Vec<Candidate<'static>> {
        VARIABLES
            .iter()
            .map(|entry| Candidate {
                text: entry.name,
                description: Some(entry.description),
                emphasis: CandidateEmphasis::Primary,
                append_space: true,
            })
            .collect()
    }
}

impl SyntaxChecker for DebugSyntax {
    fn summary(&self) -> &str {
        "<var_name> <true|false>"
    }

    fn query<'a, 'input>(&'a self, arguments: &'input str) -> SyntaxQuery<'a, 'input> {
        let Some(first) = next_token(arguments, 0) else {
            return SyntaxQuery {
                candidates: Self::variable_candidates(),
                prefix: "",
                replacement: 0..0,
                diagnostic: None,
            };
        };

        let known = VARIABLES.iter().any(|entry| entry.name == first.text);
        if !known {
            let prefix_valid = VARIABLES
                .iter()
                .any(|entry| entry.name.starts_with(first.text));
            let diagnostic = if first.complete || !prefix_valid {
                Some(Diagnostic {
                    range: first.range.clone(),
                    message: Cow::Borrowed("Unknown debug variable"),
                })
            } else {
                None
            };
            return SyntaxQuery {
                candidates: Self::variable_candidates(),
                prefix: first.text,
                replacement: first.range,
                diagnostic,
            };
        }

        if !first.complete {
            return SyntaxQuery {
                candidates: Self::variable_candidates(),
                prefix: first.text,
                replacement: first.range,
                diagnostic: None,
            };
        }

        boolean_argument_query(arguments, first.range.end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completes_debug_variables_and_boolean_values() {
        let syntax = DebugSyntax;

        let initial = syntax.query("");
        assert!(initial.diagnostic.is_none());
        let variable = initial.matches().next().unwrap();
        assert_eq!(variable.text, "display_content_range");
        assert!(variable.description.is_some());
        assert!(variable.append_space);

        assert!(syntax.query("display_").diagnostic.is_none());
        assert!(syntax.query("display_ ").diagnostic.is_some());
        let unknown = syntax.query("nope").diagnostic.unwrap();
        assert_eq!(&"nope"[unknown.range], "nope");
        assert_eq!(unknown.message, "Unknown debug variable");

        let arguments = "display_content_range ";
        let value = syntax.query(arguments);
        assert!(value.diagnostic.is_none());
        assert_eq!(value.replacement, arguments.len()..arguments.len());
    }
}
