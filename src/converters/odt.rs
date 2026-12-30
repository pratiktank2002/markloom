use crate::converters::ConvertOutput;
use crate::error::MarkloomError;
use crate::formats::Format;
use crate::markdown::{
    decode_text_bytes, decode_xml_ref, finalize_markdown, local_name_str, render_table,
    wrap_inline, zip_read_string, DocumentMetadata,
};
use crate::options::ConvertOptions;
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use std::collections::HashMap;
use std::fs::{self, File};
use std::path::Path;
use zip::ZipArchive;

#[derive(Debug, Default, Clone)]
struct TextStyle {
    bold: bool,
    italic: bool,
    heading_level: Option<usize>,
}

pub fn convert_odt(path: &Path, opts: &ConvertOptions) -> Result<ConvertOutput, MarkloomError> {
    let is_flat = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("fodt"));

    let (content_xml, meta_xml) = if is_flat {
        let bytes = fs::read(path).map_err(|e| MarkloomError::io(path, e))?;
        let text = decode_text_bytes(&bytes);
        (text.clone(), Some(text))
    } else {
        let file = File::open(path).map_err(|e| MarkloomError::io(path, e))?;
        let mut archive = ZipArchive::new(file)
            .map_err(|e| MarkloomError::conversion(path, format!("invalid ODT archive: {e}")))?;
        let content = zip_read_string(&mut archive, "content.xml")
            .ok_or_else(|| MarkloomError::conversion(path, "missing content.xml in ODT"))?;
        let meta = zip_read_string(&mut archive, "meta.xml");
        (content, meta)
    };

    let meta = meta_xml
        .as_deref()
        .map(parse_meta_xml)
        .unwrap_or_default()
        .with_source(path, Format::Odt.as_str());

    let styles = parse_auto_styles(&content_xml);
    let body = parse_odt_content(&content_xml, &styles, false, opts.include_notes);

    Ok(ConvertOutput {
        markdown: finalize_markdown(body, &meta, opts),
        format: Format::Odt,
        metadata: meta,
        warnings: Vec::new(),
    })
}

pub fn convert_odp(path: &Path, opts: &ConvertOptions) -> Result<ConvertOutput, MarkloomError> {
    let file = File::open(path).map_err(|e| MarkloomError::io(path, e))?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| MarkloomError::conversion(path, format!("invalid ODP archive: {e}")))?;

    let content_xml = zip_read_string(&mut archive, "content.xml")
        .ok_or_else(|| MarkloomError::conversion(path, "missing content.xml in ODP"))?;
    let meta = zip_read_string(&mut archive, "meta.xml")
        .as_deref()
        .map(parse_meta_xml)
        .unwrap_or_default()
        .with_source(path, Format::Odp.as_str());

    let styles = parse_auto_styles(&content_xml);
    let body = parse_odt_content(&content_xml, &styles, true, opts.include_notes);

    Ok(ConvertOutput {
        markdown: finalize_markdown(body, &meta, opts),
        format: Format::Odp,
        metadata: meta,
        warnings: Vec::new(),
    })
}

fn attr_val(e: &BytesStart<'_>, target: &str) -> Option<String> {
    for attr in e.attributes().flatten() {
        if local_name_str(attr.key) == target
            && let Ok(v) = attr.normalized_value(quick_xml::XmlVersion::Implicit1_0)
        {
            return Some(v.into_owned());
        }
    }
    None
}

