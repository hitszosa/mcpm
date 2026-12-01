//! Filesystem verification of generation-scoped Minecraft crash report candidates.

use super::*;

/// Verifies crash report path candidates against authoritative filesystem facts:
/// canonical containment inside `working_directory` (handling symlinked working directories
/// and Windows case/8.3 aliases while blocking symlink and `..` escapes), regular file,
/// written on or after this generation's start (floored to whole seconds for coarse
/// filesystem timestamps), and valid Minecraft crash report banner.
pub(super) fn verify_crash_report(
    candidates: &[PathBuf],
    working_directory: &Path,
    started_wall: SystemTime,
) -> Option<(String, CrashReportAnalysis)> {
    let Ok(canonical_wd) = std::fs::canonicalize(working_directory) else {
        return None;
    };
    let min_mtime = floor_to_whole_seconds(started_wall);
    for candidate in candidates {
        let Ok(canonical) = std::fs::canonicalize(candidate) else {
            continue;
        };
        if !canonical.starts_with(&canonical_wd) {
            continue;
        }
        let Ok(metadata) = std::fs::metadata(&canonical) else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        let Ok(modified) = metadata.modified() else {
            continue;
        };
        if modified < min_mtime {
            continue;
        }
        let Ok(analysis) = mcpm_lib::local::mc::crash_report::analyse_file(&canonical) else {
            continue;
        };
        let display_path = logs::strip_windows_verbatim(&canonical);
        return Some((display_path.to_string_lossy().into_owned(), analysis));
    }
    None
}

fn floor_to_whole_seconds(time: SystemTime) -> SystemTime {
    match time.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(duration) => SystemTime::UNIX_EPOCH + Duration::from_secs(duration.as_secs()),
        Err(_) => time,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_crash_report_enforces_containment_freshness_and_valid_banner() {
        let root = tempfile::tempdir().expect("tempdir");
        let wd = root.path().join("server");
        let outside = root.path().join("outside");
        std::fs::create_dir_all(wd.join("logs")).unwrap();
        std::fs::create_dir_all(wd.join("crash-reports")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();

        let missing = wd.join("crash-reports/missing.txt");
        let latest_log = wd.join("logs/latest.log");
        let stale_report = wd.join("crash-reports/stale.txt");
        let fresh_report = wd.join("crash-reports/fresh.txt");
        let outside_report = outside.join("other-crash.txt");

        let report_body = "---- Minecraft Crash Report ----\n// Watchdog\n\nTime: 2026-11-28 00:00:00\nDescription: Watching Server\n";
        std::fs::write(&stale_report, report_body).unwrap();
        let stale_time = SystemTime::now()
            .checked_sub(Duration::from_secs(60))
            .unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .open(&stale_report)
            .unwrap()
            .set_modified(stale_time)
            .unwrap();

        let started_wall = SystemTime::now();
        std::fs::write(&latest_log, "[00:00:00] [Server thread/INFO]: normal log\n").unwrap();
        std::fs::write(&fresh_report, report_body).unwrap();
        std::fs::write(&outside_report, report_body).unwrap();

        let mut invalid_candidates = vec![
            missing.clone(),
            latest_log.clone(),
            stale_report.clone(),
            outside_report.clone(),
            wd.join("../outside/other-crash.txt"),
        ];

        #[cfg(unix)]
        {
            // Symlink inside server directory pointing outside must be rejected.
            let escape_link = wd.join("crash-reports/escape.txt");
            std::os::unix::fs::symlink(&outside_report, &escape_link).unwrap();
            invalid_candidates.push(escape_link);

            // Symlinked working directory alias pointing to the real server directory must work.
            let wd_alias = root.path().join("server-alias");
            std::os::unix::fs::symlink(&wd, &wd_alias).unwrap();
            let aliased_candidate = wd_alias.join("crash-reports/fresh.txt");
            let (path, analysis) = verify_crash_report(&[aliased_candidate], &wd, started_wall)
                .expect("symlinked working directory alias accepted");
            assert_eq!(
                PathBuf::from(path),
                logs::strip_windows_verbatim(&std::fs::canonicalize(&fresh_report).unwrap())
            );
            assert_eq!(analysis.report_type, CrashReportType::Watchdog);
        }

        // Only invalid/stale/outside candidates -> None.
        assert!(verify_crash_report(&invalid_candidates, &wd, started_wall).is_none());

        // Falls through spoofed/invalid candidates to accept the real fresh crash report.
        invalid_candidates.push(fresh_report.clone());
        let (path, analysis) = verify_crash_report(&invalid_candidates, &wd, started_wall)
            .expect("fresh valid crash report");
        assert_eq!(
            PathBuf::from(path),
            logs::strip_windows_verbatim(&std::fs::canonicalize(&fresh_report).unwrap())
        );
        assert_eq!(analysis.report_type, CrashReportType::Watchdog);
    }
}
