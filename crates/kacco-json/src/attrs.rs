//! Single source of truth for parsing and merging `#[derive]`, `#[serde]`, and `#[json]`
//! attributes across block, container, field, and variant levels.

// Imports

use proc_macro2::{Span, TokenStream};
use quote::ToTokens;
use syn::{
    Attribute, Ident, LitStr, Meta, Path, Token,
    ext::IdentExt,
    parse::{Parse, ParseStream},
    punctuated::Punctuated,
    spanned::Spanned,
};

/// Top-level JSON token kind used to classify `#[serde(untagged)]` enum variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum JsonKind {
    Bool,
    Number,
    String,
    Seq,
    Map,
    Null,
}

impl JsonKind {
    /// Parses a `#[json(kind = "...")]` string literal.
    pub(crate) fn from_str(value: &str, span: Span) -> syn::Result<Self> {
        match value {
            "bool" => Ok(Self::Bool),
            "number" => Ok(Self::Number),
            "string" => Ok(Self::String),
            "seq" => Ok(Self::Seq),
            "map" => Ok(Self::Map),
            "null" => Ok(Self::Null),
            _ => Err(syn::Error::new(
                span,
                format!(
                    "invalid #[json(kind = {value:?})]; expected one of \"bool\", \"number\", \"string\", \"seq\", \"map\", \"null\""
                ),
            )),
        }
    }

    /// Canonical `#[json(kind = "...")]` option name.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Bool => "bool",
            Self::Number => "number",
            Self::String => "string",
            Self::Seq => "seq",
            Self::Map => "map",
            Self::Null => "null",
        }
    }

    /// Human-readable description for `Visitor::expecting`.
    pub(crate) fn expecting_label(self) -> &'static str {
        match self {
            Self::Bool => "a boolean",
            Self::Number => "a number",
            Self::String => "a string",
            Self::Seq => "an array",
            Self::Map => "an object",
            Self::Null => "null",
        }
    }
}

/// Supported wire integer types for integer-discriminant enums (`Variant = 1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IntRepr {
    I8,
    I16,
    I32,
    I64,
    I128,
    Isize,
    U8,
    U16,
    U32,
    U64,
    U128,
    Usize,
}

impl IntRepr {
    /// Parses an integer type identifier such as `u32` or `i64`.
    pub(crate) fn from_ident(ident: &Ident) -> Option<Self> {
        match ident.to_string().as_str() {
            "i8" => Some(Self::I8),
            "i16" => Some(Self::I16),
            "i32" => Some(Self::I32),
            "i64" => Some(Self::I64),
            "i128" => Some(Self::I128),
            "isize" => Some(Self::Isize),
            "u8" => Some(Self::U8),
            "u16" => Some(Self::U16),
            "u32" => Some(Self::U32),
            "u64" => Some(Self::U64),
            "u128" => Some(Self::U128),
            "usize" => Some(Self::Usize),
            _ => None,
        }
    }

    /// Returns `true` for unsigned integer types.
    pub(crate) fn is_unsigned(self) -> bool {
        matches!(
            self,
            Self::U8 | Self::U16 | Self::U32 | Self::U64 | Self::U128 | Self::Usize
        )
    }

    /// Rust type identifier (e.g. `u32`).
    pub(crate) fn type_ident(self) -> Ident {
        let name = match self {
            Self::I8 => "i8",
            Self::I16 => "i16",
            Self::I32 => "i32",
            Self::I64 => "i64",
            Self::I128 => "i128",
            Self::Isize => "isize",
            Self::U8 => "u8",
            Self::U16 => "u16",
            Self::U32 => "u32",
            Self::U64 => "u64",
            Self::U128 => "u128",
            Self::Usize => "usize",
        };
        Ident::new(name, Span::call_site())
    }

    /// Matching `serde::Serializer::serialize_*` method identifier.
    pub(crate) fn serialize_method(self) -> Ident {
        let name = match self {
            Self::I8 => "serialize_i8",
            Self::I16 => "serialize_i16",
            Self::I32 => "serialize_i32",
            Self::I64 | Self::Isize => "serialize_i64",
            Self::I128 => "serialize_i128",
            Self::U8 => "serialize_u8",
            Self::U16 => "serialize_u16",
            Self::U32 => "serialize_u32",
            Self::U64 | Self::Usize => "serialize_u64",
            Self::U128 => "serialize_u128",
        };
        Ident::new(name, Span::call_site())
    }
}

