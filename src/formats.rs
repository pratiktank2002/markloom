use serde::Serialize;
use std::fs::File;
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    // PDF
    Pdf,
    // Modern Word / OOXML
    Docx,
    // Legacy binary Word / word-processor formats (LibreOffice / antiword fallback)
    Doc,
    Wps,
    Wpd,
    Sxw,
    // Spreadsheets
    Xlsx,
    Xlsm,
    Xlsb,
    Xls,
    Ods,
    Sxc,
    Csv,
    Tsv,
    // Presentations
    Pptx,
    Ppt,
    Odp,
    Sxi,
    // OpenDocument Text
    Odt,
    // Rich Text Format
    Rtf,
    // Web & E-books
    Html,
    Epub,
    // Email
    Eml,
    // Plain text / markup / structured text
    Txt,
    Rst,
    Markdown,
    Xml,
    Json,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct FormatInfo {
    pub format: Format,
    pub category: &'static str,
    pub name: &'static str,
    pub extensions: &'static [&'static str],
    pub pure_rust: bool,
    pub notes: &'static str,
}

pub const SUPPORTED_FORMATS: &[FormatInfo] = &[
    FormatInfo {
        format: Format::Pdf,
        category: "PDF",
        name: "PDF Document",
        extensions: &["pdf"],
        pure_rust: true,
        notes: "Pure Rust via unpdf (optional pdftotext fallback)",
    },
    FormatInfo {
        format: Format::Docx,
        category: "Word",
        name: "Word Document (OOXML)",
        extensions: &["docx", "docm", "dotx", "dotm"],
        pure_rust: true,
        notes: "Headings, formatting, links, nested lists, tables, footnotes",
    },
    FormatInfo {
        format: Format::Doc,
        category: "Word",
        name: "Word 97-2003 (Legacy Binary)",
        extensions: &["doc", "dot"],
        pure_rust: false,
        notes: "Requires LibreOffice (soffice), antiword, or catdoc",
    },
    FormatInfo {
        format: Format::Odt,
        category: "OpenDocument",
        name: "OpenDocument Text",
        extensions: &["odt", "ott", "fodt"],
        pure_rust: true,
        notes: "Headings, formatting, links, nested lists, tables",
    },
    FormatInfo {
        format: Format::Rtf,
        category: "Word",
        name: "Rich Text Format",
        extensions: &["rtf"],
        pure_rust: true,
        notes: "Unicode, hex escapes, formatting, paragraphs, basic tables",
    },
    FormatInfo {
        format: Format::Wps,
        category: "Legacy",
        name: "WPS / Works Document",
        extensions: &["wps"],
        pure_rust: false,
        notes: "Requires LibreOffice (soffice)",
    },
    FormatInfo {
        format: Format::Wpd,
        category: "Legacy",
        name: "WordPerfect Document",
        extensions: &["wpd"],
        pure_rust: false,
        notes: "Requires LibreOffice (soffice)",
    },
    FormatInfo {
        format: Format::Sxw,
        category: "Legacy",
        name: "StarOffice / OpenOffice 1.x Text",
        extensions: &["sxw"],
        pure_rust: false,
        notes: "Requires LibreOffice (soffice)",
    },
    FormatInfo {
        format: Format::Xlsx,
        category: "Spreadsheet",
        name: "Excel Workbook (OOXML)",
        extensions: &["xlsx"],
        pure_rust: true,
        notes: "All sheets rendered as GFM Markdown tables via calamine",
    },
    FormatInfo {
        format: Format::Xlsm,
        category: "Spreadsheet",
        name: "Excel Macro-Enabled Workbook",
        extensions: &["xlsm"],
        pure_rust: true,
        notes: "All sheets rendered as GFM Markdown tables via calamine",
    },
    FormatInfo {
        format: Format::Xlsb,
        category: "Spreadsheet",
        name: "Excel Binary Workbook",
        extensions: &["xlsb"],
        pure_rust: true,
        notes: "All sheets rendered as GFM Markdown tables via calamine",
    },
    FormatInfo {
        format: Format::Xls,
        category: "Spreadsheet",
        name: "Excel 97-2003 Workbook",
        extensions: &["xls"],
        pure_rust: true,
        notes: "All sheets rendered as GFM Markdown tables via calamine",
    },
    FormatInfo {
        format: Format::Ods,
        category: "Spreadsheet",
        name: "OpenDocument Spreadsheet",
        extensions: &["ods"],
        pure_rust: true,
        notes: "All sheets rendered as GFM Markdown tables via calamine",
    },
    FormatInfo {
        format: Format::Sxc,
        category: "Legacy",
        name: "StarOffice / OpenOffice 1.x Calc",
        extensions: &["sxc"],
        pure_rust: false,
        notes: "Requires LibreOffice (soffice)",
    },
    FormatInfo {
        format: Format::Csv,
        category: "Spreadsheet",
        name: "Comma-Separated Values",
        extensions: &["csv"],
        pure_rust: true,
        notes: "GFM Markdown table",
    },
    FormatInfo {
        format: Format::Tsv,
        category: "Spreadsheet",
        name: "Tab-Separated Values",
        extensions: &["tsv"],
        pure_rust: true,
        notes: "GFM Markdown table",
    },
    FormatInfo {
        format: Format::Pptx,
        category: "Presentation",
        name: "PowerPoint Presentation (OOXML)",
        extensions: &["pptx", "pptm", "potx", "ppsx", "ppsm"],
        pure_rust: true,
        notes: "Slides, bullets, links, tables, speaker notes",
    },
    FormatInfo {
        format: Format::Ppt,
        category: "Presentation",
        name: "PowerPoint 97-2003 (Legacy Binary)",
        extensions: &["ppt", "pps", "pot"],
        pure_rust: false,
        notes: "Requires LibreOffice (soffice)",
    },
    FormatInfo {
        format: Format::Odp,
        category: "Presentation",
        name: "OpenDocument Presentation",
        extensions: &["odp", "otp"],
        pure_rust: true,
        notes: "Slides, bullets, tables, speaker notes",
    },
    FormatInfo {
        format: Format::Sxi,
        category: "Legacy",
        name: "StarOffice / OpenOffice 1.x Impress",
        extensions: &["sxi"],
        pure_rust: false,
        notes: "Requires LibreOffice (soffice)",
    },
    FormatInfo {
        format: Format::Html,
        category: "Web",
        name: "HTML / XHTML",
        extensions: &["html", "htm", "xhtml"],
        pure_rust: true,
        notes: "Pure Rust via htmd (strips script/style/noscript)",
    },
    FormatInfo {
        format: Format::Epub,
        category: "E-book",
        name: "EPUB E-book",
        extensions: &["epub"],
        pure_rust: true,
        notes: "Spine order, chapters converted via htmd, OPF metadata",
    },
    FormatInfo {
        format: Format::Eml,
        category: "Email",
        name: "Email Message (RFC 5322)",
        extensions: &["eml"],
        pure_rust: true,
        notes: "Headers plus plain-text or HTML body",
    },
    FormatInfo {
        format: Format::Txt,
        category: "Text",
        name: "Plain Text",
        extensions: &["txt", "text", "log"],
        pure_rust: true,
        notes: "UTF-8/UTF-16/Windows-1252 normalized text",
    },
    FormatInfo {
        format: Format::Rst,
        category: "Text",
        name: "reStructuredText",
        extensions: &["rst"],
        pure_rust: true,
        notes: "Normalized text preserving markup",
    },
    FormatInfo {
        format: Format::Markdown,
        category: "Text",
        name: "Markdown",
        extensions: &["md", "markdown"],
        pure_rust: true,
        notes: "Normalized pass-through (skipped on in-place folder runs)",
    },
    FormatInfo {
        format: Format::Xml,
        category: "Structured",
        name: "XML Document",
        extensions: &["xml"],
        pure_rust: true,
        notes: "Wrapped as fenced XML code block",
    },
    FormatInfo {
        format: Format::Json,
        category: "Structured",
        name: "JSON Document",
        extensions: &["json"],
        pure_rust: true,
        notes: "Pretty-printed as fenced JSON code block",
    },
];

