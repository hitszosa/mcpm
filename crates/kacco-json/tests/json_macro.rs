//! End-to-end integration tests for `kacco_json::json!`, verifying nested modules, scoping,
//! visibility, defaults, `null_as_default`, generics, all enum modes, and Visitor error fidelity.

// Imports

use std::{borrow::Cow, collections::BTreeMap};

use chrono::{DateTime, Utc};
use serde_json::json as val;
use url::Url;

mod outer_scope {
    use super::*;

    #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    pub struct SharedMeta {
        pub tag: String,
    }

    pub mod middle {
        use super::*;

        pub mod inner {
            use super::*;

            #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
            pub struct LocalMeta {
                pub rev: u32,
            }

            kacco_json::json! {
                #![derive(Debug, Clone, PartialEq, Serialize)]
                #![serde(rename_all = "camelCase")]

                pub struct Version {
                    id: String,
                    downloads?: {
                        server?: Artifact {
                            url: Url,
                            sha1: String,
                            size?: u64,
                            parent_meta?: super::super::SharedMeta,
                            local_meta?: self::LocalMeta,
                        },
                    },
                    java_version?: {
                        major_version: u32,
                    },
                    "release-time" as release_time: DateTime<Utc>,
                    nullable_note: Option<String>,
                    #[json(null_as_default)]
                    tags: [String] = default,
                    #[json(null_as_default)]
                    retries: u32 = 3,
                    checksum: [u8; 4] = [1, 2, 3, 4],
                    coords?: (i32, i32),
                    "type" as r#type: u32 = 1,
                    pub(self) secret?: String,
                }

                /// Verifies outer and inner objects can share the exact same identifier.
                pub struct ObjectName {
                    key1: String,
                    nested: ObjectName {
                        key1: String,
                    },
                }

                /// Verifies keyword struct names produce valid `r#type` child modules.
                pub struct Type {
                    inner: {
                        value: u32,
                    },
                }

                /// Verifies custom module renaming, generics, `= expr`, and `null_as_default`.
                #[json(mod = "resp_types", doc_hidden)]
                pub struct Response<T> {
                    data: T,
                    pagination: {
                        total_count: u64,
                    },
                    #[json(null_as_default)]
                    limit: u32 = 20,
                }

                /// Verifies `pub(in super::super)` mixed with narrower `pub(super)` keeps the
                /// child module accessible from `outer_scope`.
                pub(in super::super) struct RestrictedHierarchy {
                    pub(super) narrower: { x: u32 },
                    wider: { deep: { y: u32 } },
                }

                #[serde(transparent)]
                pub struct Wrapper(pub { code: u32 });
            }

            impl Version {
                pub fn secret(&self) -> Option<&str> {
                    self.secret.as_deref()
                }
            }
        }
    }

    pub fn verify_restricted_visibility() {
        let item: middle::inner::RestrictedHierarchy = serde_json::from_value(val!({
            "narrower": { "x": 1 },
            "wider": { "deep": { "y": 2 } }
        }))
        .unwrap();
        let deep: middle::inner::restricted_hierarchy::wider::Deep = item.wider.deep;
        assert_eq!(deep.y, 2);
    }
}

