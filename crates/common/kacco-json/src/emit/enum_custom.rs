//! Custom `serde::Deserialize` and `serde::Serialize` code generation for specialized enum modes:
//! - String enums with `#[json(other)] Other(String)` catch-all.
//! - Integer-discriminant enums (`Variant = 1`) with optional `#[json(other)] Other(IntType)`.
//! - Pairwise-disjoint `#[serde(untagged)]` enums with zero-backtracking `Visitor` dispatch.

// Imports

use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote};
use syn::{GenericParam, Generics, Ident, WherePredicate, parse_quote};

use super::{FieldEmitMode, emit_derive_attr, emit_named_field, owner_turbofish};
use crate::{
    attrs::{IntRepr, JsonKind},
    ir::{IntValue, LoweredEnum, LoweredVariant, LoweredVariantBody},
};

/// Emits a pure string enum with a `#[json(other)] Other(String)` catch-all variant.
pub(super) fn emit_string_with_other_enum(
    item: &LoweredEnum,
    other_index: usize,
    wire_names: &[Option<String>],
) -> TokenStream {
    let vis = &item.vis;
    let ident = &item.ident;
    let generics_decl = &item.generics;
    let (impl_generics, ty_generics, where_clause) = item.generics.split_for_impl();
    let derive_attr = emit_derive_attr(&item.attrs, false, false);
    let repr_attrs = &item.attrs.repr_attrs;
    let other_attrs = &item.attrs.other_attrs;

    let variants = item.variants.iter().map(|variant| {
        let v_ident = &variant.ident;
        let v_attrs = &variant.other_attrs;
        match &variant.body {
            LoweredVariantBody::Unit => quote! { #(#v_attrs)* #v_ident },
            LoweredVariantBody::Tuple(elems) => quote! { #(#v_attrs)* #v_ident(#(#elems),*) },
            LoweredVariantBody::Struct(_) => {
                unreachable!("validated as unit + single String other variant")
            }
        }
    });

    let other_ident = &item.variants[other_index].ident;

    let de_impl = item.attrs.generate_deserialize.then(|| {
        let match_arms: Vec<TokenStream> = item
            .variants
            .iter()
            .enumerate()
            .filter_map(|(idx, variant)| {
                let wire = wire_names[idx].as_deref()?;
                let v_ident = &variant.ident;
                let aliases = &variant.aliases;
                let pattern = if aliases.is_empty() {
                    quote! { #wire }
                } else {
                    quote! { #wire #(| #aliases)* }
                };
                Some(quote! { #pattern => ::core::result::Result::Ok(#ident::#v_ident) })
            })
            .collect();

        let (de_impl_generics, de_where) = de_generics(&item.generics, false);
        quote! {
            impl #de_impl_generics ::serde::Deserialize<'__kacco_de>
                for #ident #ty_generics #de_where
            {
                fn deserialize<__D>(
                    deserializer: __D,
                ) -> ::core::result::Result<Self, __D::Error>
                where
                    __D: ::serde::Deserializer<'__kacco_de>,
                {
                    struct __KaccoVisitor #generics_decl (
                        ::core::marker::PhantomData<fn() -> #ident #ty_generics>,
                    ) #where_clause;

                    impl #de_impl_generics ::serde::de::Visitor<'__kacco_de>
                        for __KaccoVisitor #ty_generics #de_where
                    {
                        type Value = #ident #ty_generics;

                        fn expecting(
                            &self,
                            formatter: &mut ::core::fmt::Formatter<'_>,
                        ) -> ::core::fmt::Result {
                            formatter.write_str("a string")
                        }

                        fn visit_str<__E>(
                            self,
                            v: &str,
                        ) -> ::core::result::Result<Self::Value, __E>
                        where
                            __E: ::serde::de::Error,
                        {
                            match v {
                                #(#match_arms,)*
                                other => ::core::result::Result::Ok(
                                    #ident::#other_ident(::std::string::String::from(other)),
                                ),
                            }
                        }

                        fn visit_string<__E>(
                            self,
                            v: ::std::string::String,
                        ) -> ::core::result::Result<Self::Value, __E>
                        where
                            __E: ::serde::de::Error,
                        {
                            match v.as_str() {
                                #(#match_arms,)*
                                _ => ::core::result::Result::Ok(#ident::#other_ident(v)),
                            }
                        }
                    }

                    deserializer.deserialize_string(__KaccoVisitor(::core::marker::PhantomData))
                }
            }
        }
    });

    let ser_impl = item.attrs.generate_serialize.then(|| {
        let arms = item.variants.iter().enumerate().map(|(idx, variant)| {
            let v_ident = &variant.ident;
            if idx == other_index {
                quote! { Self::#v_ident(value) => serializer.serialize_str(value.as_str()) }
            } else {
                let wire = wire_names[idx].as_deref().unwrap();
                quote! { Self::#v_ident => serializer.serialize_str(#wire) }
            }
        });
        quote! {
            impl #impl_generics ::serde::Serialize
                for #ident #ty_generics #where_clause
            {
                fn serialize<__S>(&self, serializer: __S) -> ::core::result::Result<__S::Ok, __S::Error>
                where
                    __S: ::serde::Serializer,
                {
                    match self {
                        #(#arms),*
                    }
                }
            }
        }
    });

    quote! {
        #(#other_attrs)*
        #(#repr_attrs)*
        #derive_attr
        #vis enum #ident #generics_decl #where_clause {
            #(#variants),*
        }
        #de_impl
        #ser_impl
    }
}

/// Emits an integer-discriminant enum (`Variant = 1`) with optional `#[json(other)] Other(Int)`.
pub(super) fn emit_integer_enum(
    item: &LoweredEnum,
    int_repr: IntRepr,
    other_index: Option<usize>,
    has_explicit_int_repr: bool,
    values: &[Option<IntValue>],
) -> TokenStream {
    let vis = &item.vis;
    let ident = &item.ident;
    let generics_decl = &item.generics;
    let (impl_generics, ty_generics, where_clause) = item.generics.split_for_impl();
    let derive_attr = emit_derive_attr(&item.attrs, false, false);
    let other_attrs = &item.attrs.other_attrs;
    let int_ty = int_repr.type_ident();

    // Fieldless integer enums emit `#[repr(<int_ty>)]` automatically if not already provided so
    // discriminants larger than `isize::MAX` (e.g. `u64`, `u128`, `i128`) always typecheck.
    // Enums with a `#[json(other)]` tuple variant omit `#[repr(<int>)]` and Rust discriminants so
    // mixed fieldless/tuple variants never collide on implicit discriminants.
    let repr_attrs: Vec<TokenStream> = if other_index.is_none() {
        let mut attrs: Vec<TokenStream> = item
            .attrs
            .repr_attrs
            .iter()
            .map(|attr| quote! { #attr })
            .collect();
        if !has_explicit_int_repr {
            attrs.push(quote! { #[repr(#int_ty)] });
        }
        attrs
    } else {
        Vec::new()
    };

    let variants = item.variants.iter().enumerate().map(|(idx, variant)| {
        let v_ident = &variant.ident;
        let v_attrs = &variant.other_attrs;
        if Some(idx) == other_index {
            match &variant.body {
                LoweredVariantBody::Tuple(elems) => quote! { #(#v_attrs)* #v_ident(#(#elems),*) },
                _ => unreachable!("validated as 1-tuple integer other variant"),
            }
        } else if other_index.is_none() {
            let lit = int_literal_tokens(values[idx].unwrap(), int_repr);
            quote! { #(#v_attrs)* #v_ident = #lit }
        } else {
            quote! { #(#v_attrs)* #v_ident }
        }
    });

    let de_impl = item.attrs.generate_deserialize.then(|| {
        let match_arms: Vec<TokenStream> = item
            .variants
            .iter()
            .enumerate()
            .filter_map(|(idx, variant)| {
                let val = values[idx]?;
                let v_ident = &variant.ident;
                let lit = int_literal_tokens(val, int_repr);
                Some(quote! { #lit => ::core::result::Result::Ok(#ident::#v_ident) })
            })
            .collect();

        let fallback_arm = match other_index {
            Some(idx) => {
                let other_ident = &item.variants[idx].ident;
                quote! { other => ::core::result::Result::Ok(#ident::#other_ident(other)) }
            }
            None => {
                let expected_list: Vec<String> = values
                    .iter()
                    .filter_map(|v| v.map(IntValue::display_string))
                    .collect();
                let expected_msg = format!(
                    "expected one of {} for `{}`",
                    expected_list.join(", "),
                    ident
                );
                quote! {
                    other => ::core::result::Result::Err(
                        ::serde::de::Error::custom(
                            ::std::format!("unexpected integer value {other}; {}", #expected_msg)
                        ),
                    )
                }
            }
        };

        let deserialize_call = match int_repr {
            IntRepr::I128 => {
                quote! { deserializer.deserialize_i128(__KaccoVisitor(::core::marker::PhantomData)) }
            }
            IntRepr::U128 => {
                quote! { deserializer.deserialize_u128(__KaccoVisitor(::core::marker::PhantomData)) }
            }
            r if r.is_unsigned() => {
                quote! { deserializer.deserialize_u64(__KaccoVisitor(::core::marker::PhantomData)) }
            }
            _ => quote! { deserializer.deserialize_i64(__KaccoVisitor(::core::marker::PhantomData)) },
        };
        let expecting_msg = format!("an integer (`{int_ty}`) for `{ident}`");
        let (de_impl_generics, de_where) = de_generics(&item.generics, false);
        let visit_methods = [
            ("visit_i64", "i64"),
            ("visit_u64", "u64"),
            ("visit_i128", "i128"),
            ("visit_u128", "u128"),
        ]
        .into_iter()
        .map(|(method, src)| emit_int_visit_method(method, src, &int_ty));

        quote! {
            impl #de_impl_generics ::serde::Deserialize<'__kacco_de>
                for #ident #ty_generics #de_where
            {
                fn deserialize<__D>(
                    deserializer: __D,
                ) -> ::core::result::Result<Self, __D::Error>
                where
                    __D: ::serde::Deserializer<'__kacco_de>,
                {
                    struct __KaccoVisitor #generics_decl (
                        ::core::marker::PhantomData<fn() -> #ident #ty_generics>,
                    ) #where_clause;

                    impl #impl_generics __KaccoVisitor #ty_generics #where_clause {
                        fn from_int<__E>(
                            value: #int_ty,
                        ) -> ::core::result::Result<#ident #ty_generics, __E>
                        where
                            __E: ::serde::de::Error,
                        {
                            match value {
                                #(#match_arms,)*
                                #fallback_arm
                            }
                        }
                    }

                    impl #de_impl_generics ::serde::de::Visitor<'__kacco_de>
                        for __KaccoVisitor #ty_generics #de_where
                    {
                        type Value = #ident #ty_generics;

                        fn expecting(
                            &self,
                            formatter: &mut ::core::fmt::Formatter<'_>,
                        ) -> ::core::fmt::Result {
                            formatter.write_str(#expecting_msg)
                        }

                        #(#visit_methods)*
                    }

                    #deserialize_call
                }
            }
        }
    });

    let ser_impl = item.attrs.generate_serialize.then(|| {
        let ser_method = int_repr.serialize_method();
        let arms = item.variants.iter().enumerate().map(|(idx, variant)| {
            let v_ident = &variant.ident;
            if Some(idx) == other_index {
                let expr = match int_repr {
                    IntRepr::Isize => quote! { *value as i64 },
                    IntRepr::Usize => quote! { *value as u64 },
                    _ => quote! { *value },
                };
                quote! { Self::#v_ident(value) => serializer.#ser_method(#expr) }
            } else {
                let lit = int_literal_tokens(values[idx].unwrap(), int_repr);
                let expr = match int_repr {
                    IntRepr::Isize => quote! { (#lit) as i64 },
                    IntRepr::Usize => quote! { (#lit) as u64 },
                    _ => quote! { #lit },
                };
                quote! { Self::#v_ident => serializer.#ser_method(#expr) }
            }
        });
        quote! {
            impl #impl_generics ::serde::Serialize
                for #ident #ty_generics #where_clause
            {
                fn serialize<__S>(&self, serializer: __S) -> ::core::result::Result<__S::Ok, __S::Error>
                where
                    __S: ::serde::Serializer,
                {
                    match self {
                        #(#arms),*
                    }
                }
            }
        }
    });

    quote! {
        #(#other_attrs)*
        #(#repr_attrs)*
        #derive_attr
        #vis enum #ident #generics_decl #where_clause {
            #(#variants),*
        }
        #de_impl
        #ser_impl
    }
}

/// Emits a pairwise-disjoint `#[serde(untagged)]` enum with a zero-backtracking custom `Visitor`.
pub(super) fn emit_disjoint_untagged_enum(
    item: &LoweredEnum,
    variant_kinds: &[JsonKind],
) -> TokenStream {
    let vis = &item.vis;
    let ident = &item.ident;
    let generics_decl = &item.generics;
    let (_, ty_generics, where_clause) = item.generics.split_for_impl();

    // When Serialize is requested, serde_derive handles untagged serialization natively without
    // any buffering or overhead; Deserialize is always handled by our custom Visitor below.
    let derive_ser = item.attrs.generate_serialize;
    let derive_attr = emit_derive_attr(&item.attrs, false, derive_ser);
    let serde_container_attr = derive_ser.then(|| quote! { #[serde(untagged)] });
    let repr_attrs = &item.attrs.repr_attrs;
    let other_attrs = &item.attrs.other_attrs;

    let field_mode = if derive_ser {
        FieldEmitMode::SerializeOnly
    } else {
        FieldEmitMode::Plain
    };
    let mut unused_helpers = Vec::new();
    let variants = item.variants.iter().map(|variant| {
        let v_ident = &variant.ident;
        let v_attrs = &variant.other_attrs;
        let v_serde = derive_ser
            .then(|| {
                variant
                    .rename_all
                    .as_ref()
                    .map(|r| quote! { #[serde(rename_all = #r)] })
            })
            .flatten();
        let body = match &variant.body {
            LoweredVariantBody::Unit => quote! {},
            LoweredVariantBody::Tuple(elems) => quote! { (#(#elems),*) },
            LoweredVariantBody::Struct(fields) => {
                let emitted_fields: Vec<TokenStream> = fields
                    .iter()
                    .map(|field| emit_named_field(field, "", "", field_mode, &mut unused_helpers))
                    .collect();
                quote! { { #(#emitted_fields),* } }
            }
        };
        quote! {
            #(#v_attrs)*
            #v_serde
            #v_ident #body
        }
    });

    let de_impl = item.attrs.generate_deserialize.then(|| {
        let expecting = format_expecting(variant_kinds);
        let visitor_methods: Vec<TokenStream> = item
            .variants
            .iter()
            .zip(variant_kinds.iter())
            .map(|(variant, kind)| emit_disjoint_visitor_methods(item, variant, *kind))
            .collect();

        let (de_impl_generics, de_where) = de_generics(&item.generics, true);

        quote! {
            impl #de_impl_generics ::serde::Deserialize<'__kacco_de>
                for #ident #ty_generics #de_where
            {
                fn deserialize<__D>(
                    deserializer: __D,
                ) -> ::core::result::Result<Self, __D::Error>
                where
                    __D: ::serde::Deserializer<'__kacco_de>,
                {
                    struct __KaccoVisitor #generics_decl (
                        ::core::marker::PhantomData<fn() -> #ident #ty_generics>,
                    ) #where_clause;

                    impl #de_impl_generics ::serde::de::Visitor<'__kacco_de>
                        for __KaccoVisitor #ty_generics #de_where
                    {
                        type Value = #ident #ty_generics;

                        fn expecting(
                            &self,
                            formatter: &mut ::core::fmt::Formatter<'_>,
                        ) -> ::core::fmt::Result {
                            formatter.write_str(#expecting)
                        }

                        #(#visitor_methods)*
                    }

                    deserializer.deserialize_any(__KaccoVisitor(::core::marker::PhantomData))
                }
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
        #de_impl
    }
}

fn emit_disjoint_visitor_methods(
    item: &LoweredEnum,
    variant: &LoweredVariant,
    kind: JsonKind,
) -> TokenStream {
    let enum_ident = &item.ident;
    let v_ident = &variant.ident;

    match kind {
        JsonKind::Bool => {
            let ty = single_tuple_ty(variant);
            emit_scalar_visit_method(
                "visit_bool",
                quote! { bool },
                "BoolDeserializer",
                ty,
                enum_ident,
                v_ident,
            )
        }
        JsonKind::Number => {
            let ty = single_tuple_ty(variant);
            let methods = [
                ("visit_i64", quote! { i64 }, "I64Deserializer"),
                ("visit_u64", quote! { u64 }, "U64Deserializer"),
                ("visit_i128", quote! { i128 }, "I128Deserializer"),
                ("visit_u128", quote! { u128 }, "U128Deserializer"),
                ("visit_f64", quote! { f64 }, "F64Deserializer"),
            ]
            .into_iter()
            .map(|(method, arg_ty, de)| {
                emit_scalar_visit_method(method, arg_ty, de, ty, enum_ident, v_ident)
            });
            quote! { #(#methods)* }
        }
        JsonKind::String => {
            let ty = single_tuple_ty(variant);
            let methods = [
                ("visit_str", quote! { &str }, "StrDeserializer"),
                (
                    "visit_borrowed_str",
                    quote! { &'__kacco_de str },
                    "BorrowedStrDeserializer",
                ),
                (
                    "visit_string",
                    quote! { ::std::string::String },
                    "StringDeserializer",
                ),
            ]
            .into_iter()
            .map(|(method, arg_ty, de)| {
                emit_scalar_visit_method(method, arg_ty, de, ty, enum_ident, v_ident)
            });
            quote! { #(#methods)* }
        }
        JsonKind::Seq => match &variant.body {
            LoweredVariantBody::Tuple(elems) => match elems.as_slice() {
                [] => quote! {
                    fn visit_seq<__A>(self, seq: __A) -> ::core::result::Result<Self::Value, __A::Error>
                    where
                        __A: ::serde::de::SeqAccess<'__kacco_de>,
                    {
                        let _: [(); 0] = ::serde::Deserialize::deserialize(
                            ::serde::de::value::SeqAccessDeserializer::new(seq),
                        )?;
                        ::core::result::Result::Ok(#enum_ident::#v_ident())
                    }
                },
                [only] => quote! {
                    fn visit_seq<__A>(self, seq: __A) -> ::core::result::Result<Self::Value, __A::Error>
                    where
                        __A: ::serde::de::SeqAccess<'__kacco_de>,
                    {
                        let inner = <#only as ::serde::Deserialize>::deserialize(
                            ::serde::de::value::SeqAccessDeserializer::new(seq),
                        )?;
                        ::core::result::Result::Ok(#enum_ident::#v_ident(inner))
                    }
                },
                many => {
                    let bindings: Vec<Ident> = (0..many.len())
                        .map(|i| format_ident!("__v{i}"))
                        .collect();
                    quote! {
                        fn visit_seq<__A>(self, seq: __A) -> ::core::result::Result<Self::Value, __A::Error>
                        where
                            __A: ::serde::de::SeqAccess<'__kacco_de>,
                        {
                            let (#(#bindings),*) = <(#(#many),*) as ::serde::Deserialize>::deserialize(
                                ::serde::de::value::SeqAccessDeserializer::new(seq),
                            )?;
                            ::core::result::Result::Ok(#enum_ident::#v_ident(#(#bindings),*))
                        }
                    }
                }
            },
            _ => unreachable!("only tuple variants have Seq kind"),
        },
        JsonKind::Map => match &variant.body {
            LoweredVariantBody::Tuple(elems) => {
                let only = &elems[0];
                quote! {
                    fn visit_map<__A>(self, map: __A) -> ::core::result::Result<Self::Value, __A::Error>
                    where
                        __A: ::serde::de::MapAccess<'__kacco_de>,
                    {
                        let inner = <#only as ::serde::Deserialize>::deserialize(
                            ::serde::de::value::MapAccessDeserializer::new(map),
                        )?;
                        ::core::result::Result::Ok(#enum_ident::#v_ident(inner))
                    }
                }
            }
            LoweredVariantBody::Struct(fields) => {
                let helper_ident = format_ident!("__KaccoVariantHelper");
                let has_generics = !item.generics.params.is_empty();
                let helper_generics = &item.generics;
                let (h_impl_generics, h_ty_generics, h_where) = item.generics.split_for_impl();
                let (_, enum_ty_generics, _) = item.generics.split_for_impl();
                let owner_path = owner_turbofish(&helper_ident, helper_generics);

                let mut serde_items = Vec::new();
                if let Some(rename_all) = &variant.rename_all {
                    serde_items.push(quote! { rename_all = #rename_all });
                }
                if item.attrs.deny_unknown_fields {
                    serde_items.push(quote! { deny_unknown_fields });
                }
                let helper_serde_attr =
                    (!serde_items.is_empty()).then(|| quote! { #[serde(#(#serde_items),*)] });

                let mut field_helpers = Vec::new();
                let emitted_fields: Vec<TokenStream> = fields
                    .iter()
                    .map(|field| {
                        emit_named_field(
                            field,
                            &owner_path,
                            "",
                            FieldEmitMode::Full {
                                emit_de: true,
                                emit_ser: false,
                            },
                            &mut field_helpers,
                        )
                    })
                    .collect();

                let phantom_field = has_generics.then(|| {
                    quote! {
                        #[serde(skip)]
                        __kacco_phantom: ::core::marker::PhantomData<fn() -> #enum_ident #enum_ty_generics>,
                    }
                });
                let helper_impl = (!field_helpers.is_empty()).then(|| {
                    quote! {
                        #[allow(non_snake_case, dead_code)]
                        impl #h_impl_generics #helper_ident #h_ty_generics #h_where {
                            #(#field_helpers)*
                        }
                    }
                });

                let field_assigns = fields.iter().map(|field| {
                    let f_ident = &field.ident;
                    quote! { #f_ident: __v.#f_ident }
                });

                quote! {
                    fn visit_map<__A>(self, map: __A) -> ::core::result::Result<Self::Value, __A::Error>
                    where
                        __A: ::serde::de::MapAccess<'__kacco_de>,
                    {
                        #[derive(::serde::Deserialize)]
                        #helper_serde_attr
                        struct #helper_ident #helper_generics #h_where {
                            #(#emitted_fields,)*
                            #phantom_field
                        }
                        #helper_impl

                        let __v = <#helper_ident #h_ty_generics as ::serde::Deserialize>::deserialize(
                            ::serde::de::value::MapAccessDeserializer::new(map),
                        )?;
                        ::core::result::Result::Ok(#enum_ident::#v_ident { #(#field_assigns),* })
                    }
                }
            }
            _ => unreachable!("only struct or 1-tuple variants have Map kind"),
        },
        JsonKind::Null => match &variant.body {
            LoweredVariantBody::Unit => quote! {
                fn visit_unit<__E>(self) -> ::core::result::Result<Self::Value, __E>
                where
                    __E: ::serde::de::Error,
                {
                    ::core::result::Result::Ok(#enum_ident::#v_ident)
                }

                fn visit_none<__E>(self) -> ::core::result::Result<Self::Value, __E>
                where
                    __E: ::serde::de::Error,
                {
                    ::core::result::Result::Ok(#enum_ident::#v_ident)
                }
            },
            LoweredVariantBody::Tuple(elems) => {
                let only = &elems[0];
                quote! {
                    fn visit_unit<__E>(self) -> ::core::result::Result<Self::Value, __E>
                    where
                        __E: ::serde::de::Error,
                    {
                        let inner = <#only as ::serde::Deserialize>::deserialize(
                            ::serde::de::value::UnitDeserializer::new(),
                        )?;
                        ::core::result::Result::Ok(#enum_ident::#v_ident(inner))
                    }

                    fn visit_none<__E>(self) -> ::core::result::Result<Self::Value, __E>
                    where
                        __E: ::serde::de::Error,
                    {
                        let inner = <#only as ::serde::Deserialize>::deserialize(
                            ::serde::de::value::UnitDeserializer::new(),
                        )?;
                        ::core::result::Result::Ok(#enum_ident::#v_ident(inner))
                    }
                }
            }
            _ => unreachable!("only unit or 1-tuple variants have Null kind"),
        },
    }
}

fn emit_int_visit_method(method_name: &str, src_ty_name: &str, target_ty: &Ident) -> TokenStream {
    let method = Ident::new(method_name, Span::call_site());
    let src_ty = Ident::new(src_ty_name, Span::call_site());
    quote! {
        fn #method<__E>(
            self,
            v: #src_ty,
        ) -> ::core::result::Result<Self::Value, __E>
        where
            __E: ::serde::de::Error,
        {
            let narrowed = <#target_ty as ::core::convert::TryFrom<#src_ty>>::try_from(v)
                .map_err(|_| {
                    ::serde::de::Error::custom(
                        ::std::format!("integer `{v}` out of range for `{}`", stringify!(#target_ty)),
                    )
                })?;
            Self::from_int(narrowed)
        }
    }
}

fn emit_scalar_visit_method(
    method_name: &str,
    arg_ty: TokenStream,
    de_name: &str,
    payload_ty: &TokenStream,
    enum_ident: &Ident,
    v_ident: &Ident,
) -> TokenStream {
    let method = Ident::new(method_name, Span::call_site());
    let de = Ident::new(de_name, Span::call_site());
    quote! {
        fn #method<__E>(self, v: #arg_ty) -> ::core::result::Result<Self::Value, __E>
        where
            __E: ::serde::de::Error,
        {
            let inner = <#payload_ty as ::serde::Deserialize>::deserialize(
                ::serde::de::value::#de::new(v),
            )?;
            ::core::result::Result::Ok(#enum_ident::#v_ident(inner))
        }
    }
}

fn single_tuple_ty(variant: &LoweredVariant) -> &TokenStream {
    match &variant.body {
        LoweredVariantBody::Tuple(elems) if elems.len() == 1 => &elems[0],
        _ => unreachable!("expected 1-tuple variant for scalar JSON kind"),
    }
}

/// Builds `impl<'__kacco_de, ...>` generics and optional `where` clause for `Deserialize<'__kacco_de>`.
fn de_generics(generics: &Generics, bound_type_params: bool) -> (TokenStream, Option<TokenStream>) {
    let mut params: Vec<TokenStream> = vec![quote! { '__kacco_de }];
    let mut predicates: Vec<WherePredicate> = generics
        .where_clause
        .as_ref()
        .map(|wc| wc.predicates.iter().cloned().collect())
        .unwrap_or_default();

    for param in &generics.params {
        match param {
            GenericParam::Lifetime(lt) => {
                let name = &lt.lifetime;
                params.push(quote! { #lt });
                predicates.push(parse_quote! { '__kacco_de: #name });
            }
            GenericParam::Type(ty) => {
                let ident = &ty.ident;
                let bounds = &ty.bounds;
                if bounds.is_empty() {
                    params.push(quote! { #ident });
                } else {
                    params.push(quote! { #ident: #bounds });
                }
                if bound_type_params {
                    predicates.push(parse_quote! { #ident: ::serde::Deserialize<'__kacco_de> });
                }
            }
            GenericParam::Const(c) => {
                let attrs = &c.attrs;
                let ident = &c.ident;
                let ty = &c.ty;
                params.push(quote! { #(#attrs)* const #ident: #ty });
            }
        }
    }

    let impl_generics = quote! { <#(#params),*> };
    let where_clause = (!predicates.is_empty()).then(|| quote! { where #(#predicates),* });
    (impl_generics, where_clause)
}

fn int_literal_tokens(value: IntValue, repr: IntRepr) -> TokenStream {
    let ty = repr.type_ident();
    match value {
        IntValue::Unsigned(u) => {
            let lit = syn::LitInt::new(&format!("{u}_{ty}"), Span::call_site());
            quote! { #lit }
        }
        IntValue::Signed(s) => {
            let abs = s.unsigned_abs();
            let lit = syn::LitInt::new(&format!("{abs}_{ty}"), Span::call_site());
            if s < 0 {
                quote! { -#lit }
            } else {
                quote! { #lit }
            }
        }
    }
}

fn format_expecting(kinds: &[JsonKind]) -> String {
    let labels: Vec<&str> = kinds.iter().map(|k| k.expecting_label()).collect();
    match labels.as_slice() {
        [] => "a value".to_owned(),
        [a] => (*a).to_owned(),
        [a, b] => format!("{a} or {b}"),
        [init @ .., last] => format!("{}, or {last}", init.join(", ")),
    }
}
