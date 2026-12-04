//! Width-aware terminal layout for mod list rows.

use std::io::{self, Write};

use textwrap::{Options, WordSeparator, WordSplitter, WrapAlgorithm};
use unicode_width::UnicodeWidthStr;

use super::{Column, Piece, Row};
use crate::display::{console::ConsoleWriter, style::tsv};

pub(super) fn write(
    output: &mut impl Write,
    rows: &[Row],
    columns: &[Column],
    color: bool,
    width: Option<usize>,
    headers: bool,
) -> io::Result<()> {
    let Some(width) = width else {
        return write_raw(output, rows, columns, headers);
    };
    if let Some(widths) = allocate(rows, columns, width) {
        for row in rows {
            write_table_row(output, row, columns, &widths, color)?;
        }
    } else {
        for row in rows {
            write_stacked_row(output, row, columns, width, color)?;
        }
    }
    Ok(())
}

/// Emits pure, unstyled, TSV-escaped rows without tree indentation or display decorations.
fn write_raw(
    output: &mut impl Write,
    rows: &[Row],
    columns: &[Column],
    headers: bool,
) -> io::Result<()> {
    if headers {
        for (index, column) in columns.iter().enumerate() {
            if index > 0 {
                write!(output, "\t")?;
            }
            write!(output, "{}", column.raw_header())?;
        }
        writeln!(output)?;
    }
    for row in rows {
        for (index, &column) in columns.iter().enumerate() {
            if index > 0 {
                write!(output, "\t")?;
            }
            write!(output, "{}", tsv(row.raw_cell(column)))?;
        }
        writeln!(output)?;
    }
    Ok(())
}

