//! Dynamic cluster subserver route completion grammar backed by a live shared route snapshot.

use std::sync::{Arc, RwLock};

use crate::display::node::graph::ClusterRouteEntry;

use super::syntax::{ArgContext, ArgGrammar, Choice, Syntax};

/// Shared live snapshot of selectable managed cluster subserver routes.
pub(in super::super) type ClusterRoutes = Arc<RwLock<Vec<ClusterRouteEntry>>>;

/// Syntax for built-in commands accepting an optional `<subserver>` route
/// (`@status [subserver]`, `@stop [subserver]`, `@kill [subserver]`, `@switch [subserver]`).
pub(in super::super) fn optional_subserver(routes: ClusterRoutes) -> Syntax {
    Syntax::structured(
        "[subserver]",
        ClusterRoutesGrammar {
            routes,
            required: false,
        },
    )
}

/// Syntax for built-in commands requiring a `<subserver>` route (`@launch <subserver>`).
pub(in super::super) fn required_subserver(routes: ClusterRoutes) -> Syntax {
    Syntax::structured(
        "<subserver>",
        ClusterRoutesGrammar {
            routes,
            required: true,
        },
    )
}

struct ClusterRoutesGrammar {
    routes: ClusterRoutes,
    required: bool,
}

impl ArgGrammar for ClusterRoutesGrammar {
    fn space_after_head(&self) -> bool {
        self.required
    }

    fn focus_validity_only_without_args(&self) -> bool {
        !self.required
    }

    fn evaluate<'a>(&'a self, ctx: &mut ArgContext<'a>) {
        let choices: Vec<Choice<'a>> = self
            .routes
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .map(|entry| {
                Choice::primary(entry.route.clone())
                    .desc(entry.description.clone())
                    .space(false)
            })
            .collect();
        ctx.suggest_enum(0, choices);
        ctx.forbid_extra_args(1);
    }
}
