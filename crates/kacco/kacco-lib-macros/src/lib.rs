//! Internal procedural macros for `kacco-lib` configuration field overrides and schema metadata.

// Imports

use proc_macro::TokenStream;

// Private Modules

mod config_fields;
mod config_schema;
mod serde_attr;

/// Exposes typed configuration leaves and their command-line shortcuts.
#[proc_macro_derive(ConfigFields, attributes(config))]
pub fn config_fields(input: TokenStream) -> TokenStream {
    syn::parse(input)
        .and_then(config_fields::expand)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Derives read-only configuration schema metadata (`SchemaNode`) from Serde structs and unit enums.
#[proc_macro_derive(ConfigSchema, attributes(config, schema))]
pub fn config_schema(input: TokenStream) -> TokenStream {
    syn::parse(input)
        .and_then(config_schema::expand)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
