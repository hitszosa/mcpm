//! Registration schema boundaries and closed V5 typed loader identity across legacy V1–V4 reads.

use std::fs;

use kacco_lib::local::{
    loader::LoaderKind,
    mc::server::{
        MinecraftServer, MinecraftServerError, MinecraftServerMetadata, SERVER_METADATA_VERSION,
        ServerLoader, inspect_metadata,
        upgrade::{self, UpgradeDecision},
    },
};
use serde_json::json;

#[test]
fn legacy_v1_to_v3_documents_normalize_without_assuming_vanilla_or_rewriting() {
    for version in 1..=3 {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join(".kacco")).unwrap();
        let manifest = root.path().join(".kacco/server.json");
        let bytes = serde_json::to_vec(&json!({
            "version": version,
            "minecraft_version": "1.12.2",
            "loader": null,
            "old_extension": "retained on disk",
            "start": "obsolete payload is ignored regardless of its shape"
        }))
        .unwrap();
        fs::write(&manifest, &bytes).unwrap();
        let registration = inspect_metadata(root.path()).unwrap();
        assert_eq!(registration.metadata_version, version);
        assert_eq!(registration.metadata.version, SERVER_METADATA_VERSION);
        assert_eq!(registration.metadata.loader, ServerLoader::Unrecognized);
        assert_eq!(registration.metadata.minecraft_version, "1.12.2");
        for result in [
            MinecraftServer::inspect(root.path()),
            MinecraftServer::load(root.path()),
        ] {
            assert!(
                matches!(result.unwrap_err(), MinecraftServerError::UpgradeRequired { version: source, .. } if source == version)
            );
        }
        assert!(matches!(
            MinecraftServer::replace(root.path(), registration.metadata).unwrap_err(),
            MinecraftServerError::UpgradeRequired { .. }
        ));
        assert_eq!(fs::read(&manifest).unwrap(), bytes);
        assert!(!root.path().join("mods").exists());
        let preview = upgrade::prepare(root.path()).unwrap();
        let updated =
            upgrade::apply(root.path(), &preview.revision, UpgradeDecision::Preserve).unwrap();
        assert_eq!(updated.metadata_version(), SERVER_METADATA_VERSION);
        let saved: serde_json::Value =
            serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
        assert_eq!(
            saved,
            json!({
                "version": SERVER_METADATA_VERSION,
                "minecraft_version": "1.12.2",
                "loader": {"type": "unrecognized"}
            })
        );
    }
}

#[test]
fn legacy_v4_known_loader_upgrades_losslessly_and_unsupported_loader_normalizes_to_unrecognized() {
    // Known loader in V4 preserves identity and version through upgrade to V5.
    let known_root = tempfile::tempdir().unwrap();
    fs::create_dir(known_root.path().join(".kacco")).unwrap();
    fs::write(
        known_root.path().join(".kacco/server.json"),
        serde_json::to_vec(&json!({
            "version": 4,
            "minecraft_version": "1.21.1",
            "loader": {"type": "fabric", "version": "0.16.10"}
        }))
        .unwrap(),
    )
    .unwrap();
    let error = MinecraftServer::inspect(known_root.path()).unwrap_err();
    assert!(matches!(
        error,
        MinecraftServerError::UpgradeRequired { version: 4, .. }
    ));
    let error = MinecraftServer::load(known_root.path()).unwrap_err();
    assert!(matches!(
        error,
        MinecraftServerError::UpgradeRequired { version: 4, .. }
    ));
    let preview = upgrade::prepare(known_root.path()).unwrap();
    assert_eq!(preview.from_version, 4);
    assert_eq!(preview.to_version, SERVER_METADATA_VERSION);
    let upgraded = upgrade::apply(
        known_root.path(),
        &preview.revision,
        UpgradeDecision::Preserve,
    )
    .unwrap();
    assert_eq!(
        upgraded.metadata().loader,
        ServerLoader::Known {
            kind: LoaderKind::Fabric,
            version: "0.16.10".into(),
        }
    );

    // Unsupported external loader string in V4 normalizes to Unrecognized with explicit preview reason.
    let unsupported_root = tempfile::tempdir().unwrap();
    fs::create_dir(unsupported_root.path().join(".kacco")).unwrap();
    fs::write(
        unsupported_root.path().join(".kacco/server.json"),
        serde_json::to_vec(&json!({
            "version": 4,
            "minecraft_version": "1.21.1",
            "loader": {"type": "external-loader", "version": "2.1"}
        }))
        .unwrap(),
    )
    .unwrap();
    let preview = upgrade::prepare(unsupported_root.path()).unwrap();
    assert!(
        preview
            .reason
            .as_deref()
            .is_some_and(|reason| reason.contains("external-loader")),
        "expected upgrade preview to mention dropped unsupported loader: {preview:?}"
    );
    let upgraded = upgrade::apply(
        unsupported_root.path(),
        &preview.revision,
        UpgradeDecision::Preserve,
    )
    .unwrap();
    assert_eq!(upgraded.metadata().loader, ServerLoader::Unrecognized);
    assert!(!unsupported_root.path().join("mods").exists());
}

