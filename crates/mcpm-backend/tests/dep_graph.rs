//! Graph snapshots, diagnostics and read-only cache selection across the Host boundary.

use std::{fs, path::Path, sync::Arc};

use anyhow::{Context, Result};
use mcpm_backend::{
    config::{self, BackendConfig},
    operations::{
        self,
        mods::{
            dep_graph::{
                Build, BuildEvent, BuildInput, BuildOutput, CandidateState, FilterInput,
                ProblemKind, TreeLabel, ViewInput,
            },
            loading::ScopeInput,
        },
    },
};
use mcpm_exec::{messaging::Session, operation};
use mcpm_lib::local::{
    cache::{
        CacheLinkPreference,
        mods::{MetadataRefresh, ModsCacheDir, ModsCacheSelection},
    },
    mcmod::dependency::graph::{
        candidate::DependencyCandidate, identifier::DependencyIdentifier, storage,
    },
    modloader::ModLoaderKind,
};

async fn build(session: Option<&Session>, input: BuildInput) -> Result<BuildOutput> {
    let mut events = match session {
        Some(session) => operation::call::<Build>(session, &input).await?,
        None => operation::execute::<Build>(input).await?,
    };
    let mut finished = None;
    let mut diagnostics = Vec::new();
    while let Some(event) = events.next().await {
        match event? {
            BuildEvent::Finished(output) => finished = Some(output),
            BuildEvent::Diagnostic(error) => diagnostics.push(error),
            BuildEvent::Progress { .. } => {}
        }
    }
    let output = finished.context("missing Finished event")?;
    assert_eq!(diagnostics.len(), output.identification_failures);
    if !output.snapshot.is_empty() {
        let graph = storage::read_json(output.snapshot.as_slice())?;
        let mut actual: Vec<_> = diagnostics
            .iter()
            .map(|diagnostic| mcpm_exec::error::ErrorReport::capture(diagnostic.as_inner()))
            .collect();
        let mut expected: Vec<_> = graph
            .identification_failures()
            .iter()
            .map(|failure| failure.error.clone())
            .collect();
        // Diagnostics stream in worker completion order while snapshot failures are sorted by path.
        actual.sort_by_cached_key(|report| serde_json::to_string(report).unwrap());
        expected.sort_by_cached_key(|report| serde_json::to_string(report).unwrap());
        assert_eq!(actual, expected);
    }
    Ok(output)
}

