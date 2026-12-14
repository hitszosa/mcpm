//! Shared Console and TUI error-chain rendering, independent of logging, JSON, and transport.

use std::io::{self, Write};

use kacco_rich::Rich;

use crate::diagnostics::{self, ErrorReport};

use super::{
    console::ConsoleWriter,
    style::{OutputStyle, text},
};

/// Captures and renders `error` with an explicit remote override (used by attach sessions).
pub(crate) fn diagnostic(
    output: &mut ConsoleWriter<'_>,
    error: &anyhow::Error,
    remote: bool,
) -> io::Result<()> {
    let captured = diagnostics::capture_diagnostic(error);
    let style = OutputStyle::stderr();
    write_report(output, &captured.report, remote, &style)?;
    write_tips(output, &captured.tips, &style)
}

/// Writes an [`ErrorReport`] cause tree using the caller's stream style.
pub(crate) fn write_report(
    output: &mut ConsoleWriter<'_>,
    report: &ErrorReport,
    remote: bool,
    style: &OutputStyle,
) -> io::Result<()> {
    let label = if remote { "remote error:" } else { "error:" };
    branch(output, report, label, style)
}

/// Writes collected recovery tips separated by trailing blank lines.
pub(crate) fn write_tips(
    output: &mut ConsoleWriter<'_>,
    tips: &[Rich],
    style: &OutputStyle,
) -> io::Result<()> {
    for tip in tips {
        super::rich::tip(output, tip, style)?;
        writeln!(output)?;
    }
    Ok(())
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

/// Plain diagnostic lines for TUI layouts; shares the Console branching and indentation rules.
pub(crate) fn lines(error: &ErrorReport, remote: bool) -> Vec<String> {
    let mut bytes = Vec::new();
    let style = OutputStyle::plain();
    let tips = diagnostics::collect_tips(error);
    write_report(&mut ConsoleWriter::new(&mut bytes), error, remote, &style)
        .expect("writing diagnostics into memory cannot fail");
    write_tips(&mut ConsoleWriter::new(&mut bytes), &tips, &style)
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
