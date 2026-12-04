//! Directory graph construction across file status, cache and worker boundaries.

use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::Path,
    sync::{Arc, Condvar, Mutex},
    time::Duration,
};

use anyhow::Result;
use mcpm_exec::error::ErrorReport;
use mcpm_lib::local::{
    cache::{
        CacheLinkPreference,
        mods::{MetadataRefresh, ModsCacheDir, ModsCacheSelection},
    },
    mcmod::{
        ModDirectory, ModEntry, ModMeta,
        dependency::graph::{
            DependencyGraph,
            build::{self, BuildOptions},
            candidate::DependencyCandidate,
            identifier::DependencyIdentifier,
            storage,
        },
    },
    modloader::{BUILTIN_LOADERS, LoaderId, ModLoader, ModLoaderMeta},
    runtime::RuntimeEnvironment,
};
use serde_json::{Value, json};

type Loaders = HashMap<LoaderId, ModLoaderMeta>;

#[derive(Debug, Default)]
struct Calls {
    filenames: Vec<String>,
    active: usize,
    peak: usize,
}

#[derive(Debug, Default)]
struct CountingLoader {
    calls: Mutex<Calls>,
    overlap: Condvar,
    wait_for_overlap: bool,
}

impl ModLoader for CountingLoader {
    fn metadata(&self) -> &ModLoaderMeta {
        &BUILTIN_LOADERS["fabric"]
    }

    fn try_identify(&self, entry: &ModEntry) -> Result<Option<ModMeta>> {
        let mut calls = self.calls.lock().unwrap();
        calls.filenames.push(entry.filename().into());
        calls.active += 1;
        calls.peak = calls.peak.max(calls.active);
        self.overlap.notify_all();
        let mut timed_out = false;
        if self.wait_for_overlap && calls.peak == 1 {
            // Hold the first inspection until another worker enters, with a bounded wait.
            let (guard, timeout) = self
                .overlap
                .wait_timeout_while(calls, Duration::from_secs(3), |calls| calls.peak < 2)
                .unwrap();
            calls = guard;
            timed_out = timeout.timed_out();
        }
        if timed_out {
            calls.active -= 1;
            drop(calls);
            panic!("parallel inspections did not overlap");
        }
        drop(calls);
        let result = self.metadata().instance().try_identify(entry);
        self.calls.lock().unwrap().active -= 1;
        result
    }
}

fn loaders(wait_for_overlap: bool) -> (Loaders, Arc<CountingLoader>) {
    let probe = Arc::new(CountingLoader {
        wait_for_overlap,
        ..Default::default()
    });
    let fabric = ModLoaderMeta::new("fabric".into(), "Fabric".into(), probe.clone());
    ([(fabric.id().clone(), fabric)].into(), probe)
}

fn jar(path: &Path, manifest: Option<Value>) -> Result<()> {
    let mut zip = zip::ZipWriter::new(fs::File::create(path)?);
    if let Some(manifest) = manifest {
        zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())?;
        zip.write_all(&serde_json::to_vec(&manifest)?)?;
    }
    zip.finish()?;
    Ok(())
}

fn fixture(dir: &Path) -> Result<()> {
    for (filename, id, version, deps) in [
        ("a-1.0.jar.disabled", "a", "1.0", json!({})),
        ("a-2.0.jar", "a", "2.0", json!({"lib":"*"})),
        ("lib.jar.disabled", "lib", "1", json!({})),
    ] {
        jar(
            &dir.join(filename),
            Some(json!({"schemaVersion":1,"id":id,"version":version,"depends":deps})),
        )?;
    }
    fs::write(dir.join("broken.jar.disabled"), b"bad zip")?;
    Ok(())
}

fn versions<'a>(graph: &'a DependencyGraph, id: &str) -> Vec<&'a str> {
    graph
        .node(&DependencyIdentifier::new(
            &BUILTIN_LOADERS["fabric"],
            id.into(),
        ))
        .unwrap()
        .candidates()
        .iter()
        .map(|c| match c.as_ref() {
            DependencyCandidate::PrimaryMod(c) => c.modinfo.version.as_str(),
            other => panic!("unexpected candidate {other:?}"),
        })
        .collect()
}

fn scan(
    directory: &ModDirectory,
    loaders: &Loaders,
    options: &BuildOptions<'_>,
    total: usize,
) -> Result<(DependencyGraph, Vec<ErrorReport>)> {
    let mut progress = Vec::new();
    let mut errors = Vec::new();
    let graph = build::build_with_progress(
        directory,
        loaders,
        options,
        |error| errors.push(ErrorReport::capture(&error)),
        |n, total| {
            progress.push((n, total));
            Ok(())
        },
        || Ok(()),
    )?;
    assert_eq!(
        progress,
        (0..=total).map(|n| (n, total)).collect::<Vec<_>>()
    );
    Ok((graph, errors))
}

#[test]
fn disabled_files_only_contribute_when_requested() -> Result<()> {
    let root = tempfile::tempdir()?;
    fixture(root.path())?;
    let dir = ModDirectory::new(root.path().into())?;
    let env = RuntimeEnvironment::new().with_mods_cache(None);
    let options = BuildOptions::new(&env);
    let (loaders, probe) = loaders(false);
    let (graph, errors) = scan(&dir, &loaders, &options, 1)?;
    assert_eq!(versions(&graph, "a"), ["2.0"]);
    assert!(versions(&graph, "lib").is_empty());
    assert!(graph.identification_failures().is_empty());
    assert!(errors.is_empty());
    assert_eq!(probe.calls.lock().unwrap().filenames, ["a-2.0.jar"]);

    let (graph, errors) = scan(&dir, &loaders, &options.with_include_disabled(true), 4)?;
    assert_eq!(versions(&graph, "a"), ["1.0", "2.0"]);
    assert_eq!(versions(&graph, "lib"), ["1"]);
    let [failure] = graph.identification_failures() else {
        panic!("expected one skipped archive")
    };
    assert_eq!(failure.path, root.path().join("broken.jar.disabled"));
    assert_eq!(errors.as_slice(), std::slice::from_ref(&failure.error));
    Ok(())
}

