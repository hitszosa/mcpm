//! Assignment expression (`KEY=VALUE`, `KEY+=VALUE`, `KEY-=VALUE`) lexer respecting TOML quoted
//! key segments.

// Imports

use anyhow::{Result, bail, ensure};

/// Assignment operator parsed from a `set` expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignOp {
    Set,
    Append,
    Remove,
}

/// Parsed `KEY<OP>VALUE` assignment expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Assignment<'a> {
    pub key: &'a str,
    pub op: AssignOp,
    pub raw_value: &'a str,
}

/// Parses a `KEY=VALUE`, `KEY+=VALUE`, or `KEY-=VALUE` expression by scanning for the first `=`
/// outside single-quoted and double-quoted TOML key segments.
pub fn parse_assignment(expr: &str) -> Result<Assignment<'_>> {
    let bytes = expr.as_bytes();
    let mut index = 0usize;
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    let mut eq_pos = None;

    while index < bytes.len() {
        let byte = bytes[index];
        if in_double {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_double = false;
            }
        } else if in_single {
            if byte == b'\'' {
                in_single = false;
            }
        } else {
            match byte {
                b'"' => in_double = true,
                b'\'' => in_single = true,
                b'=' => {
                    eq_pos = Some(index);
                    break;
                }
                _ => {}
            }
        }
        index += 1;
    }

    ensure!(
        !in_double && !in_single,
        "unterminated quote in assignment expression {expr:?}"
    );
    let Some(eq_pos) = eq_pos else {
        bail!("invalid assignment {expr:?}: expected KEY=VALUE, KEY+=VALUE, or KEY-=VALUE");
    };
    let (lhs, op) = if eq_pos > 0 && bytes[eq_pos - 1] == b'+' {
        (&expr[..eq_pos - 1], AssignOp::Append)
    } else if eq_pos > 0 && bytes[eq_pos - 1] == b'-' {
        (&expr[..eq_pos - 1], AssignOp::Remove)
    } else {
        (&expr[..eq_pos], AssignOp::Set)
    };
    let key = lhs.trim();
    ensure!(
        !key.is_empty(),
        "assignment expression {expr:?} is missing a key before the operator"
    );
    let raw_value = &expr[eq_pos + 1..];
    Ok(Assignment {
        key,
        op,
        raw_value,
    })
}
