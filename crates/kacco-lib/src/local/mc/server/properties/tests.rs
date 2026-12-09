//! Focused tests for Java `.properties` codec edge cases, RCON provisioning, path confinement,
//! lossless editing, redaction, and permission preservation.

// Imports

use std::{
    fs,
    io::{BufReader, Cursor, Write},
};

use anyhow::Result;

use super::{
    codec::{parse_document, read_reader},
    *,
};
use crate::local::managed::config_doc::{ConfigMutation, ValueTypeHint};

fn read(text: &[u8]) -> Result<Properties> {
    let mut file = tempfile::NamedTempFile::new()?;
    file.write_all(text)?;
    Ok(
        Properties::read_selected(file.path(), &["enable-rcon", "rcon.port", "rcon.password"])?
            .unwrap(),
    )
}

#[test]
fn unrelated_invalid_values_and_comments_do_not_validate() -> Result<()> {
    let properties = read(b"# invalid \\uZZZZ\\\r\nenable-rcon=true\r\nmotd=\\uBAD\rmax-players=garbage\nrcon.port=25575\nrcon.password=secret\n")?;
    assert_eq!(properties.get("enable-rcon")?.as_deref(), Some("true"));
    assert_eq!(properties.get("rcon.port")?.as_deref(), Some("25575"));
    assert_eq!(properties.get("rcon.password")?.as_deref(), Some("secret"));
    Ok(())
}

#[test]
fn logical_lines_escaped_keys_duplicates_and_surrogates() -> Result<()> {
    let properties = read(b"rcon\\u002eport:1\nrcon.port  = 25575\nrcon.password=one\\\r\n  two\\\\three\\uD83D\\uDE00\nenable-rcon=true\n")?;
    assert_eq!(properties.get("rcon.port")?.as_deref(), Some("25575"));
    assert_eq!(
        properties.get("rcon.password")?.as_deref(),
        Some("onetwo\\three😀")
    );
    Ok(())
}

#[test]
fn unused_selected_values_are_not_decoded() -> Result<()> {
    let properties = read(b"enable-rcon=false\nrcon.port=\\uZZZZ\nrcon.password=\\uD800\n")?;
    assert_eq!(properties.get("enable-rcon")?.as_deref(), Some("false"));
    assert!(properties.get("rcon.port").is_err());
    assert!(properties.get("rcon.password").is_err());
    Ok(())
}

#[test]
fn rcon_creation_roundtrips_passwords_without_property_injection_or_overwrite() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("server.properties");
    let password = "  pass\\word=:#\nother=value\r\t世界😀";
    create_rcon(&path, 25590, password)?;
    let properties = Properties::read_selected(
        &path,
        &["enable-rcon", "rcon.port", "rcon.password", "other"],
    )?
    .unwrap();
    assert_eq!(properties.get("enable-rcon")?.as_deref(), Some("true"));
    assert_eq!(properties.get("rcon.port")?.as_deref(), Some("25590"));
    assert_eq!(properties.get("rcon.password")?.as_deref(), Some(password));
    assert_eq!(properties.get("other")?, None);
    let original = fs::read(&path)?;
    assert!(create_rcon(&path, 1, "replacement").is_err());
    assert_eq!(fs::read(path)?, original);
    Ok(())
}

#[test]
fn parse_bytes_matches_java_properties_edge_cases() -> Result<()> {
    let values = parse_bytes(
        b"a=old\na:new\nempty\n=x\nspace\\ key : =value  \ncontinued=hello\\\n  #part\\\r\n world\nescaped\\u003dkey=\\uD83D\\uDE00\ntrailing=abc\\",
    )?;
    for (key, value) in [
        ("", "x"),
        ("a", "new"),
        ("empty", ""),
        ("space key", "=value  "),
        ("continued", "hello#partworld"),
        ("escaped=key", "😀"),
        ("trailing", "abc"),
    ] {
        assert_eq!(values.get(key).map(String::as_str), Some(value), "{key}");
    }
    assert!(parse_bytes(br"broken=\u12xz").is_err());
    Ok(())
}