fn allocate(rows: &[Row], columns: &[Column], width: usize) -> Option<[usize; Column::COUNT]> {
    let mut desired = [0; Column::COUNT];
    for row in rows {
        for &column in columns {
            let position = column.position();
            desired[position] = desired[position].max(row.width(column));
        }
    }
    let mut widths = [0; Column::COUNT];
    for &column in columns {
        let position = column.position();
        let (minimum, maximum) = width_bounds(column, desired[Column::Index.position()]);
        desired[position] = desired[position].min(maximum);
        widths[position] = desired[position].min(minimum);
    }
    let available = width.checked_sub(columns.len().saturating_sub(1) * 2)?;
    let mut used = widths.iter().sum::<usize>();
    if used > available {
        return None;
    }
    // Give names extra room while allowing every visible column to grow.
    while used < available {
        let mut grew = false;
        for column in [
            Column::Name,
            Column::Name,
            Column::Filename,
            Column::Modid,
            Column::Version,
            Column::Loaders,
            Column::Status,
        ] {
            let position = column.position();
            if used < available && columns.contains(&column) && widths[position] < desired[position]
            {
                widths[position] += 1;
                used += 1;
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }
    Some(widths)
}

fn width_bounds(column: Column, index_width: usize) -> (usize, usize) {
    match column {
        Column::Index => (index_width, index_width),
        Column::Name => (8, 40),
        Column::Modid => (10, 32),
        Column::Version => (6, 24),
        Column::Filename => (12, 48),
        Column::Status => (8, 8),
        Column::Loaders => (14, 40),
    }
}

fn write_table_row(
    output: &mut impl Write,
    row: &Row,
    columns: &[Column],
    widths: &[usize; Column::COUNT],
    color: bool,
) -> io::Result<()> {
    let cells: Vec<_> = columns
        .iter()
        .map(|&column| {
            wrap_cell(
                &row.cells[column.position()],
                widths[column.position()],
                column,
                row.indentation(column),
            )
        })
        .collect();
    let height = cells.iter().map(Vec::len).max().unwrap_or(1);
    for line in 0..height {
        for (position, &column) in columns.iter().enumerate() {
            let pieces = cells[position].get(line).map(Vec::as_slice).unwrap_or(&[]);
            let padding = widths[column.position()].saturating_sub(piece_width(pieces));
            write_pieces(output, pieces, color)?;
            if position + 1 < columns.len() {
                write!(output, "{}", " ".repeat(padding + 2))?;
            }
        }
        writeln!(output)?;
    }
    Ok(())
}

fn write_stacked_row(
    output: &mut impl Write,
    row: &Row,
    columns: &[Column],
    width: usize,
    color: bool,
) -> io::Result<()> {
    let mut output = ConsoleWriter::new(output);
    for &column in columns {
        let cell = &row.cells[column.position()];
        if cell.iter().all(|piece| piece.text.is_empty()) {
            continue;
        }
        if column != Column::Index && width > 3 {
            let mut details = output.subwriter();
            write_stacked_cell(&mut details, row, column, width - 2, color)?;
        } else {
            write_stacked_cell(&mut output, row, column, width, color)?;
        }
    }
    writeln!(output)
}

fn write_stacked_cell(
    output: &mut ConsoleWriter<'_>,
    row: &Row,
    column: Column,
    width: usize,
    color: bool,
) -> io::Result<()> {
    let cell = &row.cells[column.position()];
    let label = match column {
        Column::Index => "",
        Column::Name => "name: ",
        Column::Modid => "modid: ",
        Column::Version => "version: ",
        Column::Filename => "filename: ",
        Column::Status => "status: ",
        Column::Loaders => "loaders: ",
    };
    let minimum_content = if column == Column::Loaders { 14 } else { 2 };
    if width.saturating_sub(label.len()) >= minimum_content {
        for (index, line) in wrap_cell(cell, width - label.len(), column, row.indentation(column))
            .iter()
            .enumerate()
        {
            if index == 0 {
                write!(output, "{label}")?;
            } else {
                write!(output, "{}", " ".repeat(label.len()))?;
            }
            write_pieces(output, line, color)?;
            writeln!(output)?;
        }
    } else {
        // Extremely narrow terminals: put labels on their own wrapped lines.
        for line in textwrap::wrap(label.trim_end(), width.max(1)) {
            if !line.is_empty() {
                writeln!(output, "{line}")?;
            }
        }
        for line in wrap_cell(cell, width.max(1), column, row.indentation(column)) {
            write_pieces(output, &line, color)?;
            writeln!(output)?;
        }
    }
    Ok(())
}

fn wrap_cell(
    pieces: &[Piece],
    width: usize,
    column: Column,
    indentation: usize,
) -> Vec<Vec<Piece>> {
    let indentation = indentation.min(width.saturating_sub(1));
    let text: String = pieces.iter().map(|piece| piece.text.as_str()).collect();
    let mut options = Options::new(width.saturating_sub(indentation).max(1))
        .word_splitter(WordSplitter::NoHyphenation)
        .wrap_algorithm(WrapAlgorithm::FirstFit);
    if column == Column::Loaders {
        options = options.word_separator(WordSeparator::AsciiSpace);
    }
    let mut cursor = 0;
    textwrap::wrap(&text, options)
        .into_iter()
        .map(|line| {
            // Wrapping uses plain text; apply the original styles to each resulting slice.
            let start = cursor + text[cursor..].find(line.as_ref()).unwrap_or(0);
            let end = start + line.len();
            cursor = end;
            let mut offset = 0;
            let mut result = Vec::new();
            if indentation > 0 {
                result.push(Piece::new(" ".repeat(indentation), super::Paint::Plain));
            }
            for piece in pieces {
                let piece_end = offset + piece.text.len();
                let slice_start = start.max(offset);
                let slice_end = end.min(piece_end);
                if slice_start < slice_end {
                    result.push(Piece {
                        text: piece.text[slice_start - offset..slice_end - offset].to_owned(),
                        style: piece.style.clone(),
                        value: None,
                    });
                }
                offset = piece_end;
            }
            result
        })
        .collect()
}

fn piece_width(pieces: &[Piece]) -> usize {
    pieces
        .iter()
        .map(|piece| piece.text.as_str())
        .collect::<String>()
        .width()
}

fn write_pieces(output: &mut impl Write, pieces: &[Piece], color: bool) -> io::Result<()> {
    for piece in pieces {
        if color {
            write!(output, "{}", super::paint(&piece.style).style(&piece.text))?;
        } else {
            write!(output, "{}", piece.text)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{path::PathBuf, sync::Arc};

    use clap::Parser;
    use mcpm_backend::operations::mods::loading::{
        scan::{FailedIdentification, ScannedFile},
        selection::SelectedFile,
    };
    use mcpm_exec::error::ErrorReport;
    use mcpm_lib::local::{
        mcmod::{ModEntry, ModFile, ModInfo, ModMeta, NestedModMeta},
        modloader::ModLoaderKind,
    };

    use super::*;
    use crate::commands::supports::mods::{
        list::rows::{self, IndexType, RowOptions},
        source_path::PathArgs,
    };

    #[derive(Parser)]
    struct PathCli {
        #[command(flatten)]
        paths: PathArgs,
    }

    fn path_args(style: &str) -> PathArgs {
        PathCli::parse_from(["test", "--path-style", style]).paths
    }

    fn mod_info(name: &str, modid: &str, version: &str) -> ModInfo {
        ModInfo {
            name: name.into(),
            modid: modid.into(),
            version: version.into(),
            dependencies: Vec::new(),
        }
    }

    #[test]
    fn raw_tsv_strips_tree_indentation_and_decorations_and_escapes_fields() {
        let disabled = SelectedFile {
            scanned: Arc::new(ScannedFile {
                file: ModFile {
                    entry: ModEntry::new(PathBuf::from("mods/pack\\alpha.jar.disabled")).unwrap(),
                    metadata: vec![
                        ModMeta {
                            loader: ModLoaderKind::Fabric,
                            mods: vec![mod_info("Alpha\tMod", "alpha_id", "1.2.3\nbeta")],
                            nested: vec![NestedModMeta {
                                path: "META-INF/jars/child.jar".into(),
                                meta: ModMeta {
                                    loader: ModLoaderKind::Fabric,
                                    mods: vec![mod_info("Nested Child", "nested_id", "0.9.0")],
                                    nested: Vec::new(),
                                },
                            }],
                        },
                        ModMeta {
                            loader: ModLoaderKind::Forge,
                            mods: vec![mod_info("Alpha Forge", "alpha_id", "1.2.3")],
                            nested: Vec::new(),
                        },
                    ],
                },
                failures: vec![FailedIdentification {
                    loader: ModLoaderKind::NeoForge,
                    error: ErrorReport::capture(&anyhow::anyhow!("corrupt toml")),
                }],
            }),
            records: None,
        };
        let unrecognized = SelectedFile {
            scanned: Arc::new(ScannedFile {
                file: ModFile {
                    entry: ModEntry::new(PathBuf::from("mods/plain.jar")).unwrap(),
                    metadata: Vec::new(),
                },
                failures: Vec::new(),
            }),
            records: None,
        };
        let files = [disabled, unrecognized];
        let paths = path_args("full");

        // Compact + Tree: must NOT emit "[Fabric] (+2 mods)", "[unrecognized]", or indentation.
        let compact_rows = rows::collect(
            &files,
            &RowOptions {
                expanded: false,
                paths: &paths,
                index_type: IndexType::Tree,
            },
        );
        let mut out = Vec::new();
        write(&mut out, &compact_rows, &Column::ALL, false, None, true).unwrap();
        let compact = String::from_utf8(out).unwrap();
        assert_eq!(
            compact,
            concat!(
                "index\tname\tmodid\tversion\tfilename\tstatus\tloaders\n",
                "1-fabric\tAlpha\\tMod\talpha_id\t1.2.3\\nbeta\tmods/pack\\\\alpha.jar.disabled\tdisabled\tfabric,forge\n",
                "2\tplain\t\t\tmods/plain.jar\tenabled\t\n",
            )
        );

        // Expanded + Tree: nested rows keep outer archive's disabled status and zero leading spaces.
        let expanded_rows = rows::collect(
            &files[..1],
            &RowOptions {
                expanded: true,
                paths: &paths,
                index_type: IndexType::Tree,
            },
        );
        let mut out = Vec::new();
        write(&mut out, &expanded_rows, &Column::ALL, false, None, false).unwrap();
        let expanded = String::from_utf8(out).unwrap();
        let lines: Vec<Vec<&str>> = expanded.lines().map(|l| l.split('\t').collect()).collect();
        assert_eq!(lines.len(), 4);
        assert_eq!(
            lines[1],
            vec![
                "1-fabric+1",
                "Nested Child",
                "nested_id",
                "0.9.0",
                "mods/pack\\\\alpha.jar.disabled!META-INF/jars/child.jar",
                "disabled",
                "fabric",
            ]
        );
        assert_eq!(lines[3][0], "1-neoforge");
        assert_eq!(lines[3][5], "disabled");
        assert_eq!(lines[3][6], "");
    }
}
