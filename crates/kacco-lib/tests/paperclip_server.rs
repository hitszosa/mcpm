//! Static server identification and vanilla patch target tests for Paperclip/Leavesclip archives.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use kacco_lib::local::{
    loader::{
        LoaderKind,
        impls::paperclip::{VanillaPatchTarget, inspect_vanilla_patch_target},
    },
    mc::server::identify::identify,
};
use sha2::{Digest, Sha256};
use tempfile::tempdir;
use zip::{ZipWriter, write::SimpleFileOptions};

const PAPERCLIP_MAIN: &str = "io.papermc.paperclip.Main";
const LEAVESCLIP_MAIN: &str = "org.leavesmc.leavesclip.Main";
const LEGACY_PAPERCLIP_MAIN: &str = "io.papermc.paperclip.Paperclip";

#[test]
fn modern_paperclip_and_leavesclip_cold_and_expanded_identification() {
    let sample_hash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    // Cold outer JARs: Paper, Purpur, Folia must use the deterministic sha256 fingerprint
    // rather than guessing from the outer JAR filename.
    for (expected_kind, jar_name, rel_path, mc) in [
        (
            LoaderKind::Paper,
            "paper-1.21.4-999.jar",
            "1.21.4/paper-1.21.4.jar",
            "1.21.4",
        ),
        (
            LoaderKind::Purpur,
            "purpur-26.3-2416.jar",
            "26.3/purpur-26.3.jar",
            "26.3",
        ),
        (
            LoaderKind::Folia,
            "folia-26.3-17.jar",
            "26.3/folia-26.3.jar",
            "26.3",
        ),
    ] {
        let root = tempdir().unwrap();
        fs::write(root.path().join("run.sh"), format!("java -jar {jar_name}\n")).unwrap();
        let manifest = manifest_with_main(PAPERCLIP_MAIN);
        let versions = format!("{sample_hash}\t{mc}\t{rel_path}\n");
        write_jar(
            &root.path().join(jar_name),
            [
                ("META-INF/MANIFEST.MF", manifest.as_bytes()),
                ("META-INF/versions.list", versions.as_bytes()),
            ],
        );
        assert_identity(root.path(), expected_kind, mc, "sha256:0123456789ab");
    }

    // Cold Leaves outer JAR with META-INF/build-info resolves its exact build directly.
    {
        let root = tempdir().unwrap();
        fs::write(root.path().join("run.sh"), "java -jar server.jar\n").unwrap();
        let manifest = manifest_with_main(LEAVESCLIP_MAIN);
        let versions = format!("{sample_hash}\t1.21.4\t1.21.4/leaves-1.21.4.jar\n");
        let build_info = "Leaves\t1.21.4\t82\n";
        write_jar(
            &root.path().join("server.jar"),
            [
                ("META-INF/MANIFEST.MF", manifest.as_bytes()),
                ("META-INF/versions.list", versions.as_bytes()),
                ("META-INF/build-info", build_info.as_bytes()),
            ],
        );
        assert_identity(root.path(), LoaderKind::Leaves, "1.21.4", "82");
    }

    // Expanded versions/<rel_path> JAR: matching SHA-256 supplies Implementation-Version;
    // mismatched SHA-256 falls back to sha256:<12>.
    {
        let root = tempdir().unwrap();
        fs::write(root.path().join("run.sh"), "java -jar server.jar\n").unwrap();
        let expanded_path = root.path().join("versions/1.21.4/paper-1.21.4.jar");
        fs::create_dir_all(expanded_path.parent().unwrap()).unwrap();
        let inner_manifest = concat!(
            "Manifest-Version: 1.0\n",
            "Implementation-Title: Paper\n",
            "Implementation-Version: 1.21.4-212-main@abcdef1\n\n",
        );
        write_jar(
            &expanded_path,
            [("META-INF/MANIFEST.MF", inner_manifest.as_bytes())],
        );
        let actual_hash = sha256_file(&expanded_path);

        let outer_manifest = manifest_with_main(PAPERCLIP_MAIN);
        let matching_list = format!("{actual_hash}\t1.21.4\t1.21.4/paper-1.21.4.jar\n");
        write_jar(
            &root.path().join("server.jar"),
            [
                ("META-INF/MANIFEST.MF", outer_manifest.as_bytes()),
                ("META-INF/versions.list", matching_list.as_bytes()),
            ],
        );
        assert_identity(
            root.path(),
            LoaderKind::Paper,
            "1.21.4",
            "1.21.4-212-main@abcdef1",
        );

        let stale_hash = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
        let mismatched_list = format!("{stale_hash}\t1.21.4\t1.21.4/paper-1.21.4.jar\n");
        write_jar(
            &root.path().join("server.jar"),
            [
                ("META-INF/MANIFEST.MF", outer_manifest.as_bytes()),
                ("META-INF/versions.list", mismatched_list.as_bytes()),
            ],
        );
        assert_identity(root.path(), LoaderKind::Paper, "1.21.4", "sha256:fedcba987654");
    }
}

