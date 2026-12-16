//! Focused boundary tests for mod lifecycle operations: incremental dependency impacts,
//! `MatchScope::OuterOnly`, symlink/path safety, policy separation, dry-run, and TOCTOU freeze.

use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};

use kacco_exec::operation::Operation;
use kacco_lib::local::mcmod::ModEntryName;
use serde_json::json;
use zip::{ZipWriter, write::SimpleFileOptions};

use super::{
    FrozenFile, LifecycleTarget, Remove, SetEnabled,
    remove::{Input as RemoveInput, ItemStatus as RemoveStatus, Output as RemoveOutput},
    set_enabled::{
        Input as SetEnabledInput, ItemStatus as SetEnabledStatus, Output as SetEnabledOutput,
    },
};
use crate::operations::mods::{
    dep_graph::ProblemKind,
    loading::{
        ScopeInput,
        selection::{Query, QueryKind, Selection, SelectionInput},
    },
};

fn write_fabric_jar(dir: &Path, filename: &str, fabric_mod_json: serde_json::Value) -> PathBuf {
    let path = dir.join(filename);
    let file = File::create(&path).unwrap();
    let mut zip = ZipWriter::new(file);
    zip.start_file("fabric.mod.json", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(fabric_mod_json.to_string().as_bytes())
        .unwrap();
    zip.finish().unwrap();
    path
}

fn dir_scope(dir: &Path) -> ScopeInput {
    ScopeInput::Directory {
        directory: dir.to_path_buf(),
        loaders: vec!["fabric".to_owned()],
        cache: None,
    }
}

fn selection_query(kind: QueryKind, value: &str) -> LifecycleTarget {
    LifecycleTarget::Selection(
        SelectionInput::from_selection(Selection {
            queries: vec![Query {
                kind,
                value: value.into(),
            }],
            all: false,
        })
        .unwrap(),
    )
}

fn selection_all() -> LifecycleTarget {
    LifecycleTarget::Selection(
        SelectionInput::from_selection(Selection {
            queries: Vec::new(),
            all: true,
        })
        .unwrap(),
    )
}

#[tokio::test]
async fn disable_and_remove_detect_only_new_impacts_and_ignore_preexisting_broken_mods() {
    let dir = tempfile::tempdir().unwrap();
    write_fabric_jar(
        dir.path(),
        "sodium.jar",
        json!({
            "schemaVersion": 1,
            "id": "sodium",
            "version": "0.6.0",
            "name": "Sodium"
        }),
    );
    write_fabric_jar(
        dir.path(),
        "iris.jar",
        json!({
            "schemaVersion": 1,
            "id": "iris",
            "version": "1.8.0",
            "name": "Iris",
            "depends": { "sodium": ">=0.6.0" }
        }),
    );
    // Pre-existing unrelated broken mod must NEVER block healthy changes.
    write_fabric_jar(
        dir.path(),
        "broken.jar",
        json!({
            "schemaVersion": 1,
            "id": "broken",
            "version": "1.0.0",
            "name": "Broken",
            "depends": { "nonexistent_lib": "*" }
        }),
    );
    write_fabric_jar(
        dir.path(),
        "unused.jar",
        json!({
            "schemaVersion": 1,
            "id": "unused",
            "version": "1.0.0",
            "name": "Unused"
        }),
    );
    write_fabric_jar(
        dir.path(),
        "already_off.jar.disabled",
        json!({
            "schemaVersion": 1,
            "id": "already_off",
            "version": "1.0.0",
            "name": "Already Off"
        }),
    );

    // 1. Disabling `unused` succeeds in 1 pass despite pre-existing `broken.jar`.
    let out = SetEnabled::run(SetEnabledInput {
        scope: dir_scope(dir.path()),
        target: selection_query(QueryKind::ModId, "unused"),
        enabled: false,
        force_overwrite: false,
        allow_impacts: false,
        dry_run: false,
        parallelism: Some(2),
    })
    .await
    .unwrap();
    match out {
        SetEnabledOutput::Applied {
            items,
            ignored_impacts,
            ..
        } => {
            assert!(ignored_impacts.is_empty());
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].status, SetEnabledStatus::Disabled);
        }
        other => panic!("expected Applied, got {other:?}"),
    }
    assert!(dir.path().join("unused.jar.disabled").is_file());

    // 2. Disabling `sodium` without allow_impacts returns NeedsConfirmation with zero disk writes.
    let out = SetEnabled::run(SetEnabledInput {
        scope: dir_scope(dir.path()),
        target: selection_query(QueryKind::ModId, "sodium"),
        enabled: false,
        force_overwrite: false,
        allow_impacts: false,
        dry_run: false,
        parallelism: Some(2),
    })
    .await
    .unwrap();
    let frozen = match out {
        SetEnabledOutput::NeedsConfirmation {
            frozen, impacts, ..
        } => {
            assert_eq!(impacts.len(), 1);
            assert_eq!(impacts[0].kind, ProblemKind::MissingDependency);
            assert_eq!(impacts[0].modid, "sodium");
            assert_eq!(impacts[0].declared_by.as_deref(), Some("iris"));
            frozen
        }
        other => panic!("expected NeedsConfirmation, got {other:?}"),
    };
    assert!(dir.path().join("sodium.jar").is_file());

    // 3. Dry run reports impacts without modifying disk.
    let dry = SetEnabled::run(SetEnabledInput {
        scope: dir_scope(dir.path()),
        target: selection_query(QueryKind::ModId, "sodium"),
        enabled: false,
        force_overwrite: false,
        allow_impacts: false,
        dry_run: true,
        parallelism: Some(2),
    })
    .await
    .unwrap();
    match dry {
        SetEnabledOutput::DryRun { items, impacts, .. } => {
            assert_eq!(items.len(), 1);
            assert_eq!(impacts.len(), 1);
        }
        other => panic!("expected DryRun, got {other:?}"),
    }
    assert!(dir.path().join("sodium.jar").is_file());

    // 4. Confirming with frozen target + allow_impacts succeeds; idempotent re-disable is already_disabled.
    let applied = SetEnabled::run(SetEnabledInput {
        scope: dir_scope(dir.path()),
        target: LifecycleTarget::Frozen(frozen),
        enabled: false,
        force_overwrite: false,
        allow_impacts: true,
        dry_run: false,
        parallelism: Some(2),
    })
    .await
    .unwrap();
    assert!(matches!(applied, SetEnabledOutput::Applied { .. }));
    assert!(dir.path().join("sodium.jar.disabled").is_file());

    let idempotent = SetEnabled::run(SetEnabledInput {
        scope: dir_scope(dir.path()),
        target: selection_query(QueryKind::File, "sodium.jar.disabled"),
        enabled: false,
        force_overwrite: false,
        allow_impacts: false,
        dry_run: false,
        parallelism: Some(2),
    })
    .await
    .unwrap();
    match idempotent {
        SetEnabledOutput::Applied { items, .. } => {
            assert_eq!(items[0].status, SetEnabledStatus::AlreadyDisabled);
        }
        other => panic!("expected Applied already_disabled, got {other:?}"),
    }

    // 5. Removing a `.jar.disabled` file succeeds directly with zero dependency blocking.
    let removed_disabled = Remove::run(RemoveInput {
        scope: dir_scope(dir.path()),
        target: selection_query(QueryKind::File, "already_off.jar.disabled"),
        confirm_all: false,
        allow_impacts: false,
        dry_run: false,
        parallelism: Some(2),
    })
    .await
    .unwrap();
    match removed_disabled {
        RemoveOutput::Applied {
            items,
            ignored_impacts,
            ..
        } => {
            assert!(ignored_impacts.is_empty());
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].status, RemoveStatus::Removed);
        }
        other => panic!("expected Applied, got {other:?}"),
    }
    assert!(!dir.path().join("already_off.jar.disabled").exists());
}

