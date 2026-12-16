//! Import preservation, configuration ownership, runtime overrides and publication boundaries.

use super::*;
use crate::local::{loader::LoaderKind, mc::server::identify};

#[test]
fn authentication_import_uses_manifest_identity_and_preserves_foreign_operands() {
    use std::io::Write;
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("agents")).unwrap();
    let mut archive =
        zip::ZipWriter::new(fs::File::create(root.path().join("agents/renamed.jar")).unwrap());
    archive
        .start_file(
            "META-INF/MANIFEST.MF",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
    archive
        .write_all(
            b"Manifest-Version: 1.0\r\nPremain-Class: moe.yushi.authlibinjector.Premain\r\n\r\n",
        )
        .unwrap();
    archive.finish().unwrap();
    fs::write(root.path().join("agents/foreign.jar"), b"foreign agent").unwrap();
    fs::write(root.path().join("run.sh"), "cd agents\njava '-javaagent:renamed.jar=https://example.com/api/?a=b' -Dauthlibinjector.debug -Dauthlibinjector.noLogFile=false -Dauthlibinjector.future=x -Dauthlibinjector.httpdPort=invalid -javaagent:foreign.jar=opaque -cp '-Dauthlibinjector.profileKey=disabled' cpw.mods.bootstraplauncher.BootstrapLauncher --fml.forgeGroup net.minecraftforge --fml.mcVersion 1.21.1 --fml.forgeVersion 52.0.1\n").unwrap();
    let candidate = identify::identify(root.path(), "run.sh", LoaderKind::ALL)
        .unwrap()
        .remove(0);
    let conf = decode_conf(&candidate.configuration.template().unwrap()).unwrap();
    let auth = conf.authlib_injector.unwrap();
    assert_eq!(auth.jar.as_deref(), Some("agents/renamed.jar"));
    assert_eq!(auth.api_url, "https://example.com/api/?a=b");
    assert_eq!(auth.debug, ["verbose", "authlib"]);
    assert_eq!(auth.no_log_file, Some(true));
    assert!(auth.profile_key.is_none());
    assert_eq!(
        candidate.configuration.launch.jvm.extra_arguments,
        [
            "-Dauthlibinjector.future=x",
            "-Dauthlibinjector.httpdPort=invalid",
            "-javaagent:foreign.jar=opaque",
            "-cp",
            "-Dauthlibinjector.profileKey=disabled"
        ]
    );

    let mut duplicate = candidate.launch.clone();
    duplicate
        .command
        .jvm
        .push("-javaagent:renamed.jar=https://other.example/".into());
    assert!(draft(root.path(), &duplicate).is_err());

    // A missing agent cannot silently survive initialization as an unrecognized raw option.
    fs::remove_file(root.path().join("agents/renamed.jar")).unwrap();
    let error = draft(root.path(), &candidate.launch).unwrap_err();
    assert!(format!("{error:#}").contains("imported Java agent JAR"));
    for argument in ["-javaagent:missing.jar", "-javaagent:missing.jar=opaque"] {
        let mut launch = candidate.launch.clone();
        launch.command.jvm = vec![argument.into()];
        assert!(draft(root.path(), &launch).is_err());
    }
}

#[test]
fn authentication_overrides_can_set_fields_in_an_absent_optional_table() {
    let mut changes = ConfigurationOverrides::default();
    for assignment in [
        "authlib-injector.apiUrl=https://example.com/",
        "authlib-injector.debug=verbose",
        "authlib-injector.debug:=",
        "authlib-injector.debug+=['authlib', 'dumpClass']",
        "authlib-injector.jar=",
    ] {
        changes.parse(assignment).unwrap();
    }
    assert!(changes.set("authlib-injector.apiUrl", "other").is_err());
    let conf = decode_conf_with_overrides("[java]", &changes).unwrap();
    let auth = conf.authlib_injector.unwrap();
    assert_eq!(auth.debug, ["authlib", "dumpClass"]);
    assert!(auth.manual_jar().is_none());
    assert!(decode_conf("[java]").unwrap().authlib_injector.is_none());
    assert!(decode_conf("[java]\n[authlib-injector]").is_err());
    assert!(decode_conf("[java]\n[authlib-injector]\napiUrl='https://example.com/'\nnoLogFile=false\n[jvm]\nextraArguments=['-Dauthlibinjector.noLogFile']").is_err());
}