#[test]
fn modern_paperclip_rejects_corrupted_metadata_and_mismatched_brands() {
    let valid_hash = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let root = tempdir().unwrap();
    fs::write(root.path().join("run.sh"), "java -jar server.jar\n").unwrap();

    // Missing versions.list on a Paperclip entry must error instead of falling back.
    let paper_manifest = manifest_with_main(PAPERCLIP_MAIN);
    write_jar(
        &root.path().join("server.jar"),
        [("META-INF/MANIFEST.MF", paper_manifest.as_bytes())],
    );
    let err = format!("{:#}", identify(root.path(), "run.sh", LoaderKind::ALL).unwrap_err());
    assert!(err.contains("META-INF/versions.list"), "{err}");

    // Corrupted versions.list lines (bad columns, bad hash, path traversal, Windows paths).
    for bad_list in [
        "not-enough-columns\t1.21.4\n".to_owned(),
        "short_hash\t1.21.4\t1.21.4/paper-1.21.4.jar\n".to_owned(),
        format!("{valid_hash}\t1.21.4\t../paper-1.21.4.jar\n"),
        format!("{valid_hash}\t1.21.4\t/abs/paper-1.21.4.jar\n"),
        format!("{valid_hash}\t1.21.4\tC:/paper-1.21.4.jar\n"),
        format!("{valid_hash}\t1.21.4\t1.21.4\\paper-1.21.4.jar\n"),
    ] {
        write_jar(
            &root.path().join("server.jar"),
            [
                ("META-INF/MANIFEST.MF", paper_manifest.as_bytes()),
                ("META-INF/versions.list", bad_list.as_bytes()),
            ],
        );
        let err = format!("{:#}", identify(root.path(), "run.sh", LoaderKind::ALL).unwrap_err());
        assert!(err.contains("versions.list"), "{bad_list:?}: {err}");
    }

    // Mismatched Main-Class vs brand prefix or unknown fork must not be misidentified.
    let leaves_manifest = manifest_with_main(LEAVESCLIP_MAIN);
    for (manifest, rel_path) in [
        (&paper_manifest, "1.21.4/leaves-1.21.4.jar"),
        (&leaves_manifest, "1.21.4/paper-1.21.4.jar"),
        (&paper_manifest, "1.21.4/pufferfish-1.21.4.jar"),
    ] {
        let list = format!("{valid_hash}\t1.21.4\t{rel_path}\n");
        write_jar(
            &root.path().join("server.jar"),
            [
                ("META-INF/MANIFEST.MF", manifest.as_bytes()),
                ("META-INF/versions.list", list.as_bytes()),
            ],
        );
        let err = format!("{:#}", identify(root.path(), "run.sh", LoaderKind::ALL).unwrap_err());
        assert!(err.contains("no recognized loader"), "{rel_path}: {err}");
    }

    // Conflicting Leaves build-info (disagreeing MC version or brand) must error.
    let leaves_list = format!("{valid_hash}\t1.21.4\t1.21.4/leaves-1.21.4.jar\n");
    for bad_build_info in ["Leaves\t1.21.5\t82\n", "Paper\t1.21.4\t82\n"] {
        write_jar(
            &root.path().join("server.jar"),
            [
                ("META-INF/MANIFEST.MF", leaves_manifest.as_bytes()),
                ("META-INF/versions.list", leaves_list.as_bytes()),
                ("META-INF/build-info", bad_build_info.as_bytes()),
            ],
        );
        let err = format!("{:#}", identify(root.path(), "run.sh", LoaderKind::ALL).unwrap_err());
        assert!(err.contains("META-INF/build-info"), "{bad_build_info:?}: {err}");
    }
}

