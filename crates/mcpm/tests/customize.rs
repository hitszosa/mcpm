//! Custom style discovery, persistence, isolation between collections, and v1->v2 theme migration.

use std::path::Path;
use std::process::{Command, Output};

fn run(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mcpm-tools"))
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env_remove("MCPM_CONFIG_DIR")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn deleting_imported_schemes_survives_restart_without_rewriting_collections() {
    let home = tempfile::tempdir().unwrap();
    let styles = home.path().join(".mcpm/frontend/theme/styles");
    std::fs::create_dir_all(&styles).unwrap();
    let imported = "[[style]]\nversion = 1\nid = 'imported'\nname = 'Imported'\ntypes = ['tui', 'console']\nprimary = 'Cyan'\nsecondary = 'Blue'\n";
    std::fs::write(styles.join("imported.toml"), imported).unwrap();
    let id = "imported";
    let selected = run(home.path(), &["customize", "scheme", "use", id]);
    assert!(
        selected.status.success(),
        "{}",
        String::from_utf8_lossy(&selected.stderr)
    );
    let deleted = run(home.path(), &["customize", "scheme", "delete", id]);
    assert!(
        deleted.status.success(),
        "{}",
        String::from_utf8_lossy(&deleted.stderr)
    );
    let reloaded = run(home.path(), &["customize", "scheme", "list"]);
    assert!(reloaded.status.success());
    assert!(
        !String::from_utf8_lossy(&reloaded.stdout)
            .lines()
            .any(|line| line.starts_with(&format!("{id}\t")))
    );
    assert_eq!(
        std::fs::read_to_string(styles.join("imported.toml")).unwrap(),
        imported
    );
    let builtin = run(
        home.path(),
        &["customize", "scheme", "delete", "default_red"],
    );
    assert!(!builtin.status.success());
    let recreated = run(home.path(), &["customize", "scheme", "create", "imported"]);
    assert!(recreated.status.success());
    let reloaded = run(home.path(), &["customize", "scheme", "list"]);
    assert!(String::from_utf8_lossy(&reloaded.stdout).contains("imported\t"));
}

#[test]
fn style_discovery_skips_bad_files_and_entries_and_saves_to_original_collection() {
    let home = tempfile::tempdir().unwrap();
    let styles = home.path().join(".mcpm/frontend/theme/styles");
    std::fs::create_dir_all(&styles).unwrap();
    std::fs::write(styles.join("broken.toml"), "bad = [").unwrap();
    let path = styles.join("ocean.toml");
    std::fs::write(&path, "[[style]]\nversion = 1\nid = 'ocean'\nname = 'Ocean'\ntypes = ['console']\nprimary = 'bright_blue'\nsecondary = 'bright_cyan'\n\n[[style]]\nid = 'broken'\nprimary = 'invalid'\n").unwrap();
    let list = run(home.path(), &["customize", "scheme", "list"]);
    assert!(
        list.status.success(),
        "{}",
        String::from_utf8_lossy(&list.stderr)
    );
    assert!(String::from_utf8_lossy(&list.stdout).contains("ocean\tOcean"));
    let edit = run(
        home.path(),
        &["customize", "set", "styles.ocean.primary", "bright_magenta"],
    );
    assert!(
        edit.status.success(),
        "{}",
        String::from_utf8_lossy(&edit.stderr)
    );
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("bright_magenta")
    );
    assert_eq!(
        std::fs::read_to_string(styles.join("broken.toml")).unwrap(),
        "bad = ["
    );
}

#[test]
fn panel_edits_use_custom_collection_without_rewriting_source_styles() {
    let home = tempfile::tempdir().unwrap();
    let styles = home.path().join(".mcpm/frontend/theme/styles");
    std::fs::create_dir_all(&styles).unwrap();
    let source = "# Keep this collection untouched\n[[style]]\nversion = 1\nid = 'ocean'\nname = 'Ocean'\ntypes = ['console']\nprimary = 'blue'\nsecondary = 'cyan'\n";
    let path = styles.join("z-ocean.toml");
    std::fs::write(&path, source).unwrap();
    let rename = run(
        home.path(),
        &["customize", "scheme", "rename", "ocean", "Ocean Edited"],
    );
    assert!(
        rename.status.success(),
        "{}",
        String::from_utf8_lossy(&rename.stderr)
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
    assert!(!styles.join("console.toml").exists());
    assert!(!styles.join("tui.toml").exists());
    assert!(
        std::fs::read_to_string(styles.join("custom.toml"))
            .unwrap()
            .contains("Ocean Edited")
    );
    let list = run(home.path(), &["customize", "scheme", "list"]);
    assert!(list.status.success());
    assert!(
        list.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&list.stderr)
    );
    assert!(String::from_utf8_lossy(&list.stdout).contains("ocean\tOcean Edited"));
}