/// Deduplicated derive configuration tracked across inheritance boundaries.
#[derive(Clone, Default)]
pub(crate) struct DeriveSet {
    pub(crate) serialize: bool,
    pub(crate) extras: Vec<Path>,
}

impl DeriveSet {
    fn push_extra(&mut self, path: Path) {
        let key = normalize_path_key(&path);
        if !self.extras.iter().any(|existing| normalize_path_key(existing) == key) {
            self.extras.push(path);
        }
    }
}

/// Parsed block-level inner attributes (`#![...]`).
#[derive(Default)]
pub(crate) struct BlockAttrs {
    pub(crate) derives: DeriveSet,
    pub(crate) rename_all: Option<LitStr>,
    pub(crate) deny_unknown_fields: bool,
    pub(crate) doc_hidden: bool,
    pub(crate) serialize_only: bool,
}

impl BlockAttrs {
    pub(crate) fn parse(attrs: &[Attribute]) -> syn::Result<Self> {
        let mut result = Self::default();
        for attr in attrs {
            if attr.path().is_ident("derive") {
                parse_derive_attr(attr, &mut result.derives)?;
            } else if attr.path().is_ident("serde") {
                for meta in parse_meta_list(attr)? {
                    if meta.path().is_ident("rename_all") {
                        result.rename_all = Some(expect_string_value(&meta, "rename_all")?);
                    } else if meta.path().is_ident("deny_unknown_fields") {
                        expect_flag(&meta, "deny_unknown_fields")?;
                        result.deny_unknown_fields = true;
                    } else {
                        return Err(syn::Error::new_spanned(
                            meta,
                            "only `rename_all` and `deny_unknown_fields` are supported in block-level `#![serde(...)]`",
                        ));
                    }
                }
            } else if attr.path().is_ident("json") {
                for opt in parse_json_options(attr)? {
                    match opt.key.to_string().as_str() {
                        "doc_hidden" => {
                            opt.expect_flag()?;
                            result.doc_hidden = true;
                        }
                        "serialize_only" => {
                            opt.expect_flag()?;
                            result.serialize_only = true;
                        }
                        _ => {
                            return Err(syn::Error::new_spanned(
                                opt.key,
                                "unsupported block-level `#[json(...)]` option; expected `doc_hidden` or `serialize_only`",
                            ));
                        }
                    }
                }
            } else {
                return Err(syn::Error::new_spanned(
                    attr,
                    "unsupported block-level inner attribute; expected `#![derive(...)]`, `#![serde(...)]`, or `#![json(...)]`",
                ));
            }
        }
        Ok(result)
    }
}

/// Inherited defaults flowing down from the block or an enclosing container.
#[derive(Clone, Default)]
pub(crate) struct InheritedAttrs {
    pub(crate) derives: DeriveSet,
    pub(crate) object_rename_all: Option<LitStr>,
    pub(crate) deny_unknown_fields: bool,
    pub(crate) doc_hidden: bool,
    pub(crate) serialize_only: bool,
}

impl InheritedAttrs {
    pub(crate) fn from_block(block: &BlockAttrs) -> Self {
        Self {
            derives: block.derives.clone(),
            object_rename_all: block.rename_all.clone(),
            deny_unknown_fields: block.deny_unknown_fields,
            doc_hidden: block.doc_hidden,
            serialize_only: block.serialize_only,
        }
    }
}

/// Parsed attributes for a `struct`, inline object, `enum`, or inline enum.
pub(crate) struct ContainerAttrs {
    pub(crate) derives: DeriveSet,
    pub(crate) generate_deserialize: bool,
    pub(crate) generate_serialize: bool,
    pub(crate) rename_all: Option<LitStr>,
    pub(crate) deny_unknown_fields: bool,
    pub(crate) tag: Option<LitStr>,
    pub(crate) content: Option<LitStr>,
    pub(crate) untagged: Option<Span>,
    pub(crate) has_transparent_or_from: bool,
    pub(crate) serde_passthrough: Vec<TokenStream>,
    pub(crate) json_mod: Option<Ident>,
    pub(crate) doc_hidden: bool,
    pub(crate) serialize_only: bool,
    pub(crate) json_int: Option<(IntRepr, Span)>,
    pub(crate) repr_int: Option<(IntRepr, Span)>,
    pub(crate) repr_attrs: Vec<Attribute>,
    pub(crate) other_attrs: Vec<Attribute>,
}

