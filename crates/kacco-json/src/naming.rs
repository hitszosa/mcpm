//! Deterministic naming, Serde `rename_all` rules, child-module identifiers, visibility lattice,
//! and relative path depth adjustment.

// Imports

use proc_macro2::Span;
use syn::{Ident, Visibility, parse_quote};

use crate::ast::{TypePath, TypePathSegment};

/// Applies any of Serde's 8 standard `rename_all` rules to a Rust identifier.
pub(crate) fn canonical_name(name: &str, rule: Option<&str>, span: Span) -> syn::Result<String> {
    let name = strip_raw(name);
    match rule {
        None => Ok(name.to_owned()),
        Some("lowercase") => Ok(name.to_ascii_lowercase()),
        Some("UPPERCASE") => Ok(name.to_ascii_uppercase()),
        Some("PascalCase") => Ok(to_pascal_case(name)),
        Some("snake_case") => Ok(to_snake_case(name)),
        Some("SCREAMING_SNAKE_CASE") => Ok(to_snake_case(name).to_ascii_uppercase()),
        Some("kebab-case") => Ok(to_snake_case(name).replace('_', "-")),
        Some("SCREAMING-KEBAB-CASE") => {
            Ok(to_snake_case(name).to_ascii_uppercase().replace('_', "-"))
        }
        Some("camelCase") => {
            let mut camel = String::new();
            let mut capitalize = false;
            for ch in name.trim_start_matches('_').chars() {
                if ch == '_' {
                    capitalize = true;
                } else if camel.is_empty() {
                    camel.push(ch.to_ascii_lowercase());
                } else if capitalize {
                    camel.push(ch.to_ascii_uppercase());
                    capitalize = false;
                } else {
                    camel.push(ch);
                }
            }
            Ok(camel)
        }
        Some(rule) => Err(syn::Error::new(
            span,
            format!("unsupported Serde `rename_all` rule {rule:?}"),
        )),
    }
}

/// Converts a Rust identifier to `PascalCase`, preserving interior capitalization.
pub(crate) fn to_pascal_case(name: &str) -> String {
    let name = strip_raw(name);
    let mut out = String::with_capacity(name.len());
    let mut capitalize = true;
    for ch in name.chars() {
        if ch == '_' {
            capitalize = true;
        } else if capitalize {
            out.push(ch.to_ascii_uppercase());
            capitalize = false;
        } else {
            out.push(ch);
        }
    }
    out
}