fn parse_meta_xml(xml: &str) -> DocumentMetadata {
    let mut meta = DocumentMetadata::default();
    let mut reader = Reader::from_str(xml);
    let mut current: Option<String> = None;
    let mut buf = String::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = local_name_str(e.name());
                if matches!(
                    name,
                    "title" | "creator" | "initial-creator" | "subject" | "description" | "keyword" | "language" | "creation-date" | "date"
                ) {
                    current = Some(name.to_string());
                    buf.clear();
                }
            }
            Ok(Event::Text(e)) if current.is_some() => buf.push_str(&e.xml10_content()),
            Ok(Event::GeneralRef(e)) if current.is_some() => buf.push_str(&decode_xml_ref(&e)),
            Ok(Event::End(e)) => {
                if let Some(tag) = current.as_deref()
                    && local_name_str(e.name()) == tag
                {
                    let val = buf.trim().to_string();
                    if !val.is_empty() {
                        match tag {
                            "title" if meta.title.is_none() => meta.title = Some(val),
                            "creator" | "initial-creator" if meta.author.is_none() => {
                                meta.author = Some(val)
                            }
                            "subject" if meta.subject.is_none() => meta.subject = Some(val),
                            "description" if meta.description.is_none() => {
                                meta.description = Some(val)
                            }
                            "keyword" if meta.keywords.is_none() => meta.keywords = Some(val),
                            "language" if meta.language.is_none() => meta.language = Some(val),
                            "creation-date" if meta.created.is_none() => meta.created = Some(val),
                            "date" if meta.modified.is_none() => meta.modified = Some(val),
                            _ => {}
                        }
                    }
                    current = None;
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    meta
}

fn parse_auto_styles(xml: &str) -> HashMap<String, TextStyle> {
    let mut map = HashMap::new();
    let mut reader = Reader::from_str(xml);
    let mut cur_name: Option<String> = None;
    let mut cur_style = TextStyle::default();

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if local_name_str(e.name()) == "style" => {
                cur_name = attr_val(&e, "name");
                cur_style = TextStyle::default();
                if let Some(parent) = attr_val(&e, "parent-style-name") {
                    cur_style.heading_level = heading_level_from_style_name(&parent);
                }
            }
            Ok(Event::Start(e) | Event::Empty(e))
                if cur_name.is_some() && local_name_str(e.name()) == "text-properties" =>
            {
                if attr_val(&e, "font-weight").is_some_and(|w| w == "bold" || w == "700") {
                    cur_style.bold = true;
                }
                if attr_val(&e, "font-style").is_some_and(|s| s == "italic" || s == "oblique") {
                    cur_style.italic = true;
                }
            }
            Ok(Event::End(e)) if local_name_str(e.name()) == "style" => {
                if let Some(name) = cur_name.take() {
                    map.insert(name, cur_style.clone());
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    map
}

fn parse_odt_content(
    xml: &str,
    styles: &HashMap<String, TextStyle>,
    is_presentation: bool,
    include_notes: bool,
) -> String {
    let mut reader = Reader::from_str(xml);
    let mut blocks: Vec<String> = Vec::new();
    let mut in_body = false;

    let mut page_num = 0usize;
    let mut in_notes = false;

    let mut list_depth = 0usize;
    let mut in_heading = false;
    let mut heading_level = 1usize;
    let mut in_para = false;
    let mut para_heading_level: Option<usize> = None;
    let mut cur_buf = String::new();

    let mut span_stack: Vec<TextStyle> = Vec::new();
    let mut link_url: Option<String> = None;
    let mut link_buf = String::new();

    let mut in_table = false;
    let mut table_rows: Vec<Vec<String>> = Vec::new();
    let mut cur_row: Vec<String> = Vec::new();
    let mut cur_cell_paras: Vec<String> = Vec::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = local_name_str(e.name());
                match name {
                    "text" | "presentation" if !in_body => in_body = true,
                    "page" if in_body && is_presentation => {
                        page_num += 1;
                        if page_num > 1 {
                            blocks.push("---".to_string());
                        }
                        let page_name = attr_val(&e, "name");
                        let heading = match page_name {
                            Some(n) if !n.trim().is_empty() => format!("## Slide {page_num}: {n}"),
                            _ => format!("## Slide {page_num}"),
                        };
                        blocks.push(heading);
                    }
                    "notes" if in_body && is_presentation => {
                        in_notes = true;
                    }
                    "list" if in_body => list_depth += 1,
                    "table" if in_body && (!in_notes || include_notes) => {
                        in_table = true;
                        table_rows.clear();
                    }
                    "table-row" if in_table => cur_row.clear(),
                    "table-cell" if in_table => cur_cell_paras.clear(),
                    "h" if in_body && (!in_notes || include_notes) => {
                        in_heading = true;
                        heading_level = attr_val(&e, "outline-level")
                            .and_then(|v| v.parse::<usize>().ok())
                            .unwrap_or(1)
                            .clamp(1, 6);
                        cur_buf.clear();
                    }
                    "p" if in_body && (!in_notes || include_notes) => {
                        in_para = true;
                        para_heading_level = attr_val(&e, "style-name")
                            .and_then(|n| styles.get(&n))
                            .and_then(|s| s.heading_level);
                        cur_buf.clear();
                    }
                    "span" if in_heading || in_para => {
                        let st = attr_val(&e, "style-name")
                            .and_then(|n| styles.get(&n).cloned())
                            .unwrap_or_default();
                        span_stack.push(st);
                    }
                    "a" if in_heading || in_para => {
                        link_url = attr_val(&e, "href");
                        link_buf.clear();
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => {
                if in_heading || in_para {
                    match local_name_str(e.name()) {
                        "s" => {
                            let c = attr_val(&e, "c")
                                .and_then(|v| v.parse::<usize>().ok())
                                .unwrap_or(1);
                            let target = if link_url.is_some() {
                                &mut link_buf
                            } else {
                                &mut cur_buf
                            };
                            for _ in 0..c {
                                target.push(' ');
                            }
                        }
                        "tab" => {
                            let target = if link_url.is_some() {
                                &mut link_buf
                            } else {
                                &mut cur_buf
                            };
                            target.push('\t');
                        }
                        "line-break" => {
                            let target = if link_url.is_some() {
                                &mut link_buf
                            } else {
                                &mut cur_buf
                            };
                            target.push('\n');
                        }
                        _ => {}
                    }
                }
            }
            Ok(Event::Text(e)) if in_heading || in_para => {
                let raw = e.xml10_content();
                let formatted = apply_span_stack(&raw, &span_stack);
                if link_url.is_some() {
                    link_buf.push_str(&formatted);
                } else {
                    cur_buf.push_str(&formatted);
                }
            }
            Ok(Event::GeneralRef(e)) if in_heading || in_para => {
                let raw = decode_xml_ref(&e);
                let target = if link_url.is_some() {
                    &mut link_buf
                } else {
                    &mut cur_buf
                };
                target.push_str(&raw);
            }
            Ok(Event::End(e)) => {
                let name = local_name_str(e.name());
                match name {
                    "span" if !span_stack.is_empty() => {
                        span_stack.pop();
                    }
                    "a" if link_url.is_some() => {
                        if let Some(url) = link_url.take() {
                            let label = link_buf.trim();
                            if label.is_empty() {
                                cur_buf.push_str(&url);
                            } else {
                                cur_buf.push_str(&format!("[{label}]({url})"));
                            }
                            link_buf.clear();
                        }
                    }
                    "h" if in_heading => {
                        in_heading = false;
                        let trimmed = cur_buf.trim();
                        if !trimmed.is_empty() {
                            blocks.push(format!("{} {trimmed}", "#".repeat(heading_level)));
                        }
                    }
                    "p" if in_para => {
                        in_para = false;
                        let trimmed = cur_buf.trim();
                        if !trimmed.is_empty() {
                            if in_table {
                                cur_cell_paras.push(trimmed.to_string());
                            } else if in_notes {
                                blocks.push(format!("> **Notes:** {trimmed}"));
                            } else if list_depth > 0 {
                                let indent = "  ".repeat(list_depth.saturating_sub(1));
                                blocks.push(format!("{indent}- {trimmed}"));
                            } else if let Some(lvl) = para_heading_level.take() {
                                blocks.push(format!("{} {trimmed}", "#".repeat(lvl.clamp(1, 6))));
                            } else {
                                blocks.push(trimmed.to_string());
                            }
                        }
                    }
                    "table-cell" if in_table => {
                        cur_row.push(cur_cell_paras.join(" "));
                        cur_cell_paras.clear();
                    }
                    "table-row" if in_table => {
                        table_rows.push(std::mem::take(&mut cur_row));
                    }
                    "table" if in_table => {
                        in_table = false;
                        let md = render_table(&table_rows);
                        if !md.is_empty() {
                            blocks.push(md.trim_end().to_string());
                        }
                        table_rows.clear();
                    }
                    "list" => list_depth = list_depth.saturating_sub(1),
                    "notes" => in_notes = false,
                    "text" | "presentation" => in_body = false,
                    _ => {}
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    join_odt_blocks(&blocks)
}

fn heading_level_from_style_name(name: &str) -> Option<usize> {
    let lower = name.to_ascii_lowercase().replace("_20_", " ");
    if lower == "title" {
        return Some(1);
    }
    if lower == "subtitle" {
        return Some(2);
    }
    if let Some(rest) = lower.strip_prefix("heading ")
        && let Ok(lvl) = rest.trim().parse::<usize>()
    {
        return Some(lvl.clamp(1, 6));
    }
    if let Some(rest) = lower.strip_prefix("heading")
        && let Ok(lvl) = rest.trim().parse::<usize>()
    {
        return Some(lvl.clamp(1, 6));
    }
    None
}

fn join_odt_blocks(blocks: &[String]) -> String {
    let mut out = String::new();
    let mut prev_list = false;
    for block in blocks {
        let is_list = block.trim_start().starts_with("- ");
        if !out.is_empty() {
            if prev_list && is_list {
                out.push('\n');
            } else {
                out.push_str("\n\n");
            }
        }
        out.push_str(block);
        prev_list = is_list;
    }
    out
}

fn apply_span_stack(text: &str, stack: &[TextStyle]) -> String {
    let bold = stack.iter().any(|s| s.bold);
    let italic = stack.iter().any(|s| s.italic);
    if bold && italic {
        wrap_inline(text, "***")
    } else if bold {
        wrap_inline(text, "**")
    } else if italic {
        wrap_inline(text, "*")
    } else {
        text.to_string()
    }
}
