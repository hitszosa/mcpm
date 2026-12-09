//! Dynamic cluster subserver route completion grammar backed by a live shared route snapshot.

use std::sync::{Arc, RwLock};

use crate::output::shared::managed::graph::ClusterRouteEntry;

use super::syntax::{ArgContext, ArgGrammar, Choice, Emphasis, Syntax};

/// Shared live snapshot of selectable managed cluster subserver routes.
pub(in super::super) type ClusterRoutes = Arc<RwLock<Vec<ClusterRouteEntry>>>;

/// Candidate ranking preference for subserver route completions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RoutePreference {
    /// Preserve cluster topology DFS order without favoring active or inactive targets (`@status`).
    Any,
    /// Rank active (non-exited) subservers ahead of stopped ones (`@switch`, `@stop`, `@kill`).
    ActiveFirst,
    /// Rank inactive (stopped / no-run) subservers ahead of running ones (`@launch`).
    InactiveFirst,
}

/// Syntax for built-in commands accepting an optional cluster target (`root`, `/`, or subserver):
/// `@status [target]`, `@stop [target]`, `@kill [target]`.
pub(in super::super) fn optional_target(
    routes: ClusterRoutes,
    preference: RoutePreference,
) -> Syntax {
    Syntax::structured(
        "[target]",
        ClusterRoutesGrammar {
            routes,
            required: false,
            preference,
        },
    )
}

/// Syntax for built-in commands requiring a cluster target (`root`, `/`, or subserver):
/// `@launch <target>`, `@switch <target>`.
pub(in super::super) fn required_target(
    routes: ClusterRoutes,
    preference: RoutePreference,
) -> Syntax {
    Syntax::structured(
        "<target>",
        ClusterRoutesGrammar {
            routes,
            required: true,
            preference,
        },
    )
}

struct ClusterRoutesGrammar {
    routes: ClusterRoutes,
    required: bool,
    preference: RoutePreference,
}

impl ArgGrammar for ClusterRoutesGrammar {
    fn space_after_head(&self) -> bool {
        self.required
    }

    fn focus_validity_only_without_args(&self) -> bool {
        !self.required
    }

    fn evaluate<'a>(&'a self, ctx: &mut ArgContext<'a>) {
        let entries = self
            .routes
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let is_preferred = |entry: &ClusterRouteEntry| match self.preference {
            RoutePreference::Any => true,
            RoutePreference::ActiveFirst => entry.active,
            RoutePreference::InactiveFirst => !entry.active,
        };
        let to_choice = |entry: &ClusterRouteEntry| {
            let choice = if is_preferred(entry) {
                Choice::primary(entry.route.clone())
            } else {
                Choice::new(entry.route.clone(), Emphasis::Normal)
            };
            choice.desc(entry.description.clone()).space(false)
        };
        let mut choices: Vec<Choice<'a>> = entries
            .iter()
            .filter(|entry| is_preferred(entry))
            .map(to_choice)
            .collect();
        choices.extend(
            entries
                .iter()
                .filter(|entry| !is_preferred(entry))
                .map(to_choice),
        );
        ctx.suggest_enum(0, choices);
        ctx.forbid_extra_args(1);
    }
}
