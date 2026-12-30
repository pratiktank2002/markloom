use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "markloom",
    version,
    about = "Convert documents (PDF, DOCX, DOC, ODT, RTF, XLSX, XLS, ODS, CSV, PPTX, PPT, ODP, HTML, EPUB, EML, TXT, JSON, XML) to Markdown locally",
    long_about = "Fast local document-to-Markdown CLI written in Rust.\n\n\
Examples:\n  \
  markloom report.pdf\n  \
  markloom report.pdf -o out.md\n  \
  markloom report.pdf --stdout\n  \
  markloom ./docs\n  \
  markloom ./docs -r -o ./markdown_out\n  \
  markloom ./docs -r --merge combined.md\n  \
  markloom ./docs --ext pdf,docx,xlsx --frontmatter\n  \
  markloom formats\n  \
  markloom check"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,

    #[command(flatten)]
    pub convert: ConvertArgs,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// List all supported input formats and extensions
    Formats {
        /// Output format table as JSON
        #[arg(long)]
        json: bool,
    },
    /// Check availability of optional external tools for legacy binary formats
    Check {
        /// Output tool check as JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Args, Default)]
pub struct ConvertArgs {
    /// One or more files or folders to convert to Markdown
    #[arg(value_name = "INPUT")]
    pub inputs: Vec<PathBuf>,

    /// Output file (single input) or output directory (folder/multi-input). Use '-' for stdout.
    #[arg(short, long, value_name = "PATH")]
    pub output: Option<PathBuf>,

    /// Write converted Markdown to stdout (single file only)
    #[arg(long)]
    pub stdout: bool,

    /// Recurse into subdirectories when converting folders
    #[arg(short, long)]
    pub recursive: bool,

    /// Flatten directory hierarchy when writing into an output directory
    #[arg(long)]
    pub flat: bool,

    /// Merge all converted documents into a single Markdown file
    #[arg(long, value_name = "FILE")]
    pub merge: Option<PathBuf>,

    /// Only convert files matching these comma-separated extensions (e.g. pdf,docx,xlsx)
    #[arg(long, value_name = "EXTS")]
    pub ext: Option<String>,

    /// Exclude paths containing any of these comma-separated patterns
    #[arg(long, value_name = "PATTERNS")]
    pub exclude: Option<String>,

    /// Overwrite existing output Markdown files
    #[arg(long)]
    pub overwrite: bool,

    /// Skip files whose output Markdown file already exists
    #[arg(long, conflicts_with = "overwrite")]
    pub skip_existing: bool,

    /// Show which files would be converted without writing anything
    #[arg(long)]
    pub dry_run: bool,

    /// Prepend YAML frontmatter with extracted metadata (title, author, source, etc.)
    #[arg(long)]
    pub frontmatter: bool,

    /// Insert HTML page boundary markers (<!-- page N -->) for PDFs
    #[arg(long)]
    pub page_markers: bool,

    /// Omit speaker notes when converting presentations (PPTX/ODP)
    #[arg(long)]
    pub no_notes: bool,

    /// Omit footnotes and endnotes when converting DOCX documents
    #[arg(long)]
    pub no_footnotes: bool,

    /// Attempt to omit running headers and footers in PDFs
    #[arg(long)]
    pub omit_running_heads: bool,

    /// Password for encrypted PDF files
    #[arg(long, value_name = "PASSWORD")]
    pub password: Option<String>,

    /// Disable fallback to external tools (LibreOffice, pdftotext, antiword, catdoc)
    #[arg(long)]
    pub no_external_tools: bool,

    /// Maximum parallel worker threads (defaults to CPU count)
    #[arg(short, long, value_name = "N")]
    pub jobs: Option<usize>,

    /// Exit with code 0 even if some files fail to convert
    #[arg(long)]
    pub ignore_errors: bool,

    /// Output conversion report as JSON
    #[arg(long)]
    pub json: bool,

    /// Suppress non-error summary output
    #[arg(short, long)]
    pub quiet: bool,

    /// Print per-file details and warnings
    #[arg(short, long)]
    pub verbose: bool,

    /// Disable interactive progress bar
    #[arg(long)]
    pub no_progress: bool,
}