#[test]
fn nested_objects_scoping_defaults_and_visibility() {
    use outer_scope::middle::inner::{ObjectName, Response, Type, Version, Wrapper, version};

    outer_scope::verify_restricted_visibility();

    let raw = val!({
        "id": "1.21.4",
        "downloads": {
            "server": {
                "url": "https://example.com/server.jar",
                "sha1": "deadbeef",
                "parentMeta": { "tag": "stable" },
                "localMeta": { "rev": 7 }
            }
        },
        "javaVersion": { "majorVersion": 21 },
        "release-time": "2025-01-02T03:04:05Z",
        "nullableNote": null,
        "tags": null,
        "retries": null,
        "coords": [10, -20],
        "secret": "hidden"
    });

    let v: Version = serde_json::from_value(raw).expect("version should deserialize");
    let server: &version::downloads::Artifact = v
        .downloads
        .as_ref()
        .and_then(|d| d.server.as_ref())
        .expect("nested Artifact should be nameable");

    assert_eq!(v.id, "1.21.4");
    assert_eq!(server.url.as_str(), "https://example.com/server.jar");
    assert_eq!(server.size, None);
    assert_eq!(server.parent_meta.as_ref().unwrap().tag, "stable");
    assert_eq!(server.local_meta.as_ref().unwrap().rev, 7);
    assert_eq!(v.java_version.as_ref().unwrap().major_version, 21);
    assert_eq!(v.nullable_note, None);
    assert!(v.tags.is_empty());
    assert_eq!(v.retries, 3);
    assert_eq!(v.checksum, [1, 2, 3, 4]);
    assert_eq!(v.coords, Some((10, -20)));
    assert_eq!(v.r#type, 1);
    assert_eq!(v.secret(), Some("hidden"));

    // Optional `?:` omits None on serialize; plain `Option<T>` emits explicit null.
    let serialized = serde_json::to_value(&v).expect("version should serialize");
    assert!(serialized["downloads"]["server"].get("size").is_none());
    assert_eq!(serialized["nullableNote"], serde_json::Value::Null);

    // Same-name inner & outer object
    let same: ObjectName = serde_json::from_value(val!({
        "key1": "outer",
        "nested": { "key1": "inner" }
    }))
    .unwrap();
    assert_eq!(same.key1, "outer");
    assert_eq!(same.nested.key1, "inner");

    // Keyword-named struct child module (`r#type::Inner`)
    let kw: Type = serde_json::from_value(val!({ "inner": { "value": 9 } })).unwrap();
    let kw_inner: outer_scope::middle::inner::r#type::Inner = kw.inner;
    assert_eq!(kw_inner.value, 9);

    // Generic container + custom child module name + null_as_default
    let resp: Response<Vec<u32>> = serde_json::from_value(val!({
        "data": [1, 2],
        "pagination": { "totalCount": 42 },
        "limit": null
    }))
    .unwrap();
    let page: outer_scope::middle::inner::resp_types::Pagination = resp.pagination;
    assert_eq!(resp.data, vec![1, 2]);
    assert_eq!(page.total_count, 42);
    assert_eq!(resp.limit, 20);

    // Transparent tuple struct with inline object
    let wrapped: Wrapper = serde_json::from_value(val!({ "code": 200 })).unwrap();
    assert_eq!(wrapped.0.code, 200);
}

#[test]
fn enum_modes_string_int_extreme_ranges_tagged_adjacent_external() {
    kacco_json::json! {
        #![derive(Debug, Clone, PartialEq, Eq, Serialize)]

        #[serde(rename_all = "lowercase")]
        enum VersionType {
            Release,
            #[serde(alias = "rc")]
            Beta,
            "alpha-exp" as Alpha,
            #[json(other)]
            Other(String),
        }

        #[derive(Copy)]
        #[repr(i32)]
        enum SignedCode {
            Unknown = -1,
            Ok = 0,
            Hex = 0x10,
        }

        /// Verifies `#[json(int = u64)]` > `isize::MAX` auto-emits `#[repr(u64)]`.
        #[derive(Copy)]
        #[json(int = u64)]
        enum HighU64 {
            High = 10_000_000_000_000_000_000,
        }

        /// Verifies full `i128` (`i128::MIN`) and `u128` (`u128::MAX`) ranges.
        #[derive(Copy)]
        #[json(int = i128)]
        enum ExtremeI128 {
            Min = -170141183460469231731687303715884105728,
            Zero = 0,
        }

        #[derive(Copy)]
        #[json(int = u128)]
        enum ExtremeU128 {
            Max = 340282366920938463463374607431768211455,
        }

        #[derive(Copy)]
        enum ReleaseType {
            Release = 1,
            Beta = 2,
            #[json(other)]
            Other(u32),
        }

        #[serde(tag = "type")]
        enum Source {
            "file" as File {
                path: String,
                meta?: { sha1: String },
            },
            "none" as None,
        }

        #[serde(tag = "kind", content = "data")]
        enum Event {
            "list" as List([String]),
            "pair" as Pair(String, u32),
            "ping" as Ping,
        }

        /// Verifies colliding variant+field stems (`Foo::bar_baz` vs `FooBar::baz`) get distinct
        /// helper methods.
        enum Action {
            Foo { bar_baz: u32 = 1 },
            FooBar { baz: u32 = 2 },
        }
    }

    assert_eq!(
        serde_json::from_value::<VersionType>(val!("rc")).unwrap(),
        VersionType::Beta
    );
    assert_eq!(
        serde_json::from_value::<VersionType>(val!("alpha-exp")).unwrap(),
        VersionType::Alpha
    );
    let custom: VersionType = serde_json::from_value(val!("nightly")).unwrap();
    assert_eq!(custom, VersionType::Other("nightly".into()));
    assert_eq!(serde_json::to_value(&custom).unwrap(), val!("nightly"));

    let neg: SignedCode = serde_json::from_value(val!(-1)).unwrap();
    assert_eq!(neg, SignedCode::Unknown);
    assert_eq!(neg as i32, -1);
    assert_eq!(
        serde_json::from_value::<SignedCode>(val!(16)).unwrap(),
        SignedCode::Hex
    );
    assert!(serde_json::from_value::<SignedCode>(val!(99)).is_err());

    let high: HighU64 = serde_json::from_str("10000000000000000000").unwrap();
    assert_eq!(high, HighU64::High);
    assert_eq!(high as u64, 10_000_000_000_000_000_000);
    assert_eq!(serde_json::to_string(&high).unwrap(), "10000000000000000000");

    assert_eq!(ExtremeI128::Min as i128, i128::MIN);
    assert_eq!(ExtremeU128::Max as u128, u128::MAX);

    let unknown_rel: ReleaseType = serde_json::from_value(val!(99)).unwrap();
    assert_eq!(unknown_rel, ReleaseType::Other(99));
    assert_eq!(serde_json::to_value(unknown_rel).unwrap(), val!(99));
    assert!(serde_json::from_value::<ReleaseType>(val!(-5)).is_err());

    let src: Source = serde_json::from_value(val!({
        "type": "file",
        "path": "a.jar",
        "meta": { "sha1": "abc" }
    }))
    .unwrap();
    assert_eq!(
        serde_json::to_value(&src).unwrap(),
        val!({ "type": "file", "path": "a.jar", "meta": { "sha1": "abc" } })
    );
    assert_eq!(
        serde_json::from_value::<Source>(val!({ "type": "none" })).unwrap(),
        Source::None
    );

    let ev: Event =
        serde_json::from_value(val!({ "kind": "pair", "data": ["x", 5] })).unwrap();
    assert_eq!(ev, Event::Pair("x".into(), 5));

    let act1: Action = serde_json::from_value(val!({ "Foo": {} })).unwrap();
    let act2: Action = serde_json::from_value(val!({ "FooBar": {} })).unwrap();
    assert_eq!(act1, Action::Foo { bar_baz: 1 });
    assert_eq!(act2, Action::FooBar { baz: 2 });
}

#[test]
fn disjoint_untagged_visitor_generics_and_unknown_field_inheritance() {
    kacco_json::json! {
        #![derive(Debug, Clone, PartialEq, Serialize)]
        #![serde(deny_unknown_fields)]

        struct FabricMod {
            "schemaVersion" as schema_version: u32,
            authors: [
                #[serde(untagged)]
                enum Author {
                    Name(String),
                    #[serde(rename_all = "camelCase")]
                    Detailed {
                        full_name: String,
                        contact: BTreeMap<String, String> = default,
                        #[json(null_as_default)]
                        priority: u32 = 5,
                    },
                }
            ] = default,
            depends: BTreeMap<String, #[serde(untagged)] enum Constraint {
                Single(String),
                Multiple([String]),
            }> = default,
            extra?: #[serde(untagged)] enum DynamicValue {
                Empty,
                Flag(bool),
                Number(f64),
                #[json(kind = "string")]
                Link(Url),
                Items([u32]),
                Props(BTreeMap<String, String>),
            },
            loose?: #[json(allow_unknown_fields)] {
                known: u32,
            },
        }

        /// Overlapping object variants automatically fall back to standard `#[serde(untagged)]`.
        #[serde(untagged)]
        enum Overlapping {
            WithA { a: u32 },
            WithB { b: String },
        }

        /// Generic disjoint untagged enum with lifetime + const generic default.
        #[serde(untagged)]
        enum BorrowedOrMap<'a, const N: usize = 2> {
            #[json(kind = "string")]
            Borrowed(Cow<'a, str>),
            Block {
                limit: usize = N,
            },
        }
    }

    let parsed: FabricMod = serde_json::from_value(val!({
        "schemaVersion": 1,
        "authors": [
            "Alice",
            { "fullName": "Bob", "contact": { "homepage": "https://bob.test" }, "priority": null }
        ],
        "depends": {
            "minecraft": "~1.21",
            "fabricloader": [">=0.15", "<0.17"]
        },
        "extra": "https://example.org/mod",
        "loose": { "known": 4, "ignored_extra": true }
    }))
    .expect("fabric mod should deserialize");

    assert_eq!(parsed.authors[0], fabric_mod::Author::Name("Alice".into()));
    assert_eq!(
        parsed.authors[1],
        fabric_mod::Author::Detailed {
            full_name: "Bob".into(),
            contact: BTreeMap::from([("homepage".into(), "https://bob.test".into())]),
            priority: 5,
        }
    );
    assert_eq!(
        parsed.depends["fabricloader"],
        fabric_mod::Constraint::Multiple(vec![">=0.15".into(), "<0.17".into()])
    );
    assert_eq!(
        parsed.extra,
        Some(fabric_mod::DynamicValue::Link(
            Url::parse("https://example.org/mod").unwrap()
        ))
    );
    assert_eq!(parsed.loose.as_ref().unwrap().known, 4);

    // Inherited `deny_unknown_fields` rejects unknown keys on `FabricMod` and `Author::Detailed`.
    assert!(
        serde_json::from_value::<fabric_mod::Author>(val!({ "fullName": "Bob", "bogus": 1 }))
            .is_err()
    );

    // Round-trip Serialize for disjoint untagged enums
    let reencoded = serde_json::to_value(&parsed).expect("fabric mod should serialize");
    let reparsed: FabricMod = serde_json::from_value(reencoded).unwrap();
    assert_eq!(parsed, reparsed);

    // Key guarantee: malformed field inside `Detailed` reports the actual field error, NOT
    // serde's vague "data did not match any variant of untagged enum".
    let err = serde_json::from_value::<fabric_mod::Author>(val!({ "fullName": 12345 }))
        .expect_err("wrong field type must fail")
        .to_string();
    assert!(
        err.contains("invalid type: integer `12345`, expected a string"),
        "expected detailed field error, got: {err}"
    );

    // Wrong top-level JSON kind lists only valid kinds for this enum.
    let kind_err = serde_json::from_value::<fabric_mod::Author>(val!(true))
        .expect_err("boolean must fail")
        .to_string();
    assert!(
        kind_err.contains("a string or an object"),
        "expected exact expecting message, got: {kind_err}"
    );

    // Overlapping fallback still works
    assert_eq!(
        serde_json::from_value::<Overlapping>(val!({ "b": "hi" })).unwrap(),
        Overlapping::WithB { b: "hi".into() }
    );

    // Lifetime parameter + const generic default in DisjointUntagged
    let borrowed: BorrowedOrMap<'_> = serde_json::from_str("\"hello\"").unwrap();
    assert_eq!(borrowed, BorrowedOrMap::Borrowed(Cow::Borrowed("hello")));
    let block: BorrowedOrMap<'_, 7> = serde_json::from_str(r#"{}"#).unwrap();
    assert_eq!(block, BorrowedOrMap::Block { limit: 7 });
}

#[test]
fn serialize_only_works_with_non_deserializable_fields() {
    #[derive(serde::Serialize)]
    struct WriteOnly(u32);

    kacco_json::json! {
        #[json(serialize_only)]
        struct Outbound {
            payload: WriteOnly,
            nested: {
                kind: enum {
                    Ok = 1,
                },
            },
        }
    }

    let out = Outbound {
        payload: WriteOnly(7),
        nested: outbound::Nested {
            kind: outbound::nested::Kind::Ok,
        },
    };
    assert_eq!(
        serde_json::to_value(&out).unwrap(),
        val!({ "payload": 7, "nested": { "kind": 1 } })
    );
}
