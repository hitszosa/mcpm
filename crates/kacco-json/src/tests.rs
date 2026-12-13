//! Compile-time validation and expansion strategy tests for `kacco_json::json!`.

// Imports

use quote::quote;

use crate::expand;

fn assert_err_contains(input: proc_macro2::TokenStream, expected: &str) {
    let err = expand(input).expect_err("expected macro expansion to fail");
    let msg = err.to_string();
    assert!(
        msg.contains(expected),
        "expected error containing {expected:?}, got {msg:?}"
    );
}

#[test]
fn rejects_conflicting_field_and_type_syntax() {
    assert_err_contains(
        quote! {
            struct A {
                #[serde(rename = "x")]
                "y" as z: String,
            }
        },
        "cannot specify both",
    );
    assert_err_contains(
        quote! {
            struct A {
                #[serde(rename(deserialize = "x"))]
                "y" as z: String,
            }
        },
        "cannot specify both",
    );
    assert_err_contains(
        quote! {
            struct A {
                x?: u32 = 1,
            }
        },
        "cannot combine optional `?`",
    );
    assert_err_contains(
        quote! {
            struct A {
                #[serde(default)]
                x: u32 = 1,
            }
        },
        "cannot combine `= default` / `= expr` with `#[serde(default...)]`",
    );
    assert_err_contains(
        quote! {
            struct A {
                #[json(null_as_default)]
                #[serde(default = "my_fn")]
                x: u32,
            }
        },
        "cannot be combined with `#[serde(default = \"...\")]`",
    );
    assert_err_contains(
        quote! {
            struct A {
                #[json(null_as_default)]
                x?: u32,
            }
        },
        "redundant on optional",
    );
    assert_err_contains(
        quote! {
            struct A {
                x: #[serde(default)] String,
            }
        },
        "only allowed on inline object or enum",
    );
    assert_err_contains(
        quote! {
            struct A {
                a: Same { x: u32 },
                b: Same { y: u32 },
            }
        },
        "duplicate inline type `Same`",
    );
    assert_err_contains(
        quote! {
            enum E {
                V { pub x: u32 },
            }
        },
        "visibility qualifiers are not allowed",
    );
    assert_err_contains(
        quote! {
            #[repr(C)]
            #[json(int = u32)]
            struct S { x: u32 }
        },
        "`#[json(int = ...)]` is only valid on integer `enum`",
    );
}

#[test]
fn rejects_invalid_enum_configurations() {
    assert_err_contains(
        quote! {
            #[serde(content = "data")]
            enum E { A }
        },
        "requires `#[serde(tag = ...)]`",
    );
    assert_err_contains(
        quote! {
            #[serde(tag = "t")]
            enum E {
                Bad(String, u32),
            }
        },
        "multi-element tuple",
    );
    assert_err_contains(
        quote! {
            #[serde(tag = "t")]
            enum E {
                Bad([String]),
            }
        },
        "requires an object/map payload",
    );
    assert_err_contains(
        quote! {
            #[json(int = u32)]
            enum E {
                Neg = -1,
            }
        },
        "negative discriminant",
    );
    assert_err_contains(
        quote! {
            #[json(int = u8)]
            enum E {
                TooBig = 300,
            }
        },
        "overflows integer type `u8`",
    );
    assert_err_contains(
        quote! {
            enum E {
                Suffixed = 1u8,
            }
        },
        "must not carry a type suffix",
    );
    assert_err_contains(
        quote! {
            #[repr(i32)]
            #[json(int = u32)]
            enum E {
                A = 1,
            }
        },
        "conflicts with `#[repr(i32)]`",
    );
    assert_err_contains(
        quote! {
            enum E {
                A = 1,
                B = 1,
            }
        },
        "duplicate integer enum discriminant `1`",
    );
    assert_err_contains(
        quote! {
            #[json(int = u16)]
            enum E {
                A = 1,
                #[json(other)]
                Other(u32),
            }
        },
        "does not match `#[json(other)]` payload type",
    );
    assert_err_contains(
        quote! {
            enum E {
                A,
                #[json(other)]
                O1(String),
                #[json(other)]
                O2(String),
            }
        },
        "at most one `#[json(other)]`",
    );
    assert_err_contains(
        quote! {
            enum E {
                #[json(kind = "string")]
                Broken { x: u32 },
            }
        },
        "only valid on `#[serde(untagged)]`",
    );
    assert_err_contains(
        quote! {
            #[serde(untagged)]
            enum E {
                #[json(kind = "string")]
                Broken { x: u32 },
            }
        },
        "`#[json(kind = \"string\")]` does not match this variant's payload shape",
    );
}

#[test]
fn untagged_dispatch_strategy_and_edge_ident_handling() {
    let disjoint = expand(quote! {
        #[serde(untagged)]
        enum Author {
            Name(String),
            Detailed { name: String },
        }
    })
    .expect("disjoint untagged should expand")
    .to_string();
    assert!(disjoint.contains("deserialize_any"));
    assert!(disjoint.contains("MapAccessDeserializer"));
    assert!(!disjoint.contains("untagged"));

    let overlapping = expand(quote! {
        #[serde(untagged)]
        enum TwoObjects {
            First { a: u32 },
            Second { b: String },
        }
    })
    .expect("overlapping untagged should expand")
    .to_string();
    assert!(overlapping.contains("untagged"));
    assert!(!overlapping.contains("deserialize_any"));

    // Transparent inline object must NOT be misclassified as Map.
    let transparent = expand(quote! {
        #[serde(untagged)]
        enum WithTransparent {
            Raw(String),
            Wrapped(#[serde(transparent)] { value: String }),
        }
    })
    .expect("transparent untagged should fall back cleanly")
    .to_string();
    assert!(transparent.contains("untagged"));
    assert!(!transparent.contains("deserialize_any"));

    // Variant serde passthrough falls back to standard untagged rather than dropping attributes.
    let skipped = expand(quote! {
        #[serde(untagged)]
        enum WithSkip {
            Text(String),
            #[serde(skip_deserializing)]
            Skipped { x: u32 },
        }
    })
    .expect("variant serde passthrough should fall back cleanly")
    .to_string();
    assert!(skipped.contains("untagged"));
    assert!(!skipped.contains("deserialize_any"));

    // Digit/underscore-only fields must synthesize valid Rust identifiers without panicking.
    let edge_idents = expand(quote! {
        struct Edge {
            _1: { a: u32 },
            __: { b: u32 },
        }
    })
    .expect("digit/underscore fields should expand cleanly")
    .to_string();
    assert!(edge_idents.contains("struct Field1 {"));
    assert!(edge_idents.contains("struct Field {"));
}
