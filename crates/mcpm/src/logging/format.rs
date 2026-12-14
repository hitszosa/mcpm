//! Console log formatting with local crate labels and italic severity for forwarded events.

use std::fmt;

use owo_colors::{OwoColorize, Style};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::{
    fmt::{
        FmtContext, FormatEvent, FormatFields,
        format::{Compact, Format, Writer},
    },
    registry::LookupSpan,
};

#[derive(Debug)]
pub(super) struct Console {
    local_ansi: Format<Compact, ()>,
    local_plain: Format<Compact, ()>,
}

impl Default for Console {
    fn default() -> Self {
        let base = tracing_subscriber::fmt::format()
            .compact()
            .without_time()
            .with_target(false);
        Self {
            local_ansi: base.clone().with_ansi(true),
            local_plain: base.with_ansi(false),
        }
    }
}

impl<S, N> FormatEvent<S, N> for Console
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let ansi = crate::output::stderr_color_enabled() && writer.has_ansi_escapes();
        if event.metadata().target() != super::REMOTE_TARGET {
            let metadata = event.metadata();
            let source = metadata.module_path().unwrap_or(metadata.target());
            let crate_name = source.split_once("::").map_or(source, |(name, _)| name);
            write!(writer, "[")?;
            for (index, part) in crate_name.split('_').enumerate() {
                if index != 0 {
                    write!(writer, "-")?;
                }
                write!(writer, "{part}")?;
            }
            write!(writer, "] ")?;
            if ansi {
                return self.local_ansi.format_event(ctx, writer, event);
            }
            let mut plain = String::new();
            self.local_plain
                .format_event(ctx, Writer::new(&mut plain), event)?;
            return writer.write_str(&plain);
        }
        let level = event.metadata().level();
        if ansi {
            let style = match *level {
                Level::ERROR => Style::new().red(),
                Level::WARN => Style::new().yellow(),
                Level::INFO => Style::new().green(),
                Level::DEBUG => Style::new().blue(),
                Level::TRACE => Style::new().purple(),
            }
            .italic();
            write!(writer, "{:>5} ", level.as_str().style(style))?;
            ctx.format_fields(writer.by_ref(), event)?;
            writeln!(writer)
        } else {
            let mut plain = String::new();
            let mut plain_writer = Writer::new(&mut plain);
            write!(plain_writer, "{level:>5} ")?;
            ctx.format_fields(plain_writer.by_ref(), event)?;
            writeln!(plain_writer)?;
            writer.write_str(&plain)
        }
    }
}
