//! Lowering and compile-time semantic validation from syntactic [`crate::ast`] to [`crate::ir`].

// Imports

use std::collections::BTreeSet;

use proc_macro2::TokenStream;
use quote::quote;
use syn::{Generics, Ident, LitInt, LitStr, Visibility, spanned::Spanned};

use crate::{
    ast::{
        DefaultValue, EnumItem, FieldDef, MacroInput, StructBody, StructItem, TopItem,
        TupleFieldDef, TypeExpr, TypeGenericArg, TypePath, VariantBody, VariantDef,
    },
    attrs::{
        BlockAttrs, ContainerAttrs, FieldAttrs, InheritedAttrs, IntRepr, JsonKind, VariantAttrs,
    },
    ir::{
        EnumRepr, FieldDefault, IntValue, LoweredChildModule, LoweredContainerAttrs, LoweredEnum,
        LoweredField, LoweredInput, LoweredItem, LoweredStruct, LoweredStructBody,
        LoweredTupleField, LoweredVariant, LoweredVariantBody,
    },
    naming::{
        canonical_name, child_module_ident, child_type_path, lift_visibility_for_depth,
        max_visibility, relative_path_adjustment, resolve_field_visibility, strip_raw,
        type_ident_from_stem,
    },
};

/// Validates and lowers a parsed `json! { ... }` block into emission-ready IR.
pub(crate) fn lower(input: MacroInput) -> syn::Result<LoweredInput> {
    let block_attrs = BlockAttrs::parse(&input.inner_attrs)?;
    let inherited = InheritedAttrs::from_block(&block_attrs);
    let mut items = Vec::with_capacity(input.items.len());
    for item in input.items {
        let lowered = match item {
            TopItem::Struct(s) => LoweredItem::Struct(lower_struct(s, &inherited, 0)?),
            TopItem::Enum(e) => LoweredItem::Enum(lower_enum(e, &inherited, 0)?),
        };
        items.push(lowered);
    }
    Ok(LoweredInput { items })
}

// region: child collector

struct ChildCollector {
    mod_ident: Ident,
    doc_hidden: bool,
    depth: usize,
    inherited: InheritedAttrs,
    max_vis: Option<Visibility>,
    seen_names: BTreeSet<String>,
    items: Vec<LoweredItem>,
}

impl ChildCollector {
    fn new(
        parent_ident: &Ident,
        attrs: &ContainerAttrs,
        is_object: bool,
        parent_inherited: &InheritedAttrs,
        depth: usize,
    ) -> Self {
        let mod_ident = attrs
            .json_mod
            .clone()
            .unwrap_or_else(|| child_module_ident(parent_ident));
        Self {
            mod_ident,
            doc_hidden: attrs.doc_hidden,
            depth,
            inherited: attrs.child_inherited(is_object, parent_inherited),
            max_vis: None,
            seen_names: BTreeSet::new(),
            items: Vec::new(),
        }
    }

    fn register_name(&mut self, ident: &Ident, is_auto: bool) -> syn::Result<()> {
        let raw = ident.to_string();
        let key = strip_raw(&raw).to_owned();
        if !self.seen_names.insert(key.clone()) {
            let hint = if is_auto {
                format!(
                    "duplicate generated inline type `{key}` in module `{}`; give one of them an explicit name like `CustomName {{ ... }}` or `enum CustomName {{ ... }}`",
                    self.mod_ident
                )
            } else {
                format!(
                    "duplicate inline type `{key}` in module `{}`",
                    self.mod_ident
                )
            };
            return Err(syn::Error::new(ident.span(), hint));
        }
        Ok(())
    }

    fn push_item(&mut self, vis: &Visibility, item: LoweredItem) {
        self.max_vis = Some(match &self.max_vis {
            Some(existing) => max_visibility(existing, vis),
            None => vis.clone(),
        });
        self.items.push(item);
    }

    fn finish(self) -> Option<LoweredChildModule> {
        if self.items.is_empty() {
            return None;
        }
        let logical_vis = self.max_vis.unwrap_or(Visibility::Inherited);
        Some(LoweredChildModule {
            ident: self.mod_ident,
            vis: lift_visibility_for_depth(&logical_vis, self.depth),
            doc_hidden: self.doc_hidden,
            items: self.items,
        })
    }
}

// endregion

fn lower_struct(
    item: StructItem,
    inherited: &InheritedAttrs,
    depth: usize,
) -> syn::Result<LoweredStruct> {
    let attrs = ContainerAttrs::parse(&item.attrs, inherited, true)?;
    let mut children = ChildCollector::new(&item.ident, &attrs, true, inherited, depth);

    let body = match item.body {
        StructBody::Named(fields) => {
            let mut lowered = Vec::with_capacity(fields.len());
            for field in fields {
                lowered.push(lower_field(field, &item.vis, true, &mut children)?);
            }
            LoweredStructBody::Named(lowered)
        }
        StructBody::Tuple(fields) => {
            let mut lowered = Vec::with_capacity(fields.len());
            for (index, field) in fields.into_iter().enumerate() {
                lowered.push(lower_tuple_field(field, index, &item.vis, &mut children)?);
            }
            LoweredStructBody::Tuple(lowered)
        }
    };

    Ok(LoweredStruct {
        ident: item.ident,
        vis: lift_visibility_for_depth(&item.vis, depth),
        generics: item.generics,
        attrs: to_lowered_container_attrs(attrs),
        body,
        child_module: children.finish(),
    })
}