fn candidate(root: &Path, options: &str) -> identify::ServerCandidate {
    fs::write(root.join("run.sh"), format!("java {options} cpw.mods.bootstraplauncher.BootstrapLauncher --fml.forgeGroup net.minecraftforge --fml.mcVersion 1.21.1 --fml.forgeVersion 52.0.1 --launchTarget forge_server nogui\n")).unwrap();
    identify::identify(root, "run.sh", LoaderKind::ALL)
        .unwrap()
        .remove(0)
}

#[test]
fn imported_values_are_active_and_absent_values_remain_comments() {
    let root = tempfile::tempdir().unwrap();
    let candidate = candidate(
        root.path(),
        "-Xmx24G -Xms1G -Xss20M -XX:+UseG1GC -Dloader.fixed=yes -cp '-Xmx2G'",
    );
    let text = candidate.configuration.template().unwrap();
    let conf = decode_conf(&text).unwrap();
    assert_eq!(conf.java.executable.as_deref(), Some("java"));
    assert_eq!(conf.jvm.heap.maximum.as_deref(), Some("24G"));
    assert_eq!(conf.jvm.heap.initial.as_deref(), Some("1G"));
    assert_eq!(conf.jvm.thread_stack.as_deref(), Some("20M"));
    assert_eq!(conf.jvm.gc.collector, Some(Collector::G1));
    assert!(conf.jvm.heap.maximum_percentage.is_none());
    assert!(conf.jvm.memory.pre_touch.is_none());
    assert_eq!(
        candidate.configuration.launch.jvm.extra_arguments,
        ["-Dloader.fixed=yes", "-cp", "-Xmx2G"]
    );
    let empty = decode_conf(&template::default_template()).unwrap();
    assert!(empty.jvm_arguments().unwrap().is_empty());
    assert!(empty.server_arguments().is_empty());
    assert!(empty.java.executable.is_none());
    assert_eq!(empty.restart_on.rules.len(), 1);
    assert_eq!(empty.restart_on.rules[0].name.as_deref(), Some("watchdog"));

    // The uncommented conf.template.toml itself must stay a complete, valid ServerConfig.
    let full = decode_conf(template::CONF_TEMPLATE).unwrap();
    assert_eq!(full.restart_on.rules.len(), 3);

    // Vanilla `new` draft activates [java], [server].nogui, and the default watchdog restart rule
    // right below [server], while keeping the remaining [[restart_on]] examples commented.
    let vanilla = vanilla_server().unwrap().template().unwrap();
    let vanilla_conf = decode_conf(&vanilla).unwrap();
    assert_eq!(vanilla_conf.server.nogui, Some(true));
    assert_eq!(vanilla_conf.restart_on.rules.len(), 1);
    assert_eq!(
        vanilla_conf.restart_on.rules[0].name.as_deref(),
        Some("watchdog")
    );
    let server_pos = vanilla.find("[server]").unwrap();
    let restart_pos = vanilla.find("\n[[restart_on]]").unwrap();
    let commented_restart_pos = vanilla.find("# [[restart_on]]").unwrap();
    let app_pos = vanilla.find("# [application]").unwrap();
    assert!(
        server_pos < restart_pos
            && restart_pos < commented_restart_pos
            && commented_restart_pos < app_pos
    );
}