#[tokio::test]
async fn enable_detects_missing_dep_conflict_and_duplicate_primary() {
    let dir = tempfile::tempdir().unwrap();
    write_fabric_jar(
        dir.path(),
        "base.jar",
        json!({
            "schemaVersion": 1,
            "id": "base",
            "version": "1.0.0",
            "name": "Base"
        }),
    );
    write_fabric_jar(
        dir.path(),
        "base-copy.jar.disabled",
        json!({
            "schemaVersion": 1,
            "id": "base",
            "version": "2.0.0",
            "name": "Base Copy"
        }),
    );
    write_fabric_jar(
        dir.path(),
        "breaker.jar.disabled",
        json!({
            "schemaVersion": 1,
            "id": "breaker",
            "version": "1.0.0",
            "name": "Breaker",
            "breaks": { "base": "*" }
        }),
    );
    write_fabric_jar(
        dir.path(),
        "needy.jar.disabled",
        json!({
            "schemaVersion": 1,
            "id": "needy",
            "version": "1.0.0",
            "name": "Needy",
            "depends": { "missing_core": ">=1.0.0" }
        }),
    );

    // DuplicatePrimary
    let dup = SetEnabled::run(SetEnabledInput {
        scope: dir_scope(dir.path()),
        target: selection_query(QueryKind::File, "base-copy.jar.disabled"),
        enabled: true,
        force_overwrite: false,
        allow_impacts: false,
        dry_run: false,
        parallelism: Some(1),
    })
    .await
    .unwrap();
    match dup {
        SetEnabledOutput::NeedsConfirmation { impacts, .. } => {
            assert!(
                impacts
                    .iter()
                    .any(|p| p.kind == ProblemKind::DuplicatePrimary && p.modid == "base")
            );
        }
        other => panic!("expected NeedsConfirmation for DuplicatePrimary, got {other:?}"),
    }

    // Breaks / ConflictDetected
    let conflict = SetEnabled::run(SetEnabledInput {
        scope: dir_scope(dir.path()),
        target: selection_query(QueryKind::File, "breaker.jar.disabled"),
        enabled: true,
        force_overwrite: false,
        allow_impacts: false,
        dry_run: false,
        parallelism: Some(1),
    })
    .await
    .unwrap();
    match conflict {
        SetEnabledOutput::NeedsConfirmation { impacts, .. } => {
            assert!(
                impacts
                    .iter()
                    .any(|p| p.kind == ProblemKind::ConflictDetected && p.modid == "base")
            );
        }
        other => panic!("expected NeedsConfirmation for ConflictDetected, got {other:?}"),
    }

    // MissingDependency
    let missing = SetEnabled::run(SetEnabledInput {
        scope: dir_scope(dir.path()),
        target: selection_query(QueryKind::File, "needy.jar.disabled"),
        enabled: true,
        force_overwrite: false,
        allow_impacts: false,
        dry_run: false,
        parallelism: Some(1),
    })
    .await
    .unwrap();
    match missing {
        SetEnabledOutput::NeedsConfirmation { impacts, .. } => {
            assert!(
                impacts
                    .iter()
                    .any(|p| p.kind == ProblemKind::MissingDependency && p.modid == "missing_core")
            );
        }
        other => panic!("expected NeedsConfirmation for MissingDependency, got {other:?}"),
    }
}

