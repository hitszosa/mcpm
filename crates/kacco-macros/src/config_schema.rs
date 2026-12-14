//! Derives read-only configuration schema metadata (`SchemaNode`) from Serde structs and unit enums.

use proc_macro2::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, Fields, LitChar, LitStr};

use crate::serde_attr::{
    canonical_field_name, canonical_variant_name, doc_summary, serde_has_key, serde_string,
    unwrap_option,
};

pub fn expand(input: DeriveInput) -> syn::Result<TokenStream> {
    match &input.data {
        Data::Struct(_) => expand_struct(&input),
        Data::Enum(_) => expand_enum(&input),
        Data::Union(_) => Err(syn::Error::new_spanned(
            &input.ident,
            "ConfigSchema cannot be derived for unions",
        )),
    }
}

fn expand_struct(input: &DeriveInput) -> syn::Result<TokenStream> {
    let rule = serde_string(&input.attrs, "rename_all")?;
    let container_default = serde_has_key(&input.attrs, "default")?;
    let Data::Struct(data) = &input.data else {
        unreachable!();
    };
    let Fields::Named(fields) = &data.fields else {
        return Err(syn::Error::new_spanned(
            &input.ident,
            "ConfigSchema requires a named struct or unit enum",
        ));
    };

    let mut collect_stmts = Vec::new();
    let mut lookup_arms = Vec::new();

    for field in &fields.named {
        if serde_has_key(&field.attrs, "skip")? {
            continue;
        }

        let mut read_only = false;
        let mut skip_schema = false;
        let mut explicit_required = false;
        let mut explicit_desc: Option<LitStr> = None;
        for attr in field
            .attrs
            .iter()
            .filter(|attr| attr.path().is_ident("schema"))
        {
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("read_only") {
                    read_only = true;
                } else if meta.path.is_ident("skip") {
                    skip_schema = true;
                } else if meta.path.is_ident("required") {
                    explicit_required = true;
                } else if meta.path.is_ident("desc") {
                    explicit_desc = Some(meta.value()?.parse()?);
                } else {
                    return Err(meta.error("unknown schema attribute"));
                }
                Ok(())
            })?;
        }
        if skip_schema {
            continue;
        }
        if serde_has_key(&field.attrs, "flatten")? {
            return Err(syn::Error::new_spanned(
                field,
                "ConfigSchema does not support #[serde(flatten)]; implement SchemaNode manually",
            ));
        }
        if serde_has_key(&field.attrs, "skip_deserializing")? {
            return Err(syn::Error::new_spanned(
                field,
                "ConfigSchema does not support #[serde(skip_deserializing)]; mark #[schema(skip)] or implement SchemaNode manually",
            ));
        }

        let member = field.ident.as_ref().unwrap();
        let ty = &field.ty;
        let name = serde_string(&field.attrs, "rename")?
            .unwrap_or(canonical_field_name(&member.to_string(), rule.as_deref())?);
        let field_default = serde_has_key(&field.attrs, "default")?;

        let mut command: Option<LitStr> = None;
        let mut short: Option<LitChar> = None;
        for attr in field
            .attrs
            .iter()
            .filter(|attr| attr.path().is_ident("config"))
        {
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("command") {
                    command = Some(meta.value()?.parse()?);
                } else if meta.path.is_ident("command_short") {
                    short = Some(meta.value()?.parse()?);
                } else if meta.path.is_ident("name") {
                    let _: LitStr = meta.value()?.parse()?;
                } else if meta.path.is_ident("nested") || meta.path.is_ident("skip") {
                    // Recognized by ConfigFields; ignored by ConfigSchema.
                } else {
                    return Err(meta.error("unknown config attribute"));
                }
                Ok(())
            })?;
        }

        let optional_inner = unwrap_option(ty);
        let inner_ty = optional_inner.unwrap_or(ty);
        let required = explicit_required
            || (optional_inner.is_none() && !field_default && !container_default);
        let doc = explicit_desc
            .map(|value| value.value())
            .unwrap_or_else(|| doc_summary(&field.attrs));
        let shortcut_expr = command
            .map(|value| quote!(Some(#value.to_owned())))
            .unwrap_or(quote!(None));
        let short_expr = short
            .map(|value| quote!(Some(#value)))
            .unwrap_or(quote!(None));

        collect_stmts.push(quote! {
            {
                let child_path = crate::local::managed::schema::join_schema_path(prefix, #name);
                let effective_read_only = #read_only || parent_read_only;
                if <#inner_ty as crate::local::managed::schema::SchemaNode>::is_container() {
                    <#inner_ty as crate::local::managed::schema::SchemaNode>::collect_fields(
                        &child_path,
                        #doc,
                        effective_read_only,
                        out,
                    );
                } else {
                    let field_type = <#inner_ty as crate::local::managed::schema::SchemaNode>::field_type();
                    out.push(crate::local::managed::schema::FieldSchema {
                        path: child_path,
                        field_type,
                        required: #required,
                        required_for: None,
                        read_only: effective_read_only,
                        shortcut: #shortcut_expr,
                        shortcut_short: #short_expr,
                        available_for: None,
                        description: #doc.to_owned(),
                    });
                }
            }
        });

        lookup_arms.push(quote! {
            #name => {
                if let Some(mut resolved) = <#inner_ty as crate::local::managed::schema::SchemaNode>::lookup_path(rest) {
                    if #read_only {
                        resolved.read_only = true;
                    }
                    Some(resolved)
                } else {
                    None
                }
            }
        });
    }

    let ident = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
    Ok(quote! {
        impl #impl_generics crate::local::managed::schema::SchemaNode for #ident #ty_generics #where_clause {
            fn field_type() -> crate::local::managed::schema::FieldType {
                crate::local::managed::schema::FieldType::Table
            }

            fn is_container() -> bool {
                true
            }

            fn collect_fields(
                prefix: &str,
                _parent_doc: &str,
                parent_read_only: bool,
                out: &mut Vec<crate::local::managed::schema::FieldSchema>,
            ) {
                let _ = (prefix, parent_read_only, &out);
                #(#collect_stmts)*
            }

            fn lookup_path(segments: &[&str]) -> Option<crate::local::managed::schema::ResolvedField> {
                let Some((head, rest)) = segments.split_first() else {
                    return Some(crate::local::managed::schema::ResolvedField {
                        field_type: crate::local::managed::schema::FieldType::Table,
                        read_only: false,
                    });
                };
                match *head {
                    #(#lookup_arms)*
                    _ => None,
                }
            }
        }
    })
}

fn expand_enum(input: &DeriveInput) -> syn::Result<TokenStream> {
    let rule = serde_string(&input.attrs, "rename_all")?;
    let Data::Enum(data) = &input.data else {
        unreachable!();
    };
    let mut names = Vec::with_capacity(data.variants.len());
    for variant in &data.variants {
        if serde_has_key(&variant.attrs, "skip")?
            || serde_has_key(&variant.attrs, "skip_deserializing")?
        {
            continue;
        }
        if !matches!(variant.fields, Fields::Unit) {
            return Err(syn::Error::new_spanned(
                variant,
                "ConfigSchema enum derive supports unit variants only; implement SchemaNode manually for tagged enums",
            ));
        }
        let name = serde_string(&variant.attrs, "rename")?
            .unwrap_or(canonical_variant_name(&variant.ident.to_string(), rule.as_deref())?);
        names.push(name);
    }

    let ident = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
    Ok(quote! {
        impl #impl_generics crate::local::managed::schema::SchemaNode for #ident #ty_generics #where_clause {
            fn field_type() -> crate::local::managed::schema::FieldType {
                crate::local::managed::schema::FieldType::Enum(&[#(#names),*])
            }
        }
    })
}