#[test]
fn ordered_unlock_dependencies_and_unpaired_young_sizes_stay_in_one_extra_region() {
    let root = tempfile::tempdir().unwrap();
    let candidate = candidate(
        root.path(),
        "-XX:+UnlockExperimentalVMOptions -XX:+UseEpsilonGC -XX:-UnlockExperimentalVMOptions -XX:NewSize=128M -XX:MaxNewSize=256M",
    );
    let conf = decode_conf(&candidate.configuration.template().unwrap()).unwrap();
    assert_eq!(
        conf.jvm.extra_arguments,
        [
            "-XX:+UnlockExperimentalVMOptions",
            "-XX:+UseEpsilonGC",
            "-XX:-UnlockExperimentalVMOptions",
            "-XX:NewSize=128M",
            "-XX:MaxNewSize=256M"
        ]
    );
    assert!(conf.jvm.heap.young.is_none());
    assert!(conf.jvm.gc.collector.is_none());
    assert!(
        candidate
            .configuration
            .launch
            .jvm
            .extra_arguments
            .is_empty()
    );
    for text in [
        "[java]\n[jvm.heap]\nmaximum='1G'\n[jvm]\nextraArguments=['-XX:MaxHeapSize=2G']",
        "[java]\n[jvm.gc]\nstringDeduplication=true\n[jvm]\nextraArguments=['-XX:-UseStringDeduplication']",
        "[java]\n[jvm.heap]\ninitial='2G'\nmaximum='1G'",
        "[java]\n[jvm.gc]\ncollector='parallel'\n[jvm]\nextraArguments=['-XX:+UseParallelOldGC']",
    ] {
        assert!(decode_conf(text).is_ok(), "{text}");
    }
    assert!(
        decode_conf("[java]\n[jvm.memory]\nextraArguments=['-XX:NewRatio=2']").is_err(),
        "removed jvm.memory.extraArguments must be rejected by strict schema"
    );
}

#[test]
fn import_retains_existing_conf_bytes_and_invalid_preserved_conf_blocks_publication() {
    let root = tempfile::tempdir().unwrap();
    let publish_import = |identity: &crate::local::mc::server::MinecraftServerMetadata,
                          draft: Option<&ConfigurationDraft>,
                          policy: OverwritePolicy| {
        let lock = ServerLock::acquire_write(root.path()).unwrap();
        commit_import(
            root.path(),
            &lock,
            identity,
            draft,
            &ConfigurationOverrides::default(),
            policy,
        )
    };
    let initial = candidate(root.path(), "-Xmx2G");
    publish_import(
        &initial.metadata,
        Some(&initial.configuration),
        OverwritePolicy::default(),
    )
    .unwrap();
    let conf = b"# user formatting\r\n[java]\r\n# executable = 'other'\r\n\r\n[jvm.heap]\r\nmaximum='3G'\r\n";
    fs::write(root.path().join("conf.toml"), conf).unwrap();
    let next = candidate(root.path(), "-Xmx4G");
    let force = OverwritePolicy {
        replace_registration: true,
        replace_conf: false,
        preserve_conf_with_overrides: false,
    };
    publish_import(&next.metadata, Some(&next.configuration), force).unwrap();
    assert_eq!(fs::read(root.path().join("conf.toml")).unwrap(), conf);
    let read_lock = ServerLock::acquire_read(root.path()).unwrap();
    let snapshot =
        read_snapshot_locked(root.path(), &read_lock, &ConfigurationOverrides::default()).unwrap();
    assert_eq!(snapshot.metadata, next.metadata);
    assert_eq!(
        snapshot.revision,
        read_revision_locked(root.path(), &read_lock).unwrap()
    );
    assert_eq!(snapshot.conf_hash, blake3::hash(conf).to_hex().to_string());
    assert_eq!(snapshot.conf.jvm.heap.maximum.as_deref(), Some("3G"));
    drop(read_lock);
    let old_launch = fs::read(root.path().join("launch.toml")).unwrap();
    fs::write(root.path().join("conf.toml"), "[java]\nunknown = true").unwrap();
    assert!(publish_import(&next.metadata, Some(&next.configuration), force).is_err());
    assert_eq!(
        fs::read(root.path().join("launch.toml")).unwrap(),
        old_launch
    );
    assert!(
        publish_import(
            &next.metadata,
            Some(&next.configuration),
            OverwritePolicy {
                replace_registration: false,
                replace_conf: true,
                preserve_conf_with_overrides: false,
            }
        )
        .is_err()
    );
    publish_import(
        &next.metadata,
        Some(&next.configuration),
        OverwritePolicy {
            replace_registration: true,
            replace_conf: true,
            preserve_conf_with_overrides: false,
        },
    )
    .unwrap();
    assert_eq!(
        decode_conf(&fs::read_to_string(root.path().join("conf.toml")).unwrap())
            .unwrap()
            .jvm
            .heap
            .maximum
            .as_deref(),
        Some("4G")
    );
}