impl ContainerAttrs {
    /// Parses container attributes, merging inherited defaults.
    ///
    /// `is_object` controls whether `rename_all` is inherited from the enclosing scope (inherited
    /// for objects, never implicitly inherited into enums).
    pub(crate) fn parse(
        attrs: &[Attribute],
        inherited: &InheritedAttrs,
        is_object: bool,
    ) -> syn::Result<Self> {
        let mut derives = inherited.derives.clone();
        let mut rename_all = if is_object {
            inherited.object_rename_all.clone()
        } else {
            None
        };
        let mut deny_unknown_fields = inherited.deny_unknown_fields;
        let mut allow_unknown_fields = false;
        let mut tag = None;
        let mut content = None;
        let mut untagged = None;
        let mut has_transparent_or_from = false;
        let mut serde_passthrough = Vec::new();
        let mut json_mod = None;
        let mut doc_hidden = inherited.doc_hidden;
        let mut serialize_only = inherited.serialize_only;
        let mut json_int = None;
        let mut repr_int = None;
        let mut repr_attrs = Vec::new();
        let mut other_attrs = Vec::new();

        for attr in attrs {
            if attr.path().is_ident("derive") {
                parse_derive_attr(attr, &mut derives)?;
            } else if attr.path().is_ident("serde") {
                for meta in parse_meta_list(attr)? {
                    if meta.path().is_ident("rename_all") {
                        if let Some(lit) = try_string_value(&meta) {
                            rename_all = Some(lit);
                        } else {
                            // E.g. `rename_all(serialize = "...", deserialize = "...")` overrides
                            // any inherited single `rename_all`.
                            rename_all = None;
                            serde_passthrough.push(meta.to_token_stream());
                        }
                    } else if meta.path().is_ident("deny_unknown_fields") {
                        expect_flag(&meta, "deny_unknown_fields")?;
                        deny_unknown_fields = true;
                    } else if meta.path().is_ident("tag") {
                        tag = Some(expect_string_value(&meta, "tag")?);
                    } else if meta.path().is_ident("content") {
                        content = Some(expect_string_value(&meta, "content")?);
                    } else if meta.path().is_ident("untagged") {
                        expect_flag(&meta, "untagged")?;
                        untagged = Some(meta.span());
                    } else {
                        if meta.path().is_ident("transparent")
                            || meta.path().is_ident("from")
                            || meta.path().is_ident("try_from")
                        {
                            has_transparent_or_from = true;
                        }
                        serde_passthrough.push(meta.to_token_stream());
                    }
                }
            } else if attr.path().is_ident("json") {
                for opt in parse_json_options(attr)? {
                    match opt.key.to_string().as_str() {
                        "mod" => {
                            let lit = opt.expect_str()?;
                            let ident = syn::parse_str::<Ident>(&lit.value()).map_err(|_| {
                                syn::Error::new(
                                    lit.span(),
                                    format!("invalid Rust module identifier {:?}", lit.value()),
                                )
                            })?;
                            json_mod = Some(ident);
                        }
                        "doc_hidden" => {
                            opt.expect_flag()?;
                            doc_hidden = true;
                        }
                        "serialize_only" => {
                            opt.expect_flag()?;
                            serialize_only = true;
                        }
                        "allow_unknown_fields" => {
                            opt.expect_flag()?;
                            allow_unknown_fields = true;
                        }
                        "int" => {
                            let ident = opt.expect_ident()?;
                            let parsed = IntRepr::from_ident(&ident).ok_or_else(|| {
                                syn::Error::new_spanned(
                                    &ident,
                                    "expected a Rust integer type such as `u32` or `i64`",
                                )
                            })?;
                            json_int = Some((parsed, ident.span()));
                        }
                        _ => {
                            return Err(syn::Error::new_spanned(
                                opt.key,
                                "unsupported container `#[json(...)]` option",
                            ));
                        }
                    }
                }
            } else if attr.path().is_ident("repr") {
                if let Ok(metas) = parse_meta_list(attr) {
                    for meta in &metas {
                        if let Meta::Path(path) = meta
                            && let Some(ident) = path.get_ident()
                            && let Some(parsed) = IntRepr::from_ident(ident)
                        {
                            repr_int = Some((parsed, ident.span()));
                        }
                    }
                }
                repr_attrs.push(attr.clone());
            } else {
                other_attrs.push(attr.clone());
            }
        }

        if allow_unknown_fields {
            deny_unknown_fields = false;
        }
        if let Some(content_lit) = &content
            && tag.is_none()
        {
            return Err(syn::Error::new(
                content_lit.span(),
                "`#[serde(content = ...)]` requires `#[serde(tag = ...)]`",
            ));
        }
        if let Some(untagged_span) = untagged
            && tag.is_some()
        {
            return Err(syn::Error::new(
                untagged_span,
                "`#[serde(untagged)]` cannot be combined with `#[serde(tag = ...)]`",
            ));
        }
        if is_object && (tag.is_some() || content.is_some() || untagged.is_some()) {
            let span = tag
                .as_ref()
                .map(Spanned::span)
                .or_else(|| content.as_ref().map(Spanned::span))
                .or(untagged)
                .unwrap_or_else(Span::call_site);
            return Err(syn::Error::new(
                span,
                "`tag`, `content`, and `untagged` are only valid on `enum` declarations",
            ));
        }
        if is_object && let Some((_, span)) = json_int {
            return Err(syn::Error::new(
                span,
                "`#[json(int = ...)]` is only valid on integer `enum` declarations",
            ));
        }

        let generate_deserialize = !serialize_only;
        let generate_serialize = derives.serialize || serialize_only;

        Ok(Self {
            derives,
            generate_deserialize,
            generate_serialize,
            rename_all,
            deny_unknown_fields,
            tag,
            content,
            untagged,
            has_transparent_or_from,
            serde_passthrough,
            json_mod,
            doc_hidden,
            serialize_only,
            json_int,
            repr_int,
            repr_attrs,
            other_attrs,
        })
    }

