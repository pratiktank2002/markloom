use crate::converters::ConvertOutput;
use crate::error::MarkloomError;
use crate::formats::Format;
use crate::markdown::{
    decode_xml_ref, finalize_markdown, local_name_str, render_table, wrap_inline, zip_read_string,
    DocumentMetadata,
};
use crate::options::ConvertOptions;
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use std::collections::HashMap;
use std::fs::File;
use std::path::Path;
use zip::ZipArchive;

#[derive(Debug, Clone, Default)]
struct StyleInfo {
    heading_level: Option<u8>,
    is_quote: bool,
    is_code: bool,
}

#[derive(Debug, Default)]
struct RunStyle {
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
}

pub fn convert(path: &Path, opts: &ConvertOptions) -> Result<ConvertOutput, MarkloomError> {
    let file = File::open(path).map_err(|e| MarkloomError::io(path, e))?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| MarkloomError::conversion(path, format!("invalid DOCX archive: {e}")))?;

    let meta = zip_read_string(&mut archive, "docProps/core.xml")
        .map(|xml| parse_core_metadata(&xml))
        .unwrap_or_default()
        .with_source(path, Format::Docx.as_str());

    let styles = zip_read_string(&mut archive, "word/styles.xml")
        .map(|xml| parse_styles(&xml))
        .unwrap_or_default();

    let numbering = zip_read_string(&mut archive, "word/numbering.xml")
        .map(|xml| parse_numbering(&xml))
        .unwrap_or_default();

    let rels = zip_read_string(&mut archive, "word/_rels/document.xml.rels")
        .map(|xml| parse_rels(&xml))
        .unwrap_or_default();

    let doc_xml = zip_read_string(&mut archive, "word/document.xml")
        .ok_or_else(|| MarkloomError::conversion(path, "missing word/document.xml in DOCX"))?;

    let mut body = parse_document_xml(&doc_xml, &styles, &numbering, &rels);

    if opts.include_footnotes {
        if let Some(fn_xml) = zip_read_string(&mut archive, "word/footnotes.xml") {
            let fn_rels = zip_read_string(&mut archive, "word/_rels/footnotes.xml.rels")
                .map(|x| parse_rels(&x))
                .unwrap_or_default();
            let notes = parse_notes_xml(&fn_xml, &styles, &numbering, &fn_rels);
            if !notes.is_empty() {
                body.push_str("\n\n---\n\n## Footnotes\n\n");
                for (id, text) in notes {
                    body.push_str(&format!("[^{id}]: {text}\n\n"));
                }
            }
        }
        if let Some(en_xml) = zip_read_string(&mut archive, "word/endnotes.xml") {
            let en_rels = zip_read_string(&mut archive, "word/_rels/endnotes.xml.rels")
                .map(|x| parse_rels(&x))
                .unwrap_or_default();
            let notes = parse_notes_xml(&en_xml, &styles, &numbering, &en_rels);
            if !notes.is_empty() {
                body.push_str("\n\n---\n\n## Endnotes\n\n");
                for (id, text) in notes {
                    body.push_str(&format!("[^{id}]: {text}\n\n"));
                }
            }
        }
    }

    Ok(ConvertOutput {
        markdown: finalize_markdown(body, &meta, opts),
        format: Format::Docx,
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

fn parse_core_metadata(xml: &str) -> DocumentMetadata {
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
                    "title" | "creator" | "subject" | "description" | "keywords" | "created" | "modified" | "language"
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
                            "title" => meta.title = Some(val),
                            "creator" => meta.author = Some(val),
                            "subject" => meta.subject = Some(val),
                            "description" => meta.description = Some(val),
                            "keywords" => meta.keywords = Some(val),
                            "language" => meta.language = Some(val),
                            "created" => meta.created = Some(val),
                            "modified" => meta.modified = Some(val),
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

fn parse_styles(xml: &str) -> HashMap<String, StyleInfo> {
    let mut raw: HashMap<String, (StyleInfo, Option<String>)> = HashMap::new();
    let mut reader = Reader::from_str(xml);

    let mut cur_id: Option<String> = None;
    let mut cur_info = StyleInfo::default();
    let mut cur_based_on: Option<String> = None;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if local_name_str(e.name()) == "style" => {
                cur_id = attr_val(&e, "styleId");
                cur_info = StyleInfo::default();
                cur_based_on = None;
            }
            Ok(Event::Empty(e) | Event::Start(e)) if cur_id.is_some() => {
                match local_name_str(e.name()) {
                    "name" => {
                        if let Some(name) = attr_val(&e, "val") {
                            let lower = name.to_ascii_lowercase();
                            if lower == "title" {
                                cur_info.heading_level = Some(1);
                            } else if lower == "subtitle" {
                                cur_info.heading_level = Some(2);
                            } else if let Some(rest) = lower.strip_prefix("heading ") {
                                if let Ok(lvl) = rest.trim().parse::<u8>() {
                                    cur_info.heading_level = Some(lvl.clamp(1, 6));
                                }
                            } else if let Some(rest) = lower.strip_prefix("heading") {
                                if let Ok(lvl) = rest.trim().parse::<u8>() {
                                    cur_info.heading_level = Some(lvl.clamp(1, 6));
                                }
                            } else if lower.contains("quote") {
                                cur_info.is_quote = true;
                            } else if lower.contains("code") || lower.contains("verbatim") {
                                cur_info.is_code = true;
                            }
                        }
                    }
                    "outlineLvl" => {
                        if let Some(v) = attr_val(&e, "val")
                            && let Ok(lvl) = v.parse::<u8>()
                            && lvl < 6
                            && cur_info.heading_level.is_none()
                        {
                            cur_info.heading_level = Some(lvl + 1);
                        }
                    }
                    "basedOn" => {
                        cur_based_on = attr_val(&e, "val");
                    }
                    _ => {}
                }
            }
            Ok(Event::End(e)) if local_name_str(e.name()) == "style" => {
                if let Some(id) = cur_id.take() {
                    raw.insert(id, (cur_info.clone(), cur_based_on.take()));
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    // Resolve inheritance (bounded depth)
    let mut resolved = HashMap::new();
    for id in raw.keys() {
        let mut info = StyleInfo::default();
        let mut cursor = Some(id.as_str());
        let mut depth = 0;
        while let Some(cid) = cursor {
            if depth > 12 {
                break;
            }
            let Some((ci, parent)) = raw.get(cid) else {
                break;
            };
            if info.heading_level.is_none() {
                info.heading_level = ci.heading_level;
            }
            info.is_quote |= ci.is_quote;
            info.is_code |= ci.is_code;
            cursor = parent.as_deref();
            depth += 1;
        }
        resolved.insert(id.clone(), info);
    }
    resolved
}

/// Returns map of `(numId, ilvl) -> is_ordered`.
fn parse_numbering(xml: &str) -> HashMap<(String, u8), bool> {
    let mut abstract_fmts: HashMap<(String, u8), bool> = HashMap::new();
    let mut num_to_abstract: HashMap<String, String> = HashMap::new();

    let mut reader = Reader::from_str(xml);
    let mut cur_abstract: Option<String> = None;
    let mut cur_lvl: Option<u8> = None;
    let mut cur_num: Option<String> = None;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => match local_name_str(e.name()) {
                "abstractNum" => cur_abstract = attr_val(&e, "abstractNumId"),
                "lvl" if cur_abstract.is_some() => {
                    cur_lvl = attr_val(&e, "ilvl").and_then(|v| v.parse().ok());
                }
                "num" => cur_num = attr_val(&e, "numId"),
                "numFmt" => {
                    if let (Some(aid), Some(lvl), Some(fmt)) =
                        (&cur_abstract, cur_lvl, attr_val(&e, "val"))
                    {
                        let ordered = !matches!(fmt.as_str(), "bullet" | "none");
                        abstract_fmts.insert((aid.clone(), lvl), ordered);
                    }
                }
                "abstractNumId" => {
                    if let (Some(nid), Some(aid)) = (&cur_num, attr_val(&e, "val")) {
                        num_to_abstract.insert(nid.clone(), aid);
                    }
                }
                _ => {}
            },
            Ok(Event::Empty(e)) => match local_name_str(e.name()) {
                "numFmt" => {
                    if let (Some(aid), Some(lvl), Some(fmt)) =
                        (&cur_abstract, cur_lvl, attr_val(&e, "val"))
                    {
                        let ordered = !matches!(fmt.as_str(), "bullet" | "none");
                        abstract_fmts.insert((aid.clone(), lvl), ordered);
                    }
                }
                "abstractNumId" => {
                    if let (Some(nid), Some(aid)) = (&cur_num, attr_val(&e, "val")) {
                        num_to_abstract.insert(nid.clone(), aid);
                    }
                }
                _ => {}
            },
            Ok(Event::End(e)) => match local_name_str(e.name()) {
                "abstractNum" => cur_abstract = None,
                "lvl" => cur_lvl = None,
                "num" => cur_num = None,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    let mut result = HashMap::new();
    for (nid, aid) in num_to_abstract {
        for lvl in 0..=8u8 {
            if let Some(&ordered) = abstract_fmts.get(&(aid.clone(), lvl)) {
                result.insert((nid.clone(), lvl), ordered);
            }
        }
    }
    result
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

fn is_mono_font(font: &str) -> bool {
    let f = font.to_ascii_lowercase();
    f.contains("mono")
        || f.contains("consolas")
        || f.contains("courier")
        || f.contains("menlo")
        || f.contains("fira code")
        || f.contains("jetbrains")
        || f.contains("source code")
}

struct DocxParser<'a> {
    styles: &'a HashMap<String, StyleInfo>,
    numbering: &'a HashMap<(String, u8), bool>,
    rels: &'a HashMap<String, String>,
    blocks: Vec<String>,
    list_counters: HashMap<(String, u8), usize>,
}

impl<'a> DocxParser<'a> {
    fn new(
        styles: &'a HashMap<String, StyleInfo>,
        numbering: &'a HashMap<(String, u8), bool>,
        rels: &'a HashMap<String, String>,
    ) -> Self {
        Self {
            styles,
            numbering,
            rels,
            blocks: Vec::new(),
            list_counters: HashMap::new(),
        }
    }

    fn parse_stream(&mut self, xml: &str) {
        let mut reader = Reader::from_str(xml);
        let mut depth = 0usize;
        let mut table_depth = 0usize;
        let mut in_para = false;
        let mut para_depth = 0usize;
        let mut cur_para = String::new();
        let mut in_ppr = false;
        let mut in_numpr = false;
        let mut para_style: Option<String> = None;
        let mut para_outline: Option<u8> = None;
        let mut para_num_id: Option<String> = None;
        let mut para_ilvl: u8 = 0;

        let mut in_run = false;
        let mut in_rpr = false;
        let mut run_style = RunStyle::default();
        let mut run_buf = String::new();
        let mut in_text = false;

        let mut link_url: Option<String> = None;
        let mut link_buf = String::new();

        // Table state (top-level tables rendered cleanly as GFM)
        let mut table_rows: Vec<Vec<String>> = Vec::new();
        let mut cur_row: Vec<String> = Vec::new();
        let mut cur_cell_paras: Vec<String> = Vec::new();

        // Footnote / endnote ref handling
        let mut in_deleted = false;

        loop {
            match reader.read_event() {
                Ok(Event::Start(e)) => {
                    depth += 1;
                    let name = local_name_str(e.name());
                    match name {
                        "del" => in_deleted = true,
                        "tbl" => {
                            if table_depth == 0 {
                                table_rows.clear();
                            }
                            table_depth += 1;
                        }
                        "tr" if table_depth == 1 => {
                            cur_row.clear();
                        }
                        "tc" if table_depth == 1 => {
                            cur_cell_paras.clear();
                        }
                        "p" if !in_para => {
                            in_para = true;
                            para_depth = depth;
                            cur_para.clear();
                            para_style = None;
                            para_outline = None;
                            para_num_id = None;
                            para_ilvl = 0;
                        }
                        "pPr" if in_para && depth == para_depth + 1 => in_ppr = true,
                        "numPr" if in_ppr => in_numpr = true,
                        "pStyle" if in_ppr => {
                            para_style = attr_val(&e, "val");
                        }
                        "outlineLvl" if in_ppr => {
                            if let Some(v) = attr_val(&e, "val")
                                && let Ok(l) = v.parse::<u8>()
                                && l < 6
                            {
                                para_outline = Some(l + 1);
                            }
                        }
                        "numId" if in_numpr => {
                            para_num_id = attr_val(&e, "val");
                        }
                        "ilvl" if in_numpr => {
                            if let Some(v) = attr_val(&e, "val")
                                && let Ok(l) = v.parse::<u8>()
                            {
                                para_ilvl = l;
                            }
                        }
                        "hyperlink" if in_para => {
                            let url = attr_val(&e, "id")
                                .and_then(|rid| self.rels.get(&rid).cloned());
                            if url.is_some() {
                                link_url = url;
                                link_buf.clear();
                            }
                        }
                        "r" if in_para && !in_deleted => {
                            in_run = true;
                            run_style = RunStyle::default();
                            run_buf.clear();
                        }
                        "rPr" if in_run => in_rpr = true,
                        "t" | "instrText" if in_run && name == "t" => in_text = true,
                        "b" if in_rpr => {
                            let off = attr_val(&e, "val")
                                .is_some_and(|v| v == "0" || v == "false");
                            run_style.bold = !off;
                        }
                        "i" if in_rpr => {
                            let off = attr_val(&e, "val")
                                .is_some_and(|v| v == "0" || v == "false");
                            run_style.italic = !off;
                        }
                        "strike" | "dstrike" if in_rpr => {
                            let off = attr_val(&e, "val")
                                .is_some_and(|v| v == "0" || v == "false");
                            run_style.strike = !off;
                        }
                        "rFonts" if in_rpr => {
                            if let Some(f) = attr_val(&e, "ascii")
                                .or_else(|| attr_val(&e, "hAnsi"))
                                && is_mono_font(&f)
                            {
                                run_style.code = true;
                            }
                        }
                        "rStyle" if in_rpr => {
                            if let Some(sid) = attr_val(&e, "val")
                                && let Some(s) = self.styles.get(&sid)
                                && s.is_code
                            {
                                run_style.code = true;
                            }
                        }
                        _ => {}
                    }
                }
                Ok(Event::Empty(e)) => {
                    let name = local_name_str(e.name());
                    match name {
                        "pStyle" if in_ppr => para_style = attr_val(&e, "val"),
                        "outlineLvl" if in_ppr => {
                            if let Some(v) = attr_val(&e, "val")
                                && let Ok(l) = v.parse::<u8>()
                                && l < 6
                            {
                                para_outline = Some(l + 1);
                            }
                        }
                        "numId" if in_numpr => para_num_id = attr_val(&e, "val"),
                        "ilvl" if in_numpr => {
                            if let Some(v) = attr_val(&e, "val")
                                && let Ok(l) = v.parse::<u8>()
                            {
                                para_ilvl = l;
                            }
                        }
                        "b" if in_rpr => {
                            let off = attr_val(&e, "val")
                                .is_some_and(|v| v == "0" || v == "false");
                            run_style.bold = !off;
                        }
                        "i" if in_rpr => {
                            let off = attr_val(&e, "val")
                                .is_some_and(|v| v == "0" || v == "false");
                            run_style.italic = !off;
                        }
                        "strike" | "dstrike" if in_rpr => {
                            let off = attr_val(&e, "val")
                                .is_some_and(|v| v == "0" || v == "false");
                            run_style.strike = !off;
                        }
                        "rFonts" if in_rpr => {
                            if let Some(f) = attr_val(&e, "ascii")
                                .or_else(|| attr_val(&e, "hAnsi"))
                                && is_mono_font(&f)
                            {
                                run_style.code = true;
                            }
                        }
                        "rStyle" if in_rpr => {
                            if let Some(sid) = attr_val(&e, "val")
                                && let Some(s) = self.styles.get(&sid)
                                && s.is_code
                            {
                                run_style.code = true;
                            }
                        }
                        "br" if in_run => {
                            let br_type = attr_val(&e, "type");
                            if br_type.as_deref() == Some("page") {
                                run_buf.push_str("\n\n---\n\n");
                            } else {
                                run_buf.push('\n');
                            }
                        }
                        "tab" if in_run => run_buf.push('\t'),
                        "footnoteReference" | "endnoteReference" if in_run => {
                            if let Some(id) = attr_val(&e, "id") {
                                run_buf.push_str(&format!("[^{id}]"));
                            }
                        }
                        _ => {}
                    }
                }
                Ok(Event::Text(e)) if in_text => {
                    run_buf.push_str(&e.xml10_content());
                }
                Ok(Event::GeneralRef(e)) if in_text => {
                    run_buf.push_str(&decode_xml_ref(&e));
                }
                Ok(Event::End(e)) => {
                    let name = local_name_str(e.name());
                    match name {
                        "del" => in_deleted = false,
                        "t" if in_text => in_text = false,
                        "rPr" if in_rpr => in_rpr = false,
                        "r" if in_run => {
                            in_run = false;
                            let formatted = format_run(&run_buf, &run_style);
                            if link_url.is_some() {
                                link_buf.push_str(&formatted);
                            } else {
                                cur_para.push_str(&formatted);
                            }
                            run_buf.clear();
                        }
                        "hyperlink" if link_url.is_some() => {
                            if let Some(url) = link_url.take() {
                                let label = link_buf.trim();
                                if label.is_empty() {
                                    cur_para.push_str(&url);
                                } else {
                                    cur_para.push_str(&format!("[{label}]({url})"));
                                }
                                link_buf.clear();
                            }
                        }
                        "numPr" if in_numpr => in_numpr = false,
                        "pPr" if in_ppr => in_ppr = false,
                        "p" if in_para && depth == para_depth => {
                            in_para = false;
                            let rendered = self.render_paragraph(
                                &cur_para,
                                para_style.as_deref(),
                                para_outline,
                                para_num_id.as_deref(),
                                para_ilvl,
                                table_depth > 0,
                            );
                            if table_depth > 0 {
                                if !rendered.is_empty() {
                                    cur_cell_paras.push(rendered);
                                }
                            } else if !rendered.is_empty() {
                                self.blocks.push(rendered);
                            }
                        }
                        "tc" if table_depth == 1 => {
                            cur_row.push(cur_cell_paras.join(" ").trim().to_string());
                            cur_cell_paras.clear();
                        }
                        "tr" if table_depth == 1 => {
                            table_rows.push(std::mem::take(&mut cur_row));
                        }
                        "tbl" => {
                            if table_depth == 1 {
                                let md_table = render_table(&table_rows);
                                if !md_table.is_empty() {
                                    self.blocks.push(md_table.trim_end().to_string());
                                }
                                table_rows.clear();
                            }
                            table_depth = table_depth.saturating_sub(1);
                        }
                        _ => {}
                    }
                    depth = depth.saturating_sub(1);
                }
                Ok(Event::Eof) | Err(_) => break,
                _ => {}
            }
        }
    }

    fn render_paragraph(
        &mut self,
        raw: &str,
        style_id: Option<&str>,
        outline_lvl: Option<u8>,
        num_id: Option<&str>,
        ilvl: u8,
        in_table: bool,
    ) -> String {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return String::new();
        }
        if in_table {
            return trimmed.to_string();
        }

        let style = style_id.and_then(|id| self.styles.get(id));

        // List item
        if let Some(nid) = num_id
            && nid != "0"
        {
            let indent = "  ".repeat(ilvl as usize);
            let ordered = self
                .numbering
                .get(&(nid.to_string(), ilvl))
                .copied()
                .unwrap_or(false);
            if ordered {
                let counter = {
                    let entry = self
                        .list_counters
                        .entry((nid.to_string(), ilvl))
                        .or_insert(0);
                    *entry += 1;
                    *entry
                };
                // Reset deeper levels
                self.list_counters
                    .retain(|(k, l), _| !(k == nid && *l > ilvl));
                return format!("{indent}{counter}. {trimmed}");
            }
            return format!("{indent}- {trimmed}");
        }

        // Heading (explicit outline level or style)
        let heading_lvl = style.and_then(|s| s.heading_level).or(outline_lvl);
        if let Some(lvl) = heading_lvl {
            let hashes = "#".repeat(lvl.clamp(1, 6) as usize);
            return format!("{hashes} {trimmed}");
        }

        if style.is_some_and(|s| s.is_code) {
            return format!("```\n{raw}\n```");
        }

        if style.is_some_and(|s| s.is_quote) {
            return trimmed
                .lines()
                .map(|l| format!("> {l}"))
                .collect::<Vec<_>>()
                .join("\n");
        }

        trimmed.to_string()
    }
}

fn format_run(text: &str, style: &RunStyle) -> String {
    if text.is_empty() {
        return String::new();
    }
    let mut out = text.to_string();
    if style.code {
        if !out.trim().is_empty() {
            out = wrap_inline(&out, "`");
        }
        return out;
    }
    if style.bold && style.italic {
        out = wrap_inline(&out, "***");
    } else if style.bold {
        out = wrap_inline(&out, "**");
    } else if style.italic {
        out = wrap_inline(&out, "*");
    }
    if style.strike {
        out = wrap_inline(&out, "~~");
    }
    out
}

fn parse_document_xml(
    xml: &str,
    styles: &HashMap<String, StyleInfo>,
    numbering: &HashMap<(String, u8), bool>,
    rels: &HashMap<String, String>,
) -> String {
    let mut parser = DocxParser::new(styles, numbering, rels);
    parser.parse_stream(xml);
    join_docx_blocks(&parser.blocks)
}

fn join_docx_blocks(blocks: &[String]) -> String {
    let mut out = String::new();
    let mut prev_list = false;
    for block in blocks {
        let is_list = {
            let t = block.trim_start();
            t.starts_with("- ")
                || t.split_once(". ")
                    .is_some_and(|(num, _)| !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()))
        };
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

fn parse_notes_xml(
    xml: &str,
    styles: &HashMap<String, StyleInfo>,
    numbering: &HashMap<(String, u8), bool>,
    rels: &HashMap<String, String>,
) -> Vec<(String, String)> {
    let mut notes = Vec::new();
    let mut reader = Reader::from_str(xml);
    let mut cur_id: Option<String> = None;
    let mut inner_start = false;
    let mut buf = String::new();

    // Lightweight note extraction: split by <w:footnote w:id="..."> / <w:endnote w:id="...">
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = local_name_str(e.name());
                if name == "footnote" || name == "endnote" {
                    let id = attr_val(&e, "id");
                    if id.as_deref().is_some_and(|i| i != "-1" && i != "0") {
                        cur_id = id;
                        buf.clear();
                        inner_start = true;
                    }
                } else if inner_start {
                    buf.push('<');
                    buf.push_str(e.as_ref());
                    buf.push('>');
                }
            }
            Ok(Event::Empty(e)) if inner_start => {
                buf.push('<');
                buf.push_str(e.as_ref());
                buf.push_str("/>");
            }
            Ok(Event::Text(e)) if inner_start => {
                buf.push_str(e.as_ref());
            }
            Ok(Event::GeneralRef(e)) if inner_start => {
                buf.push('&');
                buf.push_str(e.as_ref());
                buf.push(';');
            }
            Ok(Event::End(e)) => {
                let name = local_name_str(e.name());
                if (name == "footnote" || name == "endnote") && inner_start {
                    inner_start = false;
                    if let Some(id) = cur_id.take() {
                        let rendered = parse_document_xml(&buf, styles, numbering, rels);
                        let trimmed = rendered.trim();
                        if !trimmed.is_empty() {
                            notes.push((id, trimmed.replace('\n', " ")));
                        }
                    }
                } else if inner_start {
                    buf.push_str("</");
                    buf.push_str(e.as_ref());
                    buf.push('>');
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    notes
}