#[test]
fn legacy_paperclip_requires_verified_patched_jar_for_brand() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("run.sh"), "java -jar server.jar\n").unwrap();
    let outer_manifest = manifest_with_main(LEGACY_PAPERCLIP_MAIN);

    // Prepare an expanded cache/patched_1.16.5.jar for Purpur.
    let patched_path = root.path().join("cache/patched_1.16.5.jar");
    fs::create_dir_all(patched_path.parent().unwrap()).unwrap();
    let purpur_manifest = concat!(
        "Manifest-Version: 1.0\n",
        "Implementation-Title: CraftBukkit\n",
        "Implementation-Version: git-Purpur-1171 (MC: 1.16.5)\n\n",
    );
    write_jar(
        &patched_path,
        [("META-INF/MANIFEST.MF", purpur_manifest.as_bytes())],
    );
    let patched_hash_upper = sha256_file(&patched_path).to_ascii_uppercase();

    let props = format!(
        "version=1.16.5\n\
         originalHash=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\n\
         patchedHash={patched_hash_upper}\n\
         sourceUrl=https\\://launcher.mojang.com/v1/objects/example/server.jar\n"
    );
    write_jar(
        &root.path().join("server.jar"),
        [
            ("META-INF/MANIFEST.MF", outer_manifest.as_bytes()),
            ("patch.properties", props.as_bytes()),
        ],
    );

    // Verified patched JAR identifies Purpur accurately.
    assert_identity(
        root.path(),
        LoaderKind::Purpur,
        "1.16.5",
        "git-Purpur-1171 (MC: 1.16.5)",
    );

    // Tampered / mismatched patched JAR cannot establish brand.
    fs::write(&patched_path, b"not-matching").unwrap();
    let err = format!("{:#}", identify(root.path(), "run.sh", LoaderKind::ALL).unwrap_err());
    assert!(err.contains("no recognized loader"), "{err}");

    // Cold legacy Paperclip JAR (no cache/patched_1.16.5.jar) must not guess Paper vs Purpur.
    fs::remove_file(&patched_path).unwrap();
    let err = format!("{:#}", identify(root.path(), "run.sh", LoaderKind::ALL).unwrap_err());
    assert!(err.contains("no recognized loader"), "{err}");

    // Conflicting Implementation-Title vs Implementation-Version inside a verified patched JAR errors.
    let conflicting_manifest = concat!(
        "Manifest-Version: 1.0\n",
        "Implementation-Title: Paper\n",
        "Implementation-Version: git-Purpur-1171 (MC: 1.16.5)\n\n",
    );
    write_jar(
        &patched_path,
        [("META-INF/MANIFEST.MF", conflicting_manifest.as_bytes())],
    );
    let conflict_hash = sha256_file(&patched_path);
    let conflict_props = format!("version=1.16.5\npatchedHash={conflict_hash}\n");
    write_jar(
        &root.path().join("server.jar"),
        [
            ("META-INF/MANIFEST.MF", outer_manifest.as_bytes()),
            ("patch.properties", conflict_props.as_bytes()),
        ],
    );
    let err = format!("{:#}", identify(root.path(), "run.sh", LoaderKind::ALL).unwrap_err());
    assert!(err.contains("conflicting brand metadata"), "{err}");
}

