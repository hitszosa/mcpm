//! Recursive-descent `syn::parse::Parse` implementation for the `kacco_json::json!` DSL.

// Imports

use syn::{
    Attribute, Expr, Generics, Ident, Lifetime, Lit, LitInt, LitStr, Token, Visibility, braced,
    bracketed,
    ext::IdentExt,
    parenthesized,
    parse::{Parse, ParseStream},
    punctuated::Punctuated,
    token::{Brace, Bracket, Paren},
};

use crate::ast::{
    DefaultValue, EnumItem, FieldDef, MacroInput, StructBody, StructItem, TopItem, TupleFieldDef,
    TypeExpr, TypeGenericArg, TypePath, TypePathSegment, VariantBody, VariantDef,
};

mod kw {
    syn::custom_keyword!(default);
}

impl Parse for MacroInput {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let inner_attrs = input.call(Attribute::parse_inner)?;
        let mut items = Vec::new();
        while !input.is_empty() {
            items.push(input.parse()?);
        }
        Ok(Self { inner_attrs, items })
    }
}

impl Parse for TopItem {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let attrs = input.call(Attribute::parse_outer)?;
        let vis: Visibility = input.parse()?;
        if input.peek(Token![struct]) {
            parse_struct(input, attrs, vis).map(Self::Struct)
        } else if input.peek(Token![enum]) {
            parse_enum(input, attrs, vis).map(Self::Enum)
        } else {
            Err(input.error("expected `struct` or `enum`"))
        }
    }
}

fn parse_struct(
    input: ParseStream,
    attrs: Vec<Attribute>,
    vis: Visibility,
) -> syn::Result<StructItem> {
    input.parse::<Token![struct]>()?;
    let ident: Ident = input.parse()?;
    let mut generics: Generics = input.parse()?;
    let body = if input.peek(Paren) {
        let content;
        parenthesized!(content in input);
        let fields = Punctuated::<TupleFieldDef, Token![,]>::parse_terminated(&content)?
            .into_iter()
            .collect();
        generics.where_clause = input.parse()?;
        input.parse::<Token![;]>()?;
        StructBody::Tuple(fields)
    } else {
        generics.where_clause = input.parse()?;
        let content;
        braced!(content in input);
        let fields = Punctuated::<FieldDef, Token![,]>::parse_terminated(&content)?
            .into_iter()
            .collect();
        StructBody::Named(fields)
    };
    Ok(StructItem {
        attrs,
        vis,
        ident,
        generics,
        body,
    })
}

fn parse_enum(
    input: ParseStream,
    attrs: Vec<Attribute>,
    vis: Visibility,
) -> syn::Result<EnumItem> {
    input.parse::<Token![enum]>()?;
    let ident: Ident = input.parse()?;
    let mut generics: Generics = input.parse()?;
    generics.where_clause = input.parse()?;
    let content;
    braced!(content in input);
    let variants = Punctuated::<VariantDef, Token![,]>::parse_terminated(&content)?
        .into_iter()
        .collect();
    Ok(EnumItem {
        attrs,
        vis,
        ident,
        generics,
        variants,
    })
}

impl Parse for FieldDef {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let attrs = input.call(Attribute::parse_outer)?;
        let vis: Visibility = input.parse()?;
        let (rename, ident) = parse_named_ident(input)?;
        let optional = if input.peek(Token![?]) {
            Some(input.parse::<Token![?]>()?.span)
        } else {
            None
        };
        input.parse::<Token![:]>()?;
        let ty: TypeExpr = input.parse()?;
        let default = if input.peek(Token![=]) {
            let eq = input.parse::<Token![=]>()?;
            Some(parse_default_value(input, eq.span)?)
        } else {
            None
        };
        Ok(Self {
            attrs,
            vis,
            rename,
            ident,
            optional,
            ty,
            default,
        })
    }
}

impl Parse for TupleFieldDef {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let attrs = input.call(Attribute::parse_outer)?;
        let vis: Visibility = input.parse()?;
        let ty: TypeExpr = input.parse()?;
        Ok(Self { attrs, vis, ty })
    }
}

fn parse_default_value(
    input: ParseStream,
    eq_span: proc_macro2::Span,
) -> syn::Result<DefaultValue> {
    let fork = input.fork();
    if fork.peek(kw::default) {
        let kw_tok: kw::default = fork.parse()?;
        if fork.is_empty() || fork.peek(Token![,]) {
            let _: kw::default = input.parse()?;
            return Ok(DefaultValue::Default(kw_tok.span));
        }
    }
    let expr: Expr = input.parse()?;
    Ok(DefaultValue::Expr(eq_span, expr))
}

