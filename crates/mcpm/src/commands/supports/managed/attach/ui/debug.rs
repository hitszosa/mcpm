//! Frontend-only boolean debug variables controlled via `@debug <var_name> <true|false>`.

use super::suggestions::{
    Syntax,
    syntax::{ArgContext, ArgGrammar, Choice},
};

/// Metadata and accessors describing one frontend attach debug variable.
pub(super) struct Descriptor {
    pub name: &'static str,
    pub description: &'static str,
    get: fn(&DebugVariables) -> bool,
    set: fn(&mut DebugVariables, bool),
}

/// Authoritative list of frontend attach debug variables (single source of truth for execution and suggestions).
pub(super) const VARIABLES: &[Descriptor] = &[Descriptor {
    name: "display_content_range",
    description: "underline the header-stripped content range on recognized log lines",
    get: |vars| vars.display_content_range,
    set: |vars, value| vars.display_content_range = value,
}];

/// Constructs the structured suggestion syntax for `@debug`, backed by [`VARIABLES`].
pub(super) fn syntax() -> Syntax {
    Syntax::structured("<var_name> <true|false>", DebugGrammar)
}

struct DebugGrammar;

impl ArgGrammar for DebugGrammar {
    fn evaluate<'a>(&'a self, ctx: &mut ArgContext<'a>) {
        let vars = VARIABLES
            .iter()
            .map(|entry| Choice::primary(entry.name).desc(entry.description).space(true));
        let Some(_) = ctx.expect_enum(0, vars, "Unknown debug variable") else {
            return;
        };
        if ctx.check_bool(1) {
            ctx.forbid_extra_args(2);
        }
    }
}

/// Session-local boolean debug flags owned by the attach frontend display.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct DebugVariables {
    pub display_content_range: bool,
}

impl DebugVariables {
    pub fn get(&self, name: &str) -> Option<bool> {
        VARIABLES
            .iter()
            .find(|entry| entry.name == name)
            .map(|entry| (entry.get)(self))
    }

    pub fn set(&mut self, name: &str, value: bool) -> bool {
        let Some(entry) = VARIABLES.iter().find(|entry| entry.name == name) else {
            return false;
        };
        (entry.set)(self, value);
        true
    }

    /// Executes `@debug` arguments and returns the human-readable notice to display.
    pub fn apply(&mut self, args: &str) -> String {
        let mut parts = args.split_whitespace();
        let Some(name) = parts.next() else {
            return self.format_all();
        };
        let Some(raw_value) = parts.next() else {
            return match self.get(name) {
                Some(current) => format!("{name} = {current}"),
                None => unknown_variable_message(name),
            };
        };
        if parts.next().is_some() {
            return "usage: @debug <var_name> <true|false>".to_owned();
        }
        let value = match raw_value {
            "true" => true,
            "false" => false,
            _ => {
                return format!(
                    "invalid boolean {raw_value:?}; expected true or false (usage: @debug <var_name> <true|false>)"
                );
            }
        };
        if self.set(name, value) {
            format!("{name} = {value}")
        } else {
            unknown_variable_message(name)
        }
    }

    fn format_all(&self) -> String {
        VARIABLES
            .iter()
            .map(|entry| {
                let value = self.get(entry.name).unwrap_or(false);
                format!("{} = {value} ({})", entry.name, entry.description)
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn unknown_variable_message(name: &str) -> String {
    let available = VARIABLES
        .iter()
        .map(|entry| entry.name)
        .collect::<Vec<_>>()
        .join(", ");
    format!("unknown debug variable {name:?}; available: {available}")
}