#[test]
fn inspect_vanilla_patch_target_parses_modern_and_legacy_and_blocks_traversal() {
    let root = tempdir().unwrap();
    let jar_path = root.path().join("core.jar");
    let hash_upper = "D052F14000000000000000000000000000000000000000000000000000000001";
    let hash_lower = hash_upper.to_ascii_lowercase();

    // Modern META-INF/download-context.
    let download_context = format!(
        "{hash_upper}\thttps://piston-data.mojang.com/v1/objects/abc/server.jar\tmojang_26.3.jar\n"
    );
    write_jar(
        &jar_path,
        [("META-INF/download-context", download_context.as_bytes())],
    );
    assert_eq!(
        inspect_vanilla_patch_target(&jar_path).unwrap(),
        Some(VanillaPatchTarget {
            cache_relative_path: PathBuf::from("cache/mojang_26.3.jar"),
            sha256: hash_lower.clone(),
            upstream_url: Some(
                "https://piston-data.mojang.com/v1/objects/abc/server.jar".to_owned()
            ),
        })
    );

    // Legacy patch.properties with escaped Java Properties URL.
    let legacy_props = format!(
        "version=1.16.5\n\
         originalHash={hash_upper}\n\
         sourceUrl=https\\://launcher.mojang.com/v1/objects/def/server.jar\n"
    );
    write_jar(&jar_path, [("patch.properties", legacy_props.as_bytes())]);
    assert_eq!(
        inspect_vanilla_patch_target(&jar_path).unwrap(),
        Some(VanillaPatchTarget {
            cache_relative_path: PathBuf::from("cache/mojang_1.16.5.jar"),
            sha256: hash_lower.clone(),
            upstream_url: Some(
                "https://launcher.mojang.com/v1/objects/def/server.jar".to_owned()
            ),
        })
    );

    // Ordinary JAR without download-context or patch.properties returns Ok(None).
    write_jar(
        &jar_path,
        [("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\n\n".as_slice())],
    );
    assert_eq!(inspect_vanilla_patch_target(&jar_path).unwrap(), None);

    // Path-traversal and malformed filenames in download-context must be rejected.
    for bad_filename in [
        "../evil.jar",
        "/abs/path.jar",
        "sub/evil.jar",
        "..\\evil.jar",
        "C:evil.jar",
        "..",
        ".",
    ] {
        let bad_ctx = format!("{hash_lower}\thttps://example.invalid/server.jar\t{bad_filename}\n");
        write_jar(&jar_path, [("META-INF/download-context", bad_ctx.as_bytes())]);
        assert!(
            inspect_vanilla_patch_target(&jar_path).is_err(),
            "expected error for download-context filename {bad_filename:?}"
        );
    }

    // Path-traversal in legacy patch.properties version must also be rejected
    // (`\\` in Java `.properties` decodes to a literal backslash).
    for bad_version in ["../evil", "/abs", "a/b", "..\\\\evil", "C:1.16.5"] {
        let bad_props = format!("version={bad_version}\noriginalHash={hash_lower}\n");
        write_jar(&jar_path, [("patch.properties", bad_props.as_bytes())]);
        assert!(
            inspect_vanilla_patch_target(&jar_path).is_err(),
            "expected error for patch.properties version {bad_version:?}"
        );
    }
}

fn manifest_with_main(main_class: &str) -> String {
    format!("Manifest-Version: 1.0\nMain-Class: {main_class}\n\n")
}

fn assert_identity(root: &Path, expected_kind: LoaderKind, expected_mc: &str, expected_ver: &str) {
    let candidates = identify(root, "run.sh", LoaderKind::ALL).unwrap();
    let [candidate] = candidates.as_slice() else {
        panic!("expected one launch candidate, got {candidates:?}");
    };
    let (kind, loader_version) = candidate.metadata.loader.known().unwrap();
    assert_eq!(
        (
            kind,
            candidate.metadata.minecraft_version.as_str(),
            loader_version
        ),
        (expected_kind, expected_mc, expected_ver)
    );
}

fn write_jar<'a>(path: &Path, members: impl IntoIterator<Item = (&'a str, &'a [u8])>) {
    let mut zip = ZipWriter::new(fs::File::create(path).unwrap());
    for (name, bytes) in members {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
}

fn sha256_file(path: &Path) -> String {
    let mut file = fs::File::open(path).unwrap();
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher).unwrap();
    format!("{:x}", hasher.finalize())
}
