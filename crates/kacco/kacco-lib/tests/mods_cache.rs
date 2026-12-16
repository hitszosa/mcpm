//! Mod metadata cache state transitions, nested snapshots, and unrecognized caching.

use std::{
    fs,
    io::{Cursor, Write},
};

use kacco_lib::local::cache::CacheLinkPreference;
use kacco_lib::local::cache::VerificationMode;
use kacco_lib::local::cache::mods::CacheStatus;
use kacco_lib::local::cache::mods::CacheUnavailableReason;
use kacco_lib::local::cache::mods::MetadataRefresh;
use kacco_lib::local::cache::mods::ModsCacheDir;
use kacco_lib::local::cache::mods::meta::CachedIdentification;
use kacco_lib::local::modloader::ModLoaderKind;
use serde_json::{Value, json};

#[test]
fn status_distinguishes_orphaned_halves_invalid_versions_and_same_size_corruption() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("input");
    let bytes = archive(&[]);
    fs::write(&source, &bytes).unwrap();
    let cache = ModsCacheDir::initialize(root.path().join("cache")).unwrap();
    let access = &cache;
    let id = access
        .import(&source, kacco_lib::local::cache::CacheLinkPreference::Copy)
        .unwrap();
    let entry = access
        .refresh_metadata(id, &selected(&["forge"]), MetadataRefresh::Force)
        .unwrap();
    let descriptor = fs::read(entry.digest_path()).unwrap();
    fs::remove_file(entry.digest_path()).unwrap();
    assert_eq!(
        access.mod_metadata(id).status(),
        &CacheStatus::Unavailable(CacheUnavailableReason::MissingDigest)
    );
    assert_eq!(access.list_metadata().unwrap()[0].id(), id);
    for invalid in [
        b"bad json".to_vec(),
        {
            let mut value: Value = serde_json::from_slice(&descriptor).unwrap();
            value["version"] = 999.into();
            serde_json::to_vec(&value).unwrap()
        },
        {
            let mut value: Value = serde_json::from_slice(&descriptor).unwrap();
            value.as_object_mut().unwrap().remove("sha256");
            serde_json::to_vec(&value).unwrap()
        },
        {
            let mut value: Value = serde_json::from_slice(&descriptor).unwrap();
            value["loaders"] = json!({});
            serde_json::to_vec(&value).unwrap()
        },
    ] {
        fs::write(entry.digest_path(), invalid).unwrap();
        assert_eq!(
            access.mod_metadata(id).status(),
            &CacheStatus::Unavailable(CacheUnavailableReason::InvalidData)
        );
    }
    fs::write(entry.digest_path(), &descriptor).unwrap();
    // Replace the name rather than writing through a protected file handle.
    fs::remove_file(entry.data_path()).unwrap();
    assert_eq!(
        access.mod_metadata(id).status(),
        &CacheStatus::Unavailable(CacheUnavailableReason::InvalidData)
    );
    fs::write(entry.data_path(), vec![b'b'; bytes.len()]).unwrap();
    assert_eq!(
        access.verify_metadata(id, VerificationMode::Structure),
        CacheStatus::Available
    );
    assert_eq!(
        access.verify_metadata(id, VerificationMode::Content),
        CacheStatus::Unavailable(CacheUnavailableReason::InvalidData)
    );
    assert!(access.remove(&(id)).unwrap());
    assert_eq!(access.mod_metadata(id).status(), &CacheStatus::NotFound);
}

