use crate::options::ConvertOptions;
use encoding_rs::{UTF_16BE, UTF_16LE, WINDOWS_1252};
use quick_xml::escape::resolve_xml_entity;
use quick_xml::events::BytesRef;
use quick_xml::name::QName;
use std::io::{Read, Seek};
use std::path::Path;
use zip::ZipArchive;

#[derive(Debug, Clone, Default)]
pub struct DocumentMetadata {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub description: Option<String>,
    pub keywords: Option<String>,
    pub language: Option<String>,
    pub created: Option<String>,
    pub modified: Option<String>,
    pub format: Option<String>,
    pub source: Option<String>,
    pub pages: Option<usize>,
}

impl DocumentMetadata {
    pub fn with_source(mut self, path: &Path, format: &str) -> Self {
        if self.source.is_none() {
            self.source = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned());
        }
        if self.format.is_none() {
            self.format = Some(format.to_string());
        }
        self
    }

    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.author.is_none()
            && self.subject.is_none()
            && self.description.is_none()
            && self.keywords.is_none()
            && self.language.is_none()
            && self.created.is_none()
            && self.modified.is_none()
            && self.format.is_none()
            && self.source.is_none()
            && self.pages.is_none()
    }
}

pub fn format_frontmatter(meta: &DocumentMetadata) -> String {
    if meta.is_empty() {
        return String::new();
    }
    let mut lines = Vec::new();
    lines.push("---".to_string());
    push_yaml_opt(&mut lines, "title", &meta.title);
    push_yaml_opt(&mut lines, "author", &meta.author);
    push_yaml_opt(&mut lines, "subject", &meta.subject);
    push_yaml_opt(&mut lines, "description", &meta.description);
    push_yaml_opt(&mut lines, "keywords", &meta.keywords);
    push_yaml_opt(&mut lines, "language", &meta.language);
    push_yaml_opt(&mut lines, "created", &meta.created);
    push_yaml_opt(&mut lines, "modified", &meta.modified);
    push_yaml_opt(&mut lines, "format", &meta.format);
    push_yaml_opt(&mut lines, "source", &meta.source);
    if let Some(pages) = meta.pages {
        lines.push(format!("pages: {pages}"));
    }
    lines.push("---".to_string());
    lines.push(String::new());
    lines.join("\n")
}

fn push_yaml_opt(lines: &mut Vec<String>, key: &str, value: &Option<String>) {
    if let Some(val) = value {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            let escaped = trimmed
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\r', "")
                .replace('\n', " ");
            lines.push(format!("{key}: \"{escaped}\""));
        }
    }
}

pub fn finalize_markdown(
    body: String,
    meta: &DocumentMetadata,
    opts: &ConvertOptions,
) -> String {
    let cleaned = normalize_markdown(&body);
    if opts.frontmatter && !meta.is_empty() && !cleaned.starts_with("---\n") {
        let fm = format_frontmatter(meta);
        if cleaned.is_empty() {
            return format!("{fm}\n");
        }
        return format!("{fm}\n{cleaned}");
    }
    cleaned
}

/// Normalize line endings, trim trailing spaces per line, and collapse
/// runs of 3+ blank lines down to a single blank line.
pub fn normalize_markdown(input: &str) -> String {
    let normalized = input.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = Vec::new();
    let mut blank_run = 0usize;

    for line in normalized.split('\n') {
        let trimmed_end = line.trim_end_matches([' ', '\t']);
        if trimmed_end.is_empty() {
            blank_run += 1;
            if blank_run <= 1 && !out.is_empty() {
                out.push(String::new());
            }
        } else {
            blank_run = 0;
            out.push(trimmed_end.to_string());
        }
    }

    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }

    if out.is_empty() {
        String::new()
    } else {
        let mut result = out.join("\n");
        result.push('\n');
        result
    }
}

