//! Shared local and remote error-chain rendering, independent of logging and transport.

use std::io::{self, Write};

use crate::diagnostics::ErrorReport;

use super::{
    console::ConsoleWriter,
    style::{OutputStyle, text},
};

/// Keeps the shared cause chain and adds typed, command-independent detail renderers.
pub(crate) fn diagnostic(
    output: &mut ConsoleWriter<'_>,
    error: &anyhow::Error,
    remote: bool,
) -> io::Result<()> {
    let has_branches =
        kacco_exec::error::contains::<kacco_exec::error::CombinedError>(error.as_ref());
    let report = ErrorReport::capture_with(error.as_ref(), |cause| {
        if cause.is::<crate::diagnostics::RemoteError>() {
            return None;
        }
        Some(if has_branches {
            cause.to_string()
        } else {
            super::backup::verification_message(cause).unwrap_or_else(|| cause.to_string())
        })
    });
    write(output, &report, remote)?;
    super::backup::verification(output, error)
}

/// The diagnostic owner supplies captured causes and decides when stderr is available.
pub(crate) fn write(
    output: &mut ConsoleWriter<'_>,
    error: &ErrorReport,
    remote: bool,
) -> io::Result<()> {
    let label = if remote { "remote error:" } else { "error:" };
    let style = OutputStyle::stderr();
    branch(output, error, label, &style)?;
    guidance(output, error, &style)
}

fn branch(
    output: &mut ConsoleWriter<'_>,
    error: &ErrorReport,
    label: &str,
    style: &OutputStyle,
) -> io::Result<()> {
    if error.message.is_empty() && error.causes.is_empty() && !error.branches.is_empty() {
        return branches(output, &error.branches, label, style);
    }
    line(output, label, &error.message, style)?;
    let mut output = output.subwriter();
    for cause in &error.causes {
        line(&mut output, "caused by:", cause, style)?;
    }
    branches(&mut output, &error.branches, "caused by:", style)
}

fn branches(
    output: &mut ConsoleWriter<'_>,
    errors: &[ErrorReport],
    first: &str,
    style: &OutputStyle,
) -> io::Result<()> {
    for (index, error) in errors.iter().enumerate() {
        branch(
            output,
            error,
            if index == 0 { first } else { "and:" },
            style,
        )?;
    }
    Ok(())
}

fn line(
    output: &mut ConsoleWriter<'_>,
    label: &str,
    message: &str,
    style: &OutputStyle,
) -> io::Result<()> {
    let trimmed = message.trim_end_matches(['\r', '\n']);
    let mut lines = trimmed.lines();
    let first = lines.next().unwrap_or("");
    writeln!(
        output,
        "{} {}",
        style.danger(label),
        style.normal(text(first))
    )?;
    let mut continuation = output.subwriter();
    for rest in lines {
        if rest.is_empty() {
            writeln!(continuation)?;
        } else {
            writeln!(continuation, "{}", style.normal(text(rest)))?;
        }
    }
    Ok(())
}

fn guidance(
    output: &mut ConsoleWriter<'_>,
    error: &ErrorReport,
    style: &OutputStyle,
) -> io::Result<()> {
    for tip in error.tips.iter().filter_map(|tip| tip.local.as_ref()) {
        super::rich::tip(output, tip, style)?;
        writeln!(output)?;
    }
    for tip in frontend_tips(error) {
        super::rich::tip(output, &tip, style)?;
        writeln!(output)?;
    }
    for branch in &error.branches {
        guidance(output, branch, style)?;
    }
    Ok(())
}

