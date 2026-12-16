//! Procedural macro for building `kacco_rich::Rich` values at compile time; re-exported by `kacco-rich`.

// Imports

use proc_macro::TokenStream;
use syn::{
    Expr, Ident, LitStr, Token,
    parse::{Parse, ParseStream},
};

// Private Modules

mod expand;
mod parse;

/// Builds a `kacco_rich::Rich` at compile time from a Markdown-subset literal.
///
/// Arguments follow `format!`: implicit captures, positional and `name = expr` arguments.
/// Interpolated values are data and are never parsed as markup.
///
/// # Syntax
///
/// | Source | Result |
/// |---|---|
/// | plain text | `Normal`; `Muted` inside a `> ` block |
/// | `` `code` `` | `Code` (command, path, file name, configuration key) |
/// | `[text](role)` | `primary`, `secondary`, `important`, `muted`, `success`, `warning` or `danger`; text may interpolate, may not contain code spans or nest |
/// | `{name}`, `{0}`, `{}`, `{x:?}` | interpolation; `` `{path}` `` and `[{n}](secondary)` style the value |
/// | blank line | starts a new block |
/// | single newline inside a block | joined with one space; wrapping is left to the renderer |
/// | block starting with `- ` | list; each `- ` starts an item, lines indented by 2+ spaces continue it |
/// | every line of a block starting with `> ` | unmarked text of the block becomes `Muted`; applies to paragraphs and lists |
/// | ` `` `, `{{`, `}}`, `[[`, `]]` | literal `` ` ``, `{`, `}`, `[`, `]` |
///
/// The common leading indentation and surrounding blank lines of the literal are removed, so it
/// can follow the indentation of the surrounding code. Labels such as `Tip:` belong to renderers.
///
/// # Compile errors
///
/// Unclosed `` ` ``, `{` or `[`; stray `}` or `]`; `[text]` without `(role)`; unknown, `normal`
/// or `code` role names; nested or empty markers; code spans inside markers; malformed or
/// unsupported format specs (`$`, `*`); unused or missing arguments; a block mixing `> ` and plain
/// lines; a line starting with `- ` in the middle of a paragraph; an unindented line inside a list
/// item; empty text. Errors report the line and column inside the literal.
#[proc_macro]
pub fn rich(input: TokenStream) -> TokenStream {
    expand_rich(input.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Expands `rich!("literal", args...)` into an expression building a `Rich`.
fn expand_rich(input: proc_macro2::TokenStream) -> syn::Result<proc_macro2::TokenStream> {
    let input: Input = syn::parse2(input)?;
    let blocks = parse::parse(&input.literal.value()).map_err(|error| {
        syn::Error::new(
            input.literal.span(),
            format!(
                "rich!: {} (line {}, column {} of the literal)",
                error.message, error.pos.line, error.pos.column
            ),
        )
    })?;
    expand::expand(&input, &blocks)
}

/// Macro input with `format!` argument rules: positional arguments precede named ones.
pub(crate) struct Input {
    pub(crate) literal: LitStr,
    pub(crate) arguments: Vec<Argument>,
}

impl Parse for Input {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let literal: LitStr = input.parse()?;
        let mut arguments: Vec<Argument> = Vec::new();
        while !input.is_empty() {
            input.parse::<Token![,]>()?;
            if input.is_empty() {
                break;
            }
            let name = if input.peek(Ident) && input.peek2(Token![=]) {
                let name: Ident = input.parse()?;
                input.parse::<Token![=]>()?;
                Some(name)
            } else {
                None
            };
            let expression: Expr = input.parse()?;
            if name.is_none() && arguments.iter().any(|argument| argument.name.is_some()) {
                return Err(syn::Error::new_spanned(
                    &expression,
                    "positional arguments cannot follow named arguments",
                ));
            }
            arguments.push(Argument { name, expression });
        }
        Ok(Self { literal, arguments })
    }
}

pub(crate) struct Argument {
    pub(crate) name: Option<Ident>,
    pub(crate) expression: Expr,
}
