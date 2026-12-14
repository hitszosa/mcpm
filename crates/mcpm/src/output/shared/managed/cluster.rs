//! Stable JSON specs, wire labels, and stderr warning formatting for Velocity cluster
//! reconciliation issues and status enums.

use std::io::{self, Write};

use kacco::operations::{
    node::reload::ClusterIssue,
    status::{ClusterTargetKind, GraphNodeFlag},
};
use kacco_lib::local::node::config::OnStopPolicy;
use kacco_rich::{Rich, rich};

use crate::{
    display::{
        console::ConsoleWriter,
        rich::block,
        style::{OutputStyle, text},
    },
    output::{self, ConsoleMode, StableLabel, json::ToJson},
};

/// Stable JSON wire specification for Velocity cluster reconciliation issues.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        pub(crate) struct ClusterIssue {
            parent: String,
            route: String,
            target: Option<String>,
            message: String,
        }
    }

    impl JsonOutput for ClusterIssue {}
}

impl StableLabel for OnStopPolicy {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Keep => "keep",
            Self::Owned => "owned",
            Self::Always => "always",
        }
    }
}

impl StableLabel for ClusterTargetKind {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Managed => "managed",
            Self::External => "external",
        }
    }
}

impl StableLabel for GraphNodeFlag {
    fn stable_label(&self) -> &'static str {
        self.as_str()
    }
}

impl ToJson for ClusterIssue {
    type Spec = json::ClusterIssue;

    fn to_json(&self) -> Self::Spec {
        json::ClusterIssue {
            parent: self.parent.to_string_lossy().into_owned(),
            route: self.route.clone(),
            target: self
                .target
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned()),
            message: self.message.clone(),
        }
    }
}

/// Formats one non-fatal [`ClusterIssue`] as a styled rich warning line shared by `launch` and `reload`.
pub(crate) fn cluster_issue_rich(issue: &ClusterIssue) -> Rich {
    let route = text(&issue.route);
    let parent = text(&issue.parent.to_string_lossy());
    let message = text(&issue.message);
    if let Some(target) = &issue.target {
        let target = text(&target.to_string_lossy());
        rich!(
            "[cluster warning:](warning) route `{route}` [({target})](muted) in [{parent}](muted): {message}"
        )
    } else {
        rich!("[cluster warning:](warning) route `{route}` in [{parent}](muted): {message}")
    }
}

/// Writes non-fatal cluster reconciliation issues to stderr in Console mode.
///
/// Adapts between styled rich warnings (`Interactive`) and plain ANSI-free `warning: ...` lines
/// (`Plain`); callers MUST NOT invoke this in JSON mode (issues stay embedded in stdout JSON).
pub(crate) fn write_issues(issues: &[ClusterIssue]) {
    if issues.is_empty() {
        return;
    }
    let mut stderr = io::stderr().lock();
    let mut writer = ConsoleWriter::new(&mut stderr);
    if output::stderr_console_mode() == ConsoleMode::Interactive {
        let style = OutputStyle::stderr();
        for issue in issues {
            let message = cluster_issue_rich(issue);
            let _ = block(&mut writer, &message, &style);
        }
    } else {
        for issue in issues {
            let route = text(&issue.route);
            let parent = text(&issue.parent.to_string_lossy());
            let message = text(&issue.message);
            if let Some(target) = &issue.target {
                let target = text(&target.to_string_lossy());
                let _ = writeln!(
                    writer,
                    "warning: cluster route \"{route}\" ({target}) in {parent}: {message}"
                );
            } else {
                let _ = writeln!(
                    writer,
                    "warning: cluster route \"{route}\" in {parent}: {message}"
                );
            }
        }
    }
}