#[test]
fn effective_port_override_is_used_for_prepared_argument_context() -> Result<()> {
    use crate::local::mc::server::{ServerLoader, launch};

    let root = tempfile::tempdir()?;
    let mut draft = vanilla_server()?;
    draft.launch.application.extra_arguments = vec!["--config".into(), "--port".into()];
    {
        let lock = ServerLock::acquire_write(root.path())?;
        commit_import(
            root.path(),
            &lock,
            &MinecraftServerMetadata {
                version: SERVER_METADATA_VERSION,
                minecraft_version: "1.21.1".into(),
                loader: ServerLoader::Vanilla,
            },
            Some(&draft),
            &ConfigurationOverrides::default(),
            OverwritePolicy::default(),
        )?;
    }
    fs::write(
        root.path().join("conf.toml"),
        "[java]\n[server]\nport=25565\n",
    )?;
    fs::create_dir(root.path().join("server.properties"))?;

    let mut overrides = ConfigurationOverrides::default();
    let executable = std::env::current_exe()?;
    overrides.set(
        "java.executable",
        executable.to_str().context("non-UTF-8 test executable")?,
    )?;
    overrides.parse("server.port=25566")?;
    let prepared = tokio::runtime::Builder::new_current_thread()
        .build()?
        .block_on(launch::prepare_launch_with_progress(
            root.path(),
            &overrides,
            None,
            || panic!("preparing a vanilla launch must not download"),
            &|_| Ok(()),
        ))?;
    assert_eq!(
        prepared.argument_port,
        ArgumentPort::Specified(std::num::NonZeroU16::new(25566).unwrap())
    );
    Ok(())
}

#[test]
fn runtime_overrides_follow_schema_and_order_list_operations_before_final_validation() {
    let source = "[java]\n[jvm.heap]\ninitial='3G'\nmaximum='2G'\n[jvm]\nextraArguments=['-Doriginal=yes']\n";
    let mut overrides = ConfigurationOverrides::default();
    for assignment in [
        "jvm.heap.initial=1G",
        "jvm.heap.maximum=4G",
        "jvm.gc.collector=g1",
        "server.world=1e3",
        "server.port=25566",
        "server.nogui=false",
        "jvm.heap.maximumRAM=8589934592",
        "jvm.extraArguments=-Ddiscard=yes",
        "jvm.extraArguments:=",
        "jvm.extraArguments=-Done=1",
        "jvm.extraArguments+-Dtwo=2",
        "jvm.extraArguments+=['-Dthree=3', '-Dfour=4']",
        "application.extraArguments:=['', '中文 world']",
        "application.extraArguments+=123",
        "application.extraArguments+=true",
    ] {
        overrides.parse(assignment).unwrap();
    }
    let wire = serde_json::to_vec(&overrides).unwrap();
    let transmitted: ConfigurationOverrides = serde_json::from_slice(&wire).unwrap();
    let effective = decode_conf_with_overrides(source, &transmitted).unwrap();
    assert_eq!(effective.jvm.heap.maximum.as_deref(), Some("4G"));
    assert_eq!(
        effective.jvm.heap.maximum_ram.as_deref(),
        Some("8589934592")
    );
    assert_eq!(effective.server.world.as_deref(), Some("1e3"));
    assert_eq!(effective.server.port, Some(25566));
    assert_eq!(effective.server.nogui, Some(false));
    assert_eq!(effective.jvm.gc.collector, Some(Collector::G1));
    assert_eq!(
        effective.jvm.extra_arguments,
        ["-Done=1", "-Dtwo=2", "-Dthree=3", "-Dfour=4"]
    );
    assert_eq!(
        effective.application.extra_arguments,
        ["", "中文 world", "123", "true"]
    );
    assert!(overrides.set("jvm.heap.maximum", "8G").is_err());
    for invalid in [
        "unknown.field=1",
        "jvm={}",
        "server.port+=1",
        "server.port=hello",
        "server.port=65536",
        "server.nogui=1",
        "jvm.extraArguments:=[1]",
        "jvm.gc.collector=auto",
        "jvm.memory.extraArguments=-XX:NewRatio=2",
        "jvm.memory.auto.heapFraction=0.7",
        "jvm.memory.auto.reserve=1G",
    ] {
        let mut changes = ConfigurationOverrides::default();
        assert!(changes.parse(invalid).is_err(), "{invalid}");
    }
    let mut extra_override = ConfigurationOverrides::default();
    extra_override.parse("jvm.extraArguments=-Xmx2G").unwrap();
    let overridden =
        decode_conf_with_overrides("[java]\n[jvm.heap]\nmaximum='1G'", &extra_override).unwrap();
    assert_eq!(overridden.jvm_arguments().unwrap(), ["-Xmx1G", "-Xmx2G"]);
}