#[tokio::test]
async fn outer_only_rejects_nested_submod_match_and_allows_explicit_file() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../mcpm/tests/fixtures/complex-mod.jar");
    fs::copy(&fixture, dir.path().join("complex-mod.jar")).unwrap();

    // Querying nested sub-mod by modid returns structured NestedOnlyMatches (zero CLI flags in backend).
    let out = SetEnabled::run(SetEnabledInput {
        scope: ScopeInput::Directory {
            directory: dir.path().to_path_buf(),
            loaders: Vec::new(),
            cache: None,
        },
        target: selection_query(QueryKind::ModId, "omnibus_nested"),
        enabled: false,
        force_overwrite: false,
        allow_impacts: false,
        dry_run: false,
        parallelism: Some(1),
    })
    .await
    .unwrap();
    match out {
        SetEnabledOutput::NestedOnlyMatches { matches } => {
            assert_eq!(matches.len(), 1);
            assert_eq!(matches[0].query, "omnibus_nested");
            assert_eq!(matches[0].matches[0].outer_filename, "complex-mod.jar");
            assert!(!matches[0].matches[0].nested_source.is_empty());
        }
        other => panic!("expected NestedOnlyMatches, got {other:?}"),
    }
    assert!(dir.path().join("complex-mod.jar").is_file());

    // Explicit --file operates on the outer archive directly.
    let explicit = SetEnabled::run(SetEnabledInput {
        scope: ScopeInput::Directory {
            directory: dir.path().to_path_buf(),
            loaders: Vec::new(),
            cache: None,
        },
        target: selection_query(QueryKind::File, "complex-mod.jar"),
        enabled: false,
        force_overwrite: false,
        allow_impacts: false,
        dry_run: false,
        parallelism: Some(1),
    })
    .await
    .unwrap();
    assert!(matches!(explicit, SetEnabledOutput::Applied { .. }));
    assert!(dir.path().join("complex-mod.jar.disabled").is_file());
}