#[tokio::test]
async fn directory_build_preserves_cache_results_problems_and_snapshot_over_session() -> Result<()>
{
    let root = tempfile::tempdir()?;
    fs::write(
        root.path().join("runtime.toml"),
        "version = 1\n[execution]\nparallelism = 4\n",
    )?;
    let config = BackendConfig::load_dir(root.path())?;
    // Each Session request runs in a fresh server task. Install its Host config in
    // this integration-test process and scope local operations to the same config.
    config::init(config.clone())?;
    let config = Arc::new(config);
    let (client, server) = tokio::io::duplex(1024);
    let mut server = Session::new(server);
    tokio::spawn(async move {
        operation::serve(&mut server, Arc::new(operations::registry().unwrap()))
            .await
            .unwrap();
    });
    let session = Session::new(client);

    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../mcpm/tests/fixtures/dependency-problems/mods");
    let mods = root.path().join("mods");
    fs::create_dir(&mods)?;
    let cache = ModsCacheDir::initialize(root.path().join("cache"))?;
    let key = cache.import(&fixtures.join("isolated.jar"), CacheLinkPreference::Copy)?;
    let digest = cache.refresh_metadata(key, ModLoaderKind::ALL, MetadataRefresh::Force)?;
    // A distinct cached version makes a silent fallback to live identification observable.
    let mut metadata: serde_json::Value = serde_json::from_slice(&fs::read(digest.digest_path())?)?;
    metadata["loaders"]["fabric"]["mods"][0]["version"] = "cached".into();
    let saved = serde_json::to_vec(&metadata)?;
    fs::write(digest.digest_path(), &saved)?;
    for filename in ["first.jar", "second.jar.disabled"] {
        cache.export_file(&key, &mods.join(filename), CacheLinkPreference::HardLink)?;
    }
    let uncached = mods.join("live.jar");
    fs::copy(fixtures.join("fabric_only.jar"), &uncached)?;
    fs::write(mods.join("broken.jar.disabled"), b"bad zip")?;
    let scope = ScopeInput::Directory {
        directory: mods.clone(),
        loaders: vec!["fabric".into()],
        cache: Some(ModsCacheSelection::Directory {
            path: cache.path().into(),
        }),
    };

    for include_disabled in [false, true] {
        let mut reference = None;
        for remote in [None, Some(&session)] {
            for parallelism in [Some(1), None] {
                let input = BuildInput {
                    scope: scope.clone(),
                    external: vec![],
                    include_disabled,
                    parallelism,
                    view: None,
                    include_snapshot: true,
                    include_problems: true,
                };
                let output = config::scope(config.clone(), build(remote, input)).await?;
                let graph = storage::read_json(output.snapshot.as_slice())?;
                let node = |id: &str| {
                    graph
                        .node(&DependencyIdentifier::from_parts(
                            ModLoaderKind::Fabric,
                            id.into(),
                        ))
                        .unwrap()
                };
                let candidates = node("isolated").candidates();
                assert_eq!(candidates.len(), if include_disabled { 2 } else { 1 });
                assert!(candidates.iter().all(|c| {
                    matches!(
                        c.as_ref(),
                        DependencyCandidate::PrimaryMod(c) if c.modinfo.version == "cached"
                    )
                }));
                assert_eq!(node("fabric_only").candidates().len(), 1);
                assert_eq!(
                    output.identification_failures,
                    usize::from(include_disabled)
                );
                if include_disabled {
                    assert_eq!(
                        graph.identification_failures()[0].path,
                        mods.join("broken.jar.disabled")
                    );
                    assert!(output.problems.trees.iter().flatten().any(|entry| {
                        matches!(
                            &entry.label,
                            TreeLabel::Node {
                                identifier,
                                duplicate_primary: Some(2),
                                ..
                            } if identifier.id == "isolated"
                        )
                    }));
                    assert_eq!(output.issues.len(), 1);
                    assert_eq!(output.issues[0].kind, ProblemKind::DuplicatePrimary);
                    assert_eq!(output.issues[0].modid, "isolated");
                    assert_eq!(
                        output.issues[0].candidate_state,
                        CandidateState::PrimaryDuplicates { count: 2 }
                    );
                } else {
                    assert!(output.problems.trees.is_empty());
                    assert!(output.issues.is_empty());
                }
                if let Some(bytes) = &reference {
                    assert_eq!(&output.snapshot, bytes);
                } else {
                    reference = Some(output.snapshot);
                }
            }
        }
    }
    assert!(cache.find_metadata(&uncached)?.is_none());
    assert_eq!(cache.scan()?.len(), 1);
    assert_eq!(fs::read(digest.digest_path())?, saved);

    // Live view projection skips snapshot and default problem-tree construction when disabled.
    let live = config::scope(
        config.clone(),
        build(
            Some(&session),
            BuildInput {
                scope: scope.clone(),
                external: vec![],
                include_disabled: true,
                parallelism: Some(2),
                view: Some(ViewInput {
                    filter: FilterInput {
                        problem: true,
                        ..Default::default()
                    },
                    ..Default::default()
                }),
                include_snapshot: false,
                include_problems: false,
            },
        ),
    )
    .await?;
    assert!(live.snapshot.is_empty());
    assert!(live.problems.trees.is_empty());
    assert_eq!(live.issues.len(), 1);
    assert_eq!(live.view.as_ref().map(|v| v.trees.len()), Some(1));
    Ok(())
}
