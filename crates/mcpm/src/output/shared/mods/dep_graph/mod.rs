//! Shared dependency graph output contracts and common graph node identifier JSON spec.

use kacco::operations::mods::dep_graph::Identifier;

// Modules

pub(crate) mod build;
pub(crate) mod stats;
pub(crate) mod view;

/// Stable JSON wire specifications shared across dependency graph outputs.
pub(crate) mod json {
    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Stable `(loader, id)` node identifier.
        pub(crate) struct ModIdentifier {
            loader: String,
            id: String,
        }
    }
}

/// Projects a backend graph [`Identifier`] into [`json::ModIdentifier`].
pub(crate) fn mod_identifier_to_json(id: &Identifier) -> json::ModIdentifier {
    json::ModIdentifier {
        loader: id.loader.clone(),
        id: id.id.clone(),
    }
}