impl Format {
    pub fn as_str(self) -> &'static str {
        match self {
            Format::Pdf => "pdf",
            Format::Docx => "docx",
            Format::Doc => "doc",
            Format::Wps => "wps",
            Format::Wpd => "wpd",
            Format::Sxw => "sxw",
            Format::Xlsx => "xlsx",
            Format::Xlsm => "xlsm",
            Format::Xlsb => "xlsb",
            Format::Xls => "xls",
            Format::Ods => "ods",
            Format::Sxc => "sxc",
            Format::Csv => "csv",
            Format::Tsv => "tsv",
            Format::Pptx => "pptx",
            Format::Ppt => "ppt",
            Format::Odp => "odp",
            Format::Sxi => "sxi",
            Format::Odt => "odt",
            Format::Rtf => "rtf",
            Format::Html => "html",
            Format::Epub => "epub",
            Format::Eml => "eml",
            Format::Txt => "txt",
            Format::Rst => "rst",
            Format::Markdown => "md",
            Format::Xml => "xml",
            Format::Json => "json",
        }
    }

    pub fn from_extension(ext: &str) -> Option<Self> {
        let lower = ext.trim_start_matches('.').to_ascii_lowercase();
        for info in SUPPORTED_FORMATS {
            if info.extensions.contains(&lower.as_str()) {
                return Some(info.format);
            }
        }
        None
    }

    /// Detect format primarily by file extension, falling back to magic bytes
    /// for files without extensions or with ambiguous names.
    pub fn detect(path: &Path) -> Option<Self> {
        if let Some(ext) = path.extension().and_then(|e| e.to_str())
            && let Some(fmt) = Self::from_extension(ext)
        {
            return Some(fmt);
        }
        Self::detect_from_magic(path)
    }

    fn detect_from_magic(path: &Path) -> Option<Self> {
        let mut file = File::open(path).ok()?;
        let mut buf = [0u8; 64];
        let n = file.read(&mut buf).ok()?;
        let head = &buf[..n];

        if head.starts_with(b"%PDF-") {
            return Some(Format::Pdf);
        }
        if head.starts_with(b"{\\rtf") {
            return Some(Format::Rtf);
        }
        if head.starts_with(b"<!DOCTYPE html")
            || head.starts_with(b"<!doctype html")
            || head.starts_with(b"<html")
            || head.starts_with(b"<HTML")
        {
            return Some(Format::Html);
        }
        if head.starts_with(b"<?xml") {
            return Some(Format::Xml);
        }
        // ZIP-based containers (DOCX, XLSX, PPTX, ODT, ODS, ODP, EPUB)
        if head.starts_with(b"PK\x03\x04") {
            return detect_zip_format(path);
        }
        // OLE2 Compound File Binary (legacy .doc / .xls / .ppt)
        if head.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
            return Some(Format::Doc);
        }
        None
    }

    pub fn is_markdown(self) -> bool {
        matches!(self, Format::Markdown)
    }
}

fn detect_zip_format(path: &Path) -> Option<Format> {
    let file = File::open(path).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;

    if let Ok(mut entry) = archive.by_name("mimetype") {
        let mut mime = String::new();
        if entry.read_to_string(&mut mime).is_ok() {
            let mime = mime.trim();
            if mime.contains("epub+zip") {
                return Some(Format::Epub);
            }
            if mime.contains("opendocument.text") {
                return Some(Format::Odt);
            }
            if mime.contains("opendocument.spreadsheet") {
                return Some(Format::Ods);
            }
            if mime.contains("opendocument.presentation") {
                return Some(Format::Odp);
            }
        }
    }

    if archive.by_name("word/document.xml").is_ok() {
        return Some(Format::Docx);
    }
    if archive.by_name("xl/workbook.xml").is_ok() {
        return Some(Format::Xlsx);
    }
    if archive.by_name("ppt/presentation.xml").is_ok() {
        return Some(Format::Pptx);
    }
    if archive.by_name("META-INF/container.xml").is_ok() {
        return Some(Format::Epub);
    }
    None
}