#[test]
fn legacy_v1_settings_auto_migrates_to_v2_theme_and_deletes_old_file() {
    let home = tempfile::tempdir().unwrap();
    let mcpm_dir = home.path().join(".mcpm");
    std::fs::create_dir_all(mcpm_dir.join("styles")).unwrap();
    std::fs::write(
        mcpm_dir.join("settings.toml"),
        "[settings]\nversion = 1\nconsole_style_dark = \"default_red\"\nconsole_style_light = \"default_light\"\ntui_style_dark = \"default_magenta\"\ntui_style_light = \"default_light\"\n\n[link]\nidle_timeout = 900\n",
    )
    .unwrap();
    std::fs::write(
        mcpm_dir.join("styles/ocean.toml"),
        "[[style]]\nversion = 1\nid = 'ocean'\nname = 'Ocean'\ntypes = ['console']\nprimary = 'Blue'\nsecondary = 'Cyan'\n",
    )
    .unwrap();
    std::fs::write(
        mcpm_dir.join("loader_colors.toml"),
        "[loader_colors.console]\nforge = \"bright_blue\"\n",
    )
    .unwrap();

    let list = run(home.path(), &["customize", "list"]);
    assert!(
        list.status.success(),
        "{}",
        String::from_utf8_lossy(&list.stderr)
    );
    assert!(!mcpm_dir.join("settings.toml").exists());
    assert!(!mcpm_dir.join("loader_colors.toml").exists());
    let theme_toml = std::fs::read_to_string(mcpm_dir.join("frontend/theme/theme.toml")).unwrap();
    assert!(theme_toml.contains("version = 2"));
    assert!(theme_toml.contains("console_dark = \"default_red\""));
    assert!(mcpm_dir.join("frontend/theme/styles/ocean.toml").is_file());
    assert!(
        mcpm_dir
            .join("frontend/theme/loader_colors.toml")
            .is_file()
    );
    let link_toml = std::fs::read_to_string(mcpm_dir.join("frontend/link.toml")).unwrap();
    assert!(link_toml.contains("idle_timeout = \"900s\""));
    let stdout = String::from_utf8_lossy(&list.stdout);
    assert!(stdout.contains("theme.console_dark\tdefault_red"), "{stdout}");
    assert!(stdout.contains("theme.tui_dark\tdefault_magenta"), "{stdout}");
    assert!(
        stdout.contains("loader_colors.console.forge\tbright_blue"),
        "{stdout}"
    );
    assert!(
        stdout.contains("loader_colors.console.velocity\tcyan"),
        "{stdout}"
    );
    assert!(
        stdout.contains("loader_colors.tui.velocity\tCyan"),
        "{stdout}"
    );
}

