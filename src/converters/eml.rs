use crate::converters::html::convert_html_str;
use crate::converters::ConvertOutput;
use crate::error::MarkloomError;
use crate::formats::Format;
use crate::markdown::{decode_text_bytes, finalize_markdown, DocumentMetadata};
use crate::options::ConvertOptions;
use std::fs;
use std::path::Path;

pub fn convert(path: &Path, opts: &ConvertOptions) -> Result<ConvertOutput, MarkloomError> {
    let bytes = fs::read(path).map_err(|e| MarkloomError::io(path, e))?;
    let raw = decode_text_bytes(&bytes);
    let normalized = raw.replace("\r\n", "\n");

    let (header_block, body_raw) = normalized
        .split_once("\n\n")
        .unwrap_or((normalized.as_str(), ""));

    let headers = parse_headers(header_block);
    let subject = get_header(&headers, "subject");
    let from = get_header(&headers, "from");
    let to = get_header(&headers, "to");
    let cc = get_header(&headers, "cc");
    let date = get_header(&headers, "date");
    let content_type = get_header(&headers, "content-type")
        .unwrap_or_default()
        .to_ascii_lowercase();

    let mut md = String::new();
    if let Some(ref s) = subject {
        md.push_str(&format!("# {s}\n\n"));
    }
    let mut header_lines = Vec::new();
    if let Some(ref v) = from {
        header_lines.push(format!("- **From:** {v}"));
    }
    if let Some(ref v) = to {
        header_lines.push(format!("- **To:** {v}"));
    }
    if let Some(ref v) = cc {
        header_lines.push(format!("- **Cc:** {v}"));
    }
    if let Some(ref v) = date {
        header_lines.push(format!("- **Date:** {v}"));
    }
    if !header_lines.is_empty() {
        md.push_str(&header_lines.join("\n"));
        md.push_str("\n\n---\n\n");
    }

    let body_md = if content_type.contains("multipart/") {
        extract_multipart_body(&content_type, body_raw)
    } else if content_type.contains("text/html") {
        convert_html_str(body_raw).unwrap_or_else(|_| body_raw.to_string())
    } else {
        body_raw.to_string()
    };

    md.push_str(body_md.trim());

    let meta = DocumentMetadata {
        title: subject,
        author: from,
        created: date,
        ..Default::default()
    }
    .with_source(path, Format::Eml.as_str());

    Ok(ConvertOutput {
        markdown: finalize_markdown(md, &meta, opts),
        format: Format::Eml,
        metadata: meta,
        warnings: Vec::new(),
    })
}

fn parse_headers(block: &str) -> Vec<(String, String)> {
    let mut headers: Vec<(String, String)> = Vec::new();
    for line in block.lines() {
        if (line.starts_with(' ') || line.starts_with('\t'))
            && let Some((_, val)) = headers.last_mut()
        {
            val.push(' ');
            val.push_str(line.trim());
            continue;
        }
        if let Some((key, val)) = line.split_once(':') {
            headers.push((key.trim().to_ascii_lowercase(), val.trim().to_string()));
        }
    }
    headers
}

fn get_header(headers: &[(String, String)], key: &str) -> Option<String> {
    headers
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.clone())
        .filter(|v| !v.is_empty())
}

fn extract_boundary(content_type: &str) -> Option<String> {
    for part in content_type.split(';') {
        let trimmed = part.trim();
        if let Some(rest) = trimmed.strip_prefix("boundary=") {
            return Some(rest.trim_matches('"').trim_matches('\'').to_string());
        }
    }
    None
}

fn extract_multipart_body(content_type: &str, body: &str) -> String {
    let Some(boundary) = extract_boundary(content_type) else {
        return body.to_string();
    };
    let delim = format!("--{boundary}");
    let mut plain_part: Option<String> = None;
    let mut html_part: Option<String> = None;

    for chunk in body.split(&delim) {
        let trimmed = chunk.trim();
        if trimmed.is_empty() || trimmed == "--" {
            continue;
        }
        let Some((p_hdrs, p_body)) = trimmed.split_once("\n\n") else {
            continue;
        };
        let hdrs = parse_headers(p_hdrs);
        let pct = get_header(&hdrs, "content-type")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let disp = get_header(&hdrs, "content-disposition")
            .unwrap_or_default()
            .to_ascii_lowercase();
        if disp.contains("attachment") {
            continue;
        }
        if pct.contains("multipart/") {
            let nested = extract_multipart_body(&pct, p_body);
            if !nested.trim().is_empty() {
                return nested;
            }
        } else if pct.contains("text/plain") && plain_part.is_none() {
            plain_part = Some(p_body.trim().to_string());
        } else if pct.contains("text/html") && html_part.is_none() {
            html_part = Some(
                convert_html_str(p_body).unwrap_or_else(|_| p_body.trim().to_string()),
            );
        }
    }

    plain_part.or(html_part).unwrap_or_else(|| body.to_string())
}