#[test]
fn nested_metadata_roundtrips_and_loader_updates_publish_all_or_nothing() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("mods.jar");
    let child = archive(&[(
        "fabric.mod.json",
        json!({"schemaVersion":1,"id":"child","version":"2","name":"Child"})
            .to_string()
            .into_bytes(),
    )]);
    let outer = archive(&[("fabric.mod.json", json!({"schemaVersion":1,"id":"outer","version":"1","jars":[{"file":"META-INF/jars/child.jar"}],"depends":{"minecraft":">=1.20"}}).to_string().into_bytes()),
        ("META-INF/jars/child.jar", child)]);
    fs::write(&source, outer).unwrap();
    let cache = ModsCacheDir::initialize(root.path().join("cache")).unwrap();
    let access = &cache;
    let id = access
        .import(&source, kacco_lib::local::cache::CacheLinkPreference::Copy)
        .unwrap();
    let fabric = selected(&["fabric"]);
    let entry = access
        .refresh_metadata(id, &fabric, MetadataRefresh::Force)
        .unwrap();
    let CachedIdentification::Recognized(snapshot) =
        entry.digest().unwrap().identification("fabric")
    else {
        panic!("expected recognized Fabric metadata");
    };
    let restored = snapshot.to_mod_meta().unwrap();
    assert_eq!(restored.nested[0].meta.mods[0].modid, "child");
    assert!(!restored.mods[0].dependencies.is_empty());
    let mut bad_snapshot = snapshot.clone();
    bad_snapshot.loader = "unknown-loader".into();
    assert!(bad_snapshot.to_mod_meta().is_err());

    // Failing refresh on a malformed Forge descriptor keeps existing cached metadata intact.
    let broken_source = root.path().join("broken.jar");
    fs::write(
        &broken_source,
        archive(&[
            (
                "fabric.mod.json",
                json!({"schemaVersion":1,"id":"ok","version":"1"})
                    .to_string()
                    .into_bytes(),
            ),
            ("META-INF/mods.toml", b"not valid toml = [".to_vec()),
        ]),
    )
    .unwrap();
    let broken_id = access
        .import(&broken_source, CacheLinkPreference::Copy)
        .unwrap();
    let broken_entry = access
        .refresh_metadata(broken_id, &fabric, MetadataRefresh::Force)
        .unwrap();
    let original = fs::read(broken_entry.digest_path()).unwrap();
    assert!(
        access
            .refresh_metadata(
                broken_id,
                &selected(&["forge"]),
                MetadataRefresh::Force
            )
            .is_err()
    );
    assert_eq!(fs::read(broken_entry.digest_path()).unwrap(), original);

    let entry = access
        .refresh_metadata(id, &selected(&["forge"]), MetadataRefresh::Force)
        .unwrap();
    assert!(matches!(
        entry.digest().unwrap().identification("forge"),
        CachedIdentification::Unrecognized
    ));
    assert!(matches!(
        entry.digest().unwrap().identification("fabric"),
        CachedIdentification::Recognized(_)
    ));
    // A parser-version change invalidates previous results, not the stored bytes.
    let mut outdated: Value =
        serde_json::from_slice(&fs::read(entry.digest_path()).unwrap()).unwrap();
    outdated["metadata_version"] = 0.into();
    fs::write(entry.digest_path(), serde_json::to_vec(&outdated).unwrap()).unwrap();
    assert_eq!(
        access.mod_metadata(id).status(),
        &CacheStatus::Unavailable(CacheUnavailableReason::InvalidData)
    );
    let fresh = access
        .refresh_metadata(id, &fabric, MetadataRefresh::MissingOrOutdated)
        .unwrap();
    assert_eq!(fresh.status(), &CacheStatus::Available);
    assert_eq!(fresh.digest().unwrap().identifications().len(), 1);
}

#[test]
fn unrecognized_is_a_cached_result_not_a_missing_digest() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("input.jar");
    fs::write(&source, archive(&[])).unwrap();
    let cache = ModsCacheDir::initialize(root.path().join("cache")).unwrap();
    let writer = &cache;
    let id = writer
        .import(&source, kacco_lib::local::cache::CacheLinkPreference::Copy)
        .unwrap();
    let missing = writer.mod_metadata(id);
    assert_eq!(
        missing.status(),
        &CacheStatus::Unavailable(CacheUnavailableReason::MissingDigest)
    );
    // No result is invented when no loaders are selected.
    writer
        .refresh_metadata(id, &[], MetadataRefresh::Force)
        .unwrap();
    assert!(!missing.digest_path().exists());
    writer
        .export_file(
            &(id),
            &root.path().join("without-digest.jar"),
            CacheLinkPreference::Copy,
        )
        .unwrap();
    let loaders = selected(&["forge"]);
    let recognized = writer
        .refresh_metadata(id, &loaders, MetadataRefresh::MissingOrOutdated)
        .unwrap();
    assert_eq!(recognized.status(), &CacheStatus::Available);
    assert!(matches!(
        recognized.digest().unwrap().identification("forge"),
        CachedIdentification::Unrecognized
    ));
    let digest_bytes = fs::read(recognized.digest_path()).unwrap();
    writer
        .refresh_metadata(id, &loaders, MetadataRefresh::MissingOrOutdated)
        .unwrap();
    assert_eq!(fs::read(recognized.digest_path()).unwrap(), digest_bytes);
    writer
        .refresh_metadata(id, &loaders, MetadataRefresh::Force)
        .unwrap();
    assert_eq!(
        writer.verify_metadata(id, VerificationMode::Content),
        CacheStatus::Available
    );
    fs::remove_file(recognized.digest_path()).unwrap();
    assert_eq!(
        writer.mod_metadata(id).status(),
        &CacheStatus::Unavailable(CacheUnavailableReason::MissingDigest)
    );
    writer
        .refresh_metadata(id, &loaders, MetadataRefresh::MissingOrOutdated)
        .unwrap();
    assert_eq!(writer.mod_metadata(id).status(), &CacheStatus::Available);
}

fn archive(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn selected(ids: &[&str]) -> Vec<ModLoaderKind> {
    ids.iter().map(|id| id.parse().unwrap()).collect()
}
