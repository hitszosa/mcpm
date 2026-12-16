//! Shared Serde attribute, doc-comment, and `Option<T>` parsing helpers for configuration derive macros.

use syn::{Attribute, GenericArgument, Meta, PathArguments, Token, Type, punctuated::Punctuated};

/// Extracts a string-valued `#[serde(<key> = "...")]` attribute if present.
pub(crate) fn serde_string(attrs: &[Attribute], key: &str) -> syn::Result<Option<String>> {
    let mut result = None;
    for attr in attrs.iter().filter(|attr| attr.path().is_ident("serde")) {
        for meta in attr.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)? {
            if !meta.path().is_ident(key) {
                continue;
            }
            if let Meta::NameValue(value) = &meta
                && let syn::Expr::Lit(expr) = &value.value
                && let syn::Lit::Str(value) = &expr.lit
            {
                result = Some(value.value());
            } else {
                return Err(syn::Error::new_spanned(
                    meta,
                    "expected one shared Serde name",
                ));
            }
        }
    }
    Ok(result)
}

/// Returns `true` if any `#[serde(...)]` attribute contains `<key>` as a bare flag or `key = ...`.
pub(crate) fn serde_has_key(attrs: &[Attribute], key: &str) -> syn::Result<bool> {
    for attr in attrs.iter().filter(|attr| attr.path().is_ident("serde")) {
        for meta in attr.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)? {
            if meta.path().is_ident(key) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Applies supported Serde `rename_all` rules to a Rust struct field identifier,
/// matching `serde_derive`'s `RenameRule::apply_to_field` semantics.
pub(crate) fn canonical_field_name(name: &str, rule: Option<&str>) -> syn::Result<String> {
    let name = name.strip_prefix("r#").unwrap_or(name);
    match rule {
        None | Some("lowercase") | Some("snake_case") => Ok(name.to_owned()),
        Some("UPPERCASE") | Some("SCREAMING_SNAKE_CASE") => Ok(name.to_ascii_uppercase()),
        Some("PascalCase") => Ok(field_to_pascal_case(name)),
        Some("camelCase") => {
            let pascal = field_to_pascal_case(name);
            Ok(lowercase_first_ascii(&pascal))
        }
        Some("kebab-case") => Ok(name.replace('_', "-")),
        Some("SCREAMING-KEBAB-CASE") => Ok(name.to_ascii_uppercase().replace('_', "-")),
        Some(rule) => Err(syn::Error::new(
            proc_macro2::Span::call_site(),
            format!("unsupported Serde rename_all rule {rule:?}"),
        )),
    }
}

/// Applies supported Serde `rename_all` rules to a Rust enum variant identifier,
/// matching `serde_derive`'s `RenameRule::apply_to_variant` semantics.
pub(crate) fn canonical_variant_name(name: &str, rule: Option<&str>) -> syn::Result<String> {
    let name = name.strip_prefix("r#").unwrap_or(name);
    match rule {
        None | Some("PascalCase") => Ok(name.to_owned()),
        Some("lowercase") => Ok(name.to_ascii_lowercase()),
        Some("UPPERCASE") => Ok(name.to_ascii_uppercase()),
        Some("camelCase") => Ok(lowercase_first_ascii(name)),
        Some("snake_case") => Ok(variant_to_snake_case(name)),
        Some("SCREAMING_SNAKE_CASE") => Ok(variant_to_snake_case(name).to_ascii_uppercase()),
        Some("kebab-case") => Ok(variant_to_snake_case(name).replace('_', "-")),
        Some("SCREAMING-KEBAB-CASE") => {
            Ok(variant_to_snake_case(name).to_ascii_uppercase().replace('_', "-"))
        }
        Some(rule) => Err(syn::Error::new(
            proc_macro2::Span::call_site(),
            format!("unsupported Serde rename_all rule {rule:?}"),
        )),
    }
}

fn field_to_pascal_case(name: &str) -> String {
    let mut pascal = String::with_capacity(name.len());
    let mut capitalize = true;
    for ch in name.chars() {
        if ch == '_' {
            capitalize = true;
        } else if capitalize {
            pascal.push(ch.to_ascii_uppercase());
            capitalize = false;
        } else {
            pascal.push(ch);
        }
    }
    pascal
}

fn lowercase_first_ascii(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => {
            let mut out = String::with_capacity(name.len());
            out.push(first.to_ascii_lowercase());
            out.push_str(chars.as_str());
            out
        }
        None => String::new(),
    }
}

fn variant_to_snake_case(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for (index, ch) in name.char_indices() {
        if index > 0 && ch.is_uppercase() {
            out.push('_');
        }
        out.push(ch.to_ascii_lowercase());
    }
    out
}

/// Joins all `///` doc comments on an item or field into a single trimmed summary line.
pub(crate) fn doc_summary(attrs: &[Attribute]) -> String {
    attrs
        .iter()
        .filter(|attr| attr.path().is_ident("doc"))
        .filter_map(|attr| {
            if let Meta::NameValue(value) = &attr.meta
                && let syn::Expr::Lit(expr) = &value.value
                && let syn::Lit::Str(value) = &expr.lit
            {
                let trimmed = value.value().trim().to_owned();
                if !trimmed.is_empty() {
                    return Some(trimmed);
                }
            }
            None
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Unwraps `Option<T>` into `Some(&T)`, returning `None` for any other type.
pub(crate) fn unwrap_option(ty: &Type) -> Option<&Type> {
    let Type::Path(path) = ty else {
        return None;
    };
    path.path
        .segments
        .last()
        .filter(|segment| segment.ident == "Option")
        .and_then(|segment| {
            if let PathArguments::AngleBracketed(args) = &segment.arguments
                && let Some(GenericArgument::Type(inner)) = args.args.first()
            {
                return Some(inner);
            }
            None
        })
}