fn lower_enum(
    item: EnumItem,
    inherited: &InheritedAttrs,
    depth: usize,
) -> syn::Result<LoweredEnum> {
    let attrs = ContainerAttrs::parse(&item.attrs, inherited, false)?;
    let mut children = ChildCollector::new(&item.ident, &attrs, false, inherited, depth);

    let mut raw_variant_attrs = Vec::with_capacity(item.variants.len());
    let mut raw_int_lits: Vec<Option<(bool, LitInt)>> = Vec::with_capacity(item.variants.len());
    let mut variant_kinds_raw = Vec::with_capacity(item.variants.len());
    let mut lowered_variants = Vec::with_capacity(item.variants.len());

    for variant in item.variants {
        let v_attrs = VariantAttrs::parse(&variant.attrs)?;
        if let Some(rename) = &variant.rename
            && v_attrs.serde_has_rename
        {
            return Err(syn::Error::new(
                rename.span(),
                "cannot specify both `\"name\" as Variant` and `#[serde(rename...)]`",
            ));
        }
        if attrs.untagged.is_none()
            && let Some((_, span)) = v_attrs.json_kind
        {
            return Err(syn::Error::new(
                span,
                "`#[json(kind = \"...\")]` is only valid on `#[serde(untagged)]` enum variants",
            ));
        }

        let inferred_kind = infer_variant_kind(&variant.body, &v_attrs)?;
        let mut int_disc = None;
        let lowered_body = match variant.body {
            VariantBody::Unit => LoweredVariantBody::Unit,
            VariantBody::Tuple(elems) => {
                let total = elems.len();
                let mut lowered_elems = Vec::with_capacity(total);
                let stem = variant.ident.to_string();
                for (index, elem) in elems.into_iter().enumerate() {
                    let elem_stem = if total == 1 {
                        stem.clone()
                    } else {
                        format!("{stem}Field{index}")
                    };
                    let ty = lower_type(elem, &elem_stem, &item.vis, &mut children)?;
                    lowered_elems.push(ty);
                }
                LoweredVariantBody::Tuple(lowered_elems)
            }
            VariantBody::Struct(fields) => {
                let mut lowered_fields = Vec::with_capacity(fields.len());
                for field in fields {
                    if !matches!(field.vis, Visibility::Inherited) {
                        return Err(syn::Error::new_spanned(
                            &field.vis,
                            "visibility qualifiers are not allowed on enum variant fields",
                        ));
                    }
                    lowered_fields.push(lower_field(field, &item.vis, false, &mut children)?);
                }
                LoweredVariantBody::Struct(lowered_fields)
            }
            VariantBody::IntDiscriminant { negative, lit } => {
                int_disc = Some((negative, lit));
                LoweredVariantBody::Unit
            }
        };

        let rename = variant.rename.or_else(|| v_attrs.serde_rename.clone());
        lowered_variants.push(LoweredVariant {
            ident: variant.ident,
            rename,
            aliases: v_attrs.serde_aliases.clone(),
            rename_all: v_attrs.serde_rename_all.clone(),
            serde_other: v_attrs.serde_other.is_some(),
            json_other: v_attrs.json_other.is_some(),
            serde_passthrough: v_attrs.serde_passthrough.clone(),
            other_attrs: v_attrs.other_attrs.clone(),
            body: lowered_body,
        });
        raw_int_lits.push(int_disc);
        variant_kinds_raw.push(inferred_kind);
        raw_variant_attrs.push(v_attrs);
    }

    let repr = classify_and_validate_enum(
        &attrs,
        &lowered_variants,
        &raw_variant_attrs,
        &raw_int_lits,
        &variant_kinds_raw,
    )?;

    Ok(LoweredEnum {
        ident: item.ident,
        vis: lift_visibility_for_depth(&item.vis, depth),
        generics: item.generics,
        attrs: to_lowered_container_attrs(attrs),
        repr,
        variants: lowered_variants,
        child_module: children.finish(),
    })
}