#[test]
fn recognized_and_unrecognized_cache_hits_bypass_inspection_without_importing_misses() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let mods = root.path().join("mods");
    fs::create_dir(&mods)?;
    let dir = ModDirectory::new(mods.clone())?;
    let cache = ModsCacheDir::initialize(root.path().join("cache"))?;
    let (loaders, probe) = loaders(false);
    let mut saved = Vec::new();
    for (filename, manifest) in [
        (
            "cached.jar",
            Some(json!({"schemaVersion":1,"id":"cached","version":"1"})),
        ),
        ("plain.jar", None),
    ] {
        let source = root.path().join(filename);
        jar(&source, manifest)?;
        let key = cache.import(&source, CacheLinkPreference::Copy)?;
        let digest = cache.refresh_metadata(key, &loaders, MetadataRefresh::Force)?;
        cache.export_file(&key, &mods.join(filename), CacheLinkPreference::HardLink)?;
        saved.push((
            digest.digest_path().to_owned(),
            fs::read(digest.digest_path())?,
        ));
    }
    probe.calls.lock().unwrap().filenames.clear();
    let uncached = mods.join("uncached.jar");
    jar(
        &uncached,
        Some(json!({"schemaVersion":1,"id":"uncached","version":"2"})),
    )?;
    assert!(cache.find_metadata(&uncached)?.is_none());
    let env = RuntimeEnvironment::new().with_mods_cache(Some(ModsCacheSelection::Directory {
        path: cache.path().into(),
    }));
    let (graph, errors) = scan(&dir, &loaders, &BuildOptions::new(&env), 3)?;
    assert!(errors.is_empty());
    assert_eq!(versions(&graph, "cached"), ["1"]);
    assert_eq!(versions(&graph, "uncached"), ["2"]);
    assert_eq!(graph.nodes().count(), 2);
    assert_eq!(probe.calls.lock().unwrap().filenames, ["uncached.jar"]);
    assert!(cache.find_metadata(&uncached)?.is_none());
    assert_eq!(cache.scan()?.len(), 2);
    for (path, bytes) in saved {
        assert_eq!(fs::read(path)?, bytes);
    }
    Ok(())
}

#[test]
fn invalid_cache_fails_before_progress_with_only_disabled_files() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(root.path().join("broken.jar.disabled"), b"bad zip")?;
    let path = root.path().join("uninitialized");
    fs::create_dir(&path)?;
    let env =
        RuntimeEnvironment::new().with_mods_cache(Some(ModsCacheSelection::Directory { path }));
    let expected = env.mods_cache().unwrap_err();
    let error = build::build_with_progress(
        &ModDirectory::new(root.path().into())?,
        &BUILTIN_LOADERS,
        &BuildOptions::new(&env),
        |_| panic!("unexpected diagnostic"),
        |_, _| panic!("unexpected progress"),
        || Ok(()),
    )
    .unwrap_err();
    assert_eq!(format!("{error:#}"), format!("{expected:#}"));
    Ok(())
}

#[test]
fn overlapping_inspections_preserve_snapshot_and_failure_order() -> Result<()> {
    let root = tempfile::tempdir()?;
    fixture(root.path())?;
    for n in 3..12 {
        jar(
            &root.path().join(format!("a-{n}.jar")),
            Some(json!({"schemaVersion":1,"id":"a","version":n.to_string()})),
        )?;
    }
    fs::write(root.path().join("bad.jar"), b"bad zip")?;
    fs::write(root.path().join("worse.jar"), b"bad zip")?;
    let env = RuntimeEnvironment::new().with_mods_cache(None);
    let dir = ModDirectory::new(root.path().into())?;
    let run = |workers| -> Result<_> {
        let (mut loaders, probe) = loaders(workers > 1);
        loaders.insert("forge".into(), BUILTIN_LOADERS["forge"].clone());
        let options = BuildOptions::new(&env).with_parallelism(workers);
        let (graph, errors) = scan(&dir, &loaders, &options, 12)?;
        let peak = probe.calls.lock().unwrap().peak;
        if workers == 1 {
            assert_eq!(peak, 1);
        } else {
            assert!((2..=workers).contains(&peak));
        }
        let failures = graph.identification_failures();
        assert_eq!(errors.len(), 4);
        let order: Vec<_> = failures
            .iter()
            .map(|f| {
                (
                    f.path.file_name().unwrap().to_str().unwrap(),
                    f.loader.as_str(),
                )
            })
            .collect();
        assert_eq!(
            order,
            [
                ("bad.jar", "fabric"),
                ("bad.jar", "forge"),
                ("worse.jar", "fabric"),
                ("worse.jar", "forge")
            ]
        );
        let mut bytes = Vec::new();
        storage::write_json(&graph, &mut bytes)?;
        Ok(bytes)
    };
    assert_eq!(run(1)?, run(4)?);
    Ok(())
}
