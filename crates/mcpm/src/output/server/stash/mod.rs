//! Output contracts and Console/TSV/JSON renderers for `mcpm stash` commands.

// Modules

pub(crate) mod create;
pub(crate) mod delete;
pub(crate) mod info;
pub(crate) mod list;
pub(crate) mod rename;
pub(crate) mod shared;
pub(crate) mod status;
pub(crate) mod switch;
pub(crate) mod verify;

#[cfg(test)]
mod tests {
    use kacco::operations::server::stash::{
        Difference, FileEntry, FileRecord, ManifestSnapshot, Selector, StashSnapshot,
        StatusComparison, WorkspaceComparison,
    };
    use uuid::Uuid;

    use crate::output::{ConsoleMode, OutputFormat, ToConsole, ToJson, ToTsv, TsvColumn, json};

    use super::*;

    fn sample_snapshot() -> StashSnapshot {
        StashSnapshot {
            id: Uuid::parse_str("0195c8a0-7f12-7d3e-9a4b-1c2d3e4f5a6b").unwrap(),
            name: "before-update".to_owned(),
            created_at: "2026-12-08T08:30:00Z".to_owned(),
            backup_id: Uuid::parse_str("0195c8a0-7f10-7a11-8b2c-9d8e7f6a5b4c").unwrap(),
        }
    }

    #[test]
    fn mode_specs_match_table_vs_console_json_contract() {
        for table_spec in [list::MODE, info::MODE] {
            assert!(table_spec.supports(OutputFormat::Console));
            assert!(table_spec.supports(OutputFormat::Tsv));
            assert!(table_spec.supports(OutputFormat::Json));
            assert!(!table_spec.supports(OutputFormat::Tui));
            assert_eq!(table_spec.default_tty(), OutputFormat::Console);
            assert_eq!(table_spec.default_non_tty(), OutputFormat::Tsv);
        }
        for spec in [
            create::MODE,
            switch::MODE,
            status::MODE,
            rename::MODE,
            delete::MODE,
            verify::MODE,
        ] {
            assert!(spec.supports(OutputFormat::Console));
            assert!(spec.supports(OutputFormat::Json));
            assert!(!spec.supports(OutputFormat::Tsv));
            assert!(!spec.supports(OutputFormat::Tui));
            assert_eq!(spec.default_tty(), OutputFormat::Console);
            assert_eq!(spec.default_non_tty(), OutputFormat::Console);
        }
    }

    #[test]
    fn list_and_info_json_tsv_and_plain_console_contracts() {
        let stash = sample_snapshot();
        let hash_a = "1".repeat(64);
        let checksum = "a".repeat(64);

        let list_rows = [list::Row {
            stash: sample_snapshot(),
            head: Some(true),
            backup_path: "/srv/mc/.mcpm/data/0195c8a0-7f10-7a11-8b2c-9d8e7f6a5b4c".to_owned(),
        }];
        let list_out = list::Output {
            entries: &list_rows,
            columns: list::ListColumn::DEFAULTS,
            labeled: false,
        };
        let list_json: serde_json::Value =
            serde_json::from_str(&json::to_line(&list_out.to_json()).unwrap()).unwrap();
        assert_eq!(list_json[0]["id"], stash.id.to_string());
        assert_eq!(list_json[0]["name"], "before-update");
        assert_eq!(list_json[0]["created_at"], "2026-12-08T08:30:00Z");
        assert_eq!(list_json[0]["backup_id"], stash.backup_id.to_string());
        assert_eq!(list_json[0]["head"], true);
        assert_eq!(
            list_json[0]["backup_path"],
            "/srv/mc/.mcpm/data/0195c8a0-7f10-7a11-8b2c-9d8e7f6a5b4c"
        );

        let mut list_tsv = Vec::new();
        list_out
            .to_tsv(&mut list_tsv, list::ListColumn::DEFAULTS, true)
            .unwrap();
        assert_eq!(
            String::from_utf8(list_tsv).unwrap(),
            "name\ttime\thead\nbefore-update\t2026-12-08T08:30:00Z\ttrue\n"
        );

        let info_rows = [info::Row {
            stash: sample_snapshot(),
            head: None,
            backup_path: "/srv/mc/.mcpm/data/0195c8a0-7f10-7a11-8b2c-9d8e7f6a5b4c".to_owned(),
            manifest: Some(ManifestSnapshot {
                checksum: checksum.clone(),
                files: vec![FileRecord {
                    name: "sodium-0.5.11.jar".to_owned(),
                    size: 812_456,
                    blake3: hash_a.clone(),
                }],
            }),
        }];

        let info_compact = info::Output {
            entries: &info_rows,
            columns: info::InfoColumn::ALL,
            details: false,
        };
        let compact_json: serde_json::Value =
            serde_json::from_str(&json::to_line(&info_compact.to_json()).unwrap()).unwrap();
        assert!(compact_json[0]["head"].is_null());
        assert_eq!(compact_json[0]["file_count"], 1);
        assert_eq!(compact_json[0]["size"], 812_456);
        assert!(compact_json[0]["files"].is_null());

        let info_detailed = info::Output {
            entries: &info_rows,
            columns: info::InfoColumn::ALL,
            details: true,
        };
        let detailed_json: serde_json::Value =
            serde_json::from_str(&json::to_line(&info_detailed.to_json()).unwrap()).unwrap();
        assert_eq!(detailed_json[0]["files"][0]["path"], "sodium-0.5.11.jar");
        assert_eq!(detailed_json[0]["files"][0]["size"], 812_456);
        assert_eq!(detailed_json[0]["files"][0]["blake3"], hash_a);

        let mut plain = Vec::new();
        info_detailed
            .to_console(&mut plain, ConsoleMode::Plain)
            .unwrap();
        let plain = String::from_utf8(plain).unwrap();
        assert!(!plain.contains("\x1b["));
        assert!(plain.contains("size: 812456 bytes"));
        assert!(plain.contains(&format!("BLAKE3: {hash_a}")));
    }