fn lower_field(
    field: FieldDef,
    enclosing_vis: &Visibility,
    allow_vis_emit: bool,
    children: &mut ChildCollector,
) -> syn::Result<LoweredField> {
    let f_attrs = FieldAttrs::parse(&field.attrs)?;
    if let Some(rename) = &field.rename
        && f_attrs.serde_has_rename
    {
        return Err(syn::Error::new(
            rename.span(),
            "cannot specify both `\"key\" as field` and `#[serde(rename...)]`",
        ));
    }
    if let (Some(_), Some(default)) = (field.optional, &field.default) {
        return Err(syn::Error::new(
            default.span(),
            "cannot combine optional `?` with `= default` or `= expr`; use `field: Option<T> = default` for nullable-with-default",
        ));
    }
    if let Some(default) = &field.default
        && f_attrs.serde_has_default
    {
        return Err(syn::Error::new(
            default.span(),
            "cannot combine `= default` / `= expr` with `#[serde(default...)]`",
        ));
    }
    if let Some(span) = f_attrs.null_as_default {
        if field.optional.is_some() {
            return Err(syn::Error::new(
                span,
                "`#[json(null_as_default)]` is redundant on optional `?:` fields, which already map `null` to `None`",
            ));
        }
        if f_attrs.serde_has_deserialize_with {
            return Err(syn::Error::new(
                span,
                "`#[json(null_as_default)]` conflicts with `#[serde(deserialize_with = ...)]`",
            ));
        }
        if f_attrs.serde_has_default_path {
            return Err(syn::Error::new(
                span,
                "`#[json(null_as_default)]` cannot be combined with `#[serde(default = \"...\")]`; use `= expr` instead",
            ));
        }
    }

    let effective_vis = resolve_field_visibility(&field.vis, enclosing_vis);
    let stem = field.ident.to_string();
    let inner_ty = lower_type(field.ty, &stem, &effective_vis, children)?;

    let ty = if field.optional.is_some() {
        quote! { ::core::option::Option<#inner_ty> }
    } else {
        inner_ty
    };

    let default = match field.default {
        None => FieldDefault::None,
        Some(DefaultValue::Default(_)) => FieldDefault::TraitDefault,
        Some(DefaultValue::Expr(_, expr)) => FieldDefault::Expr(expr),
    };

    Ok(LoweredField {
        ident: field.ident,
        vis: if allow_vis_emit {
            lift_visibility_for_depth(&effective_vis, children.depth)
        } else {
            Visibility::Inherited
        },
        ty,
        rename: field.rename.or(f_attrs.serde_rename),
        optional: field.optional.is_some(),
        default,
        null_as_default: f_attrs.null_as_default.is_some(),
        serde_has_default: f_attrs.serde_has_default,
        serde_has_skip_serializing_if: f_attrs.serde_has_skip_serializing_if,
        serde_passthrough: f_attrs.serde_passthrough,
        other_attrs: f_attrs.other_attrs,
    })
}

fn lower_tuple_field(
    field: TupleFieldDef,
    index: usize,
    enclosing_vis: &Visibility,
    children: &mut ChildCollector,
) -> syn::Result<LoweredTupleField> {
    let f_attrs = FieldAttrs::parse(&field.attrs)?;
    if let Some(span) = f_attrs.null_as_default {
        return Err(syn::Error::new(
            span,
            "`#[json(null_as_default)]` is only supported on named fields",
        ));
    }
    if let Some(rename) = f_attrs.serde_rename {
        return Err(syn::Error::new(
            rename.span(),
            "`#[serde(rename = ...)]` is not valid on tuple struct fields",
        ));
    }
    let effective_vis = resolve_field_visibility(&field.vis, enclosing_vis);
    let stem = format!("Field{index}");
    let ty = lower_type(field.ty, &stem, &effective_vis, children)?;

    Ok(LoweredTupleField {
        vis: lift_visibility_for_depth(&effective_vis, children.depth),
        ty,
        serde_passthrough: f_attrs.serde_passthrough,
        other_attrs: f_attrs.other_attrs,
    })
}

fn lower_type(
    ty: TypeExpr,
    stem: &str,
    field_vis: &Visibility,
    children: &mut ChildCollector,
) -> syn::Result<TokenStream> {
    match ty {
        TypeExpr::InlineObject {
            attrs,
            ident,
            brace_span,
            fields,
        } => {
            let is_auto = ident.is_none();
            let obj_ident = ident.unwrap_or_else(|| type_ident_from_stem(stem, brace_span));
            children.register_name(&obj_ident, is_auto)?;

            let synthetic = StructItem {
                attrs,
                vis: field_vis.clone(),
                ident: obj_ident.clone(),
                generics: Generics::default(),
                body: StructBody::Named(fields),
            };
            let lowered = lower_struct(synthetic, &children.inherited, children.depth + 1)?;
            children.push_item(field_vis, LoweredItem::Struct(lowered));

            let rel = child_type_path(&children.mod_ident, &obj_ident);
            Ok(emit_type_path(&rel))
        }
        TypeExpr::InlineEnum {
            attrs,
            enum_span,
            ident,
            variants,
        } => {
            let is_auto = ident.is_none();
            let enum_ident = ident.unwrap_or_else(|| type_ident_from_stem(stem, enum_span));
            children.register_name(&enum_ident, is_auto)?;

            let synthetic = EnumItem {
                attrs,
                vis: field_vis.clone(),
                ident: enum_ident.clone(),
                generics: Generics::default(),
                variants,
            };
            let lowered = lower_enum(synthetic, &children.inherited, children.depth + 1)?;
            children.push_item(field_vis, LoweredItem::Enum(lowered));

            let rel = child_type_path(&children.mod_ident, &enum_ident);
            Ok(emit_type_path(&rel))
        }
        TypeExpr::Array { elem } => {
            let item_stem = format!("{stem}_item");
            let elem_ty = lower_type(*elem, &item_stem, field_vis, children)?;
            Ok(quote! { ::std::vec::Vec<#elem_ty> })
        }
        TypeExpr::FixedArray { elem, len } => {
            let item_stem = format!("{stem}_item");
            let elem_ty = lower_type(*elem, &item_stem, field_vis, children)?;
            Ok(quote! { [#elem_ty; #len] })
        }
        TypeExpr::Tuple {
            elems,
            trailing_comma,
        } => {
            if elems.is_empty() {
                return Ok(quote! { () });
            }
            if elems.len() == 1 && !trailing_comma {
                let single = elems.into_iter().next().unwrap();
                return lower_type(single, stem, field_vis, children);
            }
            let mut lowered = Vec::with_capacity(elems.len());
            for (index, elem) in elems.into_iter().enumerate() {
                let elem_stem = format!("{stem}_field_{index}");
                lowered.push(lower_type(elem, &elem_stem, field_vis, children)?);
            }
            if lowered.len() == 1 {
                let only = &lowered[0];
                Ok(quote! { (#only,) })
            } else {
                Ok(quote! { (#(#lowered),*) })
            }
        }
        TypeExpr::Path(path) => lower_type_path(path, stem, field_vis, children),
    }
}

fn lower_type_path(
    path: TypePath,
    stem: &str,
    field_vis: &Visibility,
    children: &mut ChildCollector,
) -> syn::Result<TokenStream> {
    let (prefix_supers, skip_first) = relative_path_adjustment(&path, children.depth);
    let leading_colon = path.leading_colon;

    let mut rendered_segments = Vec::with_capacity(path.segments.len() + prefix_supers);
    if prefix_supers > 0 {
        let span = path.segments[0].ident.span();
        for _ in 0..prefix_supers {
            let super_ident = Ident::new("super", span);
            rendered_segments.push(quote! { #super_ident });
        }
    }

    let iter = path.segments.into_iter().skip(usize::from(skip_first));
    for segment in iter {
        let ident = segment.ident;
        if let Some(args) = segment.args {
            let type_arg_count = args
                .iter()
                .filter(|arg| matches!(arg, TypeGenericArg::Type(_)))
                .count();
            let mut type_arg_index = 0usize;
            let mut rendered_args = Vec::with_capacity(args.len());
            for arg in args {
                match arg {
                    TypeGenericArg::Lifetime(lt) => rendered_args.push(quote! { #lt }),
                    TypeGenericArg::Const(expr) => rendered_args.push(quote! { #expr }),
                    TypeGenericArg::Type(ty) => {
                        let arg_stem = if type_arg_count == 1 {
                            stem.to_owned()
                        } else if type_arg_count == 2 && type_arg_index == 1 {
                            format!("{stem}_value")
                        } else {
                            format!("{stem}_arg_{type_arg_index}")
                        };
                        type_arg_index += 1;
                        rendered_args.push(lower_type(ty, &arg_stem, field_vis, children)?);
                    }
                }
            }
            rendered_segments.push(quote! { #ident<#(#rendered_args),*> });
        } else {
            rendered_segments.push(quote! { #ident });
        }
    }

    Ok(quote! { #leading_colon #(#rendered_segments)::* })
}

fn emit_type_path(path: &TypePath) -> TokenStream {
    let leading = &path.leading_colon;
    let segments = path.segments.iter().map(|seg| {
        let ident = &seg.ident;
        quote! { #ident }
    });
    quote! { #leading #(#segments)::* }
}

// region: enum classification & validation

fn classify_and_validate_enum(
    attrs: &ContainerAttrs,
    variants: &[LoweredVariant],
    raw_variant_attrs: &[VariantAttrs],
    raw_int_lits: &[Option<(bool, LitInt)>],
    inferred_kinds: &[Option<JsonKind>],
) -> syn::Result<EnumRepr> {
    let has_int_variant = raw_int_lits.iter().any(Option::is_some);
    let other_indices: Vec<usize> = variants
        .iter()
        .enumerate()
        .filter_map(|(i, v)| v.json_other.then_some(i))
        .collect();

    if other_indices.len() > 1 {
        let second = raw_variant_attrs[other_indices[1]].json_other.unwrap();
        return Err(syn::Error::new(
            second,
            "an enum may have at most one `#[json(other)]` variant",
        ));
    }
    let other_index = other_indices.first().copied();

    // 1. Integer discriminant enum
    if has_int_variant {
        return validate_int_enum(attrs, variants, raw_variant_attrs, raw_int_lits, other_index);
    }

    if let Some((_, span)) = attrs.json_int {
        return Err(syn::Error::new(
            span,
            "`#[json(int = ...)]` requires integer enum variants such as `Variant = 1`",
        ));
    }

    // 2. String enum with `#[json(other)] Other(String)`
    if let Some(other_idx) = other_index {
        return validate_string_with_other_enum(attrs, variants, raw_variant_attrs, other_idx);
    }

    // 3. Internally tagged validation (`#[serde(tag = "...")]` without `content`)
    if attrs.tag.is_some() && attrs.content.is_none() {
        for (variant, kind) in variants.iter().zip(inferred_kinds.iter()) {
            if let LoweredVariantBody::Tuple(elems) = &variant.body {
                if elems.len() != 1 {
                    return Err(syn::Error::new(
                        variant.ident.span(),
                        "internally tagged enums (`#[serde(tag = \"...\")]`) do not support multi-element tuple variants",
                    ));
                }
                if let Some(known) = kind
                    && *known != JsonKind::Map
                {
                    return Err(syn::Error::new(
                        variant.ident.span(),
                        format!(
                            "internally tagged newtype variant `{}` wraps {}, but serde requires an object/map payload",
                            variant.ident,
                            known.expecting_label()
                        ),
                    ));
                }
            }
        }
        return Ok(EnumRepr::Standard);
    }

    // 4. Untagged enum -> use zero-backtracking Visitor when all variants have disjoint kinds
    if attrs.untagged.is_some() {
        if let Some(serde_other_span) = raw_variant_attrs.iter().find_map(|v| v.serde_other) {
            return Err(syn::Error::new(
                serde_other_span,
                "`#[serde(other)]` is not valid on `#[serde(untagged)]` enums",
            ));
        }

        let can_use_disjoint = attrs.serde_passthrough.is_empty()
            && variants.iter().all(|v| v.serde_passthrough.is_empty())
            && !variants.is_empty()
            && inferred_kinds.iter().all(Option::is_some);

        if can_use_disjoint {
            let kinds: Vec<JsonKind> = inferred_kinds.iter().map(|k| k.unwrap()).collect();
            let unique: BTreeSet<JsonKind> = kinds.iter().copied().collect();
            if unique.len() == kinds.len() {
                return Ok(EnumRepr::DisjointUntagged {
                    variant_kinds: kinds,
                });
            }
        }
        return Ok(EnumRepr::Standard);
    }

    // 5. Standard serde enum (unit string, externally tagged, adjacently tagged)
    Ok(EnumRepr::Standard)
}

fn validate_int_enum(
    attrs: &ContainerAttrs,
    variants: &[LoweredVariant],
    raw_variant_attrs: &[VariantAttrs],
    raw_int_lits: &[Option<(bool, LitInt)>],
    other_index: Option<usize>,
) -> syn::Result<EnumRepr> {
    if let Some(tag) = &attrs.tag {
        return Err(syn::Error::new(
            tag.span(),
            "integer enums cannot be combined with `#[serde(tag = ...)]`",
        ));
    }
    if let Some(span) = attrs.untagged {
        return Err(syn::Error::new(
            span,
            "integer enums cannot be combined with `#[serde(untagged)]`",
        ));
    }
    if let Some(rename_all) = &attrs.rename_all {
        return Err(syn::Error::new(
            rename_all.span(),
            "integer enums cannot be combined with `#[serde(rename_all = ...)]`",
        ));
    }
    if let Some(extra) = attrs.serde_passthrough.first() {
        return Err(syn::Error::new_spanned(
            extra,
            "unsupported `#[serde(...)]` container attribute on an integer enum",
        ));
    }

    if let (Some((json_ty, json_span)), Some((repr_ty, _))) = (attrs.json_int, attrs.repr_int)
        && json_ty != repr_ty
    {
        return Err(syn::Error::new(
            json_span,
            format!(
                "`#[json(int = {})]` conflicts with `#[repr({})]`",
                json_ty.type_ident(),
                repr_ty.type_ident()
            ),
        ));
    }

    let explicit_int = attrs.json_int.or(attrs.repr_int);

    let other_int_repr = if let Some(idx) = other_index {
        let variant = &variants[idx];
        let other_span = raw_variant_attrs[idx].json_other.unwrap();
        let LoweredVariantBody::Tuple(elems) = &variant.body else {
            return Err(syn::Error::new(
                other_span,
                "`#[json(other)]` in an integer enum must be a 1-tuple variant such as `Unknown(u32)`",
            ));
        };
        if elems.len() != 1 {
            return Err(syn::Error::new(
                other_span,
                "`#[json(other)]` must be a single-element tuple variant",
            ));
        }
        let parsed_ty = syn::parse2::<Ident>(elems[0].clone())
            .ok()
            .and_then(|ident| IntRepr::from_ident(&ident))
            .ok_or_else(|| {
                syn::Error::new(
                    variant.ident.span(),
                    "`#[json(other)]` in an integer enum must hold a Rust integer type such as `u32` or `i64`",
                )
            })?;
        Some(parsed_ty)
    } else {
        None
    };

    let int_repr = match (explicit_int, other_int_repr) {
        (Some((explicit, span)), Some(other_ty)) => {
            if explicit != other_ty {
                return Err(syn::Error::new(
                    span,
                    format!(
                        "integer enum type `{}` does not match `#[json(other)]` payload type `{}`",
                        explicit.type_ident(),
                        other_ty.type_ident()
                    ),
                ));
            }
            explicit
        }
        (Some((explicit, _)), None) => explicit,
        (None, Some(other_ty)) => other_ty,
        (None, None) => IntRepr::I64,
    };

    let mut seen_values: BTreeSet<IntValue> = BTreeSet::new();
    let mut values = Vec::with_capacity(variants.len());

    for (idx, variant) in variants.iter().enumerate() {
        if let Some(alias) = variant.aliases.first() {
            return Err(syn::Error::new(
                alias.span(),
                "`#[serde(alias = ...)]` is not supported on integer enum variants",
            ));
        }
        if let Some(extra) = variant.serde_passthrough.first() {
            return Err(syn::Error::new_spanned(
                extra,
                "unsupported `#[serde(...)]` attribute on an integer enum variant",
            ));
        }
        if Some(idx) == other_index {
            if let Some(rename) = &variant.rename {
                return Err(syn::Error::new(
                    rename.span(),
                    "`#[json(other)]` variant cannot have a string rename",
                ));
            }
            values.push(None);
            continue;
        }
        if let Some(rename) = &variant.rename {
            return Err(syn::Error::new(
                rename.span(),
                "cannot mix string renames with integer enum variants",
            ));
        }
        let Some((negative, lit)) = &raw_int_lits[idx] else {
            return Err(syn::Error::new(
                variant.ident.span(),
                "every variant in an integer enum must have an `= <int>` discriminant or `#[json(other)]`",
            ));
        };
        let value = parse_int_value(*negative, lit, int_repr)?;
        if !seen_values.insert(value) {
            return Err(syn::Error::new(
                lit.span(),
                format!(
                    "duplicate integer enum discriminant `{}`",
                    value.display_string()
                ),
            ));
        }
        values.push(Some(value));
    }

    Ok(EnumRepr::Integer {
        int_repr,
        other_index,
        has_explicit_int_repr: attrs.repr_int.is_some(),
        values,
    })
}

fn parse_int_value(negative: bool, lit: &LitInt, repr: IntRepr) -> syn::Result<IntValue> {
    if !lit.suffix().is_empty() {
        return Err(syn::Error::new(
            lit.span(),
            "integer enum discriminants must not carry a type suffix; specify the wire type via `#[json(int = ...)]` or `#[repr(...)]`",
        ));
    }
    if negative && repr.is_unsigned() {
        return Err(syn::Error::new(
            lit.span(),
            format!(
                "negative discriminant is not valid for unsigned integer type `{}`",
                repr.type_ident()
            ),
        ));
    }
    let magnitude = lit.base10_parse::<u128>().map_err(|_| {
        syn::Error::new(
            lit.span(),
            format!("integer literal out of range for `{}`", repr.type_ident()),
        )
    })?;

    if repr.is_unsigned() {
        let fits = match repr {
            IntRepr::U8 => u8::try_from(magnitude).is_ok(),
            IntRepr::U16 => u16::try_from(magnitude).is_ok(),
            IntRepr::U32 => u32::try_from(magnitude).is_ok(),
            IntRepr::U64 => u64::try_from(magnitude).is_ok(),
            IntRepr::U128 => true,
            IntRepr::Usize => usize::try_from(magnitude).is_ok(),
            _ => unreachable!(),
        };
        if !fits {
            return Err(syn::Error::new(
                lit.span(),
                format!(
                    "discriminant `{magnitude}` overflows integer type `{}`",
                    repr.type_ident()
                ),
            ));
        }
        return Ok(IntValue::Unsigned(magnitude));
    }

    let signed: i128 = if negative {
        let min_abs = (i128::MAX as u128) + 1;
        if magnitude > min_abs {
            return Err(syn::Error::new(
                lit.span(),
                format!(
                    "discriminant `-{magnitude}` overflows integer type `{}`",
                    repr.type_ident()
                ),
            ));
        } else if magnitude == min_abs {
            i128::MIN
        } else {
            -(magnitude as i128)
        }
    } else {
        i128::try_from(magnitude).map_err(|_| {
            syn::Error::new(
                lit.span(),
                format!(
                    "discriminant `{magnitude}` overflows integer type `{}`",
                    repr.type_ident()
                ),
            )
        })?
    };

    let fits = match repr {
        IntRepr::I8 => i8::try_from(signed).is_ok(),
        IntRepr::I16 => i16::try_from(signed).is_ok(),
        IntRepr::I32 => i32::try_from(signed).is_ok(),
        IntRepr::I64 => i64::try_from(signed).is_ok(),
        IntRepr::I128 => true,
        IntRepr::Isize => isize::try_from(signed).is_ok(),
        _ => unreachable!(),
    };
    if !fits {
        return Err(syn::Error::new(
            lit.span(),
            format!(
                "discriminant `{signed}` overflows integer type `{}`",
                repr.type_ident()
            ),
        ));
    }
    Ok(IntValue::Signed(signed))
}

fn validate_string_with_other_enum(
    attrs: &ContainerAttrs,
    variants: &[LoweredVariant],
    raw_variant_attrs: &[VariantAttrs],
    other_idx: usize,
) -> syn::Result<EnumRepr> {
    let other_span = raw_variant_attrs[other_idx].json_other.unwrap();
    if let Some(tag) = &attrs.tag {
        return Err(syn::Error::new(
            tag.span(),
            "`#[json(other)]` cannot be combined with `#[serde(tag = ...)]`",
        ));
    }
    if let Some(span) = attrs.untagged {
        return Err(syn::Error::new(
            span,
            "`#[json(other)]` cannot be combined with `#[serde(untagged)]`",
        ));
    }
    if let Some(extra) = attrs.serde_passthrough.first() {
        return Err(syn::Error::new_spanned(
            extra,
            "unsupported `#[serde(...)]` container attribute on a `#[json(other)]` string enum",
        ));
    }

    let other_variant = &variants[other_idx];
    if let Some(rename) = &other_variant.rename {
        return Err(syn::Error::new(
            rename.span(),
            "`#[json(other)]` variant cannot have a string rename",
        ));
    }
    if let Some(alias) = other_variant.aliases.first() {
        return Err(syn::Error::new(
            alias.span(),
            "`#[json(other)]` variant cannot have `#[serde(alias = ...)]`",
        ));
    }
    if let Some(extra) = other_variant.serde_passthrough.first() {
        return Err(syn::Error::new_spanned(
            extra,
            "unsupported `#[serde(...)]` attribute on a `#[json(other)]` variant",
        ));
    }

    let LoweredVariantBody::Tuple(elems) = &other_variant.body else {
        return Err(syn::Error::new(
            other_span,
            "`#[json(other)]` in a string enum must be a 1-tuple variant such as `Other(String)`",
        ));
    };
    if elems.len() != 1 || !is_string_tokens(&elems[0]) {
        return Err(syn::Error::new(
            other_variant.ident.span(),
            "`#[json(other)]` in a string enum must hold `String` (e.g. `Other(String)`)",
        ));
    }

    let rename_rule = attrs.rename_all.as_ref().map(LitStr::value);
    let rename_span = attrs
        .rename_all
        .as_ref()
        .map(Spanned::span)
        .unwrap_or(other_span);
    let mut wire_names = Vec::with_capacity(variants.len());
    let mut seen_names: BTreeSet<String> = BTreeSet::new();

    for (idx, variant) in variants.iter().enumerate() {
        if idx == other_idx {
            wire_names.push(None);
            continue;
        }
        if variant.serde_other {
            return Err(syn::Error::new(
                raw_variant_attrs[idx].serde_other.unwrap(),
                "cannot combine `#[serde(other)]` with `#[json(other)]`",
            ));
        }
        if let Some(extra) = variant.serde_passthrough.first() {
            return Err(syn::Error::new_spanned(
                extra,
                "unsupported `#[serde(...)]` attribute on a `#[json(other)]` string enum variant",
            ));
        }
        if !matches!(variant.body, LoweredVariantBody::Unit) {
            return Err(syn::Error::new(
                variant.ident.span(),
                "enums with `#[json(other)] Other(String)` may only contain unit variants besides the catch-all",
            ));
        }
        let wire = match &variant.rename {
            Some(lit) => lit.value(),
            None => canonical_name(&variant.ident.to_string(), rename_rule.as_deref(), rename_span)?,
        };
        if !seen_names.insert(wire.clone()) {
            return Err(syn::Error::new(
                variant.ident.span(),
                format!("duplicate wire string value {wire:?} in string enum"),
            ));
        }
        for alias in &variant.aliases {
            if !seen_names.insert(alias.value()) {
                return Err(syn::Error::new(
                    alias.span(),
                    format!("duplicate wire alias {:?} in string enum", alias.value()),
                ));
            }
        }
        wire_names.push(Some(wire));
    }

    Ok(EnumRepr::StringWithOther {
        other_index: other_idx,
        wire_names,
    })
}

fn infer_variant_kind(body: &VariantBody, v_attrs: &VariantAttrs) -> syn::Result<Option<JsonKind>> {
    if let Some((explicit, span)) = v_attrs.json_kind {
        let shape_ok = match (explicit, body) {
            (JsonKind::Bool | JsonKind::Number | JsonKind::String, VariantBody::Tuple(elems)) => {
                elems.len() == 1
            }
            (JsonKind::Seq, VariantBody::Tuple(_)) => true,
            (JsonKind::Map, VariantBody::Struct(_)) => true,
            (JsonKind::Map, VariantBody::Tuple(elems)) => elems.len() == 1,
            (JsonKind::Null, VariantBody::Unit) => true,
            (JsonKind::Null, VariantBody::Tuple(elems)) => elems.len() == 1,
            _ => false,
        };
        if !shape_ok {
            return Err(syn::Error::new(
                span,
                format!(
                    "`#[json(kind = {:?})]` does not match this variant's payload shape",
                    explicit.as_str()
                ),
            ));
        }
        return Ok(Some(explicit));
    }
    Ok(match body {
        VariantBody::Unit => Some(JsonKind::Null),
        VariantBody::Struct(_) => Some(JsonKind::Map),
        VariantBody::IntDiscriminant { .. } => Some(JsonKind::Number),
        VariantBody::Tuple(elems) => match elems.as_slice() {
            [] => Some(JsonKind::Seq),
            [only] => infer_type_kind(only),
            _ => Some(JsonKind::Seq),
        },
    })
}

fn infer_type_kind(ty: &TypeExpr) -> Option<JsonKind> {
    match ty {
        TypeExpr::InlineObject { attrs, .. } => {
            let parsed = ContainerAttrs::parse(attrs, &InheritedAttrs::default(), true).ok()?;
            if parsed.has_transparent_or_from {
                None
            } else {
                Some(JsonKind::Map)
            }
        }
        TypeExpr::Array { .. } | TypeExpr::FixedArray { .. } => Some(JsonKind::Seq),
        TypeExpr::Tuple {
            elems,
            trailing_comma,
        } => {
            if elems.is_empty() {
                Some(JsonKind::Null)
            } else if elems.len() == 1 && !trailing_comma {
                infer_type_kind(&elems[0])
            } else {
                Some(JsonKind::Seq)
            }
        }
        TypeExpr::InlineEnum {
            attrs, variants, ..
        } => infer_inline_enum_kind(attrs, variants),
        TypeExpr::Path(path) => infer_path_kind(path),
    }
}

fn infer_inline_enum_kind(attrs: &[syn::Attribute], variants: &[VariantDef]) -> Option<JsonKind> {
    let parsed = ContainerAttrs::parse(attrs, &InheritedAttrs::default(), false).ok()?;
    if parsed.has_transparent_or_from || parsed.untagged.is_some() {
        return None;
    }
    if parsed.tag.is_some() {
        return Some(JsonKind::Map);
    }
    if variants
        .iter()
        .any(|v| matches!(v.body, VariantBody::IntDiscriminant { .. }))
    {
        return Some(JsonKind::Number);
    }
    let all_string_unit_or_other = variants.iter().all(|v| match &v.body {
        VariantBody::Unit => true,
        VariantBody::Tuple(elems) if elems.len() == 1 => VariantAttrs::parse(&v.attrs)
            .ok()
            .and_then(|va| va.json_other)
            .is_some(),
        _ => false,
    });
    if !variants.is_empty() && all_string_unit_or_other {
        return Some(JsonKind::String);
    }
    None
}

fn infer_path_kind(path: &TypePath) -> Option<JsonKind> {
    let last = path.segments.last()?;
    let ident = last.ident.to_string();
    match ident.as_str() {
        "bool" => Some(JsonKind::Bool),
        "i8" | "i16" | "i32" | "i64" | "i128" | "isize" | "u8" | "u16" | "u32" | "u64"
        | "u128" | "usize" | "f32" | "f64" => Some(JsonKind::Number),
        "String" | "char" => Some(JsonKind::String),
        "Vec" | "VecDeque" | "LinkedList" | "HashSet" | "BTreeSet" => Some(JsonKind::Seq),
        "HashMap" | "BTreeMap" => Some(JsonKind::Map),
        "Box" => last.args.as_ref()?.iter().find_map(|arg| match arg {
            TypeGenericArg::Type(inner) => infer_type_kind(inner),
            _ => None,
        }),
        _ => None,
    }
}

fn is_string_tokens(tokens: &TokenStream) -> bool {
    let Ok(path) = syn::parse2::<syn::Path>(tokens.clone()) else {
        return false;
    };
    let segments: Vec<String> = path
        .segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect();
    matches!(
        segments.as_slice(),
        [s] if s == "String"
    ) || matches!(
        segments.as_slice(),
        [a, b, c] if (a == "std" || a == "alloc") && b == "string" && c == "String"
    )
}

// endregion

fn to_lowered_container_attrs(attrs: ContainerAttrs) -> LoweredContainerAttrs {
    LoweredContainerAttrs {
        extra_derives: attrs.derives.extras,
        generate_deserialize: attrs.generate_deserialize,
        generate_serialize: attrs.generate_serialize,
        rename_all: attrs.rename_all,
        deny_unknown_fields: attrs.deny_unknown_fields,
        tag: attrs.tag,
        content: attrs.content,
        untagged: attrs.untagged.is_some(),
        serde_passthrough: attrs.serde_passthrough,
        repr_attrs: attrs.repr_attrs,
        other_attrs: attrs.other_attrs,
    }
}