#[test]
fn customize_subcommands_honor_mode_gates_and_structured_contracts() {
    let home = tempfile::tempdir().unwrap();

    // 1. `customize list --tsv -H --columns key,value,label,display` & `--json` array.
    let list_tsv = run(
        home.path(),
        &[
            "customize",
            "list",
            "--tsv",
            "-H",
            "--columns",
            "key,value,label,display",
        ],
    );
    assert!(list_tsv.status.success(), "{list_tsv:?}");
    let tsv_str = String::from_utf8(list_tsv.stdout).unwrap();
    assert!(tsv_str.starts_with("key\tvalue\tlabel\tdisplay\n"), "{tsv_str}");
    assert!(
        tsv_str.contains("theme.console_dark\tdefault_dark\tConsole Dark\tDefault Dark\n"),
        "{tsv_str}"
    );

    let list_json = run(home.path(), &["customize", "list", "--json"]);
    assert!(list_json.status.success(), "{list_json:?}");
    assert!(list_json.stderr.is_empty());
    let arr: serde_json::Value = serde_json::from_slice(&list_json.stdout).unwrap();
    assert!(arr.is_array());
    assert!(arr.as_array().unwrap().iter().any(|item| {
        item["key"] == "theme.console_dark"
            && item["value"] == "default_dark"
            && item["display"] == "Default Dark"
    }));

    // 2. `customize get` defaults to plain Console on non-TTY, supports `--json`, rejects `--tsv` with exit 2.
    let get_plain = run(home.path(), &["customize", "get", "theme.console_dark"]);
    assert!(get_plain.status.success(), "{get_plain:?}");
    let get_str = String::from_utf8(get_plain.stdout).unwrap();
    assert!(!get_str.contains("\x1b["));
    assert!(get_str.contains("key: theme.console_dark\n"), "{get_str}");
    assert!(get_str.contains("value: default_dark\n"), "{get_str}");
    assert!(get_str.contains("display: Default Dark\n"), "{get_str}");

    let get_json = run(
        home.path(),
        &["customize", "get", "theme.console_dark", "--json"],
    );
    assert!(get_json.status.success(), "{get_json:?}");
    assert!(get_json.stderr.is_empty());
    let obj: serde_json::Value = serde_json::from_slice(&get_json.stdout).unwrap();
    assert_eq!(obj["key"], "theme.console_dark");
    assert_eq!(obj["value"], "default_dark");
    assert_eq!(obj["display"], "Default Dark");
    assert!(obj.get("previous_value").is_none());

    let get_tsv = run(
        home.path(),
        &["customize", "get", "theme.console_dark", "--tsv"],
    );
    assert_eq!(get_tsv.status.code(), Some(2), "{get_tsv:?}");

    // 3. `customize set` returns previous_value in JSON and rejects `--tsv` with exit 2.
    let set_json = run(
        home.path(),
        &["customize", "set", "theme.console_dark", "default_red", "--json"],
    );
    assert!(set_json.status.success(), "{set_json:?}");
    assert!(set_json.stderr.is_empty());
    let set_obj: serde_json::Value = serde_json::from_slice(&set_json.stdout).unwrap();
    assert_eq!(set_obj["key"], "theme.console_dark");
    assert_eq!(set_obj["value"], "default_red");
    assert_eq!(set_obj["previous_value"], "default_dark");

    let set_tsv = run(
        home.path(),
        &["customize", "set", "theme.console_dark", "default_dark", "--tsv"],
    );
    assert_eq!(set_tsv.status.code(), Some(2), "{set_tsv:?}");

    // 4. `customize scheme list` default 3 columns, full 7 columns, and JSON array.
    let scheme_list_tsv = run(home.path(), &["customize", "scheme", "list", "--tsv", "-H"]);
    assert!(scheme_list_tsv.status.success(), "{scheme_list_tsv:?}");
    let sl_str = String::from_utf8(scheme_list_tsv.stdout).unwrap();
    assert!(sl_str.starts_with("id\tname\tactive\n"), "{sl_str}");

    let scheme_list_json = run(home.path(), &["customize", "scheme", "list", "--json"]);
    assert!(scheme_list_json.status.success(), "{scheme_list_json:?}");
    assert!(scheme_list_json.stderr.is_empty());
    let sl_arr: serde_json::Value = serde_json::from_slice(&scheme_list_json.stdout).unwrap();
    assert!(sl_arr.is_array());
    assert!(sl_arr.as_array().unwrap().iter().any(|item| {
        item["id"] == "default_red" && item["active"] == true && item["bundled"] == true
    }));

    // 5. `customize scheme create|rename|use|delete` return single-object JSON receipts and reject `--tsv`.
    let created = run(
        home.path(),
        &[
            "customize",
            "scheme",
            "create",
            "ocean",
            "--name",
            "Ocean",
            "--json",
        ],
    );
    assert!(created.status.success(), "{created:?}");
    let created_obj: serde_json::Value = serde_json::from_slice(&created.stdout).unwrap();
    assert_eq!(created_obj["action"], "create");
    assert_eq!(created_obj["id"], "ocean");
    assert_eq!(created_obj["name"], "Ocean");
    assert_eq!(created_obj["cloned_from"], "default_red");
    assert_eq!(created_obj["active"], true);

    let renamed = run(
        home.path(),
        &[
            "customize",
            "scheme",
            "rename",
            "ocean",
            "Ocean Blue",
            "--json",
        ],
    );
    assert!(renamed.status.success(), "{renamed:?}");
    let renamed_obj: serde_json::Value = serde_json::from_slice(&renamed.stdout).unwrap();
    assert_eq!(renamed_obj["action"], "rename");
    assert_eq!(renamed_obj["name"], "Ocean Blue");
    assert_eq!(renamed_obj["previous_name"], "Ocean");

    let used = run(
        home.path(),
        &["customize", "scheme", "use", "default_dark", "--json"],
    );
    assert!(used.status.success(), "{used:?}");
    let used_obj: serde_json::Value = serde_json::from_slice(&used.stdout).unwrap();
    assert_eq!(used_obj["action"], "use");
    assert_eq!(used_obj["id"], "default_dark");
    assert_eq!(used_obj["previous_id"], "ocean");

    let deleted = run(
        home.path(),
        &["customize", "scheme", "delete", "ocean", "--json"],
    );
    assert!(deleted.status.success(), "{deleted:?}");
    let deleted_obj: serde_json::Value = serde_json::from_slice(&deleted.stdout).unwrap();
    assert_eq!(deleted_obj["action"], "delete");
    assert_eq!(deleted_obj["id"], "ocean");
    assert_eq!(deleted_obj["name"], "Ocean Blue");
    assert_eq!(deleted_obj["reset_themes"], serde_json::json!([]));

    let use_tsv = run(
        home.path(),
        &["customize", "scheme", "use", "default_dark", "--tsv"],
    );
    assert_eq!(use_tsv.status.code(), Some(2), "{use_tsv:?}");
}