#[test]
fn imports_preserve_foreign_absolute_java_and_application_operand_boundaries() {
    let root = tempfile::tempdir().unwrap();
    let mut launch = candidate(root.path(), "").launch;
    launch.path_separator = ';';
    launch.directory.push("run");
    for executable in [r"C:\jdk\bin\java.exe", r"\\host\share\java.exe"] {
        launch.executable = executable.into();
        let imported = draft(root.path(), &launch).unwrap();
        let conf = decode_conf(&imported.template().unwrap()).unwrap();
        assert_eq!(conf.java.executable.as_deref(), Some(executable));
    }
    launch.command.application = [
        "--universe",
        "nogui",
        "--config",
        "--port",
        "--world",
        "world",
        "--port",
        "25566",
        "--demo",
    ]
    .map(String::from)
    .into();
    let imported = draft(root.path(), &launch).unwrap();
    let conf = decode_conf(&imported.template().unwrap()).unwrap();
    assert_eq!(conf.server.nogui, None);
    assert_eq!(conf.server.port, Some(25566));
    assert_eq!(conf.server.world.as_deref(), Some("world"));
    assert_eq!(
        imported.launch.application.extra_arguments,
        ["--universe", "nogui", "--config", "--port", "--demo"]
    );
    launch.command.application = ["--custom", "nogui", "--port", "25566"]
        .map(String::from)
        .into();
    let imported = draft(root.path(), &launch).unwrap();
    assert_eq!(
        imported.launch.application.extra_arguments,
        launch.command.application
    );
    assert!(
        decode_conf(&imported.template().unwrap())
            .unwrap()
            .server
            .port
            .is_none()
    );
    launch.command.jvm = [
        "-Dnote=IgnoreUnrecognizedVMOptions",
        "-XX:+PrintCompilation",
    ]
    .map(String::from)
    .into();
    let imported = draft(root.path(), &launch).unwrap();
    assert_eq!(
        imported.launch.jvm.extra_arguments,
        ["-Dnote=IgnoreUnrecognizedVMOptions"]
    );
    assert_eq!(
        decode_conf(&imported.template().unwrap())
            .unwrap()
            .jvm
            .extra_arguments,
        ["-XX:+PrintCompilation"]
    );
    for arguments in [
        ["-XX:+UnlockDiagnosticVMOptions", "-XX:+DebugNonSafepoints"],
        [
            "-XX:+IgnoreUnrecognizedVMOptions",
            "-XX:+FutureUnknownOption",
        ],
    ] {
        launch.command.jvm = arguments.map(String::from).into();
        let imported = draft(root.path(), &launch).unwrap();
        assert!(imported.launch.jvm.extra_arguments.is_empty());
        let conf = decode_conf(&imported.template().unwrap()).unwrap();
        assert_eq!(conf.jvm.extra_arguments, arguments);
    }
}

