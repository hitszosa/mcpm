//! Standalone procedural macro crate for concise, Rust-native JSON model definitions via [`json!`].
//!
//! [`json!`] lets you define nested JSON structs and enums inline without cluttering the surrounding
//! module with single-use helper types. Nested inline objects and enums are placed in deterministic
//! `snake_case` child modules, inherit visibility and `#[derive(...)]` traits automatically, and
//! expand into standard Rust types with `serde` implementations.
//!
//! # Requirements
//! Because `kacco-json` is a standalone procedural macro crate with no runtime library dependency,
//! downstream crates invoking [`json!`] must depend on `serde` (with `features = ["derive"]`).
//!
//! # Highlights
//! - Inline objects `{ ... }` / `Name { ... }`, inline arrays `[T]`, inline enums `enum { ... }`.
//! - Field key renaming via `"jsonKey" as rust_field` and optional keys via `field?: T`.
//! - Default values via `= default` / `= expr` and `#[json(null_as_default)]`.
//! - Five JSON enum modes: string enums (with optional `#[json(other)]` capture), integer enums
//!   (`Variant = 1`), internally tagged, adjacently tagged, externally tagged, and untagged enums
//!   with zero-backtracking disjoint-kind `Visitor` generation for precise error diagnostics.

// Imports

use proc_macro::TokenStream;

// Private Modules

mod ast;
mod attrs;
mod emit;
mod ir;
mod lower;
mod naming;
mod parse;
#[cfg(test)]
mod tests;

/// Expands a concise Rust-native JSON model block into `struct`/`enum` definitions, deterministic
/// `snake_case` child modules for inline types, and `serde` implementations.
#[proc_macro]
pub fn json(input: TokenStream) -> TokenStream {
    expand(input.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Core pipeline: parse -> lower/validate -> emit.
pub(crate) fn expand(input: proc_macro2::TokenStream) -> syn::Result<proc_macro2::TokenStream> {
    let parsed: ast::MacroInput = syn::parse2(input)?;
    let lowered = lower::lower(parsed)?;
    Ok(emit::emit(&lowered))
}