    /// Derives the inherited context passed down to nested inline types inside this container.
    pub(crate) fn child_inherited(&self, is_object: bool, parent: &InheritedAttrs) -> InheritedAttrs {
        InheritedAttrs {
            derives: self.derives.clone(),
            object_rename_all: if is_object {
                self.rename_all.clone()
            } else {
                parent.object_rename_all.clone()
            },
            deny_unknown_fields: self.deny_unknown_fields,
            doc_hidden: self.doc_hidden,
            serialize_only: self.serialize_only,
        }
    }
}

/// Parsed attributes for a struct or variant field.
pub(crate) struct FieldAttrs {
    pub(crate) serde_rename: Option<LitStr>,
    pub(crate) serde_has_rename: bool,
    pub(crate) serde_has_default: bool,
    pub(crate) serde_has_default_path: bool,
    pub(crate) serde_has_deserialize_with: bool,
    pub(crate) serde_has_skip_serializing_if: bool,
    pub(crate) serde_passthrough: Vec<TokenStream>,
    pub(crate) null_as_default: Option<Span>,
    pub(crate) other_attrs: Vec<Attribute>,
}

impl FieldAttrs {
    pub(crate) fn parse(attrs: &[Attribute]) -> syn::Result<Self> {
        let mut serde_rename = None;
        let mut serde_has_rename = false;
        let mut serde_has_default = false;
        let mut serde_has_default_path = false;
        let mut serde_has_deserialize_with = false;
        let mut serde_has_skip_serializing_if = false;
        let mut serde_passthrough = Vec::new();
        let mut null_as_default = None;
        let mut other_attrs = Vec::new();

        for attr in attrs {
            if attr.path().is_ident("serde") {
                for meta in parse_meta_list(attr)? {
                    if meta.path().is_ident("rename") {
                        serde_has_rename = true;
                        if let Some(lit) = try_string_value(&meta) {
                            serde_rename = Some(lit);
                        } else {
                            serde_passthrough.push(meta.to_token_stream());
                        }
                    } else if meta.path().is_ident("default") {
                        serde_has_default = true;
                        if matches!(meta, Meta::NameValue(_)) {
                            serde_has_default_path = true;
                        }
                        serde_passthrough.push(meta.to_token_stream());
                    } else if meta.path().is_ident("deserialize_with") {
                        serde_has_deserialize_with = true;
                        serde_passthrough.push(meta.to_token_stream());
                    } else if meta.path().is_ident("skip_serializing_if") {
                        serde_has_skip_serializing_if = true;
                        serde_passthrough.push(meta.to_token_stream());
                    } else {
                        serde_passthrough.push(meta.to_token_stream());
                    }
                }
            } else if attr.path().is_ident("json") {
                for opt in parse_json_options(attr)? {
                    match opt.key.to_string().as_str() {
                        "null_as_default" => {
                            let span = opt.key.span();
                            opt.expect_flag()?;
                            null_as_default = Some(span);
                        }
                        _ => {
                            return Err(syn::Error::new_spanned(
                                opt.key,
                                "unsupported field `#[json(...)]` option; expected `null_as_default`",
                            ));
                        }
                    }
                }
            } else {
                other_attrs.push(attr.clone());
            }
        }

        Ok(Self {
            serde_rename,
            serde_has_rename,
            serde_has_default,
            serde_has_default_path,
            serde_has_deserialize_with,
            serde_has_skip_serializing_if,
            serde_passthrough,
            null_as_default,
            other_attrs,
        })
    }
}

