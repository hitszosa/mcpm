//! Cache-aware opening: loader bypass, partial results, stale identities and directory ownership.

use std::{
    fs,
    io::{Cursor, Write},
    path::Path,
};

use kacco_lib::local::cache::CacheLinkPreference;
use kacco_lib::local::cache::mods::MetadataRefresh;
use kacco_lib::local::cache::mods::ModsCacheDir;
use kacco_lib::local::cache::mods::ModsCacheSelection;
use kacco_lib::local::mcmod;
use kacco_lib::local::mcmod::IdentificationErrorAction;
use kacco_lib::local::mcmod::LoaderCacheMissReason;
use kacco_lib::local::mcmod::LoaderCacheUsage;
use kacco_lib::local::mcmod::ModEntry;
use kacco_lib::local::mcmod::ModOpenCacheReport;
use kacco_lib::local::modloader::ModLoaderKind;
use kacco_lib::local::runtime::RuntimeEnvironment;

const LOADERS: [ModLoaderKind; 2] = [ModLoaderKind::Fabric, ModLoaderKind::Forge];

fn fixture(root: &Path) -> (ModsCacheDir, std::path::PathBuf) {
    let cache = ModsCacheDir::initialize(root.join("cache")).unwrap();
    let source = root.join("example.jar");
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    archive
        .start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    archive
        .write_all(br#"{"schemaVersion":1,"id":"example","version":"1"}"#)
        .unwrap();
    fs::write(&source, archive.finish().unwrap().into_inner()).unwrap();
    (cache, source)
}

fn context(cache: &ModsCacheDir) -> RuntimeEnvironment {
    RuntimeEnvironment::new().with_mods_cache(Some(ModsCacheSelection::Directory {
        path: cache.path().to_owned(),
    }))
}

fn open(path: &Path, loaders: &[ModLoaderKind], context: &RuntimeEnvironment) -> mcmod::ModOpenReport {
    mcmod::open(
        ModEntry::new(path.to_owned()).unwrap(),
        loaders,
        context,
        |_, _, _, _| IdentificationErrorAction::Abort,
    )
    .unwrap()
}

#[test]
fn recognized_and_null_results_bypass_loaders_and_preserve_input_identity() {
    let root = tempfile::tempdir().unwrap();
    let (cache, source) = fixture(root.path());
    let writer = &cache;
    let id = writer
        .import(&source, CacheLinkPreference::Copy)
        .unwrap();
    writer
        .refresh_metadata(id, &LOADERS, MetadataRefresh::Force)
        .unwrap();
    let linked = root.path().join("renamed.jar.disabled");
    writer
        .export_file(&id, &linked, CacheLinkPreference::HardLink)
        .unwrap();
    let context = context(&cache);
    let report = open(&linked, &LOADERS, &context);
    assert_eq!(report.cache.reuse(), mcmod::ModCacheReuse::Full);
    assert_eq!(report.file.entry.path(), linked);
    assert!(matches!(
        report.file.entry.status(),
        mcmod::ModStatus::Disabled
    ));
    assert_eq!(report.file.metadata.len(), 1);
    assert_eq!(report.file.metadata[0].mods[0].modid, "example");
    match report.cache {
        ModOpenCacheReport::Matched {
            id: matched,
            loaders,
            ..
        } => {
            assert_eq!(matched, id);
            assert_eq!(loaders[&ModLoaderKind::Fabric], LoaderCacheUsage::Recognized);
            assert_eq!(loaders[&ModLoaderKind::Forge], LoaderCacheUsage::Unrecognized);
        }
        other => panic!("unexpected report: {other:?}"),
    }
    // Direct .dat paths also match, while preserving the separately supplied name.
    let data = cache.mod_metadata(id).data_path().to_owned();
    let entry = ModEntry::from_parts(data, mcmod::ModEntryName::new("cache.jar").unwrap());
    let direct = mcmod::open(entry, &LOADERS, &context, |_, _, _, _| {
        IdentificationErrorAction::Abort
    })
    .unwrap();
    assert!(
        matches!(direct.cache, ModOpenCacheReport::Matched { id: matched, .. } if matched == id)
    );
}

#[test]
fn missing_loader_is_identified_but_cached_null_is_not() {
    let root = tempfile::tempdir().unwrap();
    let (cache, source) = fixture(root.path());
    let writer = &cache;
    let id = writer
        .import(&source, CacheLinkPreference::Copy)
        .unwrap();
    let entry = writer
        .refresh_metadata(id, &[ModLoaderKind::Forge], MetadataRefresh::Force)
        .unwrap();
    let saved = fs::read(entry.digest_path()).unwrap();
    let linked = root.path().join("linked.jar");
    writer
        .export_file(&id, &linked, CacheLinkPreference::HardLink)
        .unwrap();
    let report = open(&linked, &LOADERS, &context(&cache));
    assert_eq!(report.cache.reuse(), mcmod::ModCacheReuse::Partial);
    assert_eq!(report.file.metadata.len(), 1);
    match report.cache {
        ModOpenCacheReport::Matched { loaders, .. } => {
            assert_eq!(
                loaders[&ModLoaderKind::Fabric],
                LoaderCacheUsage::Miss(LoaderCacheMissReason::Missing)
            );
            assert_eq!(loaders[&ModLoaderKind::Forge], LoaderCacheUsage::Unrecognized);
        }
        other => panic!("unexpected report: {other:?}"),
    }
    assert_eq!(fs::read(entry.digest_path()).unwrap(), saved);
    let repeated = open(&linked, &LOADERS, &context(&cache));
    assert_eq!(repeated.cache.reuse(), mcmod::ModCacheReuse::Partial);
}

#[test]
fn skipped_and_aborted_loader_errors_do_not_publish() {
    let root = tempfile::tempdir().unwrap();
    let cache = ModsCacheDir::initialize(root.path().join("cache")).unwrap();
    let source = root.path().join("broken_forge.jar");
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    archive
        .start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    archive
        .write_all(br#"{"schemaVersion":1,"id":"example","version":"1"}"#)
        .unwrap();
    archive
        .start_file("META-INF/mods.toml", zip::write::SimpleFileOptions::default())
        .unwrap();
    archive.write_all(b"invalid = [").unwrap();
    fs::write(&source, archive.finish().unwrap().into_inner()).unwrap();

    let context = context(&cache);
    assert!(
        mcmod::open(
            ModEntry::new(source.clone()).unwrap(),
            &LOADERS,
            &context,
            |_, _, _, _| IdentificationErrorAction::Abort
        )
        .is_err()
    );
    assert!(cache.list_metadata().unwrap().is_empty());
    let report = mcmod::open(
        ModEntry::new(source).unwrap(),
        &LOADERS,
        &context,
        |_, _, _, _| IdentificationErrorAction::Skip,
    )
    .unwrap();
    assert_eq!(report.file.metadata[0].mods[0].modid, "example");
    assert!(cache.list_metadata().unwrap().is_empty());
}

#[test]
fn independent_copies_reuse_content_without_becoming_hard_links() {
    let root = tempfile::tempdir().unwrap();
    let (cache, source) = fixture(root.path());
    let writer = &cache;
    let id = writer
        .import(&source, CacheLinkPreference::Copy)
        .unwrap();
    writer
        .refresh_metadata(id, &LOADERS, MetadataRefresh::Force)
        .unwrap();
    let data = writer.mod_metadata(id).data_path().to_owned();
    let copy = root.path().join("copy.jar");
    fs::copy(&source, &copy).unwrap();
    let copy_identity = kacco_lib::local::files::FileIdentity::read(&copy).unwrap();
    assert_ne!(
        copy_identity,
        kacco_lib::local::files::FileIdentity::read(&data).unwrap()
    );
    let context = context(&cache);
    let report = open(&copy, &LOADERS, &context);
    assert_eq!(report.cache.reuse(), mcmod::ModCacheReuse::Full);
    assert_eq!(
        kacco_lib::local::files::FileIdentity::read(&copy).unwrap(),
        copy_identity
    );
    cache.remove(&id).unwrap();
    let report = open(&copy, &LOADERS, &context);
    assert!(matches!(report.cache, ModOpenCacheReport::Miss { .. }));
    assert!(cache.list_metadata().unwrap().is_empty());
}

#[test]
fn missing_and_corrupt_digests_are_not_written_by_open() {
    let root = tempfile::tempdir().unwrap();
    let (cache, source) = fixture(root.path());
    let writer = &cache;
    let id = writer
        .import(&source, CacheLinkPreference::Copy)
        .unwrap();
    let entry = writer.mod_metadata(id);
    let linked = root.path().join("linked.jar");
    writer
        .export_file(&id, &linked, CacheLinkPreference::HardLink)
        .unwrap();
    let context = context(&cache);
    for corrupt in [None, Some(b"invalid JSON".as_slice())] {
        if let Some(bytes) = corrupt {
            fs::write(entry.digest_path(), bytes).unwrap();
        }
        let report = open(&linked, &LOADERS, &context);
        assert_eq!(report.file.metadata[0].mods[0].modid, "example");
        match report.cache {
            ModOpenCacheReport::Matched { loaders, .. } => {
                assert_eq!(
                    loaders[&ModLoaderKind::Fabric],
                    LoaderCacheUsage::Miss(LoaderCacheMissReason::Unavailable)
                );
            }
            other => panic!("unexpected report: {other:?}"),
        }
        if let Some(bytes) = corrupt {
            assert_eq!(fs::read(entry.digest_path()).unwrap(), bytes);
        } else {
            assert!(!entry.digest_path().exists());
        }
    }
}

#[test]
fn unusable_cached_content_falls_back_to_loader_and_source_identification() {
    for kind in ["directory", "corrupt", "symlink"] {
        #[cfg(not(unix))]
        if kind == "symlink" {
            continue;
        }
        let root = tempfile::tempdir().unwrap();
        let (cache, source) = fixture(root.path());
        let key = cache.import(&source, CacheLinkPreference::Copy).unwrap();
        cache
            .refresh_metadata(key, &LOADERS, MetadataRefresh::Force)
            .unwrap();
        let stored = cache.content_path(&key);
        fs::remove_file(&stored).unwrap();
        match kind {
            "directory" => fs::create_dir(&stored).unwrap(),
            "corrupt" => fs::write(
                &stored,
                vec![0; fs::metadata(&source).unwrap().len() as usize],
            )
            .unwrap(),
            _ => {
                #[cfg(unix)]
                std::os::unix::fs::symlink(&source, &stored).unwrap();
            }
        }
        let report = open(&source, &LOADERS, &context(&cache));
        assert_eq!(report.file.metadata[0].mods[0].modid, "example");
        assert_eq!(report.cache.reuse(), mcmod::ModCacheReuse::None);
        let source_snapshot = cache.find_ident_info(&source).unwrap().unwrap();
        assert!(matches!(
            source_snapshot.status(),
            kacco_lib::local::cache::mods::CacheStatus::Unavailable(_)
        ));
        assert_eq!(source_snapshot.matches().count(), 0);
    }
    let root = tempfile::tempdir().unwrap();
    let cache = ModsCacheDir::initialize(root.path().join("cache")).unwrap();
    // Errors in the actual input must remain errors rather than cache misses.
    assert!(
        cache
            .find_metadata(&root.path().join("missing.jar"))
            .is_err()
    );
}
