//! Resolution and analysis of stream-captured Minecraft crash report paths.

use super::*;
use std::collections::HashSet;

/// Resolves raw crash report paths captured during one server generation against
/// `working_directory`, deduplicating by canonical path in arrival order and analysing each file.
pub(super) fn resolve_crash_reports(
    raw_paths: &[String],
    working_directory: &Path,
) -> Vec<DetectedCrashReport> {
    if raw_paths.is_empty() {
        return Vec::new();
    }
    let Ok(canonical_wd) = std::fs::canonicalize(working_directory) else {
        return Vec::new();
    };
    let wd = strip_windows_verbatim(working_directory);
    let mut seen = HashSet::new();
    let mut reports = Vec::new();

    for raw in raw_paths {
        let candidate = strip_windows_verbatim(Path::new(raw));
        let resolved = if candidate.is_absolute() {
            candidate
        } else {
            wd.join(candidate)
        };
        let Ok(canonical) = std::fs::canonicalize(&resolved) else {
            continue;
        };
        if !canonical.starts_with(&canonical_wd)
            || !canonical.is_file()
            || !seen.insert(canonical.clone())
        {
            continue;
        }
        let path = strip_windows_verbatim(&canonical)
            .to_string_lossy()
            .into_owned();
        let analysis = kacco_lib::local::mc::crash_report::analyse_file(&canonical)
            .map_err(|error| ErrorReport::capture(&anyhow::Error::new(error)));
        reports.push(DetectedCrashReport { path, analysis });
    }
    reports
}

/// Strips Windows verbatim prefixes (`\\?\` / `\\?\UNC\`) so `Path::components()` normalizes
/// `.` / `..` segments and display paths stay readable.
fn strip_windows_verbatim(path: &Path) -> PathBuf {
    let Some(text) = path.to_str() else {
        return path.to_path_buf();
    };
    if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{unc}"))
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kacco_lib::local::mc::crash_report::CrashReportType;

    #[test]
    fn resolves_multiple_reports_deduplicates_and_keeps_containment() {
        let root = tempfile::tempdir().expect("tempdir");
        let wd = root.path().join("server");
        let outside = root.path().join("outside");
        std::fs::create_dir_all(wd.join("crash-reports")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();

        let watchdog = wd.join("crash-reports/crash-1.txt");
        let other = wd.join("crash-reports/crash-2.txt");
        let broken = wd.join("crash-reports/broken.txt");
        let outside_report = outside.join("escape.txt");

        std::fs::write(
            &watchdog,
            "---- Minecraft Crash Report ----\n// Watchdog\n\nTime: 2026-12-02 14:20:48\nDescription: Watching Server\n",
        )
        .unwrap();
        std::fs::write(
            &other,
            "---- Minecraft Crash Report ----\n// Oops\n\nTime: 2026-12-02 14:20:49\nDescription: Exception in server tick loop\n",
        )
        .unwrap();
        std::fs::write(&broken, "not a crash report\n").unwrap();
        std::fs::write(
            &outside_report,
            "---- Minecraft Crash Report ----\nTime: 2026-12-02 14:20:49\nDescription: Watching Server\n",
        )
        .unwrap();

        let raw_paths = vec![
            format!("{}/./crash-reports/crash-1.txt", wd.display()),
            "crash-reports/crash-1.txt".to_owned(),
            "../outside/escape.txt".to_owned(),
            "crash-reports/missing.txt".to_owned(),
            "crash-reports/crash-2.txt".to_owned(),
            "crash-reports/broken.txt".to_owned(),
        ];

        let reports = resolve_crash_reports(&raw_paths, &wd);
        assert_eq!(reports.len(), 3);
        assert_eq!(
            reports[0].analysis.as_ref().unwrap().report_type,
            CrashReportType::Watchdog
        );
        assert_eq!(
            reports[1].analysis.as_ref().unwrap().report_type,
            CrashReportType::Others
        );
        assert!(reports[2].analysis.is_err());
    }
}
