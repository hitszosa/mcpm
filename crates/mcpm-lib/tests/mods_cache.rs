//! Mod metadata cache state transitions, nested snapshots, and unrecognized caching.

use std::{
    collections::HashMap,
    fs,
    io::{Cursor, Write},
    sync::{
        Arc, LazyLock,
        atomic::{AtomicUsize, Ordering},
    },
};

use mcpm_lib::local::cache::CacheLinkPreference;
use mcpm_lib::local::cache::VerificationMode;
use mcpm_lib::local::cache::mods::CacheStatus;
use mcpm_lib::local::cache::mods::CacheUnavailableReason;
use mcpm_lib::local::cache::mods::MetadataRefresh;
use mcpm_lib::local::cache::mods::ModsCacheDir;
use mcpm_lib::local::cache::mods::meta::CachedIdentification;
use mcpm_lib::local::mcmod::ModEntry;
use mcpm_lib::local::mcmod::ModMeta;
use mcpm_lib::local::modloader::BUILTIN_LOADERS;
use mcpm_lib::local::modloader::LoaderId;
use mcpm_lib::local::modloader::ModLoader;
use mcpm_lib::local::modloader::ModLoaderMeta;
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
        .import(&source, mcpm_lib::local::cache::CacheLinkPreference::Copy)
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
        .import(&source, mcpm_lib::local::cache::CacheLinkPreference::Copy)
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
    let restored = snapshot.to_mod_meta(&fabric).unwrap();
    assert_eq!(restored.nested[0].meta.mods[0].modid, "child");
    assert!(!restored.mods[0].dependencies.is_empty());
    assert!(snapshot.to_mod_meta(&HashMap::new()).is_err());
    let original = fs::read(entry.digest_path()).unwrap();
    let mut failing = selected(&["forge"]);
    failing.insert(FAILURE.id().clone(), FAILURE.clone());
    assert!(
        access
            .refresh_metadata(id, &failing, MetadataRefresh::Force)
            .is_err()
    );
    assert_eq!(fs::read(entry.digest_path()).unwrap(), original);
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
        .import(&source, mcpm_lib::local::cache::CacheLinkPreference::Copy)
        .unwrap();
    let missing = writer.mod_metadata(id);
    assert_eq!(
        missing.status(),
        &CacheStatus::Unavailable(CacheUnavailableReason::MissingDigest)
    );
    // No result is invented when no loaders are selected.
    writer
        .refresh_metadata(id, &HashMap::new(), MetadataRefresh::Force)
        .unwrap();
    assert!(!missing.digest_path().exists());
    writer
        .export_file(
            &(id),
            &root.path().join("without-digest.jar"),
            CacheLinkPreference::Copy,
        )
        .unwrap();
    let failing = [(FAILURE.id().clone(), FAILURE.clone())]
        .into_iter()
        .collect();
    assert!(
        writer
            .refresh_metadata(id, &failing, MetadataRefresh::Force)
            .is_err()
    );
    assert!(!missing.digest_path().exists());
    let loaders = [(UNRECOGNIZED.id().clone(), UNRECOGNIZED.clone())]
        .into_iter()
        .collect();
    let recognized = writer
        .refresh_metadata(id, &loaders, MetadataRefresh::MissingOrOutdated)
        .unwrap();
    assert_eq!(recognized.status(), &CacheStatus::Available);
    assert!(matches!(
        recognized.digest().unwrap().identification("unrecognized"),
        CachedIdentification::Unrecognized
    ));
    assert_eq!(UNRECOGNIZED_CALLS.load(Ordering::SeqCst), 1);
    writer
        .refresh_metadata(id, &loaders, MetadataRefresh::MissingOrOutdated)
        .unwrap();
    assert_eq!(UNRECOGNIZED_CALLS.load(Ordering::SeqCst), 1);
    writer
        .refresh_metadata(id, &loaders, MetadataRefresh::Force)
        .unwrap();
    assert_eq!(UNRECOGNIZED_CALLS.load(Ordering::SeqCst), 2);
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
    assert_eq!(UNRECOGNIZED_CALLS.load(Ordering::SeqCst), 3);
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

fn selected(ids: &[&str]) -> HashMap<LoaderId, ModLoaderMeta> {
    ids.iter()
        .map(|id| {
            let loader = BUILTIN_LOADERS.get(*id).unwrap();
            (loader.id().clone(), loader.clone())
        })
        .collect()
}

static FAILURE: LazyLock<ModLoaderMeta> = LazyLock::new(|| {
    ModLoaderMeta::new(
        "zz_failure".into(),
        "Failure".into(),
        Arc::new(FailingLoader),
    )
});

#[derive(Debug)]
struct FailingLoader;

impl ModLoader for FailingLoader {
    fn metadata(&self) -> &ModLoaderMeta {
        &FAILURE
    }
    fn try_identify(&self, _entry: &ModEntry) -> anyhow::Result<Option<ModMeta>> {
        anyhow::bail!("deliberate identification failure")
    }
}

static UNRECOGNIZED_CALLS: AtomicUsize = AtomicUsize::new(0);
static UNRECOGNIZED: LazyLock<ModLoaderMeta> = LazyLock::new(|| {
    ModLoaderMeta::new(
        "unrecognized".into(),
        "Unrecognized".into(),
        Arc::new(UnrecognizedLoader),
    )
});

#[derive(Debug)]
struct UnrecognizedLoader;

impl ModLoader for UnrecognizedLoader {
    fn metadata(&self) -> &ModLoaderMeta {
        &UNRECOGNIZED
    }
    fn try_identify(&self, _entry: &ModEntry) -> anyhow::Result<Option<ModMeta>> {
        UNRECOGNIZED_CALLS.fetch_add(1, Ordering::SeqCst);
        Ok(None)
    }
}