#[test]
fn imports_preserve_raw_repetition_and_unrepresentable_application_values() {
    let root = tempfile::tempdir().unwrap();
    for jvm in [
        "-Xms0 -Xmxnot-a-Java-size -Xss0 -XX:MaxDirectMemorySize=0",
        "-Xmx1G -Xmx2G -XX:+UseG1GC -XX:+UseZGC",
    ] {
        let candidate = candidate(root.path(), jvm);
        let conf = decode_conf(&candidate.configuration.template().unwrap()).unwrap();
        assert_eq!(conf.jvm_arguments().unwrap(), candidate.launch.command.jvm);
    }
    let negated_gc = candidate(root.path(), "-XX:-UseG1GC -XX:+UseG1GC");
    let negated_gc_conf = decode_conf(&negated_gc.configuration.template().unwrap()).unwrap();
    assert!(negated_gc_conf.jvm.gc.collector.is_none());
    assert_eq!(
        negated_gc_conf.jvm.extra_arguments,
        ["-XX:-UseG1GC", "-XX:+UseG1GC"]
    );
    let mut launch = candidate(root.path(), "").launch;
    for application in [
        vec!["--port", "not-a-port", "--world", ""],
        vec!["--port", "25565", "--port", "25566"],
        vec!["nogui", "--config"],
    ] {
        launch.command.application = application.into_iter().map(String::from).collect();
        let draft = draft(root.path(), &launch).unwrap();
        assert_eq!(
            draft.launch.application.extra_arguments,
            launch.command.application
        );
        let conf = decode_conf(&draft.template().unwrap()).unwrap();
        assert!(conf.server_arguments().is_empty());
    }
}

#[test]
fn independent_exports_keep_per_command_environment_snapshots() {
    let root = tempfile::tempdir().unwrap();
    let launch = "java cpw.mods.bootstraplauncher.BootstrapLauncher --fml.forgeGroup net.minecraftforge --fml.mcVersion 1.21.1 --fml.forgeVersion 52.0.1\n";
    fs::write(root.path().join("child.sh"), launch).unwrap();
    fs::write(root.path().join("run.sh"), format!("EXPORTED='first value'\nLOCAL_ONLY=private\nexport EXPORTED LATER\nLATER=later\nsh ./child.sh\nEXPORTED='second value'\n{launch}")).unwrap();
    let candidates = identify::identify(root.path(), "run.sh", LoaderKind::ALL).unwrap();
    assert_eq!(candidates.len(), 2);
    for (candidate, value) in candidates.iter().zip(["first value", "second value"]) {
        let environment = &candidate.configuration.launch.process.environment;
        assert_eq!(environment.get("EXPORTED").map(String::as_str), Some(value));
        assert_eq!(environment.get("LATER").map(String::as_str), Some("later"));
        assert!(!environment.contains_key("LOCAL_ONLY"));
    }
}

#[test]
fn aikar_style_unlock_and_non_gc_xx_flags_import_without_reordering() {
    let root = tempfile::tempdir().unwrap();
    let candidate = candidate(
        root.path(),
        "-Dloader.fixed=yes -Xms8G -Xmx8G -XX:+UseG1GC -XX:+ParallelRefProcEnabled -XX:+UnlockExperimentalVMOptions -XX:+PerfDisableSharedMem",
    );
    let conf = decode_conf(&candidate.configuration.template().unwrap()).unwrap();
    assert_eq!(conf.jvm.heap.initial.as_deref(), Some("8G"));
    assert_eq!(conf.jvm.heap.maximum.as_deref(), Some("8G"));
    assert!(conf.jvm.gc.collector.is_none());
    assert_eq!(
        conf.jvm.extra_arguments,
        [
            "-XX:+UseG1GC",
            "-XX:+ParallelRefProcEnabled",
            "-XX:+UnlockExperimentalVMOptions",
            "-XX:+PerfDisableSharedMem",
        ]
    );
    assert_eq!(
        candidate.configuration.launch.jvm.extra_arguments,
        ["-Dloader.fixed=yes"]
    );
    assert!(detect_jvm_overrides(&candidate.configuration.launch, &conf).is_empty());
}