/// Derives mcpm CLI recovery tips from backend error messages so backend crates stay CLI-agnostic.
fn frontend_tips(error: &ErrorReport) -> Vec<kacco_rich::Rich> {
    let mut tips = Vec::new();
    let messages = std::iter::once(error.message.as_str())
        .chain(error.causes.iter().map(String::as_str));
    let mut has_upgrade = false;
    let mut has_artifact = false;
    let mut has_jar_entry = false;
    let mut has_domain_mismatch = false;
    let mut has_cross_type = false;
    let (server_root, node_root) = match crate::program::try_roots() {
        Some(roots) => (roots.server.to_string(), roots.node.to_string()),
        None => ("mcpm".to_owned(), "mcpm node".to_owned()),
    };
    for message in messages {
        if !has_upgrade
            && message.contains("requires an upgrade")
            && message.contains("server metadata version")
        {
            has_upgrade = true;
            tips.push(kacco_rich::rich!(
                "Deprecated server metadata version; run `{server_root} info --upgrade` in Console mode to upgrade the metadata version."
            ));
        }
        if !has_artifact && message.contains("bundled mcloader-injector-agent.jar") {
            has_artifact = true;
            tips.push(kacco_rich::rich!(
                "Reinstall mcpm or run `mcpm-tools debug validate` to verify bundled installation files."
            ));
        }
        if !has_jar_entry && message.contains("add-loader requires a -jar entry in launch.toml") {
            has_jar_entry = true;
            tips.push(kacco_rich::rich!(
                "Run `{server_root} init --entry` first to configure a `-jar` launch entry."
            ));
        }
        if !has_domain_mismatch
            && error.tips.is_empty()
            && message.contains("is a Velocity Node workspace; this operation requires a Minecraft Server workspace")
        {
            has_domain_mismatch = true;
            tips.push(kacco_rich::rich!(
                "This directory is a Velocity Node workspace; use `{node_root}` commands (or top-level `{server_root}` lifecycle commands)."
            ));
        }
        if !has_domain_mismatch
            && error.tips.is_empty()
            && message.contains("is a Minecraft Server workspace; this operation requires a Velocity Node workspace")
        {
            has_domain_mismatch = true;
            tips.push(kacco_rich::rich!(
                "This directory is a Minecraft Server workspace; use top-level `{server_root}` commands instead of `{node_root}`."
            ));
        }
        if !has_cross_type
            && message.contains("cannot convert existing Velocity Node workspace")
            && message.contains("into a Minecraft Server workspace")
        {
            has_cross_type = true;
            tips.push(kacco_rich::rich!(
                "Use `{node_root} init` to re-initialize this Velocity Node workspace, or initialize a Minecraft Server in a separate directory."
            ));
        }
        if !has_cross_type
            && message.contains("cannot convert existing Minecraft Server workspace")
            && message.contains("into a Velocity Node workspace")
        {
            has_cross_type = true;
            tips.push(kacco_rich::rich!(
                "Use `{server_root} init` to re-initialize this Minecraft Server workspace, or initialize a Velocity Node in a separate directory."
            ));
        }
    }
    tips
}

/// Plain diagnostic lines for TUI layouts; shares the Console branching and indentation rules.
pub(crate) fn lines(error: &ErrorReport, remote: bool) -> Vec<String> {
    let mut bytes = Vec::new();
    let label = if remote { "remote error:" } else { "error:" };
    let style = OutputStyle::plain();
    branch(&mut ConsoleWriter::new(&mut bytes), error, label, &style)
        .expect("writing diagnostics into memory cannot fail");
    guidance(&mut ConsoleWriter::new(&mut bytes), error, &style)
        .expect("writing diagnostics into memory cannot fail");
    String::from_utf8(bytes)
        .expect("diagnostics are UTF-8")
        .lines()
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kacco_exec::error::CombinedError;

    #[test]
    fn nested_aggregate_layout_keeps_linear_causes_at_each_branch_depth() {
        let inner = CombinedError::new(
            anyhow::anyhow!("Error7")
                .context("Error6")
                .context("Error5"),
            anyhow::anyhow!("Error8"),
        );
        let outer = CombinedError::new(
            anyhow::anyhow!("Error3").context("Error2"),
            anyhow::Error::new(inner).context("Error4"),
        );
        let error = anyhow::Error::new(outer)
            .context("Error1")
            .context("Error0");
        assert_eq!(
            lines(&ErrorReport::capture(&error), false).join("\n"),
            "error: Error0\n  caused by: Error1\n  caused by: Error2\n    caused by: Error3\n  and: Error4\n    caused by: Error5\n      caused by: Error6\n      caused by: Error7\n    and: Error8"
        );
    }
}
