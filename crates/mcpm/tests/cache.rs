//! Cache CLI workflows, batch failure recovery and content/metadata ownership.

use std::{
    fs,
    path::Path,
    process::{Command, Output, Stdio},
};

use serde_json::Value;

fn run(root: &Path, cache: &Path, arguments: &[&std::ffi::OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mcpm-tools"))
        .args(["--log-level", "off", "cache", "--directory"])
        .arg(cache)
        .args(arguments)
        .current_dir(root)
        .env("HOME", root)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn imports_json(output: &Output) -> Vec<Value> {
    serde_json::from_slice::<Vec<Value>>(&output.stdout).unwrap()
}

fn batch(root: &Path, cache: &Path, arguments: &[&str], input: &str) -> Output {
    use std::io::Write;
    let mut child = Command::new(env!("CARGO_BIN_EXE_mcpm-tools"))
        .args(["--log-level", "off", "cache", "--directory"])
        .arg(cache)
        .args(arguments)
        .current_dir(root)
        .env("HOME", root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn batch_refresh_and_queries_keep_content_and_named_metadata_independent() {
    use kacco_lib::{
        local::cache::{
            CacheLinkPreference,
            mods::{CacheStatus, CacheUnavailableReason, ModsCacheDir},
        },
        source::{
            FileHash, FileId, FileMatch, FileRef, FileSummary, MatchedFileRole, ProjectId,
            ProjectRef, SourceId,
        },
    };
    let root = tempfile::tempdir().unwrap();
    mcpm::init_layout();
    let cache = ModsCacheDir::initialize(root.path().join("cache")).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/complex-mod.jar");
    let other_fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/dependency-problems/mods/fabric_only.jar");
    let first = cache.import(&fixture, CacheLinkPreference::Copy).unwrap();
    let second = cache
        .import(&other_fixture, CacheLinkPreference::Copy)
        .unwrap();
    assert!(cache.inspect(&first).unwrap().metadata.is_empty());
    let summary = FileSummary::read(&fixture, Default::default()).unwrap();
    for source in ["modrinth", "curseforge"] {
        cache
            .write_ident_info(
                first,
                &FileMatch {
                    reference: FileRef {
                        project: ProjectRef {
                            source: SourceId(source.into()),
                            id: ProjectId("project".into()),
                        },
                        id: FileId("release".into()),
                    },
                    filename: "fixture.jar".into(),
                    size: summary.size,
                    hashes: vec![FileHash::Sha1(summary.sha1.clone())],
                    role: MatchedFileRole::Primary,
                },
            )
            .unwrap();
    }
    let ident = cache.ident_info(first);
    let original_ident = fs::read(ident.path()).unwrap();
    let first_text = first.to_string();
    let second_text = second.to_string();
    let refreshed = batch(
        root.path(),
        cache.path(),
        &["refresh", &first_text, "meta", "--loader", "fabric"],
        &format!("{second}\n\n{first}\n"),
    );
    assert!(refreshed.status.success(), "{refreshed:?}");
    let refreshed_stdout = String::from_utf8(refreshed.stdout).unwrap();
    assert!(!refreshed_stdout.contains('\x1b'), "{refreshed_stdout:?}");
    assert!(
        refreshed_stdout.contains("Refresh (meta): 2 selected, 2 succeeded, 0 failed"),
        "{refreshed_stdout:?}"
    );
    assert_eq!(cache.mod_metadata(second).status(), &CacheStatus::Available);
    assert_eq!(
        cache
            .mod_metadata(first)
            .digest()
            .unwrap()
            .identifications()
            .len(),
        1
    );
    assert_eq!(fs::read(ident.path()).unwrap(), original_ident);
    let meta = cache.mod_metadata(first);
    let original_meta = fs::read(meta.digest_path()).unwrap();
    let invalid = batch(
        root.path(),
        cache.path(),
        &["refresh", &first_text, "meta", "--force"],
        "invalid-hash\n",
    );
    assert!(!invalid.status.success());
    assert_eq!(fs::read(meta.digest_path()).unwrap(), original_meta);
    fs::write(meta.digest_path(), b"broken metadata").unwrap();
    let identified = batch(
        root.path(),
        cache.path(),
        &[
            "refresh",
            &first_text,
            "ident",
            "--source",
            "curseforge",
            "--source",
            "modrinth",
        ],
        "",
    );
    assert!(identified.status.success(), "{identified:?}");
    let identified_stdout = String::from_utf8(identified.stdout).unwrap();
    assert!(!identified_stdout.contains('\x1b'), "{identified_stdout:?}");
    assert!(
        identified_stdout
            .contains("Refresh (ident): 1 selected, 1 succeeded, 0 partial_failed, 0 failed"),
        "{identified_stdout:?}"
    );
    assert_eq!(fs::read(ident.path()).unwrap(), original_ident);
    let info = batch(
        root.path(),
        cache.path(),
        &["info", &first_text, "--columns", "status,metadatas"],
        "",
    );
    assert!(info.status.success(), "{info:?}");
    assert_eq!(
        String::from_utf8(info.stdout).unwrap(),
        "available\tident,meta\n"
    );
    assert_eq!(
        cache.mod_metadata(first).status(),
        &CacheStatus::Unavailable(CacheUnavailableReason::InvalidData)
    );
    assert_eq!(cache.ident_info(first).status(), &CacheStatus::Available);
    fs::write(ident.path(), b"broken metadata").unwrap();
    let verified = batch(
        root.path(),
        cache.path(),
        &["verify", &first_text],
        &format!("{second}\n"),
    );
    assert!(verified.status.success(), "{verified:?}");
    let listed = batch(root.path(), cache.path(), &["list"], "");
    assert!(listed.status.success());
    let listed = String::from_utf8(listed.stdout).unwrap();
    let expected = {
        let mut ids = [first_text, second_text];
        ids.sort();
        format!("{}\n{}\n", ids[0], ids[1])
    };
    assert_eq!(listed, expected);
    assert_eq!(fs::read(meta.digest_path()).unwrap(), b"broken metadata");
    assert_eq!(fs::read(ident.path()).unwrap(), b"broken metadata");
}

#[test]
fn failed_query_preflight_does_not_emit_result_headers() {
    let root = tempfile::tempdir().unwrap();
    let cache = root.path().join("missing-cache");
    let output = batch(root.path(), &cache, &["info", "--all", "--headers"], "");
    assert!(!output.status.success(), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert!(!cache.exists());
}

#[test]
fn all_selection_rejects_mixed_inputs_and_includes_orphan_and_invalid_entries() {
    use kacco_lib::local::cache::{
        CacheDir, CacheLinkPreference,
        codec::CacheDirMetadata,
        hash::Blake3Hash,
        mods::{CacheStatus, ModsCacheDir},
    };

    let root = tempfile::tempdir().unwrap();
    mcpm::init_layout();
    let cache = ModsCacheDir::initialize(root.path().join("cache")).unwrap();
    for arguments in [
        vec!["info", "--all"],
        vec!["verify", "--all"],
        vec!["refresh", "--all", "meta"],
        vec!["refresh", "ident", "--all"],
    ] {
        let empty = batch(root.path(), cache.path(), &arguments, "\n");
        assert!(empty.status.success(), "{empty:?}");
    }
    assert!(cache.scan().unwrap().is_empty());

    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let ids = [
        "complex-mod.jar",
        "dependency-problems/mods/fabric_only.jar",
    ]
    .map(|name| {
        cache
            .import(&fixtures.join(name), CacheLinkPreference::Copy)
            .unwrap()
    });
    let first_text = ids[0].to_string();
    for arguments in [
        vec!["info", "--all"],
        vec!["verify", "--all"],
        vec!["refresh", "--all", "meta"],
        vec!["refresh", "ident", "--all"],
    ] {
        // Reject all nonblank stdin before refreshing any entry, even malformed IDs.
        for input in [first_text.as_str(), "invalid-hash"] {
            let rejected = batch(root.path(), cache.path(), &arguments, input);
            assert!(!rejected.status.success(), "{rejected:?}");
        }
    }
    for arguments in [
        vec!["info", &first_text, "--all"],
        vec!["verify", &first_text, "--all"],
        vec!["refresh", &first_text, "meta", "--all"],
        vec!["refresh", "--all", &first_text, "ident"],
    ] {
        let rejected = batch(root.path(), cache.path(), &arguments, "");
        assert!(!rejected.status.success(), "{rejected:?}");
    }
    for id in ids {
        assert!(cache.inspect(&id).unwrap().metadata.is_empty());
    }

    let refreshed = batch(
        root.path(),
        cache.path(),
        &["refresh", "meta", "--all", "--loader", "fabric"],
        "",
    );
    assert!(refreshed.status.success(), "{refreshed:?}");
    let refreshed_stdout = String::from_utf8(refreshed.stdout).unwrap();
    assert!(!refreshed_stdout.contains('\x1b'), "{refreshed_stdout:?}");
    assert!(
        refreshed_stdout.contains("Refresh (meta): 2 selected, 2 succeeded, 0 failed"),
        "{refreshed_stdout:?}"
    );
    for id in ids {
        let metadata = cache.mod_metadata(id);
        assert_eq!(metadata.status(), &CacheStatus::Available);
        let mut checked = metadata.digest().unwrap().identifications();
        assert_eq!(checked.len(), 1);
        assert_eq!(checked.next().unwrap().0, "fabric");
    }
    let verified = batch(root.path(), cache.path(), &["verify", "--all"], "");
    assert!(verified.status.success(), "{verified:?}");

    // Deliberately orphan metadata to ensure --all uses diagnostic inventory, not valid contents only.
    let generic = CacheDir::new(cache.path()).unwrap();
    generic
        .write_metadata(&ids[0], "custom", &CacheDirMetadata::new())
        .unwrap()
        .unwrap();
    fs::remove_file(cache.content_path(&ids[0])).unwrap();
    let info = batch(
        root.path(),
        cache.path(),
        &["info", "--all", "--columns", "blake3,status,metadatas"],
        "",
    );
    assert!(info.status.success(), "{info:?}");
    let mut expected = [
        format!("{}\tnot_found\tcustom,meta\n", ids[0]),
        format!("{}\tavailable\tmeta\n", ids[1]),
    ];
    expected.sort();
    assert_eq!(String::from_utf8(info.stdout).unwrap(), expected.concat());
    let orphaned = batch(root.path(), cache.path(), &["verify", "--all"], "");
    assert!(!orphaned.status.success(), "{orphaned:?}");

    let invalid = Blake3Hash::new([0; 32]);
    fs::create_dir_all(cache.content_path(&invalid)).unwrap();
    let inventory = batch(
        root.path(),
        cache.path(),
        &["info", "--all", "--columns", "blake3,status"],
        "",
    );
    assert!(inventory.status.success(), "{inventory:?}");
    assert!(
        String::from_utf8(inventory.stdout)
            .unwrap()
            .starts_with(&format!("{invalid}\tunavailable\n"))
    );
}

#[test]
fn verification_and_autoremove_continue_after_content_and_removal_failures() {
    use kacco_lib::local::cache::{
        CacheDir, CacheLinkPreference, codec::CacheDirMetadata, hash::Blake3Hash,
        mods::ModsCacheDir,
    };

    // Exercise explicit sequential inputs as well as sequential and concurrent inventories.
    for parallelism in [None, Some("1"), Some("2")] {
        let root = tempfile::tempdir().unwrap();
        mcpm::init_layout();
    let cache = ModsCacheDir::initialize(root.path().join("cache")).unwrap();
        let ids = [b"valid content", b"other content", b"orphan source"].map(|bytes| {
            let source = root.path().join("source.jar");
            fs::write(&source, bytes).unwrap();
            cache.import(&source, CacheLinkPreference::Copy).unwrap()
        });
        let [valid, corrupt, orphan] = ids;
        let generic = CacheDir::new(cache.path()).unwrap();
        for id in ids {
            generic
                .write_metadata(&id, "custom", &CacheDirMetadata::new())
                .unwrap()
                .unwrap();
        }
        // Replace the immutable cached file to simulate corruption without changing its permissions.
        fs::remove_file(cache.content_path(&corrupt)).unwrap();
        fs::write(cache.content_path(&corrupt), b"broken content").unwrap();
        let external = root.path().join("external.jar");
        fs::hard_link(cache.content_path(&corrupt), &external).unwrap();
        fs::remove_file(cache.content_path(&orphan)).unwrap();
        let invalid = Blake3Hash::new([0; 32]);
        fs::create_dir_all(cache.content_path(&invalid)).unwrap();
        let invalid_child = cache.content_path(&invalid).join("retained");
        fs::write(&invalid_child, b"do not recursively remove").unwrap();
        let absent = Blake3Hash::new([255; 32]);
        let explicit = [invalid, corrupt, valid, orphan, absent].map(|id| id.to_string());
        let mut arguments = vec!["verify"];
        if let Some(parallelism) = parallelism {
            arguments.extend(["--all", "--parallelism", parallelism]);
        } else {
            arguments.extend(explicit.iter().map(String::as_str));
        }
        let verified = batch(root.path(), cache.path(), &arguments, "");
        assert!(!verified.status.success(), "{verified:?}");
        let output = String::from_utf8(verified.stdout).unwrap();
        // Both later failures must be checked after the invalid first entry, with non-empty reasons.
        let rows: Vec<Vec<&str>> = output
            .lines()
            .map(|line| line.split('\t').collect())
            .collect();
        let corrupt_row = rows
            .iter()
            .find(|cells| cells[0] == corrupt.to_string())
            .expect("corrupt row");
        assert_eq!(corrupt_row.len(), 3);
        assert_eq!(corrupt_row[1], "unavailable");
        assert!(!corrupt_row[2].is_empty(), "{corrupt_row:?}");
        let orphan_row = rows
            .iter()
            .find(|cells| cells[0] == orphan.to_string())
            .expect("orphan row");
        assert_eq!(orphan_row.len(), 3);
        assert_eq!(orphan_row[1], "not_found");
        assert!(!orphan_row[2].is_empty(), "{orphan_row:?}");
        assert!(!output.contains(&valid.to_string()));
        assert!(cache.content_path(&corrupt).is_file());
        assert!(
            cache
                .inspect(&orphan)
                .unwrap()
                .metadata
                .iter()
                .any(|metadata| metadata.name == "custom")
        );

        arguments.extend([
            "--autoremove",
            "--details",
            "--columns",
            "blake3,status,reason,removal",
        ]);
        let removed = batch(root.path(), cache.path(), &arguments, "");
        assert!(!removed.status.success(), "{removed:?}");
        let output = String::from_utf8(removed.stdout).unwrap();
        assert!(output.contains(&format!("{valid}\tavailable\t\t\n")));
        let removed_rows: Vec<Vec<&str>> = output
            .lines()
            .map(|line| line.split('\t').collect())
            .collect();
        let corrupt_removed = removed_rows
            .iter()
            .find(|cells| cells[0] == corrupt.to_string())
            .expect("corrupt removed row");
        assert_eq!(corrupt_removed[3], "removed");
        let invalid_removed = removed_rows
            .iter()
            .find(|cells| cells[0] == invalid.to_string())
            .expect("invalid removal row");
        assert_eq!(invalid_removed[3], "failed");
        assert!(cache.content_path(&valid).is_file());
        let metadata = cache.inspect(&valid).unwrap().metadata;
        assert_eq!(metadata.len(), 1);
        assert_eq!(metadata[0].name, "custom");
        for id in [corrupt, orphan] {
            let inspection = cache.inspect(&id).unwrap();
            assert!(!cache.content_path(&id).exists());
            assert!(inspection.metadata.is_empty());
        }
        assert_eq!(fs::read(external).unwrap(), b"broken content");
        assert_eq!(
            fs::read(invalid_child).unwrap(),
            b"do not recursively remove"
        );
    }
}

#[test]
fn remove_all_deletes_content_and_orphan_metadata_through_cache_inventory() {
    use kacco_lib::local::cache::{
        CacheDir, CacheLinkPreference, codec::CacheDirMetadata, mods::ModsCacheDir,
    };

    let root = tempfile::tempdir().unwrap();
    mcpm::init_layout();
    let cache = ModsCacheDir::initialize(root.path().join("cache")).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/complex-mod.jar");
    let content = cache.import(&fixture, CacheLinkPreference::Copy).unwrap();
    let orphan_fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/dependency-problems/mods/fabric_only.jar");
    let orphan = cache
        .import(&orphan_fixture, CacheLinkPreference::Copy)
        .unwrap();
    CacheDir::new(cache.path())
        .unwrap()
        .write_metadata(&orphan, "custom", &CacheDirMetadata::new())
        .unwrap()
        .unwrap();
    fs::remove_file(cache.content_path(&orphan)).unwrap();
    assert_eq!(cache.scan().unwrap().len(), 2);

    let unconfirmed = batch(root.path(), cache.path(), &["remove", "--all"], "");
    assert!(!unconfirmed.status.success(), "{unconfirmed:?}");
    assert!(unconfirmed.stdout.is_empty(), "{unconfirmed:?}");
    assert_eq!(
        cache
            .scan()
            .unwrap()
            .into_iter()
            .map(|entry| entry.key)
            .collect::<Vec<_>>(),
        {
            let mut ids = vec![content, orphan];
            ids.sort();
            ids
        },
    );
    let removed = batch(root.path(), cache.path(), &["remove", "--all", "--yes"], "");
    assert!(removed.status.success(), "{removed:?}");
    let mut expected = [content, orphan];
    expected.sort();
    let stdout = String::from_utf8(removed.stdout).unwrap();
    assert!(!stdout.contains('\x1b'), "{stdout:?}");
    let rows: Vec<_> = stdout
        .lines()
        .map(|line| {
            let (id, status) = line.split_once("  ").expect("plain remove line");
            assert_eq!(status, "removed");
            id.to_owned()
        })
        .collect();
    assert_eq!(rows, expected.map(|id| id.to_string()));
    assert!(cache.scan().unwrap().is_empty());
    assert!(!cache.content_path(&content).exists());

    let empty = batch(root.path(), cache.path(), &["remove", "--all", "--yes"], "");
    assert!(empty.status.success(), "{empty:?}");
    assert!(empty.stdout.is_empty());
}

#[test]
fn batches_preserve_input_order_and_completed_items_when_a_later_item_fails() {
    let root = tempfile::tempdir().unwrap();
    let cache = root.path().join("cache");
    assert!(
        run(root.path(), &cache, &["init".as_ref()])
            .status
            .success()
    );
    let first = root.path().join("first.jar");
    let second = root.path().join("second.jar.disabled");
    fs::write(&first, b"first content").unwrap();
    fs::write(&second, b"second content").unwrap();
    let imported = run(
        root.path(),
        &cache,
        &[
            "import".as_ref(),
            "--json".as_ref(),
            first.as_os_str(),
            second.as_os_str(),
        ],
    );
    assert!(imported.status.success(), "{imported:?}");
    let imported = imports_json(&imported);
    assert_eq!(imported.len(), 2);
    assert_eq!(
        fs::read(imported[0]["file"].as_str().unwrap()).unwrap(),
        b"first content"
    );
    assert_eq!(
        fs::read(imported[1]["file"].as_str().unwrap()).unwrap(),
        b"second content"
    );
    let id = imported[0]["blake3"].as_str().unwrap();
    let first_copy = root.path().join("copy one.jar");
    let second_copy = root.path().join("copy two.jar");
    let copied = run(
        root.path(),
        &cache,
        &[
            "export".as_ref(),
            id.as_ref(),
            first_copy.as_os_str(),
            second_copy.as_os_str(),
        ],
    );
    assert!(copied.status.success(), "{copied:?}");
    assert_eq!(String::from_utf8_lossy(&copied.stdout).lines().count(), 2);
    assert_eq!(fs::read(&first_copy).unwrap(), b"first content");
    assert_eq!(fs::read(&second_copy).unwrap(), b"first content");
    let retained = root.path().join("retained.jar");
    let skipped = root.path().join("skipped.jar");
    let failed = run(
        root.path(),
        &cache,
        &[
            "export".as_ref(),
            id.as_ref(),
            retained.as_os_str(),
            first_copy.as_os_str(),
            skipped.as_os_str(),
        ],
    );
    assert!(!failed.status.success());
    assert_eq!(String::from_utf8_lossy(&failed.stdout).lines().count(), 1);
    assert_eq!(fs::read(&retained).unwrap(), b"first content");
    assert!(!skipped.exists());
    let missing = root.path().join("missing.jar");
    let partial = run(
        root.path(),
        &cache,
        &[
            "import".as_ref(),
            second.as_os_str(),
            missing.as_os_str(),
            first.as_os_str(),
        ],
    );
    assert!(!partial.status.success());
    let partial_stdout = String::from_utf8(partial.stdout).unwrap();
    assert_eq!(partial_stdout.lines().count(), 1);
    assert!(
        partial_stdout.starts_with(&format!("{}  reused  ", imported[1]["blake3"].as_str().unwrap())),
        "{partial_stdout:?}"
    );
    let partial_json = run(
        root.path(),
        &cache,
        &[
            "import".as_ref(),
            "--json".as_ref(),
            second.as_os_str(),
            missing.as_os_str(),
            first.as_os_str(),
        ],
    );
    assert!(!partial_json.status.success());
    assert!(partial_json.stdout.is_empty(), "{partial_json:?}");
    let err_env: Value = serde_json::from_slice(&partial_json.stderr).unwrap();
    assert!(err_env["error"]["message"].is_string(), "{err_env:?}");
    let listed = run(root.path(), &cache, &["list".as_ref()]);
    assert!(listed.status.success());
    assert_eq!(String::from_utf8_lossy(&listed.stdout).lines().count(), 2);
    let protected_target = cache.join("unexpected.dat");
    let rejected = run(
        root.path(),
        &cache,
        &["export".as_ref(), id.as_ref(), protected_target.as_os_str()],
    );
    assert!(!rejected.status.success());
    assert!(!protected_target.exists());
}

#[test]
fn output_modes_reject_tsv_on_writes_and_preserve_json_stderr_purity() {
    use kacco_lib::local::cache::hash::Blake3Hash;

    let root = tempfile::tempdir().unwrap();
    let cache = root.path().join("cache");
    let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/complex-mod.jar");
    let sample_str = sample.to_str().unwrap();
    let dummy_id = Blake3Hash::new([7; 32]).to_string();
    let export_dest = root.path().join("out.jar");
    let export_dest_str = export_dest.to_str().unwrap();

    // All 6 write/maintenance commands reject --tsv with exit code 2.
    for args in [
        vec!["--tsv", "init"],
        vec!["--tsv", "import", sample_str],
        vec!["--tsv", "export", &dummy_id, export_dest_str],
        vec!["--tsv", "remove", "--all", "--yes"],
        vec!["--tsv", "rebuild-index"],
        vec!["--tsv", "refresh", "--all", "meta"],
        vec!["--tsv", "refresh", "--all", "ident"],
    ] {
        let out = batch(root.path(), &cache, &args, "");
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
        assert!(out.stdout.is_empty(), "{args:?}: {out:?}");
    }

    // init --json returns version 3; rebuild-index --json returns indexed count.
    let init_out = batch(root.path(), &cache, &["init", "--json"], "");
    assert!(init_out.status.success(), "{init_out:?}");
    assert!(init_out.stderr.is_empty());
    let init_json: Value = serde_json::from_slice(&init_out.stdout).unwrap();
    assert_eq!(init_json["version"], 3);

    let import_out = batch(root.path(), &cache, &["import", "--json", sample_str], "");
    assert!(import_out.status.success(), "{import_out:?}");
    let imported = imports_json(&import_out);
    let id = imported[0]["blake3"].as_str().unwrap().to_owned();

    let rebuild_out = batch(root.path(), &cache, &["rebuild-index", "--json"], "");
    assert!(rebuild_out.status.success(), "{rebuild_out:?}");
    let rebuild_json: Value = serde_json::from_slice(&rebuild_out.stdout).unwrap();
    assert_eq!(rebuild_json["indexed"], 1);

    // list --json omits decoded metadatas (null), while list --json --details decodes them ([]).
    let list_light = batch(root.path(), &cache, &["list", "--json"], "");
    assert!(list_light.status.success(), "{list_light:?}");
    let light_json: Vec<Value> = serde_json::from_slice(&list_light.stdout).unwrap();
    assert_eq!(light_json.len(), 1);
    assert!(light_json[0]["metadata_names"].is_array());
    assert!(light_json[0]["metadatas"].is_null());

    let list_details = batch(root.path(), &cache, &["list", "--json", "--details"], "");
    assert!(list_details.status.success(), "{list_details:?}");
    let details_json: Vec<Value> = serde_json::from_slice(&list_details.stdout).unwrap();
    assert!(details_json[0]["metadatas"].is_array());

    // verify --json on failure: exit code 1, valid JSON on stdout, strictly 0 bytes on stderr.
    let verify_fail = batch(root.path(), &cache, &["verify", &dummy_id, "--json"], "");
    assert_eq!(verify_fail.status.code(), Some(1), "{verify_fail:?}");
    assert!(verify_fail.stderr.is_empty(), "{verify_fail:?}");
    let verify_json: Value = serde_json::from_slice(&verify_fail.stdout).unwrap();
    assert_eq!(verify_json["ok"], false);
    assert_eq!(verify_json["summary"]["failed"], 1);
    assert_eq!(verify_json["entries"].as_array().unwrap().len(), 1);
    assert_eq!(verify_json["entries"][0]["blake3"], dummy_id);
    assert!(verify_json["entries"][0]["error"].is_string());

    // refresh meta --json on missing item: exit code 1, full JSON report, 0 bytes on stderr.
    let meta_fail = batch(
        root.path(),
        &cache,
        &["refresh", &id, &dummy_id, "meta", "--json"],
        "",
    );
    assert_eq!(meta_fail.status.code(), Some(1), "{meta_fail:?}");
    assert!(meta_fail.stderr.is_empty(), "{meta_fail:?}");
    let meta_json: Value = serde_json::from_slice(&meta_fail.stdout).unwrap();
    assert_eq!(meta_json["kind"], "meta");
    assert_eq!(
        meta_json["loaders"],
        serde_json::json!(["fabric", "forge", "neoforge"])
    );
    assert_eq!(meta_json["summary"]["total"], 2);
    assert_eq!(meta_json["summary"]["succeeded"], 1);
    assert_eq!(meta_json["summary"]["failed"], 1);
    assert_eq!(meta_json["entries"].as_array().unwrap().len(), 2);
    assert_eq!(meta_json["entries"][1]["status"], "failed");
    assert!(meta_json["entries"][1]["error"]["message"].is_string());

    // refresh ident --json on missing item: sanitizes API key in sources, exit code 1, 0 bytes on stderr.
    let ident_fail = batch(
        root.path(),
        &cache,
        &[
            "refresh",
            &dummy_id,
            "ident",
            "--source",
            "curseforge@secret-api-key",
            "--json",
        ],
        "",
    );
    assert_eq!(ident_fail.status.code(), Some(1), "{ident_fail:?}");
    assert!(ident_fail.stderr.is_empty(), "{ident_fail:?}");
    let ident_stdout = String::from_utf8(ident_fail.stdout).unwrap();
    assert!(!ident_stdout.contains("secret-api-key"), "{ident_stdout:?}");
    let ident_json: Value = serde_json::from_str(&ident_stdout).unwrap();
    assert_eq!(ident_json["kind"], "ident");
    assert_eq!(ident_json["sources"], serde_json::json!(["curseforge"]));
    assert_eq!(ident_json["summary"]["preparation_failed"], 1);
    assert_eq!(ident_json["entries"][0]["overall_status"], "failed");
    assert!(ident_json["entries"][0]["error"]["message"].is_string());
}