/// Render a 2D slice of rows into a clean GFM Markdown table.
pub fn render_table(rows: &[Vec<String>]) -> String {
    if rows.is_empty() {
        return String::new();
    }
    let col_count = rows.iter().map(Vec::len).max().unwrap_or(0);
    if col_count == 0 {
        return String::new();
    }

    let sanitize = |cell: &str| -> String {
        cell.replace("\r\n", "\n")
            .replace('\r', "\n")
            .trim()
            .replace('\n', "<br>")
            .replace('|', "\\|")
    };

    let mut out = String::new();

    // Header row
    out.push('|');
    for c in 0..col_count {
        let val = rows[0].get(c).map(|s| sanitize(s)).unwrap_or_default();
        out.push(' ');
        out.push_str(&val);
        out.push_str(" |");
    }
    out.push('\n');

    // Separator row
    out.push('|');
    for _ in 0..col_count {
        out.push_str(" --- |");
    }
    out.push('\n');

    // Body rows
    for row in &rows[1..] {
        out.push('|');
        for c in 0..col_count {
            let val = row.get(c).map(|s| sanitize(s)).unwrap_or_default();
            out.push(' ');
            out.push_str(&val);
            out.push_str(" |");
        }
        out.push('\n');
    }

    out
}

/// Wrap inline formatted text without adding stray markers around whitespace-only text.
pub fn wrap_inline(text: &str, marker: &str) -> String {
    if text.trim().is_empty() {
        return text.to_string();
    }
    let leading_len = text.len() - text.trim_start().len();
    let trailing_len = text.len() - text.trim_end().len();
    let lead = &text[..leading_len];
    let trail = &text[text.len() - trailing_len..];
    let core = text.trim();
    format!("{lead}{marker}{core}{marker}{trail}")
}

/// Decode arbitrary text bytes supporting UTF-8 BOM, UTF-16LE/BE BOM, valid UTF-8,
/// and falling back to Windows-1252.
pub fn decode_text_bytes(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let (cow, _, _) = UTF_16LE.decode(rest);
        return cow.into_owned();
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let (cow, _, _) = UTF_16BE.decode(rest);
        return cow.into_owned();
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    let (cow, _, _) = WINDOWS_1252.decode(bytes);
    cow.into_owned()
}

/// Extract local name (without XML namespace prefix) as UTF-8.
pub fn local_name_str<'a>(name: QName<'a>) -> &'a str {
    name.local_name().into_inner()
}

/// Resolve an XML general reference (`&amp;`, `&lt;`, `&#39;`, `&#x2019;`, etc.).
pub fn decode_xml_ref(r: &BytesRef<'_>) -> String {
    if let Ok(Some(ch)) = r.resolve_char_ref() {
        return ch.to_string();
    }
    let name: &str = r.as_ref();
    if let Some(resolved) = resolve_xml_entity(name) {
        return resolved.to_string();
    }
    match name {
        "nbsp" => " ".to_string(),
        "mdash" => "—".to_string(),
        "ndash" => "–".to_string(),
        "hellip" => "…".to_string(),
        "lsquo" => "‘".to_string(),
        "rsquo" => "’".to_string(),
        "ldquo" => "“".to_string(),
        "rdquo" => "”".to_string(),
        "copy" => "©".to_string(),
        "reg" => "®".to_string(),
        "trade" => "™".to_string(),
        other => format!("&{other};"),
    }
}

/// Read an entry from a ZIP archive as decoded text.
pub fn zip_read_string<R: Read + Seek>(archive: &mut ZipArchive<R>, name: &str) -> Option<String> {
    let mut entry = archive.by_name(name).ok()?;
    let mut buf = Vec::new();
    entry.read_to_end(&mut buf).ok()?;
    Some(decode_text_bytes(&buf))
}

/// Resolve a relative target path inside a ZIP container (handles `..` and `.`).
pub fn resolve_zip_path(base_dir: &str, target: &str) -> String {
    if let Some(stripped) = target.strip_prefix('/') {
        return normalize_zip_segments(stripped);
    }
    let combined = if base_dir.is_empty() {
        target.to_string()
    } else {
        format!("{}/{target}", base_dir.trim_end_matches('/'))
    };
    normalize_zip_segments(&combined)
}

fn normalize_zip_segments(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for seg in normalized.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

/// Decode basic percent-encoding in ZIP/OPF/HTML hrefs.
pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((h << 4) | l);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Strip `#fragment` and `?query` from a relative URI path.
pub fn strip_fragment(uri: &str) -> &str {
    uri.split(['#', '?']).next().unwrap_or(uri)
}

/// Pick the best fence length (at least 3 backticks) that won't collide with content.
pub fn code_fence(content: &str) -> String {
    let mut max_run = 0usize;
    let mut cur = 0usize;
    for ch in content.chars() {
        if ch == '`' {
            cur += 1;
            max_run = max_run.max(cur);
        } else {
            cur = 0;
        }
    }
    "`".repeat(max_run.max(2) + 1)
}