#[test]
fn malformed_or_unsupported_v5_documents_are_rejected() {
    for value in [
        json!({"version":0,"minecraft_version":"1.21.1","loader":null}),
        json!({"version":6,"minecraft_version":"1.21.1","loader":{"type":"vanilla"}}),
        json!({"version":5,"minecraft_version":"1.21.1","loader":null}),
        json!({"version":5,"minecraft_version":"1.21.1"}),
        json!({"version":5,"minecraft_version":" 1.21.1 ","loader":{"type":"vanilla"}}),
        json!({"version":5,"minecraft_version":"1.21.1","loader":{"type":"vanilla","version":"1"}}),
        json!({"version":5,"minecraft_version":"1.21.1","loader":{"type":"vanilla","version":null}}),
        json!({"version":5,"minecraft_version":"1.21.1","loader":{"type":"unrecognized","version":"1"}}),
        json!({"version":5,"minecraft_version":"1.21.1","loader":{"type":"unrecognized","version":null}}),
        json!({"version":5,"minecraft_version":"1.21.1","loader":{"type":"forge"}}),
        json!({"version":5,"minecraft_version":"1.21.1","loader":{"type":"forge","version":" "}}),
        json!({"version":5,"minecraft_version":"1.21.1","loader":{"type":"forge","version":" 1.0 "}}),
        json!({"version":5,"minecraft_version":"1.21.1","loader":{"type":"external-loader","version":"2.1"}}),
        json!({"version":4,"minecraft_version":"1.21.1","loader":null}),
        json!({"version":3,"minecraft_version":"1.21.1"}),
    ] {
        assert!(
            serde_json::from_value::<MinecraftServerMetadata>(value.clone()).is_err(),
            "{value}"
        );
    }
}

#[test]
fn plugin_core_servers_never_create_mods_directory_on_create_or_load() {
    for kind in [
        LoaderKind::Paper,
        LoaderKind::Purpur,
        LoaderKind::Folia,
        LoaderKind::Leaves,
    ] {
        let root = tempfile::tempdir().unwrap();
        let metadata = MinecraftServerMetadata {
            version: SERVER_METADATA_VERSION,
            minecraft_version: "1.21.4".into(),
            loader: ServerLoader::Known {
                kind,
                version: "212".into(),
            },
        };
        let created = MinecraftServer::create(root.path(), metadata).unwrap();
        assert!(created.mods().is_none());
        assert!(created.mod_loader().is_none());
        assert!(created.plugin_loader().is_some());
        assert!(!root.path().join("mods").exists());

        let loaded = MinecraftServer::load(root.path()).unwrap();
        assert!(loaded.mods().is_none());
        assert!(loaded.mod_loader().is_none());
        assert!(loaded.plugin_loader().is_some());
        assert!(!root.path().join("mods").exists());
    }
}
