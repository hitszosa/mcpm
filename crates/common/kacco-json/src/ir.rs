//! Validated, resolved intermediate representation (IR) for `kacco_json::json!`.
//!
//! Every attribute inheritance rule, child-module layout, enum classification, and compile-time
//! validation is finalized before constructing these types, so the emission layer performs pure
//! token generation.

// Imports

use proc_macro2::TokenStream;
use syn::{Attribute, Expr, Generics, Ident, LitStr, Path, Visibility};

use crate::attrs::{IntRepr, JsonKind};

/// Complete lowered output for one `json! { ... }` invocation.
pub(crate) struct LoweredInput {
    pub(crate) items: Vec<LoweredItem>,
}

/// Top-level or nested generated Rust item.
pub(crate) enum LoweredItem {
    Struct(LoweredStruct),
    Enum(LoweredEnum),
}

/// Generated `snake_case` child module holding inline types owned by a parent type.
pub(crate) struct LoweredChildModule {
    pub(crate) ident: Ident,
    pub(crate) vis: Visibility,
    pub(crate) doc_hidden: bool,
    pub(crate) items: Vec<LoweredItem>,
}

/// Resolved container-level traits and attributes shared by structs and enums.
pub(crate) struct LoweredContainerAttrs {
    pub(crate) extra_derives: Vec<Path>,
    pub(crate) generate_deserialize: bool,
    pub(crate) generate_serialize: bool,
    pub(crate) rename_all: Option<LitStr>,
    pub(crate) deny_unknown_fields: bool,
    pub(crate) tag: Option<LitStr>,
    pub(crate) content: Option<LitStr>,
    pub(crate) untagged: bool,
    pub(crate) serde_passthrough: Vec<TokenStream>,
    pub(crate) repr_attrs: Vec<Attribute>,
    pub(crate) other_attrs: Vec<Attribute>,
}

/// Lowered `struct` (top-level or extracted inline object).
pub(crate) struct LoweredStruct {
    pub(crate) ident: Ident,
    pub(crate) vis: Visibility,
    pub(crate) generics: Generics,
    pub(crate) attrs: LoweredContainerAttrs,
    pub(crate) body: LoweredStructBody,
    pub(crate) child_module: Option<LoweredChildModule>,
}

/// Lowered fields of a named or tuple `struct`.
pub(crate) enum LoweredStructBody {
    Named(Vec<LoweredField>),
    Tuple(Vec<LoweredTupleField>),
}

/// Lowered named field of a struct or enum struct variant.
pub(crate) struct LoweredField {
    pub(crate) ident: Ident,
    pub(crate) vis: Visibility,
    pub(crate) ty: TokenStream,
    pub(crate) rename: Option<LitStr>,
    pub(crate) optional: bool,
    pub(crate) default: FieldDefault,
    pub(crate) null_as_default: bool,
    pub(crate) serde_has_default: bool,
    pub(crate) serde_has_skip_serializing_if: bool,
    pub(crate) serde_passthrough: Vec<TokenStream>,
    pub(crate) other_attrs: Vec<Attribute>,
}

/// Lowered positional field of a tuple `struct`.
pub(crate) struct LoweredTupleField {
    pub(crate) vis: Visibility,
    pub(crate) ty: TokenStream,
    pub(crate) serde_passthrough: Vec<TokenStream>,
    pub(crate) other_attrs: Vec<Attribute>,
}

/// Default value behavior of a named field.
pub(crate) enum FieldDefault {
    None,
    TraitDefault,
    Expr(Expr),
}

/// Lowered `enum` (top-level or extracted inline enum).
pub(crate) struct LoweredEnum {
    pub(crate) ident: Ident,
    pub(crate) vis: Visibility,
    pub(crate) generics: Generics,
    pub(crate) attrs: LoweredContainerAttrs,
    pub(crate) repr: EnumRepr,
    pub(crate) variants: Vec<LoweredVariant>,
    pub(crate) child_module: Option<LoweredChildModule>,
}

/// Single-truth classification driving enum code generation.
pub(crate) enum EnumRepr {
    /// Uses `serde::Deserialize` / `serde::Serialize` derives directly.
    Standard,
    /// Pure string unit variants plus one `#[json(other)] Other(String)` catch-all.
    StringWithOther {
        other_index: usize,
        /// Resolved canonical wire string for each non-`other` variant (parallel to `variants`).
        wire_names: Vec<Option<String>>,
    },
    /// Integer discriminant enum (`Variant = 1`) with optional `#[json(other)] Other(IntType)`.
    Integer {
        int_repr: IntRepr,
        other_index: Option<usize>,
        /// Whether any user-written `#[repr(<int>)]` is already present on the enum.
        has_explicit_int_repr: bool,
        /// Resolved wire integer value for each non-`other` variant (parallel to `variants`).
        values: Vec<Option<IntValue>>,
    },
    /// `#[serde(untagged)]` whose variants all have pairwise-disjoint top-level JSON kinds.
    DisjointUntagged {
        variant_kinds: Vec<JsonKind>,
    },
}

/// Validated integer discriminant covering the full `i128` and `u128` ranges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum IntValue {
    Signed(i128),
    Unsigned(u128),
}

impl IntValue {
    pub(crate) fn display_string(self) -> String {
        match self {
            Self::Signed(v) => v.to_string(),
            Self::Unsigned(v) => v.to_string(),
        }
    }
}

/// Lowered enum variant.
pub(crate) struct LoweredVariant {
    pub(crate) ident: Ident,
    pub(crate) rename: Option<LitStr>,
    pub(crate) aliases: Vec<LitStr>,
    pub(crate) rename_all: Option<LitStr>,
    pub(crate) serde_other: bool,
    pub(crate) json_other: bool,
    pub(crate) serde_passthrough: Vec<TokenStream>,
    pub(crate) other_attrs: Vec<Attribute>,
    pub(crate) body: LoweredVariantBody,
}

/// Lowered payload of an enum variant.
///
/// Integer enum discriminants are lowered to [`Self::Unit`] with their single-truth values stored
/// in [`EnumRepr::Integer::values`].
pub(crate) enum LoweredVariantBody {
    Unit,
    Tuple(Vec<TokenStream>),
    Struct(Vec<LoweredField>),
}
