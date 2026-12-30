use crate::converters::html::convert_html_str;
use crate::converters::ConvertOutput;
use crate::error::MarkloomError;
use crate::formats::Format;
use crate::markdown::{
    decode_xml_ref, finalize_markdown, local_name_str, percent_decode, resolve_zip_path,
    strip_fragment, zip_read_string, DocumentMetadata,
};
use crate::options::ConvertOptions;
use quick_xml::events::Event;
use quick_xml::Reader;
use std::collections::HashMap;
use std::fs::File;
use std::path::Path;
use zip::ZipArchive;

pub fn convert(path: &Path, opts: &ConvertOptions) -> Result<ConvertOutput, MarkloomError> {
    let file = File::open(path).map_err(|e| MarkloomError::io(path, e))?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| MarkloomError::conversion(path, format!("invalid EPUB archive: {e}")))?;

    let opf_path = find_opf_path(&mut archive)
        .ok_or_else(|| MarkloomError::conversion(path, "missing OPF package in EPUB"))?;

    let opf_dir = match opf_path.rfind('/') {
        Some(idx) => &opf_path[..idx],
        None => "",
    };

    let opf_xml = zip_read_string(&mut archive, &opf_path)
        .ok_or_else(|| MarkloomError::conversion(path, format!("cannot read {opf_path}")))?;

    let (mut meta, manifest, spine) = parse_opf(&opf_xml);
    meta = meta.with_source(path, Format::Epub.as_str());

    let mut chapters = Vec::new();
    let mut warnings = Vec::new();

    for idref in spine {
        let Some((href, media_type)) = manifest.get(&idref) else {
            continue;
        };
        if !media_type.contains("html") && !media_type.contains("xml") && !href.ends_with(".xhtml") && !href.ends_with(".html") && !href.ends_with(".htm") {
            continue;
        }
        let decoded_href = percent_decode(strip_fragment(href));
        let entry_path = resolve_zip_path(opf_dir, &decoded_href);
        let Some(chapter_html) = zip_read_string(&mut archive, &entry_path) else {
            warnings.push(format!("missing spine item: {entry_path}"));
            continue;
        };
        match convert_html_str(&chapter_html) {
            Ok(md) => {
                let trimmed = md.trim();
                if !trimmed.is_empty() {
                    chapters.push(trimmed.to_string());
                }
            }
            Err(e) => warnings.push(format!("failed to convert chapter {entry_path}: {e}")),
        }
    }

    let body = chapters.join("\n\n---\n\n");
    Ok(ConvertOutput {
        markdown: finalize_markdown(body, &meta, opts),
        format: Format::Epub,
        metadata: meta,
        warnings,
    })
}

fn find_opf_path<R: std::io::Read + std::io::Seek>(archive: &mut ZipArchive<R>) -> Option<String> {
    if let Some(container_xml) = zip_read_string(archive, "META-INF/container.xml") {
        let mut reader = Reader::from_str(&container_xml);
        reader.config_mut().trim_text(true);
        loop {
            match reader.read_event() {
                Ok(Event::Start(e) | Event::Empty(e)) if local_name_str(e.name()) == "rootfile" => {
                    for attr in e.attributes().flatten() {
                        if local_name_str(attr.key) == "full-path"
                            && let Ok(val) = attr.normalized_value(quick_xml::XmlVersion::Implicit1_0)
                        {
                            return Some(val.into_owned());
                        }
                    }
                }
                Ok(Event::Eof) | Err(_) => break,
                _ => {}
            }
        }
    }

    // Fallback: locate the first .opf entry
    for i in 0..archive.len() {
        if let Ok(entry) = archive.by_index(i)
            && let Ok(name) = entry.name()
            && name.ends_with(".opf")
        {
            return Some(name.into_owned());
        }
    }
    None
}

fn parse_opf(xml: &str) -> (DocumentMetadata, HashMap<String, (String, String)>, Vec<String>) {
    let mut meta = DocumentMetadata::default();
    let mut manifest = HashMap::new();
    let mut spine = Vec::new();

    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);

    let mut current_meta_tag: Option<String> = None;
    let mut meta_buf = String::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = local_name_str(e.name());
                match name {
                    "title" | "creator" | "subject" | "description" | "language" | "date" => {
                        current_meta_tag = Some(name.to_string());
                        meta_buf.clear();
                    }
                    "item" => {
                        parse_manifest_item(&e, &mut manifest);
                    }
                    "itemref" => {
                        parse_spine_itemref(&e, &mut spine);
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => match local_name_str(e.name()) {
                "item" => parse_manifest_item(&e, &mut manifest),
                "itemref" => parse_spine_itemref(&e, &mut spine),
                _ => {}
            },
            Ok(Event::Text(e)) => {
                if current_meta_tag.is_some() {
                    meta_buf.push_str(&e.xml10_content());
                }
            }
            Ok(Event::GeneralRef(e)) => {
                if current_meta_tag.is_some() {
                    meta_buf.push_str(&decode_xml_ref(&e));
                }
            }
            Ok(Event::End(e)) => {
                if let Some(tag) = current_meta_tag.as_deref()
                    && local_name_str(e.name()) == tag
                {
                    let val = meta_buf.trim().to_string();
                    if !val.is_empty() {
                        match tag {
                            "title" if meta.title.is_none() => meta.title = Some(val),
                            "creator" if meta.author.is_none() => meta.author = Some(val),
                            "subject" if meta.subject.is_none() => meta.subject = Some(val),
                            "description" if meta.description.is_none() => {
                                meta.description = Some(val)
                            }
                            "language" if meta.language.is_none() => meta.language = Some(val),
                            "date" if meta.created.is_none() => meta.created = Some(val),
                            _ => {}
                        }
                    }
                    current_meta_tag = None;
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    (meta, manifest, spine)
}

fn parse_manifest_item(
    e: &quick_xml::events::BytesStart<'_>,
    manifest: &mut HashMap<String, (String, String)>,
) {
    let mut id = None;
    let mut href = None;
    let mut media_type = String::new();
    for attr in e.attributes().flatten() {
        let key = local_name_str(attr.key);
        let Ok(val) = attr.normalized_value(quick_xml::XmlVersion::Implicit1_0) else {
            continue;
        };
        match key {
            "id" => id = Some(val.into_owned()),
            "href" => href = Some(val.into_owned()),
            "media-type" => media_type = val.into_owned(),
            _ => {}
        }
    }
    if let (Some(id), Some(href)) = (id, href) {
        manifest.insert(id, (href, media_type));
    }
}

fn parse_spine_itemref(e: &quick_xml::events::BytesStart<'_>, spine: &mut Vec<String>) {
    for attr in e.attributes().flatten() {
        if local_name_str(attr.key) == "idref"
            && let Ok(val) = attr.normalized_value(quick_xml::XmlVersion::Implicit1_0)
        {
            spine.push(val.into_owned());
        }
    }
}
