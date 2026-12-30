use crate::converters::ConvertOutput;
use crate::error::MarkloomError;
use crate::formats::Format;
use crate::markdown::{
    decode_xml_ref, finalize_markdown, local_name_str, render_table, resolve_zip_path, wrap_inline,
    zip_read_string, DocumentMetadata,
};
use crate::options::ConvertOptions;
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use std::collections::HashMap;
use std::fs::File;
use std::path::Path;
use zip::ZipArchive;

pub fn convert(path: &Path, opts: &ConvertOptions) -> Result<ConvertOutput, MarkloomError> {
    let file = File::open(path).map_err(|e| MarkloomError::io(path, e))?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| MarkloomError::conversion(path, format!("invalid PPTX archive: {e}")))?;

    let slide_paths = ordered_slide_paths(&mut archive);
    if slide_paths.is_empty() {
        return Err(MarkloomError::conversion(path, "no slides found in PPTX"));
    }

    let mut sections = Vec::new();
    for (idx, slide_path) in slide_paths.iter().enumerate() {
        let Some(xml) = zip_read_string(&mut archive, slide_path) else {
            continue;
        };
        let rels_path = rels_path_for(slide_path);
        let rels = zip_read_string(&mut archive, &rels_path)
            .map(|r| parse_rels(&r))
            .unwrap_or_default();

        let (title, body_blocks) = parse_slide(&xml, &rels);
        let slide_num = idx + 1;
        let heading = match title {
            Some(t) if !t.trim().is_empty() => format!("## Slide {slide_num}: {}", t.trim()),
            _ => format!("## Slide {slide_num}"),
        };

        let mut parts = vec![heading];
        parts.extend(body_blocks);

        if opts.include_notes
            && let Some(notes_target) = find_notes_target(&rels)
        {
            let slide_dir = slide_path.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
            let notes_path = resolve_zip_path(slide_dir, &notes_target);
            if let Some(notes_xml) = zip_read_string(&mut archive, &notes_path) {
                let notes_text = parse_notes(&notes_xml);
                if !notes_text.trim().is_empty() {
                    let quoted = notes_text
                        .trim()
                        .lines()
                        .map(|l| format!("> {l}"))
                        .collect::<Vec<_>>()
                        .join("\n");
                    parts.push(format!("> **Speaker Notes:**\n{quoted}"));
                }
            }
        }

        sections.push(parts.join("\n\n"));
    }

    let meta = DocumentMetadata {
        title: path.file_stem().map(|s| s.to_string_lossy().into_owned()),
        pages: Some(slide_paths.len()),
        ..Default::default()
    }
    .with_source(path, Format::Pptx.as_str());

    let body = sections.join("\n\n---\n\n");
    Ok(ConvertOutput {
        markdown: finalize_markdown(body, &meta, opts),
        format: Format::Pptx,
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

fn ordered_slide_paths<R: std::io::Read + std::io::Seek>(
    archive: &mut ZipArchive<R>,
) -> Vec<String> {
    // Try presentation.xml + presentation.xml.rels for exact presentation order
    if let (Some(pres_xml), Some(pres_rels_xml)) = (
        zip_read_string(archive, "ppt/presentation.xml"),
        zip_read_string(archive, "ppt/_rels/presentation.xml.rels"),
    ) {
        let rels = parse_rels(&pres_rels_xml);
        let mut rids = Vec::new();
        let mut reader = Reader::from_str(&pres_xml);
        loop {
            match reader.read_event() {
                Ok(Event::Start(e) | Event::Empty(e)) if local_name_str(e.name()) == "sldId" => {
                    if let Some(rid) = attr_val(&e, "id") {
                        // In OOXML sldId has numeric `id` and `r:id`; pick the one in rels
                        if rels.contains_key(&rid) {
                            rids.push(rid);
                        } else {
                            for attr in e.attributes().flatten() {
                                if let Ok(v) = attr.normalized_value(quick_xml::XmlVersion::Implicit1_0)
                                    && rels.contains_key(v.as_ref())
                                {
                                    rids.push(v.into_owned());
                                    break;
                                }
                            }
                        }
                    }
                }
                Ok(Event::Eof) | Err(_) => break,
                _ => {}
            }
        }
        let ordered: Vec<String> = rids
            .into_iter()
            .filter_map(|rid| rels.get(&rid).map(|t| resolve_zip_path("ppt", t)))
            .collect();
        if !ordered.is_empty() {
            return ordered;
        }
    }

    // Fallback: enumerate ppt/slides/slide*.xml sorted numerically
    let mut slides = Vec::new();
    for i in 0..archive.len() {
        if let Ok(entry) = archive.by_index(i)
            && let Ok(name) = entry.name()
            && name.starts_with("ppt/slides/slide")
            && name.ends_with(".xml")
        {
            slides.push(name.into_owned());
        }
    }
    slides.sort_by_key(|s| {
        s.rsplit_once("slide")
            .and_then(|(_, rest)| rest.strip_suffix(".xml"))
            .and_then(|n| n.parse::<usize>().ok())
            .unwrap_or(usize::MAX)
    });
    slides
}

fn rels_path_for(part_path: &str) -> String {
    match part_path.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{part_path}.rels"),
    }
}

fn parse_rels(xml: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) if local_name_str(e.name()) == "Relationship" => {
                if let (Some(id), Some(target)) = (attr_val(&e, "Id"), attr_val(&e, "Target")) {
                    map.insert(id, target);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    map
}

fn find_notes_target(rels: &HashMap<String, String>) -> Option<String> {
    rels.values()
        .find(|t| t.contains("notesSlide"))
        .cloned()
}

fn parse_slide(xml: &str, rels: &HashMap<String, String>) -> (Option<String>, Vec<String>) {
    let mut reader = Reader::from_str(xml);
    let mut title: Option<String> = None;
    let mut blocks: Vec<String> = Vec::new();

    let mut in_shape = false;
    let mut is_title_shape = false;
    let mut shape_paras: Vec<(u8, String)> = Vec::new();

    let mut in_table = false;
    let mut table_rows: Vec<Vec<String>> = Vec::new();
    let mut cur_row: Vec<String> = Vec::new();
    let mut cur_cell_paras: Vec<String> = Vec::new();

    let mut in_para = false;
    let mut para_lvl = 0u8;
    let mut cur_para = String::new();

    let mut in_run = false;
    let mut run_bold = false;
    let mut run_italic = false;
    let mut run_link: Option<String> = None;
    let mut run_buf = String::new();
    let mut in_text = false;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => match local_name_str(e.name()) {
                "sp" => {
                    in_shape = true;
                    is_title_shape = false;
                    shape_paras.clear();
                }
                "ph" if in_shape => {
                    if let Some(t) = attr_val(&e, "type")
                        && (t == "title" || t == "ctrTitle")
                    {
                        is_title_shape = true;
                    }
                }
                "tbl" => {
                    in_table = true;
                    table_rows.clear();
                }
                "tr" if in_table => cur_row.clear(),
                "tc" if in_table => cur_cell_paras.clear(),
                "p" => {
                    in_para = true;
                    para_lvl = 0;
                    cur_para.clear();
                }
                "pPr" if in_para => {
                    if let Some(l) = attr_val(&e, "lvl")
                        && let Ok(parsed) = l.parse::<u8>()
                    {
                        para_lvl = parsed;
                    }
                }
                "r" if in_para => {
                    in_run = true;
                    run_bold = false;
                    run_italic = false;
                    run_link = None;
                    run_buf.clear();
                }
                "rPr" if in_run => {
                    run_bold = attr_val(&e, "b").is_some_and(|v| v == "1" || v == "true");
                    run_italic = attr_val(&e, "i").is_some_and(|v| v == "1" || v == "true");
                }
                "hlinkClick" if in_run => {
                    run_link = attr_val(&e, "id").and_then(|id| rels.get(&id).cloned());
                }
                "t" if in_run => in_text = true,
                _ => {}
            },
            Ok(Event::Empty(e)) => match local_name_str(e.name()) {
                "ph" if in_shape => {
                    if let Some(t) = attr_val(&e, "type")
                        && (t == "title" || t == "ctrTitle")
                    {
                        is_title_shape = true;
                    }
                }
                "pPr" if in_para => {
                    if let Some(l) = attr_val(&e, "lvl")
                        && let Ok(parsed) = l.parse::<u8>()
                    {
                        para_lvl = parsed;
                    }
                }
                "rPr" if in_run => {
                    run_bold = attr_val(&e, "b").is_some_and(|v| v == "1" || v == "true");
                    run_italic = attr_val(&e, "i").is_some_and(|v| v == "1" || v == "true");
                }
                "hlinkClick" if in_run => {
                    run_link = attr_val(&e, "id").and_then(|id| rels.get(&id).cloned());
                }
                "br" if in_para => cur_para.push('\n'),
                _ => {}
            },
            Ok(Event::Text(e)) if in_text => run_buf.push_str(&e.xml10_content()),
            Ok(Event::GeneralRef(e)) if in_text => run_buf.push_str(&decode_xml_ref(&e)),
            Ok(Event::End(e)) => match local_name_str(e.name()) {
                "t" if in_text => in_text = false,
                "r" if in_run => {
                    in_run = false;
                    let mut text = run_buf.clone();
                    if run_bold && run_italic {
                        text = wrap_inline(&text, "***");
                    } else if run_bold {
                        text = wrap_inline(&text, "**");
                    } else if run_italic {
                        text = wrap_inline(&text, "*");
                    }
                    if let Some(url) = run_link.take()
                        && !text.trim().is_empty()
                    {
                        text = format!("[{}]({url})", text.trim());
                    }
                    cur_para.push_str(&text);
                    run_buf.clear();
                }
                "p" if in_para => {
                    in_para = false;
                    let trimmed = cur_para.trim().to_string();
                    if !trimmed.is_empty() {
                        if in_table {
                            cur_cell_paras.push(trimmed);
                        } else if in_shape {
                            shape_paras.push((para_lvl, trimmed));
                        }
                    }
                }
                "tc" if in_table => {
                    cur_row.push(cur_cell_paras.join(" "));
                    cur_cell_paras.clear();
                }
                "tr" if in_table => {
                    table_rows.push(std::mem::take(&mut cur_row));
                }
                "tbl" if in_table => {
                    in_table = false;
                    let md = render_table(&table_rows);
                    if !md.is_empty() {
                        blocks.push(md.trim_end().to_string());
                    }
                    table_rows.clear();
                }
                "sp" if in_shape => {
                    in_shape = false;
                    if !shape_paras.is_empty() {
                        if is_title_shape && title.is_none() {
                            let joined = shape_paras
                                .iter()
                                .map(|(_, p)| p.as_str())
                                .collect::<Vec<_>>()
                                .join(" ");
                            title = Some(joined);
                        } else if shape_paras.len() == 1 && shape_paras[0].0 == 0 {
                            blocks.push(shape_paras[0].1.clone());
                        } else {
                            let list = shape_paras
                                .iter()
                                .map(|(lvl, p)| format!("{}- {p}", "  ".repeat(*lvl as usize)))
                                .collect::<Vec<_>>()
                                .join("\n");
                            blocks.push(list);
                        }
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    (title, blocks)
}

fn parse_notes(xml: &str) -> String {
    let (_, blocks) = parse_slide(xml, &HashMap::new());
    blocks
        .into_iter()
        .filter(|b| !b.chars().all(|c| c.is_ascii_digit()))
        .collect::<Vec<_>>()
        .join("\n\n")
}