#[test]
fn upsert_key_preserves_document_collapses_duplicates_and_roundtrips_escapes() -> Result<()> {
    assert_eq!(
        upsert_key(None, "enable-rcon", "true")?,
        b"enable-rcon=true\n"
    );

    let crlf_doc = b"# header\r\n\r\nrcon\\u002eport : 1\r\nmotd = Keep # verbatim\r\nrcon.port=2\\\r\n  5575\r\nmax-players=20";
    let updated = upsert_key(Some(crlf_doc), "rcon.port", "25590")?;
    assert_eq!(
        updated,
        b"# header\r\n\r\nmotd = Keep # verbatim\r\nrcon.port=25590\r\nmax-players=20"
    );

    let appended = upsert_key(Some(&updated), "online-mode", "false")?;
    assert_eq!(
        appended,
        b"# header\r\n\r\nmotd = Keep # verbatim\r\nrcon.port=25590\r\nmax-players=20\r\nonline-mode=false\r\n"
    );

    let mixed = b"\t! comment\\\r\n  k=old\rkeep=left\\\\\r\n k=ne\\\r  #part\\\n \t\r";
    // Split CRLF, backslash runs and leading whitespace across BufRead buffer fills.
    let mut reader = BufReader::with_capacity(1, Cursor::new(mixed));
    let properties = read_reader(&mut reader, None)?;
    assert_eq!(properties.get("k")?.as_deref(), Some("ne#part"));
    assert_eq!(
        upsert_key(Some(mixed), "k", "new")?,
        b"\t! comment\\\r\nkeep=left\\\\\r\nk=new\r"
    );

    let trailing_cont = upsert_key(Some(b"other=abc\\"), "added", "1")?;
    let parsed_cont = parse_bytes(&trailing_cont)?;
    assert_eq!(parsed_cont.get("other").map(String::as_str), Some("abc"));
    assert_eq!(parsed_cont.get("added").map(String::as_str), Some("1"));

    let trailing_cr_cont = upsert_key(Some(b"other=abc\\\r"), "added", "1")?;
    let parsed_cr_cont = parse_bytes(&trailing_cr_cont)?;
    assert_eq!(parsed_cr_cont.get("other").map(String::as_str), Some("abc"));
    assert_eq!(parsed_cr_cont.get("added").map(String::as_str), Some("1"));

    let key = " #!k=e:y\\ \t\n\r\u{c}😀";
    let value = "  v a\\l=:#!\n\r\t\u{c}世界😀  ";
    let encoded = upsert_key(None, key, value)?;
    let parsed = parse_bytes(&encoded)?;
    assert_eq!(parsed.get(key).map(String::as_str), Some(value));
    Ok(())
}

#[test]
fn rcon_version_threshold_matches_1_9_pre4_across_release_formats() {
    for supported in [
        "1.9-pre4",
        "1.9-pre5",
        "1.9-rc1",
        "1.9",
        "1.9.4",
        "1.12.2",
        "1.21.11",
        "26.1",
        "26.3-snapshot-1",
        "16w14a",
        "24w14a",
    ] {
        assert!(supports_rcon_properties(supported), "{supported}");
    }
    for unsupported in [
        "1.2.5",
        "1.7.10",
        "1.8.9",
        "1.9-pre1",
        "1.9-pre3",
        "1.9-pre4garbage",
        "1.9-rc1extra",
        "16w07b",
        "15w51b",
        "custom",
        "",
    ] {
        assert!(!supports_rcon_properties(unsupported), "{unsupported}");
    }
}

#[test]
fn properties_path_rejects_escape_reserved_paths_and_non_regular_files() -> Result<()> {
    let root = tempfile::tempdir()?;
    let ok = properties_path_from_launch(root.path(), None)?;
    let mut launch = super::super::config::vanilla_server()?.launch;
    launch.process.working_directory = Some(".".into());
    assert_eq!(properties_path_from_launch(root.path(), Some(&launch))?, ok);

    let layout = crate::config::layout::current();
    let meta_sub = format!("{}/subdir", layout.meta_dir_name());
    let manifest_name = layout.workspace_manifest_name().to_owned();
    let manifest_sub = format!("{}/subdir", layout.workspace_manifest_name());
    for bad_cwd in [
        "../outside",
        "/absolute",
        "sub/../work",
        meta_sub.as_str(),
        "conf.toml",
        "conf.toml/subdir",
        "launch.toml",
        "launch.toml/subdir",
        manifest_name.as_str(),
        manifest_sub.as_str(),
    ] {
        launch.process.working_directory = Some(bad_cwd.into());
        assert!(
            properties_path_from_launch(root.path(), Some(&launch)).is_err(),
            "{bad_cwd}"
        );
    }

    fs::write(root.path().join("server.jar"), b"jar")?;
    for bad_file_cwd in ["server.jar", "server.jar/subdir"] {
        launch.process.working_directory = Some(bad_file_cwd.into());
        assert!(
            properties_path_from_launch(root.path(), Some(&launch)).is_err(),
            "{bad_file_cwd}"
        );
    }

    fs::create_dir(&ok)?;
    assert!(properties_path_from_launch(root.path(), None).is_err());
    fs::remove_dir(&ok)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;

        let outside = tempfile::tempdir()?;
        symlink(outside.path(), root.path().join("escape"))?;
        launch.process.working_directory = Some("escape/missing".into());
        assert!(properties_path_from_launch(root.path(), Some(&launch)).is_err());

        let meta_name = layout.meta_dir_name();
        fs::create_dir(root.path().join(meta_name))?;
        symlink(meta_name, root.path().join("reserved"))?;
        launch.process.working_directory = Some("reserved/missing".into());
        assert!(properties_path_from_launch(root.path(), Some(&launch)).is_err());

        // Even a dangling file symlink must not be mistaken for a missing file.
        symlink(outside.path().join("missing"), &ok)?;
        assert!(properties_path_from_launch(root.path(), None).is_err());
    }
    Ok(())
}

