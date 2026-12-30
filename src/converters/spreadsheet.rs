use crate::converters::ConvertOutput;
use crate::error::MarkloomError;
use crate::formats::Format;
use crate::markdown::{decode_text_bytes, finalize_markdown, render_table, DocumentMetadata};
use crate::options::ConvertOptions;
use calamine::{open_workbook_auto, Data, Reader};
use std::fs;
use std::path::Path;

pub fn convert_workbook(
    path: &Path,
    format: Format,
    opts: &ConvertOptions,
) -> Result<ConvertOutput, MarkloomError> {
    let mut workbook = open_workbook_auto(path)
        .map_err(|e| MarkloomError::conversion(path, format!("failed to open spreadsheet: {e}")))?;

    let sheet_names = workbook.sheet_names();
    let mut sections = Vec::new();
    let mut warnings = Vec::new();

    for name in &sheet_names {
        let range = match workbook.worksheet_range(name) {
            Ok(r) => r,
            Err(e) => {
                warnings.push(format!("failed to read sheet '{name}': {e}"));
                continue;
            }
        };

        let mut rows: Vec<Vec<String>> = range
            .rows()
            .map(|row| row.iter().map(format_cell).collect())
            .collect();

        trim_empty_edges(&mut rows);

        if rows.is_empty() {
            continue;
        }

        let heading = if sheet_names.len() > 1 {
            format!("## {name}\n\n")
        } else {
            format!("# {name}\n\n")
        };

        sections.push(format!("{heading}{}", render_table(&rows)));
    }

    let meta = DocumentMetadata {
        title: path.file_stem().map(|s| s.to_string_lossy().into_owned()),
        pages: Some(sheet_names.len()),
        ..Default::default()
    }
    .with_source(path, format.as_str());

    let body = sections.join("\n\n");
    Ok(ConvertOutput {
        markdown: finalize_markdown(body, &meta, opts),
        format,
        metadata: meta,
        warnings,
    })
}

pub fn convert_delimited(
    path: &Path,
    delimiter: u8,
    format: Format,
    opts: &ConvertOptions,
) -> Result<ConvertOutput, MarkloomError> {
    let bytes = fs::read(path).map_err(|e| MarkloomError::io(path, e))?;
    let text = decode_text_bytes(&bytes);

    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());

    let mut rows = Vec::new();
    for record in reader.records() {
        let record = record.map_err(|e| MarkloomError::conversion(path, e.to_string()))?;
        rows.push(record.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    }

    trim_empty_edges(&mut rows);
    let body = render_table(&rows);
    let meta = DocumentMetadata {
        title: path.file_stem().map(|s| s.to_string_lossy().into_owned()),
        ..Default::default()
    }
    .with_source(path, format.as_str());

    Ok(ConvertOutput {
        markdown: finalize_markdown(body, &meta, opts),
        format,
        metadata: meta,
        warnings: Vec::new(),
    })
}

fn format_cell(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::String(s) => s.clone(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => {
            if f.fract() == 0.0 && f.abs() < 1e15 {
                format!("{:.0}", f)
            } else {
                format!("{f}")
            }
        }
        Data::Bool(b) => b.to_string(),
        Data::DateTime(dt) => format!("{dt}"),
        Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone(),
        Data::Error(e) => format!("#{e:?}"),
    }
}

fn trim_empty_edges(rows: &mut Vec<Vec<String>>) {
    while rows
        .last()
        .is_some_and(|r| r.iter().all(|c| c.trim().is_empty()))
    {
        rows.pop();
    }
    while let Some(first) = rows.first() {
        if first.iter().all(|c| c.trim().is_empty()) {
            rows.remove(0);
        } else {
            break;
        }
    }
    if rows.is_empty() {
        return;
    }
    let max_non_empty_col = rows
        .iter()
        .filter_map(|r| r.iter().rposition(|c| !c.trim().is_empty()))
        .max();
    if let Some(last_col) = max_non_empty_col {
        for r in rows.iter_mut() {
            r.truncate(last_col + 1);
        }
    } else {
        rows.clear();
    }
}