/// Parsed attributes for an enum variant.
pub(crate) struct VariantAttrs {
    pub(crate) serde_rename: Option<LitStr>,
    pub(crate) serde_has_rename: bool,
    pub(crate) serde_aliases: Vec<LitStr>,
    pub(crate) serde_rename_all: Option<LitStr>,
    pub(crate) serde_other: Option<Span>,
    pub(crate) serde_passthrough: Vec<TokenStream>,
    pub(crate) json_other: Option<Span>,
    pub(crate) json_kind: Option<(JsonKind, Span)>,
    pub(crate) other_attrs: Vec<Attribute>,
}

impl VariantAttrs {
    pub(crate) fn parse(attrs: &[Attribute]) -> syn::Result<Self> {
        let mut serde_rename = None;
        let mut serde_has_rename = false;
        let mut serde_aliases = Vec::new();
        let mut serde_rename_all = None;
        let mut serde_other = None;
        let mut serde_passthrough = Vec::new();
        let mut json_other = None;
        let mut json_kind = None;
        let mut other_attrs = Vec::new();

        for attr in attrs {
            if attr.path().is_ident("serde") {
                for meta in parse_meta_list(attr)? {
                    if meta.path().is_ident("rename") {
                        serde_has_rename = true;
                        if let Some(lit) = try_string_value(&meta) {
                            serde_rename = Some(lit);
                        } else {
                            serde_passthrough.push(meta.to_token_stream());
                        }
                    } else if meta.path().is_ident("alias") {
                        let lit = expect_string_value(&meta, "alias")?;
                        serde_aliases.push(lit);
                    } else if meta.path().is_ident("rename_all") {
                        if let Some(lit) = try_string_value(&meta) {
                            serde_rename_all = Some(lit);
                        } else {
                            serde_passthrough.push(meta.to_token_stream());
                        }
                    } else if meta.path().is_ident("other") {
                        expect_flag(&meta, "other")?;
                        serde_other = Some(meta.span());
                    } else {
                        serde_passthrough.push(meta.to_token_stream());
                    }
                }
            } else if attr.path().is_ident("json") {
                for opt in parse_json_options(attr)? {
                    match opt.key.to_string().as_str() {
                        "other" => {
                            let span = opt.key.span();
                            opt.expect_flag()?;
                            json_other = Some(span);
                        }
                        "kind" => {
                            let lit = opt.expect_str()?;
                            let kind = JsonKind::from_str(&lit.value(), lit.span())?;
                            json_kind = Some((kind, lit.span()));
                        }
                        _ => {
                            return Err(syn::Error::new_spanned(
                                opt.key,
                                "unsupported variant `#[json(...)]` option; expected `other` or `kind = \"...\"`",
                            ));
                        }
                    }
                }
            } else {
                other_attrs.push(attr.clone());
            }
        }

        Ok(Self {
            serde_rename,
            serde_has_rename,
            serde_aliases,
            serde_rename_all,
            serde_other,
            serde_passthrough,
            json_other,
            json_kind,
            other_attrs,
        })
    }
}

