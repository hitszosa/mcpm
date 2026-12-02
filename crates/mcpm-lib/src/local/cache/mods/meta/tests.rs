//! Metadata refresh integrity under disk tampering and concurrent publication.

use std::{
    collections::HashMap,
    fs,
    io::{Cursor, Write},
    sync::{Arc, Barrier},
};

use super::{CachedIdentification, MOD_METADATA_VERSION, MetadataRefresh};
use crate::local::{
    cache::{
        CacheLinkPreference,
        mods::{CacheStatus, CacheUnavailableReason, ModsCacheDir},
    },
    modloader::BUILTIN_LOADERS,
};

#[test]
fn metadata_refresh_rejects_tampered_or_missing_cache_content_without_clobbering_digest() {
    let root = tempfile::tempdir().unwrap();
    let bytes = archive(&[]);
    let source = root.path().join("mod.jar");
    fs::write(&source, &bytes).unwrap();
    let cache = ModsCacheDir::initialize(root.path().join("cache")).unwrap();
    let id = cache.import(&source, CacheLinkPreference::Copy).unwrap();
    let forge: HashMap<_, _> = [("forge".into(), BUILTIN_LOADERS.get("forge").unwrap().clone())]
        .into_iter()
        .collect();
    let entry = cache
        .refresh_metadata(id, &forge, MetadataRefresh::Force)
        .unwrap();
    let original = fs::read(entry.digest_path()).unwrap();

    // Same-size corruption of cached content must fail refresh and keep the prior digest intact.
    fs::remove_file(entry.data_path()).unwrap();
    fs::write(entry.data_path(), vec![b'x'; bytes.len()]).unwrap();
    assert!(
        cache
            .refresh_metadata(id, &forge, MetadataRefresh::Force)
            .is_err()
    );
    assert_eq!(fs::read(entry.digest_path()).unwrap(), original);

    // Removing the cache object prevents publishing new metadata.
    cache.remove(&id).unwrap();
    assert!(
        cache
            .refresh_metadata(id, &forge, MetadataRefresh::Force)
            .is_err()
    );
    assert!(!entry.digest_path().exists());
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

#[test]
fn concurrent_metadata_publications_are_complete_valid_snapshots() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("empty.jar");
    fs::write(&source, archive(&[])).unwrap();
    let cache = ModsCacheDir::initialize(root.path().join("cache")).unwrap();
    let id = cache.import(&source, CacheLinkPreference::Copy).unwrap();
    let barrier = Arc::new(Barrier::new(4));
    let path = cache.path().to_owned();
    std::thread::scope(|scope| {
        for loader in ["fabric", "forge", "neoforge"] {
            let barrier = barrier.clone();
            let path = path.clone();
            scope.spawn(move || {
                let cache = ModsCacheDir::new(path).unwrap();
                let selected = [(loader.into(), BUILTIN_LOADERS.get(loader).unwrap().clone())]
                    .into_iter()
                    .collect();
                barrier.wait();
                for _ in 0..25 {
                    cache
                        .refresh_metadata(id, &selected, MetadataRefresh::Force)
                        .unwrap();
                }
            });
        }
        barrier.wait();
        for _ in 0..100 {
            let entry = cache.mod_metadata(id);
            match entry.status() {
                CacheStatus::Unavailable(CacheUnavailableReason::MissingDigest) => {}
                CacheStatus::Available => {
                    let digest = entry.digest().unwrap();
                    assert_eq!(digest.metadata_version(), MOD_METADATA_VERSION);
                    assert!(digest.valid_metadata());
                    assert_eq!(digest.blake3, id);
                    assert!(
                        digest.identifications().all(|(_, result)| matches!(
                            result,
                            CachedIdentification::Unrecognized
                        ))
                    );
                }
                status => panic!("observed torn/invalid metadata: {status:?}"),
            }
        }
    });
    let entry = cache.mod_metadata(id);
    assert_eq!(entry.status(), &CacheStatus::Available);
    // We deliberately do not require the union of all three writers' results.
}