#[test]
fn invalid_ports_keep_launch_and_init_distinct_from_missing_fields() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("server.properties");
    for bad in ["25575 ", "0", "65536"] {
        fs::write(
            &path,
            format!("enable-rcon=true\nrcon.port={bad}\nrcon.password=pw\nserver-port={bad}\n"),
        )?;
        assert!(matches!(
            inspect_rcon_for_init(&path),
            InitRconProbe::NeedsPrompt {
                currently_enabled: true,
                existing_port: None,
                has_password: true,
                invalid_port: Some(_),
            }
        ));
        assert!(prepare_explicit_rcon(&path, None, None).is_err());
        let properties = Properties::read(&path)?.unwrap();
        assert_eq!(
            properties.rcon().endpoint_config(),
            RconEndpointConfig::Invalid
        );
        assert!(matches!(
            properties.server_port()?,
            PortField::Invalid { .. }
        ));
    }
    let properties =
        parse_document(b"enable-rcon=true\nrcon.password=pw\nserver-ip=::\nserver-port=65535")?;
    assert_eq!(
        properties.rcon().endpoint_config(),
        RconEndpointConfig::Configured {
            host: "::1".into(),
            port: DEFAULT_RCON_PORT,
            default_port: true,
        }
    );
    assert!(matches!(properties.server_port()?, PortField::Valid(port) if port.get() == 65535));
    let properties =
        parse_document(b"enable-rcon=true\nrcon.password=pw\nrcon.port=\nserver-port=")?;
    assert_eq!(
        properties.rcon().endpoint_config(),
        RconEndpointConfig::Invalid
    );
    assert_eq!(properties.server_port()?, PortField::Empty);

    let properties = parse_document(b"enable-rcon=true\nrcon.port=25575\nrcon.password=")?;
    assert_eq!(
        properties.rcon().endpoint_config(),
        RconEndpointConfig::Invalid
    );

    fs::write(&path, "enable-rcon=false\nrcon.port=\\uZZZZ\n")?;
    let selected = Properties::read_selected(&path, RCON_KEYS)?.unwrap();
    assert_eq!(
        selected.rcon().endpoint_config(),
        RconEndpointConfig::Disabled
    );
    Ok(())
}

#[test]
fn init_rcon_probe_explicit_and_interactive_flows_preserve_properties() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("server.properties");

    assert_eq!(
        inspect_rcon_for_init(&path),
        InitRconProbe::NeedsPrompt {
            currently_enabled: false,
            existing_port: None,
            has_password: false,
            invalid_port: None,
        }
    );

    assert!(prepare_explicit_rcon(&path, None, None).is_err());
    assert!(prepare_explicit_rcon(&path, Some(25580), None).is_err());
    let plan = prepare_explicit_rcon(&path, Some(25580), Some("s3cr3t".into()))?;
    assert_eq!(apply_prepared_rcon(&path, plan)?, 25580);
    assert_eq!(inspect_rcon_for_init(&path), InitRconProbe::AlreadyComplete);

    fs::write(
        &path,
        "# keep me\nenable-rcon=true\nrcon.port=25590\nrcon.password=\n",
    )?;
    assert_eq!(
        inspect_rcon_for_init(&path),
        InitRconProbe::NeedsPrompt {
            currently_enabled: true,
            existing_port: Some(25590),
            has_password: false,
            invalid_port: None,
        }
    );
    assert!(prepare_explicit_rcon(&path, None, None).is_err());
    apply_disable_rcon(&path)?;
    let after_disable = fs::read_to_string(&path)?;
    assert!(after_disable.contains("# keep me\n"));
    assert!(after_disable.contains("enable-rcon=false\n"));

    let enabled = apply_interactive_enable(&path, None, true)?;
    assert_eq!(enabled.port, 25590);
    assert!(
        enabled
            .generated_password
            .as_deref()
            .is_some_and(|p| !p.is_empty())
    );
    assert_eq!(inspect_rcon_for_init(&path), InitRconProbe::AlreadyComplete);

    fs::write(&path, "bad=\\uZZZZ\n")?;
    assert!(matches!(
        inspect_rcon_for_init(&path),
        InitRconProbe::ParseFailed { .. }
    ));
    assert!(prepare_explicit_rcon(&path, Some(25575), Some("pw".into())).is_err());
    Ok(())
}