// Helpers

fn parse_derive_attr(attr: &Attribute, out: &mut DeriveSet) -> syn::Result<()> {
    let paths = attr.parse_args_with(Punctuated::<Path, Token![,]>::parse_terminated)?;
    for path in paths {
        if is_serde_trait(&path, "Serialize") {
            out.serialize = true;
        } else if is_serde_trait(&path, "Deserialize") {
            // `Deserialize` is generated by default unless `#[json(serialize_only)]` is set.
        } else {
            out.push_extra(path);
        }
    }
    Ok(())
}

fn is_serde_trait(path: &Path, trait_name: &str) -> bool {
    let segments: Vec<String> = path
        .segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect();
    match segments.as_slice() {
        [name] => name == trait_name,
        [crate_name, name] => crate_name == "serde" && name == trait_name,
        _ => false,
    }
}

fn normalize_path_key(path: &Path) -> String {
    path.to_token_stream()
        .to_string()
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect()
}

// region: parse_json_options

/// Single key or `key = value` entry inside `#[json(...)]` (supports keyword keys like `mod`).
struct JsonOption {
    key: Ident,
    value: Option<JsonOptionValue>,
}

enum JsonOptionValue {
    Str(LitStr),
    Ident(Ident),
}

impl JsonOption {
    fn expect_flag(self) -> syn::Result<()> {
        if self.value.is_none() {
            Ok(())
        } else {
            Err(syn::Error::new_spanned(
                self.key,
                "this `#[json(...)]` option does not take a value",
            ))
        }
    }

    fn expect_str(self) -> syn::Result<LitStr> {
        match self.value {
            Some(JsonOptionValue::Str(lit)) => Ok(lit),
            _ => Err(syn::Error::new_spanned(
                &self.key,
                format!("expected `{} = \"...\"`", self.key),
            )),
        }
    }

    fn expect_ident(self) -> syn::Result<Ident> {
        match self.value {
            Some(JsonOptionValue::Ident(ident)) => Ok(ident),
            _ => Err(syn::Error::new_spanned(
                &self.key,
                format!("expected `{} = <ident>`", self.key),
            )),
        }
    }
}

impl Parse for JsonOption {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let key = input.call(Ident::parse_any)?;
        let value = if input.peek(Token![=]) {
            input.parse::<Token![=]>()?;
            if input.peek(LitStr) {
                Some(JsonOptionValue::Str(input.parse()?))
            } else {
                Some(JsonOptionValue::Ident(input.parse()?))
            }
        } else {
            None
        };
        Ok(Self { key, value })
    }
}

fn parse_json_options(attr: &Attribute) -> syn::Result<Punctuated<JsonOption, Token![,]>> {
    attr.parse_args_with(Punctuated::<JsonOption, Token![,]>::parse_terminated)
}

// endregion

fn parse_meta_list(attr: &Attribute) -> syn::Result<Punctuated<Meta, Token![,]>> {
    attr.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
}

fn expect_flag(meta: &Meta, name: &str) -> syn::Result<()> {
    if matches!(meta, Meta::Path(_)) {
        Ok(())
    } else {
        Err(syn::Error::new_spanned(
            meta,
            format!("`{name}` does not take a value"),
        ))
    }
}

fn try_string_value(meta: &Meta) -> Option<LitStr> {
    if let Meta::NameValue(nv) = meta
        && let syn::Expr::Lit(expr) = &nv.value
        && let syn::Lit::Str(lit) = &expr.lit
    {
        return Some(lit.clone());
    }
    None
}

fn expect_string_value(meta: &Meta, name: &str) -> syn::Result<LitStr> {
    try_string_value(meta)
        .ok_or_else(|| syn::Error::new_spanned(meta, format!("expected `{name} = \"...\"`")))
}
