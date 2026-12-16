//! Token generation from validated [`crate::ir`] into Rust structs, enums, child modules, and
//! `serde` implementations.

// Imports

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{GenericParam, Generics, Ident};

use crate::{
    ir::{
        EnumRepr, FieldDefault, LoweredChildModule, LoweredContainerAttrs, LoweredEnum,
        LoweredField, LoweredInput, LoweredItem, LoweredStruct, LoweredStructBody,
        LoweredVariant, LoweredVariantBody,
    },
    naming::strip_raw,
};

// Private Modules

mod enum_custom;

/// Emits all lowered items into a single `TokenStream`.
pub(crate) fn emit(input: &LoweredInput) -> TokenStream {
    let items = input.items.iter().map(emit_item);
    quote! { #(#items)* }
}

fn emit_item(item: &LoweredItem) -> TokenStream {
    match item {
        LoweredItem::Struct(s) => emit_struct(s),
        LoweredItem::Enum(e) => emit_enum(e),
    }
}

fn emit_child_module(module: &LoweredChildModule) -> TokenStream {
    let vis = &module.vis;
    let ident = &module.ident;
    let doc_hidden = module.doc_hidden.then(|| quote! { #[doc(hidden)] });
    let items = module.items.iter().map(emit_item);
    quote! {
        #doc_hidden
        #vis mod #ident {
            #[allow(unused_imports)]
            use super::*;
            #(#items)*
        }
    }
}

fn emit_struct(item: &LoweredStruct) -> TokenStream {
    let vis = &item.vis;
    let ident = &item.ident;
    let (impl_generics, ty_generics, where_clause) = item.generics.split_for_impl();
    let owner_path = owner_turbofish(ident, &item.generics);

    let derive_attr = emit_derive_attr(
        &item.attrs,
        item.attrs.generate_deserialize,
        item.attrs.generate_serialize,
    );
    let has_serde_derive = item.attrs.generate_deserialize || item.attrs.generate_serialize;
    let serde_container_attr = has_serde_derive
        .then(|| emit_serde_container_attr(&item.attrs))
        .flatten();
    let repr_attrs = &item.attrs.repr_attrs;
    let other_attrs = &item.attrs.other_attrs;

    let mut helpers = Vec::new();
    let body_tokens = match &item.body {
        LoweredStructBody::Named(fields) => {
            let emitted_fields: Vec<TokenStream> = fields
                .iter()
                .map(|field| {
                    emit_named_field(
                        field,
                        &owner_path,
                        "",
                        FieldEmitMode::Full {
                            emit_de: item.attrs.generate_deserialize,
                            emit_ser: item.attrs.generate_serialize,
                        },
                        &mut helpers,
                    )
                })
                .collect();
            quote! {
                #where_clause
                {
                    #(#emitted_fields),*
                }
            }
        }
        LoweredStructBody::Tuple(fields) => {
            let emitted_fields = fields.iter().map(|field| {
                let f_vis = &field.vis;
                let f_ty = &field.ty;
                let f_other = &field.other_attrs;
                let f_serde = (has_serde_derive && !field.serde_passthrough.is_empty()).then(|| {
                    let passthrough = &field.serde_passthrough;
                    quote! { #[serde(#(#passthrough),*)] }
                });
                quote! {
                    #(#f_other)*
                    #f_serde
                    #f_vis #f_ty
                }
            });
            quote! {
                (#(#emitted_fields),*) #where_clause;
            }
        }
    };

    let generics_decl = &item.generics;
    let helper_impl = (!helpers.is_empty()).then(|| {
        quote! {
            #[allow(non_snake_case, dead_code)]
            impl #impl_generics #ident #ty_generics #where_clause {
                #(#helpers)*
            }
        }
    });
    let child_mod = item.child_module.as_ref().map(emit_child_module);

    quote! {
        #(#other_attrs)*
        #(#repr_attrs)*
        #derive_attr
        #serde_container_attr
        #vis struct #ident #generics_decl #body_tokens
        #helper_impl
        #child_mod
    }
}

fn emit_enum(item: &LoweredEnum) -> TokenStream {
    let main = match &item.repr {
        EnumRepr::Standard => emit_standard_enum(item),
        EnumRepr::StringWithOther {
            other_index,
            wire_names,
        } => enum_custom::emit_string_with_other_enum(item, *other_index, wire_names),
        EnumRepr::Integer {
            int_repr,
            other_index,
            has_explicit_int_repr,
            values,
        } => enum_custom::emit_integer_enum(
            item,
            *int_repr,
            *other_index,
            *has_explicit_int_repr,
            values,
        ),
        EnumRepr::DisjointUntagged { variant_kinds } => {
            enum_custom::emit_disjoint_untagged_enum(item, variant_kinds)
        }
    };
    let child_mod = item.child_module.as_ref().map(emit_child_module);
    quote! {
        #main
        #child_mod
    }
}

fn emit_standard_enum(item: &LoweredEnum) -> TokenStream {
    let vis = &item.vis;
    let ident = &item.ident;
    let (impl_generics, ty_generics, where_clause) = item.generics.split_for_impl();
    let owner_path = owner_turbofish(ident, &item.generics);

    let derive_attr = emit_derive_attr(
        &item.attrs,
        item.attrs.generate_deserialize,
        item.attrs.generate_serialize,
    );
    let has_serde_derive = item.attrs.generate_deserialize || item.attrs.generate_serialize;
    let serde_container_attr = has_serde_derive
        .then(|| emit_serde_container_attr(&item.attrs))
        .flatten();
    let repr_attrs = &item.attrs.repr_attrs;
    let other_attrs = &item.attrs.other_attrs;

    let mut helpers = Vec::new();
    let variants: Vec<TokenStream> = item
        .variants
        .iter()
        .enumerate()
        .map(|(variant_idx, variant)| {
            emit_standard_variant(
                variant,
                variant_idx,
                &owner_path,
                has_serde_derive,
                item.attrs.generate_deserialize,
                item.attrs.generate_serialize,
                &mut helpers,
            )
        })
        .collect();

    let generics_decl = &item.generics;
    let helper_impl = (!helpers.is_empty()).then(|| {
        quote! {
            #[allow(non_snake_case, dead_code)]
            impl #impl_generics #ident #ty_generics #where_clause {
                #(#helpers)*
            }
        }
    });

    quote! {
        #(#other_attrs)*
        #(#repr_attrs)*
        #derive_attr
        #serde_container_attr
        #vis enum #ident #generics_decl #where_clause {
            #(#variants),*
        }
        #helper_impl
    }
}

fn emit_standard_variant(
    variant: &LoweredVariant,
    variant_idx: usize,
    owner_path: &str,
    has_serde_derive: bool,
    emit_de: bool,
    emit_ser: bool,
    helpers: &mut Vec<TokenStream>,
) -> TokenStream {
    let ident = &variant.ident;
    let other_attrs = &variant.other_attrs;
    let serde_attr = has_serde_derive
        .then(|| emit_variant_serde_attr(variant))
        .flatten();

    let body = match &variant.body {
        LoweredVariantBody::Unit => quote! {},
        LoweredVariantBody::Tuple(elems) => quote! { (#(#elems),*) },
        LoweredVariantBody::Struct(fields) => {
            let prefix = format!("v{variant_idx}_");
            let emitted_fields: Vec<TokenStream> = fields
                .iter()
                .map(|field| {
                    emit_named_field(
                        field,
                        owner_path,
                        &prefix,
                        FieldEmitMode::Full { emit_de, emit_ser },
                        helpers,
                    )
                })
                .collect();
            quote! { { #(#emitted_fields),* } }
        }
    };

    quote! {
        #(#other_attrs)*
        #serde_attr
        #ident #body
    }
}

// Shared emission helpers (reused by `enum_custom`)

#[derive(Clone, Copy)]
pub(super) enum FieldEmitMode {
    /// Standard struct / enum variant field with serde derive.
    Full { emit_de: bool, emit_ser: bool },
    /// Field on a `DisjointUntagged` enum declaration that derives `Serialize` only.
    SerializeOnly,
    /// Field on a `DisjointUntagged` enum declaration with no serde derives.
    Plain,
}

pub(super) fn emit_named_field(
    field: &LoweredField,
    owner_path: &str,
    helper_prefix: &str,
    mode: FieldEmitMode,
    helpers: &mut Vec<TokenStream>,
) -> TokenStream {
    let vis = &field.vis;
    let ident = &field.ident;
    let ty = &field.ty;
    let other_attrs = &field.other_attrs;

    let serde_attr = match mode {
        FieldEmitMode::Plain => None,
        FieldEmitMode::SerializeOnly => {
            let mut items = Vec::new();
            if let Some(rename) = &field.rename {
                items.push(quote! { rename = #rename });
            }
            if field.optional && !field.serde_has_skip_serializing_if {
                items.push(quote! { skip_serializing_if = "::core::option::Option::is_none" });
            }
            items.extend(field.serde_passthrough.iter().cloned());
            (!items.is_empty()).then(|| quote! { #[serde(#(#items),*)] })
        }
        FieldEmitMode::Full { emit_de, emit_ser } => {
            if !emit_de && !emit_ser {
                None
            } else {
                let mut items = Vec::new();
                if let Some(rename) = &field.rename {
                    items.push(quote! { rename = #rename });
                }
                if field.optional {
                    if emit_de && !field.serde_has_default {
                        items.push(quote! { default });
                    }
                    if emit_ser && !field.serde_has_skip_serializing_if {
                        items.push(
                            quote! { skip_serializing_if = "::core::option::Option::is_none" },
                        );
                    }
                } else if emit_de {
                    let ident_str = ident.to_string();
                    let raw_name = strip_raw(&ident_str);
                    match (&field.default, field.null_as_default) {
                        (FieldDefault::None, false) => {}
                        (FieldDefault::TraitDefault, false) => {
                            if !field.serde_has_default {
                                items.push(quote! { default });
                            }
                        }
                        (FieldDefault::None | FieldDefault::TraitDefault, true) => {
                            let de_ident = format_ident!("__kacco_de_{helper_prefix}{raw_name}");
                            let de_path = format!("{owner_path}::{de_ident}");
                            if !field.serde_has_default {
                                items.push(quote! { default });
                            }
                            items.push(quote! { deserialize_with = #de_path });
                            helpers.push(quote! {
                                #[doc(hidden)]
                                fn #de_ident<'__kacco_de, __D>(
                                    deserializer: __D,
                                ) -> ::core::result::Result<#ty, __D::Error>
                                where
                                    __D: ::serde::Deserializer<'__kacco_de>,
                                    #ty: ::serde::Deserialize<'__kacco_de> + ::core::default::Default,
                                {
                                    <::core::option::Option<#ty> as ::serde::Deserialize>::deserialize(deserializer)
                                        .map(::core::option::Option::unwrap_or_default)
                                }
                            });
                        }
                        (FieldDefault::Expr(expr), false) => {
                            let def_ident =
                                format_ident!("__kacco_default_{helper_prefix}{raw_name}");
                            let def_path = format!("{owner_path}::{def_ident}");
                            items.push(quote! { default = #def_path });
                            helpers.push(quote! {
                                #[doc(hidden)]
                                fn #def_ident() -> #ty {
                                    #expr
                                }
                            });
                        }
                        (FieldDefault::Expr(expr), true) => {
                            let def_ident =
                                format_ident!("__kacco_default_{helper_prefix}{raw_name}");
                            let de_ident = format_ident!("__kacco_de_{helper_prefix}{raw_name}");
                            let def_path = format!("{owner_path}::{def_ident}");
                            let de_path = format!("{owner_path}::{de_ident}");
                            items.push(quote! { default = #def_path });
                            items.push(quote! { deserialize_with = #de_path });
                            helpers.push(quote! {
                                #[doc(hidden)]
                                fn #def_ident() -> #ty {
                                    #expr
                                }
                                #[doc(hidden)]
                                fn #de_ident<'__kacco_de, __D>(
                                    deserializer: __D,
                                ) -> ::core::result::Result<#ty, __D::Error>
                                where
                                    __D: ::serde::Deserializer<'__kacco_de>,
                                    #ty: ::serde::Deserialize<'__kacco_de>,
                                {
                                    <::core::option::Option<#ty> as ::serde::Deserialize>::deserialize(deserializer)
                                        .map(|__opt| __opt.unwrap_or_else(Self::#def_ident))
                                }
                            });
                        }
                    }
                }
                items.extend(field.serde_passthrough.iter().cloned());
                (!items.is_empty()).then(|| quote! { #[serde(#(#items),*)] })
            }
        }
    };

    quote! {
        #(#other_attrs)*
        #serde_attr
        #vis #ident: #ty
    }
}

pub(super) fn emit_derive_attr(
    attrs: &LoweredContainerAttrs,
    derive_de: bool,
    derive_ser: bool,
) -> Option<TokenStream> {
    let mut paths: Vec<TokenStream> = attrs
        .extra_derives
        .iter()
        .map(|path| quote! { #path })
        .collect();
    if derive_ser {
        paths.push(quote! { ::serde::Serialize });
    }
    if derive_de {
        paths.push(quote! { ::serde::Deserialize });
    }
    (!paths.is_empty()).then(|| quote! { #[derive(#(#paths),*)] })
}

pub(super) fn emit_serde_container_attr(attrs: &LoweredContainerAttrs) -> Option<TokenStream> {
    let mut items = Vec::new();
    if let Some(rename_all) = &attrs.rename_all {
        items.push(quote! { rename_all = #rename_all });
    }
    if attrs.deny_unknown_fields {
        items.push(quote! { deny_unknown_fields });
    }
    if let Some(tag) = &attrs.tag {
        items.push(quote! { tag = #tag });
    }
    if let Some(content) = &attrs.content {
        items.push(quote! { content = #content });
    }
    if attrs.untagged {
        items.push(quote! { untagged });
    }
    items.extend(attrs.serde_passthrough.iter().cloned());
    (!items.is_empty()).then(|| quote! { #[serde(#(#items),*)] })
}

fn emit_variant_serde_attr(variant: &LoweredVariant) -> Option<TokenStream> {
    let mut items = Vec::new();
    if let Some(rename) = &variant.rename {
        items.push(quote! { rename = #rename });
    }
    for alias in &variant.aliases {
        items.push(quote! { alias = #alias });
    }
    if let Some(rename_all) = &variant.rename_all {
        items.push(quote! { rename_all = #rename_all });
    }
    if variant.serde_other {
        items.push(quote! { other });
    }
    items.extend(variant.serde_passthrough.iter().cloned());
    (!items.is_empty()).then(|| quote! { #[serde(#(#items),*)] })
}

pub(super) fn owner_turbofish(ident: &Ident, generics: &Generics) -> String {
    if generics.params.is_empty() {
        return ident.to_string();
    }
    let args: Vec<String> = generics
        .params
        .iter()
        .map(|param| match param {
            GenericParam::Lifetime(lt) => lt.lifetime.to_string(),
            GenericParam::Type(ty) => ty.ident.to_string(),
            GenericParam::Const(c) => c.ident.to_string(),
        })
        .collect();
    format!("{ident}::<{}>", args.join(", "))
}
