//! Derives typed configuration paths and shortcut declarations from Serde field names.

// Imports

use proc_macro2::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, Fields, LitChar, LitStr};

use crate::serde_attr::{
    canonical_field_name, doc_summary, serde_has_key, serde_string, unwrap_option,
};

pub fn expand(input: DeriveInput) -> syn::Result<TokenStream> {
    let rule = serde_string(&input.attrs, "rename_all")?;
    let Data::Struct(data) = &input.data else {
        return Err(syn::Error::new_spanned(
            &input.ident,
            "ConfigFields requires a named struct",
        ));
    };
    let Fields::Named(fields) = &data.fields else {
        return Err(syn::Error::new_spanned(
            &input.ident,
            "ConfigFields requires a named struct",
        ));
    };
    let mut lookup = Vec::new();
    let mut apply = Vec::new();
    let mut visit = Vec::new();
    for field in &fields.named {
        if serde_has_key(&field.attrs, "skip")? {
            continue;
        }
        let mut nested = false;
        let mut skip = false;
        let mut explicit_name: Option<LitStr> = None;
        let mut command: Option<LitStr> = None;
        let mut short: Option<LitChar> = None;
        for attr in field
            .attrs
            .iter()
            .filter(|attr| attr.path().is_ident("config"))
        {
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("nested") {
                    nested = true;
                } else if meta.path.is_ident("skip") {
                    skip = true;
                } else if meta.path.is_ident("name") {
                    explicit_name = Some(meta.value()?.parse()?);
                } else if meta.path.is_ident("command") {
                    command = Some(meta.value()?.parse()?);
                } else if meta.path.is_ident("command_short") {
                    short = Some(meta.value()?.parse()?);
                } else {
                    return Err(meta.error("unknown config attribute"));
                }
                Ok(())
            })?;
        }
        if skip {
            continue;
        }
        if serde_has_key(&field.attrs, "flatten")? {
            return Err(syn::Error::new_spanned(
                field,
                "ConfigFields does not support #[serde(flatten)]; mark #[config(skip)] or implement ConfigFields manually",
            ));
        }
        if serde_has_key(&field.attrs, "skip_deserializing")? {
            return Err(syn::Error::new_spanned(
                field,
                "ConfigFields does not support #[serde(skip_deserializing)]; mark #[config(skip)] or implement ConfigFields manually",
            ));
        }
        let member = field.ident.as_ref().unwrap();
        let ty = &field.ty;
        let name = serde_string(&field.attrs, "rename")?
            .unwrap_or(canonical_field_name(&member.to_string(), rule.as_deref())?);
        if let Some(explicit) = explicit_name
            && explicit.value() != name
        {
            return Err(syn::Error::new_spanned(
                explicit,
                format!("config name must match canonical Serde name {name:?}"),
            ));
        }
        let help = doc_summary(&field.attrs);
        if nested {
            if command.is_some() || short.is_some() {
                return Err(syn::Error::new_spanned(
                    field,
                    "nested fields cannot declare shortcuts",
                ));
            }
            let optional = unwrap_option(ty);
            let inner = optional.unwrap_or(ty);
            let target = if optional.is_some() {
                quote!(self.#member.get_or_insert_with(::std::default::Default::default))
            } else {
                quote!(&mut self.#member)
            };
            lookup.push(quote! {
                if let [head, rest @ ..] = segments && *head == #name {
                    return <#inner as crate::local::managed::overrides::ConfigFields>::field(rest);
                }
            });
            apply.push(quote! {
                if let [head, rest @ ..] = segments && *head == #name {
                    return <#inner as crate::local::managed::overrides::ConfigFields>::apply_field(#target, rest, value, mode);
                }
            });
            visit.push(quote! {
                prefix.push(#name);
                <#inner as crate::local::managed::overrides::ConfigFields>::visit_shortcuts(prefix, visitor);
                prefix.pop();
            });
        } else {
            let has_shortcut = command.is_some() || short.is_some();
            let command = command
                .map(|value| quote!(Some(#value)))
                .unwrap_or(quote!(None));
            let short = short
                .map(|value| quote!(Some(#value)))
                .unwrap_or(quote!(None));
            let descriptor = quote!(
                crate::local::managed::overrides::Field::of::<#ty>(#command, #short, #help)
            );
            lookup.push(quote! {
                if segments == [#name] {
                    return Some(#descriptor);
                }
            });
            apply.push(quote! {
                if segments == [#name] {
                    return crate::local::managed::overrides::FieldValue::apply(&mut self.#member, value, mode);
                }
            });
            if has_shortcut {
                visit.push(
                    quote! { prefix.push(#name); visitor(prefix, #descriptor); prefix.pop(); },
                );
            }
        }
    }
    let ident = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
    Ok(quote! {
        impl #impl_generics crate::local::managed::overrides::ConfigFields for #ident #ty_generics #where_clause {
            fn field(segments: &[&str]) -> Option<crate::local::managed::overrides::Field> {
                let _ = segments;
                #(#lookup)*
                None
            }
            fn apply_field(
                &mut self,
                segments: &[&str],
                value: &::toml::Value,
                mode: crate::local::managed::overrides::Mode,
            ) -> ::anyhow::Result<()> {
                let _ = (value, mode);
                #(#apply)*
                Err(::anyhow::anyhow!(
                    "unknown configuration field {:?} in {}",
                    crate::local::managed::schema::join_schema_segments(segments),
                    stringify!(#ident),
                ))
            }
            fn visit_shortcuts(
                prefix: &mut Vec<&'static str>,
                visitor: &mut dyn FnMut(&[&'static str], crate::local::managed::overrides::Field),
            ) {
                let _ = (&prefix, &visitor);
                #(#visit)*
            }
        }
    })
}