#[test]
fn detect_jvm_overrides_reports_both_directions_aliases_and_skips_operands() {
    let launch = decode_launch(
        "[jvm]\nextraArguments=['-cp', '-Xmx2G', '-Xmx4G', '-XX:NewSize=128M', '-cp']\n[entry]\ntype='jar'\npath='server.jar'\n",
    )
    .unwrap();
    let conf = decode_conf(
        "[java]\n[jvm.heap]\nmaximum='8G'\nyoung='512M'\n[jvm.gc]\ncollector='parallel'\n[jvm]\nextraArguments=['-cp', '-Xmx1G', '-XX:MaxHeapSize=2G', '-XX:+UseParallelOldGC', '-cp']\n",
    )
    .unwrap();
    let warnings = detect_jvm_overrides(&launch, &conf);
    assert_eq!(
        warnings,
        vec![
            JvmOverrideWarning {
                earlier_flag: "-Xmx4G".into(),
                earlier_source: JvmOptionSource::LaunchExtraArguments,
                later_flag: "-Xmx8G".into(),
                later_source: JvmOptionSource::ConfStructured {
                    field: "jvm.heap.maximum".into(),
                },
            },
            JvmOverrideWarning {
                earlier_flag: "-XX:NewSize=128M".into(),
                earlier_source: JvmOptionSource::LaunchExtraArguments,
                later_flag: "-Xmn512M".into(),
                later_source: JvmOptionSource::ConfStructured {
                    field: "jvm.heap.young".into(),
                },
            },
            JvmOverrideWarning {
                earlier_flag: "-Xmx8G".into(),
                earlier_source: JvmOptionSource::ConfStructured {
                    field: "jvm.heap.maximum".into(),
                },
                later_flag: "-XX:MaxHeapSize=2G".into(),
                later_source: JvmOptionSource::ConfExtraArguments,
            },
            JvmOverrideWarning {
                earlier_flag: "-XX:+UseParallelGC".into(),
                earlier_source: JvmOptionSource::ConfStructured {
                    field: "jvm.gc.collector".into(),
                },
                later_flag: "-XX:+UseParallelOldGC".into(),
                later_source: JvmOptionSource::ConfExtraArguments,
            },
        ]
    );
    let unset_conf = decode_conf("[java]\n[jvm]\nextraArguments=['-Xmx2G']\n").unwrap();
    assert!(detect_jvm_overrides(&launch, &unset_conf).is_empty());

    let empty_launch = decode_launch("[entry]\ntype='jar'\npath='server.jar'\n").unwrap();
    let disabled_gc_conf = decode_conf(
        "[java]\n[jvm.gc]\ncollector='g1'\n[jvm]\nextraArguments=['-XX:-UseG1GC']\n",
    )
    .unwrap();
    assert_eq!(
        detect_jvm_overrides(&empty_launch, &disabled_gc_conf),
        vec![JvmOverrideWarning {
            earlier_flag: "-XX:+UseG1GC".into(),
            earlier_source: JvmOptionSource::ConfStructured {
                field: "jvm.gc.collector".into(),
            },
            later_flag: "-XX:-UseG1GC".into(),
            later_source: JvmOptionSource::ConfExtraArguments,
        }]
    );
}

#[test]
fn server_read_configured_port_resolves_cli_and_properties_deterministically() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("run")).unwrap();

    // No CLI port and missing server.properties -> Missing.
    std::fs::write(
        root.path().join("launch.toml"),
        "[entry]\ntype = 'jar'\npath = 'server.jar'\n[process]\nworkingDirectory = 'run'\n",
    )
    .unwrap();
    std::fs::write(root.path().join("conf.toml"), "[java]\n").unwrap();
    assert_eq!(
        read_configured_port(root.path()).unwrap(),
        ConfiguredPort::Missing
    );

    // Falls back to <workingDirectory>/server.properties server-port.
    std::fs::write(
        root.path().join("run/server.properties"),
        "server-port=25566\n",
    )
    .unwrap();
    assert_eq!(
        read_configured_port(root.path()).unwrap(),
        ConfiguredPort::Port(std::num::NonZeroU16::new(25566).unwrap())
    );

    // Invalid server-port=0 reports Unknown instead of guessing.
    std::fs::write(
        root.path().join("run/server.properties"),
        "server-port=0\n",
    )
    .unwrap();
    assert_eq!(
        read_configured_port(root.path()).unwrap(),
        ConfiguredPort::Unknown
    );

    // Explicit conf.toml server.port takes precedence over server.properties.
    std::fs::write(
        root.path().join("conf.toml"),
        "[java]\n[server]\nport = 25570\n",
    )
    .unwrap();
    assert_eq!(
        read_configured_port(root.path()).unwrap(),
        ConfiguredPort::Port(std::num::NonZeroU16::new(25570).unwrap())
    );

    // Unrecognized CLI option fails closed to Unknown.
    std::fs::write(
        root.path().join("conf.toml"),
        "[java]\n[application]\nextraArguments = ['--custom-mod-flag']\n",
    )
    .unwrap();
    assert_eq!(
        read_configured_port(root.path()).unwrap(),
        ConfiguredPort::Unknown
    );
}