    #[test]
    fn status_json_and_plain_console_preserve_full_digests_without_ansi() {
        let expected_hash = "a".repeat(64);
        let actual_hash = "b".repeat(64);
        let file_expected = "1".repeat(64);
        let file_actual = "2".repeat(64);
        let comparison = StatusComparison {
            head: Some(sample_snapshot()),
            comparison: Some(WorkspaceComparison {
                expected: expected_hash.clone(),
                actual: actual_hash.clone(),
                differences: vec![
                    Difference::Missing {
                        expected: FileEntry {
                            path: "old.jar".to_owned(),
                            size: 100,
                            blake3: file_expected.clone(),
                        },
                    },
                    Difference::Unexpected {
                        actual: FileEntry {
                            path: "new.jar".to_owned(),
                            size: 200,
                            blake3: file_actual.clone(),
                        },
                    },
                    Difference::Changed {
                        expected: FileEntry {
                            path: "mod.jar".to_owned(),
                            size: 300,
                            blake3: file_expected.clone(),
                        },
                        actual: FileEntry {
                            path: "mod.jar".to_owned(),
                            size: 400,
                            blake3: file_actual.clone(),
                        },
                    },
                ],
            }),
        };

        let model = status::Output {
            status: &comparison,
        };
        let value: serde_json::Value =
            serde_json::from_str(&json::to_line(&model.to_json()).unwrap()).unwrap();
        assert_eq!(value["state"], "modified");
        assert_eq!(value["expected_checksum"], expected_hash);
        assert_eq!(value["actual_checksum"], actual_hash);
        assert_eq!(value["differences"][0]["change"], "removed");
        assert_eq!(value["differences"][0]["expected"]["size"], 100);
        assert!(value["differences"][0]["actual"].is_null());
        assert_eq!(value["differences"][1]["change"], "added");
        assert!(value["differences"][1]["expected"].is_null());
        assert_eq!(value["differences"][1]["actual"]["size"], 200);
        assert_eq!(value["differences"][2]["change"], "modified");
        assert_eq!(value["differences"][2]["expected"]["blake3"], file_expected);
        assert_eq!(value["differences"][2]["actual"]["blake3"], file_actual);

        let mut plain = Vec::new();
        model.to_console(&mut plain, ConsoleMode::Plain).unwrap();
        let plain = String::from_utf8(plain).unwrap();
        assert!(!plain.contains("\x1b["));
        assert!(plain.contains("Status: modified"));
        assert!(plain.contains(&format!("Expected checksum: {expected_hash}")));
        assert!(plain.contains(&format!("Actual checksum: {actual_hash}")));
        assert!(plain.contains("Differences (3):"));
        assert!(plain.contains(&format!(
            "removed: old.jar\n    Expected: 100 bytes, blake3={file_expected}"
        )));
        assert!(plain.contains(&format!(
            "added: new.jar\n    Actual: 200 bytes, blake3={file_actual}"
        )));
    }

    #[test]
    fn verify_and_delete_batch_json_and_plain_console_embed_errors() {
        let head_err = anyhow::anyhow!("invalid UUID in HEAD").context("failed to read stash HEAD");
        let item_err = anyhow::anyhow!("stash missing").context("failed to resolve stash");
        let items = [
            verify::Item {
                selector: Selector::Name("ok-snap".to_owned()),
                outcome: Ok(sample_snapshot()),
            },
            verify::Item {
                selector: Selector::Name("missing".to_owned()),
                outcome: Err(item_err),
            },
        ];
        let verify_out = verify::Output {
            head_error: Some(&head_err),
            items: &items,
        };
        let value: serde_json::Value =
            serde_json::from_str(&json::to_line(&verify_out.to_json()).unwrap()).unwrap();
        let arr = value.as_array().unwrap();
        assert_eq!(arr.len(), 3);
        assert_eq!(arr[0]["target"], "HEAD");
        assert_eq!(arr[0]["target_type"], "head");
        assert_eq!(arr[0]["status"], "failed");
        assert_eq!(arr[0]["error"]["message"], "failed to read stash HEAD");
        assert_eq!(arr[1]["status"], "valid");
        assert!(arr[1]["error"].is_null());
        assert_eq!(arr[2]["status"], "failed");
        assert_eq!(arr[2]["target_type"], "name");
        assert_eq!(arr[2]["error"]["message"], "failed to resolve stash");

        let mut plain = Vec::new();
        verify_out
            .to_console(&mut plain, ConsoleMode::Plain)
            .unwrap();
        let plain = String::from_utf8(plain).unwrap();
        assert!(!plain.contains("\x1b["));
        assert!(plain.contains("HEAD: failed"));
        assert!(plain.contains("Target: name=missing"));
        assert!(plain.contains("Summary: total=2 passed=1 failed=1 head=failed"));
    }
}
