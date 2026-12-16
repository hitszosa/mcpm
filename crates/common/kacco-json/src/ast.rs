//! Syntactic AST for the `kacco_json::json!` DSL.
//!
//! Represents the parsed input faithfully before attribute inheritance, child-module extraction,
//! or semantic validation.

// Imports

use proc_macro2::Span;
use syn::{Attribute, Expr, Generics, Ident, Lifetime, LitInt, LitStr, Token, Visibility};

/// Root input passed to `json! { ... }`.
pub(crate) struct MacroInput {
    pub(crate) inner_attrs: Vec<Attribute>,
    pub(crate) items: Vec<TopItem>,
}

/// Top-level `struct` or `enum` declaration inside `json! { ... }`.
pub(crate) enum TopItem {
    Struct(StructItem),
    Enum(EnumItem),
}

/// Top-level `struct` declaration (named fields or tuple fields).
pub(crate) struct StructItem {
    pub(crate) attrs: Vec<Attribute>,
    pub(crate) vis: Visibility,
    pub(crate) ident: Ident,
    pub(crate) generics: Generics,
    pub(crate) body: StructBody,
}

/// Body of a top-level `struct`.
pub(crate) enum StructBody {
    Named(Vec<FieldDef>),
    Tuple(Vec<TupleFieldDef>),
}

/// Top-level `enum` declaration.
pub(crate) struct EnumItem {
    pub(crate) attrs: Vec<Attribute>,
    pub(crate) vis: Visibility,
    pub(crate) ident: Ident,
    pub(crate) generics: Generics,
    pub(crate) variants: Vec<VariantDef>,
}

/// Named field inside a `struct`, inline `{ ... }` object, or enum struct variant.
pub(crate) struct FieldDef {
    pub(crate) attrs: Vec<Attribute>,
    pub(crate) vis: Visibility,
    pub(crate) rename: Option<LitStr>,
    pub(crate) ident: Ident,
    pub(crate) optional: Option<Span>,
    pub(crate) ty: TypeExpr,
    pub(crate) default: Option<DefaultValue>,
}

/// Positional field inside a tuple `struct`.
pub(crate) struct TupleFieldDef {
    pub(crate) attrs: Vec<Attribute>,
    pub(crate) vis: Visibility,
    pub(crate) ty: TypeExpr,
}

/// Default value specifier on a named field (`= default` or `= <expr>`).
pub(crate) enum DefaultValue {
    Default(Span),
    Expr(Span, Expr),
}

impl DefaultValue {
    pub(crate) fn span(&self) -> Span {
        match self {
            Self::Default(span) | Self::Expr(span, _) => *span,
        }
    }
}

/// Variant inside a top-level or inline `enum`.
pub(crate) struct VariantDef {
    pub(crate) attrs: Vec<Attribute>,
    pub(crate) rename: Option<LitStr>,
    pub(crate) ident: Ident,
    pub(crate) body: VariantBody,
}

/// Payload or discriminant of an enum variant.
pub(crate) enum VariantBody {
    Unit,
    Tuple(Vec<TypeExpr>),
    Struct(Vec<FieldDef>),
    IntDiscriminant {
        negative: bool,
        lit: LitInt,
    },
}

/// Recursive type expression in field, variant, array, tuple, or generic-argument position.
pub(crate) enum TypeExpr {
    InlineObject {
        attrs: Vec<Attribute>,
        ident: Option<Ident>,
        brace_span: Span,
        fields: Vec<FieldDef>,
    },
    InlineEnum {
        attrs: Vec<Attribute>,
        enum_span: Span,
        ident: Option<Ident>,
        variants: Vec<VariantDef>,
    },
    Array {
        elem: Box<TypeExpr>,
    },
    FixedArray {
        elem: Box<TypeExpr>,
        len: Expr,
    },
    Tuple {
        elems: Vec<TypeExpr>,
        trailing_comma: bool,
    },
    Path(TypePath),
}

/// Rust type path whose generic type arguments recursively accept [`TypeExpr`].
pub(crate) struct TypePath {
    pub(crate) leading_colon: Option<Token![::]>,
    pub(crate) segments: Vec<TypePathSegment>,
}

/// One segment of a [`TypePath`], optionally carrying angle-bracketed generic arguments.
pub(crate) struct TypePathSegment {
    pub(crate) ident: Ident,
    pub(crate) args: Option<Vec<TypeGenericArg>>,
}

/// Argument inside `<...>` on a [`TypePathSegment`].
pub(crate) enum TypeGenericArg {
    Lifetime(Lifetime),
    Type(TypeExpr),
    Const(Expr),
}
