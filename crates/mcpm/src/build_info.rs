//! Immutable build identity and detailed version metadata shared by all executables.

use owo_colors::OwoColorize;

pub(crate) const VERSION: &str = env!("MCPM_BUILD_VERSION");

const CONTRIBUTORS: &str = include_str!(concat!(env!("OUT_DIR"), "/contributors.txt"));

pub(crate) fn long_version() -> String {
    format!(
        "{}\nBuild: {} ({})\nCommit: {}\n\nThis is an open-source project licensed under the {}. It has received strong support from {}, to which it has been transferred and entrusted for maintenance.\n\nContributors:\n{}",
        env!("MCPM_BUILD_VERSION"),
        env!("MCPM_BUILD_CHANNEL"),
        env!("MCPM_BUILD_PROFILE"),
        env!("MCPM_BUILD_COMMIT"),
        "GNU General Public License v3.0".bold(),
        "HITSZ-OSA".bold(),
        CONTRIBUTORS.trim_end_matches(['\r', '\n']),
    )
}

/// Debug builds expose their identity in version details without a startup warning.
pub(crate) fn is_unofficial_release() -> bool {
    env!("MCPM_BUILD_PROFILE") == "release" && env!("MCPM_BUILD_CHANNEL") == "unofficial"
}