#[test]
fn launch_preflights_before_downloading_and_returns_a_plan_without_a_lease() {
    use crate::local::{
        managed::authlib_injector::{JarPolicy, tests as auth_tests},
        mc::server::{
            MinecraftServer, MinecraftServerMetadata, SERVER_METADATA_VERSION, ServerLoader, launch,
        },
    };
    let server = auth_tests::FixtureServer::new();
    let root = tempfile::tempdir().unwrap();
    fn assert_send(_: impl Send) {}
    assert_send(launch::prepare(root.path(), || server.downloader()));
    MinecraftServer::create(
        root.path(),
        MinecraftServerMetadata {
            version: SERVER_METADATA_VERSION,
            minecraft_version: "1.21.1".into(),
            loader: ServerLoader::Vanilla,
        },
    )
    .unwrap();
    fs::create_dir(root.path().join("work")).unwrap();
    fs::write(
        root.path().join("launch.toml"),
        "[process]\nworkingDirectory='work'\n[entry]\ntype='class'\nmainClass='example.Main'\n",
    )
    .unwrap();
    fs::write(root.path().join("conf.toml"), "[java]\n").unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut invalid = ConfigurationOverrides::default();
        invalid.set("java.executable", "./missing-java").unwrap();
        invalid
            .set("authlib-injector.apiUrl", "https://example.com/")
            .unwrap();
        assert!(
            launch::prepare_with_overrides(root.path(), &invalid, None, || panic!(
                "invalid local conditions must precede downloading"
            ))
            .await
            .is_err()
        );
        assert!(!root.path().join(".kacco/authlib-injector").exists());

        let mut raw_agents = vec![
            "-javaagent:../.kacco/./authlib-injector/authlib-injector.jar=https://other.example/",
        ];
        if cfg!(windows) {
            raw_agents.push(
                "-javaagent:../.kacco/AUTHLIB-INJECTOR/AUTHLIB-INJECTOR.JAR=https://other.example/",
            );
        }
        for raw in raw_agents {
            let mut duplicate = ConfigurationOverrides::default();
            duplicate
                .set(
                    "java.executable",
                    std::env::current_exe().unwrap().to_str().unwrap(),
                )
                .unwrap();
            duplicate
                .set("authlib-injector.apiUrl", "https://example.com/")
                .unwrap();
            duplicate.set("jvm.extraArguments", vec![raw]).unwrap();
            assert!(
                launch::prepare_with_overrides(root.path(), &duplicate, None, || panic!(
                    "missing managed path must not hide a duplicate agent"
                ))
                .await
                .is_err()
            );
            assert!(!root.path().join(".kacco/authlib-injector").exists());
        }

        let mut changes = ConfigurationOverrides::default();
        changes
            .set(
                "java.executable",
                std::env::current_exe().unwrap().to_str().unwrap(),
            )
            .unwrap();
        changes
            .set("authlib-injector.apiUrl", "https://example.com/")
            .unwrap();
        let plan =
            launch::prepare_with_overrides(root.path(), &changes, None, || server.downloader())
                .await
                .unwrap();
        let managed = fs::canonicalize(root.path())
            .unwrap()
            .join(".kacco/authlib-injector/authlib-injector.jar");
        assert!(plan.arguments().contains(&format!(
            "-javaagent:{}=https://example.com/",
            managed.display()
        )));
        assert_eq!(
            plan.directory(),
            fs::canonicalize(root.path().join("work")).unwrap()
        );
        let _lease = auth_tests::lock_storage(root.path()).unwrap();
        drop(_lease);

        changes
            .set(
                "jvm.extraArguments",
                vec![format!(
                    "-javaagent:{}=https://other.example/",
                    managed.display()
                )],
            )
            .unwrap();
        assert!(
            launch::prepare_with_overrides(
                root.path(),
                &changes,
                Some(JarPolicy::Refresh),
                || panic!("duplicate agents must fail before downloading")
            )
            .await
            .is_err()
        );
        assert_eq!(
            fs::read_to_string(root.path().join("conf.toml")).unwrap(),
            "[java]\n"
        );
    });
}