impl Parse for VariantDef {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let attrs = input.call(Attribute::parse_outer)?;
        let (rename, ident) = parse_named_ident(input)?;
        let body = if input.peek(Brace) {
            let content;
            braced!(content in input);
            let fields = Punctuated::<FieldDef, Token![,]>::parse_terminated(&content)?
                .into_iter()
                .collect();
            VariantBody::Struct(fields)
        } else if input.peek(Paren) {
            let content;
            parenthesized!(content in input);
            let elems = Punctuated::<TypeExpr, Token![,]>::parse_terminated(&content)?
                .into_iter()
                .collect();
            VariantBody::Tuple(elems)
        } else if input.peek(Token![=]) {
            input.parse::<Token![=]>()?;
            let negative = input.parse::<Option<Token![-]>>()?.is_some();
            let lit: LitInt = input.parse()?;
            VariantBody::IntDiscriminant { negative, lit }
        } else {
            VariantBody::Unit
        };
        Ok(Self {
            attrs,
            rename,
            ident,
            body,
        })
    }
}

fn parse_named_ident(input: ParseStream) -> syn::Result<(Option<LitStr>, Ident)> {
    if input.peek(LitStr) {
        let rename: LitStr = input.parse()?;
        input.parse::<Token![as]>()?;
        let ident: Ident = input.parse()?;
        Ok((Some(rename), ident))
    } else {
        Ok((None, input.parse()?))
    }
}

impl Parse for TypeExpr {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let attrs = input.call(Attribute::parse_outer)?;
        if input.peek(Brace) {
            let content;
            let brace = braced!(content in input);
            let fields = Punctuated::<FieldDef, Token![,]>::parse_terminated(&content)?
                .into_iter()
                .collect();
            return Ok(Self::InlineObject {
                attrs,
                ident: None,
                brace_span: brace.span.join(),
                fields,
            });
        }
        if input.peek(Token![enum]) {
            let enum_tok = input.parse::<Token![enum]>()?;
            let ident = if input.peek(Ident) {
                Some(input.parse()?)
            } else {
                None
            };
            let content;
            braced!(content in input);
            let variants = Punctuated::<VariantDef, Token![,]>::parse_terminated(&content)?
                .into_iter()
                .collect();
            return Ok(Self::InlineEnum {
                attrs,
                enum_span: enum_tok.span,
                ident,
                variants,
            });
        }
        if input.peek(Ident) && input.peek2(Brace) {
            let ident: Ident = input.parse()?;
            let content;
            let brace = braced!(content in input);
            let fields = Punctuated::<FieldDef, Token![,]>::parse_terminated(&content)?
                .into_iter()
                .collect();
            return Ok(Self::InlineObject {
                attrs,
                ident: Some(ident),
                brace_span: brace.span.join(),
                fields,
            });
        }
        if let Some(attr) = attrs.first() {
            return Err(syn::Error::new_spanned(
                attr,
                "attributes on type expressions are only allowed on inline object or enum definitions",
            ));
        }
        if input.peek(Bracket) {
            let content;
            bracketed!(content in input);
            let elem: TypeExpr = content.parse()?;
            if content.peek(Token![;]) {
                content.parse::<Token![;]>()?;
                let len: Expr = content.parse()?;
                if !content.is_empty() {
                    return Err(content.error("unexpected token after array length"));
                }
                return Ok(Self::FixedArray {
                    elem: Box::new(elem),
                    len,
                });
            }
            if !content.is_empty() {
                return Err(content.error("unexpected token inside `[T]` array type"));
            }
            return Ok(Self::Array {
                elem: Box::new(elem),
            });
        }
        if input.peek(Paren) {
            let content;
            parenthesized!(content in input);
            let elems = Punctuated::<TypeExpr, Token![,]>::parse_terminated(&content)?;
            let trailing_comma = elems.trailing_punct();
            return Ok(Self::Tuple {
                elems: elems.into_iter().collect(),
                trailing_comma,
            });
        }
        input.parse().map(Self::Path)
    }
}

impl Parse for TypePath {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let leading_colon = input.parse::<Option<Token![::]>>()?;
        let mut segments = Vec::new();
        segments.push(input.parse()?);
        while input.peek(Token![::]) {
            input.parse::<Token![::]>()?;
            segments.push(input.parse()?);
        }
        Ok(Self {
            leading_colon,
            segments,
        })
    }
}

impl Parse for TypePathSegment {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let ident = if input.peek(Token![super])
            || input.peek(Token![self])
            || input.peek(Token![crate])
            || input.peek(Token![Self])
        {
            input.call(Ident::parse_any)?
        } else {
            input.parse::<Ident>()?
        };
        let args = if input.peek(Token![<]) {
            input.parse::<Token![<]>()?;
            let mut items = Vec::new();
            while !input.peek(Token![>]) {
                items.push(input.parse::<TypeGenericArg>()?);
                if input.peek(Token![,]) {
                    input.parse::<Token![,]>()?;
                } else {
                    break;
                }
            }
            input.parse::<Token![>]>()?;
            Some(items)
        } else {
            None
        };
        Ok(Self { ident, args })
    }
}

impl Parse for TypeGenericArg {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        if input.peek(Lifetime) {
            return input.parse().map(Self::Lifetime);
        }
        if input.peek(Lit) || input.peek(Token![-]) {
            return input.parse().map(Self::Const);
        }
        input.parse().map(Self::Type)
    }
}
