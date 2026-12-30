#[derive(Debug, Clone)]
pub struct ConvertOptions {
    /// Prepend YAML frontmatter with extracted metadata.
    pub frontmatter: bool,
    /// Insert HTML page boundary markers for paginated formats (PDF).
    pub page_markers: bool,
    /// Include speaker notes from presentations (PPTX/ODP).
    pub include_notes: bool,
    /// Include footnotes/endnotes from documents (DOCX).
    pub include_footnotes: bool,
    /// Omit running headers/footers in PDFs when possible.
    pub omit_running_heads: bool,
    /// Optional password for encrypted PDFs.
    pub password: Option<String>,
    /// Allow fallback to external tools (LibreOffice / pdftotext / antiword) when needed.
    pub allow_external_tools: bool,
}

impl Default for ConvertOptions {
    fn default() -> Self {
        Self {
            frontmatter: false,
            page_markers: false,
            include_notes: true,
            include_footnotes: true,
            omit_running_heads: false,
            password: None,
            allow_external_tools: true,
        }
    }
}