#[tokio::test]
async fn overwrite_policy_stays_separate_from_allow_impacts_and_rejects_symlinks_and_escapes() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let outside_jar = write_fabric_jar(
        outside.path(),
        "outside.jar",
        json!({ "schemaVersion": 1, "id": "outside", "version": "1.0.0", "name": "Outside" }),
    );

    // Path traversal outside directory is rejected.
    let escape = SetEnabled::run(SetEnabledInput {
        scope: dir_scope(dir.path()),
        target: selection_query(QueryKind::File, &outside_jar.to_string_lossy()),
        enabled: false,
        force_overwrite: true,
        allow_impacts: true,
        dry_run: false,
        parallelism: Some(1),
    })
    .await;
    assert!(escape.is_err());

    // Symlink source is rejected even with force.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside_jar, dir.path().join("linked.jar")).unwrap();
        let sym_source = Remove::run(RemoveInput {
            scope: dir_scope(dir.path()),
            target: selection_query(QueryKind::File, "linked.jar"),
            confirm_all: true,
            allow_impacts: true,
            dry_run: false,
            parallelism: Some(1),
        })
        .await;
        assert!(sym_source.is_err());
        assert!(outside_jar.is_file());
        fs::remove_file(dir.path().join("linked.jar")).unwrap();
    }

    // Regular file collision: allow_impacts=true MUST NOT enable force_overwrite!
    write_fabric_jar(
        dir.path(),
        "alpha.jar",
        json!({ "schemaVersion": 1, "id": "alpha", "version": "1.0.0", "name": "Alpha" }),
    );
    write_fabric_jar(
        dir.path(),
        "alpha.jar.disabled",
        json!({ "schemaVersion": 1, "id": "alpha", "version": "2.0.0", "name": "Alpha" }),
    );
    let collision_without_force = SetEnabled::run(SetEnabledInput {
        scope: dir_scope(dir.path()),
        target: selection_query(QueryKind::File, "alpha.jar.disabled"),
        enabled: true,
        force_overwrite: false,
        allow_impacts: true,
        dry_run: false,
        parallelism: Some(1),
    })
    .await;
    assert!(collision_without_force.is_err());
    assert!(dir.path().join("alpha.jar").is_file());
    assert!(dir.path().join("alpha.jar.disabled").is_file());

    // Target symlink is rejected EVEN WITH force_overwrite=true!
    #[cfg(unix)]
    {
        write_fabric_jar(
            dir.path(),
            "beta.jar.disabled",
            json!({ "schemaVersion": 1, "id": "beta", "version": "1.0.0", "name": "Beta" }),
        );
        std::os::unix::fs::symlink(&outside_jar, dir.path().join("beta.jar")).unwrap();
        let sym_target = SetEnabled::run(SetEnabledInput {
            scope: dir_scope(dir.path()),
            target: selection_query(QueryKind::File, "beta.jar.disabled"),
            enabled: true,
            force_overwrite: true,
            allow_impacts: true,
            dry_run: false,
            parallelism: Some(1),
        })
        .await;
        assert!(sym_target.is_err());
        fs::remove_file(dir.path().join("beta.jar")).unwrap();
    }

    // Explicit force_overwrite=true replaces existing regular file.
    let overwritten = SetEnabled::run(SetEnabledInput {
        scope: dir_scope(dir.path()),
        target: selection_query(QueryKind::File, "alpha.jar.disabled"),
        enabled: true,
        force_overwrite: true,
        allow_impacts: true,
        dry_run: false,
        parallelism: Some(1),
    })
    .await
    .unwrap();
    match overwritten {
        SetEnabledOutput::Applied { items, .. } => {
            assert_eq!(items.len(), 1);
            assert!(items[0].overwrote_existing);
        }
        other => panic!("expected Applied with overwrite, got {other:?}"),
    }
    assert!(dir.path().join("alpha.jar").is_file());
    assert!(!dir.path().join("alpha.jar.disabled").exists());
}

