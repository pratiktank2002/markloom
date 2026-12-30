use crate::converters::ConvertOutput;
use crate::error::MarkloomError;
use crate::formats::Format;
use crate::markdown::{decode_text_bytes, finalize_markdown, DocumentMetadata};
use crate::options::ConvertOptions;
use htmd::HtmlToMarkdown;
use quick_xml::escape::unescape;
use std::fs;
use std::path::Path;

pub fn convert(path: &Path, opts: &ConvertOptions) -> Result<ConvertOutput, MarkloomError> {
    let bytes = fs::read(path).map_err(|e| MarkloomError::io(path, e))?;
    let html = decode_text_bytes(&bytes);
    let mut meta = extract_html_metadata(&html).with_source(path, Format::Html.as_str());
    let md = convert_html_str(&html).map_err(|e| MarkloomError::conversion(path, e))?;

    if meta.title.is_none() {
        meta.title = path.file_stem().map(|s| s.to_string_lossy().into_owned());
    }

    Ok(ConvertOutput {
        markdown: finalize_markdown(md, &meta, opts),
        format: Format::Html,
        metadata: meta,
        warnings: Vec::new(),
    })
}

pub fn convert_html_str(html: &str) -> Result<String, String> {
    let converter = HtmlToMarkdown::builder()
        .skip_tags(vec!["script", "style", "noscript", "template", "svg"])
        .build();
    converter.convert(html).map_err(|e| e.to_string())
}

pub fn extract_html_metadata(html: &str) -> DocumentMetadata {
    let mut meta = DocumentMetadata::default();
    let lower = html.to_ascii_lowercase();

    if let Some(start_idx) = lower.find("<title")
        && let Some(gt_rel) = lower[start_idx..].find('>')
    {
        let content_start = start_idx + gt_rel + 1;
        if let Some(end_rel) = lower[content_start..].find("</title>") {
            let raw = &html[content_start..content_start + end_rel];
            let decoded = unescape(raw.trim())
                .map(|c| c.into_owned())
                .unwrap_or_else(|_| raw.trim().to_string());
            if !decoded.is_empty() {
                meta.title = Some(decoded);
            }
        }
    }

    // Extract common <meta name="..." content="..."> tags
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find("<meta ") {
        let tag_start = pos + rel;
        let Some(tag_end_rel) = lower[tag_start..].find('>') else {
            break;
        };
        let tag = &html[tag_start..tag_start + tag_end_rel + 1];
        if let (Some(name), Some(content)) = (extract_attr(tag, "name"), extract_attr(tag, "content"))
        {
            match name.to_ascii_lowercase().as_str() {
                "author" if meta.author.is_none() => meta.author = Some(content),
                "description" if meta.description.is_none() => meta.description = Some(content),
                "keywords" if meta.keywords.is_none() => meta.keywords = Some(content),
                _ => {}
            }
        }
        pos = tag_start + tag_end_rel + 1;
    }

    meta
}

fn extract_attr(tag: &str, attr_name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let needle = format!("{attr_name}=");
    let idx = lower.find(&needle)?;
    let rest = tag[idx + needle.len()..].trim_start();
    let quote = rest.chars().next()?;
    if quote == '"' || quote == '\'' {
        let inner = &rest[1..];
        let end = inner.find(quote)?;
        let val = inner[..end].trim();
        if !val.is_empty() {
            return Some(val.to_string());
        }
    } else {
        let end = rest
            .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
            .unwrap_or(rest.len());
        let val = rest[..end].trim();
        if !val.is_empty() {
            return Some(val.to_string());
        }
    }
    None
}