#[test]
fn lossless_remove_ordered_lazy_repair_redaction_and_permissions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let path = root.join("server.properties");

    let sample = b"# Header comment\r\n\r\ndup=first\r\nkeep=line1\\\r\n  line2\r\ndup:second\r\n=empty_key\r\n";
    let (after_rm, removed) = remove_key(sample, "dup")?;
    assert!(removed);
    let (after_rm, removed_empty) = remove_key(&after_rm, "")?;
    assert!(removed_empty);
    assert_eq!(after_rm, b"# Header comment\r\n\r\nkeep=line1\\\r\n  line2\r\n");
    let (after_noop, removed_again) = remove_key(&after_rm, "dup")?;
    assert!(!removed_again);
    assert_eq!(after_noop, after_rm);

    let ordered = parse_ordered(b"b=1\na=2\nb=3\nc=4\n")?;
    assert_eq!(
        ordered,
        vec![
            ("b".to_owned(), "3".to_owned()),
            ("a".to_owned(), "2".to_owned()),
            ("c".to_owned(), "4".to_owned()),
        ]
    );

    // bind_mutations rejects explicit --type, list ops, and non-string patch values.
    assert!(
        bind_mutations(&[ConfigMutation::Set {
            expr: "motd=hi".into(),
            value_type: ValueTypeHint::String,
        }])
        .is_err()
    );
    assert!(
        bind_mutations(&[ConfigMutation::Set {
            expr: "motd+=hi".into(),
            value_type: ValueTypeHint::Auto,
        }])
        .is_err()
    );
    assert!(
        bind_mutations(&[ConfigMutation::Patch {
            patch: serde_json::json!({ "max-players": 20 }),
        }])
        .is_err()
    );

    fs::write(
        &path,
        b"# Comment above secret\nbroken=\\uZZZZ\nserver-port=25565\nrcon.password=topsecret\nrcon.password=\n",
    )?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;
    }
    let canonical_path = fs::canonicalize(&path)?;
    let (got_path, port_entries) = get_properties(root, &["server-port".into()], None)?;
    assert_eq!(got_path, canonical_path);
    assert_eq!(port_entries[0].value, serde_json::json!("25565"));

    let bound_repair = bind_mutations(&[ConfigMutation::Set {
        expr: "broken=fixed".into(),
        value_type: ValueTypeHint::Auto,
    }])?;
    let repaired = mutate_properties(root, &bound_repair, false, false, false)?;
    assert!(repaired.changed);
    assert_eq!(repaired.changes[0].before, None);
    assert_eq!(repaired.changes[0].after, Some(serde_json::json!("fixed")));

    // Shadowed earlier rcon.password=topsecret still enforces Unix 0o600 on save.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&path)?.permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    // Overwrite rcon.password cleanly via bind_mutations and verify redaction vs explicit get.
    let bound_pw = bind_mutations(&[ConfigMutation::Patch {
        patch: serde_json::json!({ "rcon.password": "topsecret" }),
    }])?;
    mutate_properties(root, &bound_pw, false, false, false)?;
    let (_, pw_entries) = get_properties(root, &["rcon.password".into()], None)?;
    assert_eq!(pw_entries[0].value, serde_json::json!("topsecret"));

    let (shown_path, shown) = show_properties(root, true, false)?;
    assert_eq!(shown_path, canonical_path);
    assert_eq!(shown.data["rcon.password"], serde_json::json!("<redacted>"));
    assert_eq!(shown.secrets_redacted, vec!["rcon.password".to_owned()]);
    let raw = shown.raw.as_deref().unwrap();
    assert!(raw.contains("# Comment above secret\n"), "{raw}");
    assert!(raw.contains("rcon.password=<redacted>\n"), "{raw}");
    assert!(!raw.contains("topsecret"), "{raw}");

    let (_, shown_plain) = show_properties(root, true, true)?;
    assert_eq!(
        shown_plain.data["rcon.password"],
        serde_json::json!("topsecret")
    );
    assert!(
        shown_plain
            .raw
            .as_deref()
            .unwrap()
            .contains("rcon.password=topsecret")
    );
    Ok(())
}