#[tokio::test]
async fn remove_all_requires_confirmation_freezes_targets_and_detects_toctou_drift() {
    let dir = tempfile::tempdir().unwrap();
    let a = write_fabric_jar(
        dir.path(),
        "a.jar",
        json!({ "schemaVersion": 1, "id": "a", "version": "1.0.0", "name": "A" }),
    );
    write_fabric_jar(
        dir.path(),
        "b.jar",
        json!({ "schemaVersion": 1, "id": "b", "version": "1.0.0", "name": "B", "depends": { "a": "*" } }),
    );

    // remove --all without confirm_all: no dependency blocking (emptying all), requires remove_all confirmation.
    let first = Remove::run(RemoveInput {
        scope: dir_scope(dir.path()),
        target: selection_all(),
        confirm_all: false,
        allow_impacts: false,
        dry_run: false,
        parallelism: Some(1),
    })
    .await
    .unwrap();
    let frozen = match first {
        RemoveOutput::NeedsConfirmation {
            remove_all,
            frozen,
            impacts,
            ..
        } => {
            assert!(remove_all);
            assert!(impacts.is_empty());
            assert_eq!(frozen.len(), 2);
            frozen
        }
        other => panic!("expected NeedsConfirmation for remove --all, got {other:?}"),
    };

    // Frozen list protects newly arriving files and detects mutated frozen files.
    write_fabric_jar(
        dir.path(),
        "newcomer.jar",
        json!({ "schemaVersion": 1, "id": "newcomer", "version": "1.0.0", "name": "Newcomer" }),
    );
    let drifted = Remove::run(RemoveInput {
        scope: dir_scope(dir.path()),
        target: LifecycleTarget::Frozen(vec![FrozenFile {
            filename: ModEntryName::new("a.jar").unwrap().filename().to_owned(),
            size: fs::metadata(&a).unwrap().len() + 99,
        }]),
        confirm_all: true,
        allow_impacts: true,
        dry_run: false,
        parallelism: Some(1),
    })
    .await;
    assert!(drifted.is_err());

    let applied = Remove::run(RemoveInput {
        scope: dir_scope(dir.path()),
        target: LifecycleTarget::Frozen(frozen),
        confirm_all: true,
        allow_impacts: true,
        dry_run: false,
        parallelism: Some(1),
    })
    .await
    .unwrap();
    assert!(matches!(applied, RemoveOutput::Applied { .. }));
    assert!(!dir.path().join("a.jar").exists());
    assert!(!dir.path().join("b.jar").exists());
    assert!(dir.path().join("newcomer.jar").is_file());
}