/// Converts a Rust identifier to `snake_case`.
pub(crate) fn to_snake_case(name: &str) -> String {
    let name = strip_raw(name);
    let mut out = String::with_capacity(name.len() + 4);
    for (index, ch) in name.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if index > 0 && !out.ends_with('_') {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Strips a leading `r#` raw-identifier prefix if present.
pub(crate) fn strip_raw(name: &str) -> &str {
    name.strip_prefix("r#").unwrap_or(name)
}

/// Converts a Rust type identifier into its `snake_case` child-module identifier.
///
/// Escapes Rust keywords as raw identifiers (`r#type`) and appends `_mod` for the four keywords
/// that Rust forbids as raw identifiers (`self`, `super`, `crate`, `Self`).
pub(crate) fn child_module_ident(type_ident: &Ident) -> Ident {
    let raw = to_snake_case(&type_ident.to_string());
    let span = type_ident.span();
    match raw.as_str() {
        "self" | "super" | "crate" | "Self" => Ident::new(&format!("{raw}_mod"), span),
        s if is_rust_keyword(s) => Ident::new_raw(s, span),
        s => Ident::new(s, span),
    }
}

/// Converts a field or context stem into a `PascalCase` Rust type identifier.
///
/// Guarantees a valid identifier even for underscore- or digit-heavy field names such as `_1` or
/// `__` by prefixing `Field`.
pub(crate) fn type_ident_from_stem(stem: &str, span: Span) -> Ident {
    let mut pascal = to_pascal_case(stem);
    let starts_valid = pascal
        .chars()
        .next()
        .is_some_and(|ch| ch.is_alphabetic() || ch == '_');
    if !starts_valid {
        pascal.insert_str(0, "Field");
    }
    match pascal.as_str() {
        "Self" => Ident::new("SelfType", span),
        s if is_rust_keyword(s) => Ident::new_raw(s, span),
        s => Ident::new(s, span),
    }
}

/// Returns the effective visibility of a field when its own visibility may be omitted.
///
/// Fields without an explicit visibility inherit the enclosing struct's visibility.
pub(crate) fn resolve_field_visibility(
    field_vis: &Visibility,
    struct_vis: &Visibility,
) -> Visibility {
    match field_vis {
        Visibility::Inherited => struct_vis.clone(),
        explicit => explicit.clone(),
    }
}

/// Lifts a call-site visibility so an item placed `depth` child modules below the macro invocation
/// remains accessible from the exact same scope as at `depth == 0`.
///
/// For example, an inherited/private visibility (`depth == 0`) becomes `pub(super)` at `depth == 1`
/// and `pub(in super::super)` at `depth == 2`, while `pub` and `pub(crate)` stay unchanged.
pub(crate) fn lift_visibility_for_depth(vis: &Visibility, depth: usize) -> Visibility {
    if depth == 0 {
        return vis.clone();
    }
    match vis {
        Visibility::Public(_) => vis.clone(),
        Visibility::Inherited => super_visibility(depth),
        Visibility::Restricted(restricted) => {
            if restricted.path.leading_colon.is_some() {
                return vis.clone();
            }
            let Some(first) = restricted.path.segments.first() else {
                return vis.clone();
            };
            match first.ident.to_string().as_str() {
                "crate" => vis.clone(),
                "self" if restricted.path.segments.len() == 1 => super_visibility(depth),
                "self" => {
                    let supers = (0..depth).map(|_| Ident::new("super", first.ident.span()));
                    let rest = restricted.path.segments.iter().skip(1);
                    parse_quote! { pub(in #(#supers::)* #(#rest)::*) }
                }
                "super" => {
                    let supers = (0..depth).map(|_| Ident::new("super", first.ident.span()));
                    let rest = restricted.path.segments.iter();
                    parse_quote! { pub(in #(#supers::)* #(#rest)::*) }
                }
                _ => vis.clone(),
            }
        }
    }
}

fn super_visibility(levels: usize) -> Visibility {
    if levels == 1 {
        parse_quote! { pub(super) }
    } else {
        let supers = (0..levels).map(|_| Ident::new("super", Span::call_site()));
        parse_quote! { pub(in #(#supers)::*) }
    }
}

/// Computes a visibility that is at least as broad as both `a` and `b`, ensuring child modules
/// never hide types exposed by sibling fields.
pub(crate) fn max_visibility(a: &Visibility, b: &Visibility) -> Visibility {
    match (classify_vis(a), classify_vis(b)) {
        (VisScope::Public, _) => a.clone(),
        (_, VisScope::Public) => b.clone(),
        (VisScope::Crate, _) => a.clone(),
        (_, VisScope::Crate) => b.clone(),
        (VisScope::Private, _) => b.clone(),
        (_, VisScope::Private) => a.clone(),
        (VisScope::Supers(na), VisScope::Supers(nb)) => {
            if na >= nb {
                a.clone()
            } else {
                b.clone()
            }
        }
        (VisScope::CratePath(pa), VisScope::CratePath(pb)) => {
            if is_prefix(&pa, &pb) {
                a.clone()
            } else if is_prefix(&pb, &pa) {
                b.clone()
            } else {
                parse_quote! { pub(crate) }
            }
        }
        // Incomparable restricted paths (e.g. `pub(super)` vs `pub(in crate::a)`): widen safely to
        // `pub(crate)`, which is always an ancestor of both.
        _ => parse_quote! { pub(crate) },
    }
}

enum VisScope {
    Private,
    Supers(usize),
    CratePath(Vec<String>),
    Crate,
    Public,
    Other,
}

fn classify_vis(vis: &Visibility) -> VisScope {
    match vis {
        Visibility::Public(_) => VisScope::Public,
        Visibility::Inherited => VisScope::Private,
        Visibility::Restricted(restricted) => {
            let segs: Vec<String> = restricted
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            if segs.as_slice() == ["crate"] {
                VisScope::Crate
            } else if segs.as_slice() == ["self"] {
                VisScope::Private
            } else if !segs.is_empty() && segs.iter().all(|s| s == "super") {
                VisScope::Supers(segs.len())
            } else if segs.first().is_some_and(|s| s == "crate") {
                VisScope::CratePath(segs)
            } else {
                VisScope::Other
            }
        }
    }
}

fn is_prefix(shorter: &[String], longer: &[String]) -> bool {
    shorter.len() <= longer.len() && shorter.iter().zip(longer).all(|(a, b)| a == b)
}

/// Computes the number of extra `super::` segments needed and whether to drop a leading `self::`
/// when a relative path is emitted `depth` child modules below the macro invocation site.
pub(crate) fn relative_path_adjustment(path: &TypePath, depth: usize) -> (usize, bool) {
    if depth == 0 || path.leading_colon.is_some() {
        return (0, false);
    }
    let Some(first) = path.segments.first() else {
        return (0, false);
    };
    match first.ident.to_string().as_str() {
        "super" => (depth, false),
        "self" if path.segments.len() > 1 => (depth, true),
        _ => (0, false),
    }
}

/// Builds a two-segment relative path `<mod_ident>::<type_ident>`.
pub(crate) fn child_type_path(mod_ident: &Ident, type_ident: &Ident) -> TypePath {
    TypePath {
        leading_colon: None,
        segments: vec![
            TypePathSegment {
                ident: mod_ident.clone(),
                args: None,
            },
            TypePathSegment {
                ident: type_ident.clone(),
                args: None,
            },
        ],
    }
}

/// Returns `true` if `s` is a Rust 2024 strict or reserved keyword.
fn is_rust_keyword(s: &str) -> bool {
    matches!(
        s,
        "as" | "async"
            | "await"
            | "break"
            | "const"
            | "continue"
            | "crate"
            | "dyn"
            | "else"
            | "enum"
            | "extern"
            | "false"
            | "fn"
            | "for"
            | "gen"
            | "if"
            | "impl"
            | "in"
            | "let"
            | "loop"
            | "match"
            | "mod"
            | "move"
            | "mut"
            | "pub"
            | "ref"
            | "return"
            | "self"
            | "Self"
            | "static"
            | "struct"
            | "super"
            | "trait"
            | "true"
            | "type"
            | "unsafe"
            | "use"
            | "where"
            | "while"
            | "abstract"
            | "become"
            | "box"
            | "do"
            | "final"
            | "macro"
            | "override"
            | "priv"
            | "try"
            | "typeof"
            | "unsized"
            | "virtual"
            | "yield"
    )
}
