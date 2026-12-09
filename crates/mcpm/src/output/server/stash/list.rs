//! Output contract and Console/TSV/JSON renderers for `mcpm stash list`.

use std::{
    borrow::Cow,
    io::{self, Write},
};

use clap::ValueEnum;
use kacco::operations::server::stash::StashSnapshot;

use crate::{
    display::{console::ConsoleWriter, style::text},
    output::{
        ConsoleMode, ModeSpec, ToConsole, ToJson, ToTsv, TsvColumn,
        tsv::{write_columns_header, write_columns_row},
    },
};

/// Supported output modes for `mcpm stash list` (`Console` on TTY, `TSV` on non-TTY, explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::table();

/// Selectable columns for `mcpm stash list` (`-C <NITHB>`, `--columns`, `--column`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "snake_case")]
pub(crate) enum ListColumn {
    Name,
    Id,
    Time,
    Head,
    Backup,
}

impl ListColumn {
    /// Default 3-column set when neither `--details` nor explicit columns are provided.
    pub(crate) const DEFAULTS: &'static [Self] = &[Self::Name, Self::Time, Self::Head];

    /// Compact `-C` single-letter identifier.
    pub(crate) const fn letter(self) -> char {
        match self {
            Self::Name => 'N',
            Self::Id => 'I',
            Self::Time => 'T',
            Self::Head => 'H',
            Self::Backup => 'B',
        }
    }
}

impl TsvColumn for ListColumn {
    const ALL: &'static [Self] = &[Self::Name, Self::Id, Self::Time, Self::Head, Self::Backup];

    fn name(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Id => "id",
            Self::Time => "time",
            Self::Head => "head",
            Self::Backup => "backup",
        }
    }
}

/// One lightweight snapshot inventory row for `mcpm stash list`.
pub(crate) struct Row {
    pub(crate) stash: StashSnapshot,
    pub(crate) head: Option<bool>,
    pub(crate) backup_path: String,
}

impl Row {
    fn field(&self, column: ListColumn) -> Cow<'_, str> {
        match column {
            ListColumn::Name => Cow::Borrowed(&self.stash.name),
            ListColumn::Id => Cow::Owned(self.stash.id.to_string()),
            ListColumn::Time => Cow::Borrowed(&self.stash.created_at),
            ListColumn::Head => match self.head {
                Some(true) => Cow::Borrowed("true"),
                Some(false) => Cow::Borrowed("false"),
                None => Cow::Borrowed(""),
            },
            ListColumn::Backup => Cow::Owned(self.stash.backup_id.to_string()),
        }
    }
}

/// Unified non-interactive output model for `mcpm stash list` (`Console`, `TSV`, and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) entries: &'a [Row],
    pub(crate) columns: &'a [ListColumn],
    pub(crate) labeled: bool,
}

/// Stable JSON wire specifications for `mcpm stash list --json`.
pub(crate) mod json {
    use crate::output::{json::JsonOutput, server::stash::shared};

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// One JSON Array item emitted by `mcpm stash list --json`.
        pub(crate) struct ListItem {
            #[serde(flatten)]
            snapshot: shared::json::StashSnapshot,
            head: Option<bool>,
            backup_path: String,
        }
    }

    impl JsonOutput for ListItem {}
}

impl ToJson for Output<'_> {
    type Spec = Vec<json::ListItem>;

    fn to_json(&self) -> Self::Spec {
        self.entries
            .iter()
            .map(|row| json::ListItem {
                snapshot: row.stash.to_json(),
                head: row.head,
                backup_path: row.backup_path.clone(),
            })
            .collect()
    }
}

impl ToTsv for Output<'_> {
    type Column = ListColumn;

    fn to_tsv(
        &self,
        out: &mut impl Write,
        columns: &[Self::Column],
        headers: bool,
    ) -> io::Result<()> {
        write_columns_header(out, headers, columns)?;
        for entry in self.entries {
            write_columns_row(out, columns, |column| entry.field(column))?;
        }
        Ok(())
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let style = mode.style();
        let mut console = ConsoleWriter::new(out);
        if self.labeled && self.columns.len() == 1 {
            writeln!(console, "{}:", self.columns[0].name())?;
        }
        for (index, entry) in self.entries.iter().enumerate() {
            if self.labeled {
                if index > 0 && self.columns.len() > 1 {
                    writeln!(console)?;
                }
                for &column in self.columns {
                    let raw = entry.field(column);
                    let value = match column {
                        ListColumn::Name => style.primary(text(&raw)),
                        ListColumn::Time | ListColumn::Head => style.secondary(text(&raw)),
                        ListColumn::Id | ListColumn::Backup => style.muted(text(&raw)),
                    };
                    if self.columns.len() == 1 {
                        writeln!(console, "{value}")?;
                    } else {
                        writeln!(console, "{}: {value}", column.name())?;
                    }
                }
            } else if entry.head == Some(true) {
                writeln!(
                    console,
                    "{}  {}  {}",
                    style.primary(text(&entry.stash.name)),
                    style.secondary(text(&entry.stash.created_at)),
                    style.secondary("HEAD"),
                )?;
            } else {
                writeln!(
                    console,
                    "{}  {}",
                    style.primary(text(&entry.stash.name)),
                    style.secondary(text(&entry.stash.created_at)),
                )?;
            }
        }
        Ok(())
    }
}
