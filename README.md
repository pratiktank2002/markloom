# markloom

Fast local document-to-Markdown CLI and Rust library. Convert individual files or entire folders of PDFs, Word documents, spreadsheets, presentations, OpenDocument files, RTF, HTML, EPUB, emails, and structured text directly into clean Markdown — offline and in parallel.

## Features

- **Pure-Rust core converters** for PDF, DOCX, ODT, ODP, RTF, XLSX/XLSM/XLSB/XLS/ODS, CSV/TSV, PPTX, HTML/XHTML, EPUB, EML, TXT/RST/MD, XML, and JSON
- **Optional external fallback** via LibreOffice (`soffice`/`libreoffice`) for legacy binary formats (`.doc`, `.dot`, `.ppt`, `.pps`, `.pot`, `.wps`, `.wpd`, `.sxw`, `.sxc`, `.sxi`), plus `pdftotext` / `antiword` / `catdoc` fallbacks when available
- **Parallel folder conversion** powered by `rayon` (with isolated LibreOffice profiles so even batch `.doc` conversion runs safely in parallel)
- **Flexible output modes**: in-place next to source files, mirrored directory tree (`-o`), flattened directory (`--flat`), single-file stdout (`--stdout` / `-o -`), or merged document with a table of contents (`--merge`)
- **Smart format detection**: extension matching with magic-byte fallback (detects extensionless PDFs, RTFs, HTML, XML, ZIP Office/ODF/EPUB containers, OLE2)
- **Rich Markdown output**: YAML frontmatter (`--frontmatter`), PDF page markers (`--page-markers`), GFM tables, nested lists, hyperlinks, speaker notes, and footnotes/endnotes
- **Automation-friendly**: `--dry-run`, `--skip-existing`, `--overwrite`, `--ext`, `--exclude`, `--json` report, `--ignore-errors`, `--quiet`, `--verbose`

## Supported Formats

Run `markloom formats` (or `markloom formats --json`) for the live list.

| Category | Extensions | Engine |
| :--- | :--- | :--- |
| PDF | `.pdf` | pure Rust (`unpdf`, optional `pdftotext` fallback) |
| Word | `.docx`, `.docm`, `.dotx`, `.dotm` | pure Rust (`zip` + `quick-xml`) |
| Word (Legacy) | `.doc`, `.dot` | external (`soffice` / `antiword` / `catdoc`) |
| OpenDocument | `.odt`, `.ott`, `.fodt`, `.odp`, `.otp` | pure Rust (`zip` + `quick-xml`) |
| Rich Text | `.rtf` | pure Rust |
| Spreadsheets | `.xlsx`, `.xlsm`, `.xlsb`, `.xls`, `.ods` | pure Rust (`calamine`) |
| Delimited | `.csv`, `.tsv` | pure Rust (`csv`) |
| Presentations | `.pptx`, `.pptm`, `.potx`, `.ppsx`, `.ppsm` | pure Rust (`zip` + `quick-xml`) |
| Presentations (Legacy) | `.ppt`, `.pps`, `.pot` | external (`soffice`) |
| Legacy Office | `.wps`, `.wpd`, `.sxw`, `.sxc`, `.sxi` | external (`soffice`) |
| Web | `.html`, `.htm`, `.xhtml` | pure Rust (`htmd`) |
| E-books | `.epub` | pure Rust (`zip` + `quick-xml` + `htmd`) |
| Email | `.eml` | pure Rust |
| Text & Structured | `.txt`, `.text`, `.log`, `.rst`, `.md`, `.markdown`, `.xml`, `.json` | pure Rust |

## Installation

Build and install locally with Cargo:

```bash
cargo install --path .
```

Or build the release binary:

```bash
cargo build --release
# binary at ./target/release/markloom
```

Check which optional external fallback tools are available on your system:

```bash
markloom check
```

## CLI Usage

```bash
# Convert a single file (writes report.md next to report.pdf)
markloom report.pdf

# Convert to a specific output file
markloom report.pdf -o out/report.md

# Print converted Markdown to stdout
markloom report.pdf --stdout

# Convert all supported files in a folder directly to .md (beside each file)
markloom ./documents

# Convert a folder recursively into a separate output directory (preserves structure)
markloom ./documents -r -o ./markdown

# Convert recursively and flatten all outputs into one folder (auto-resolves name collisions)
markloom ./documents -r -o ./markdown --flat

# Merge all documents in a folder into a single Markdown file with a table of contents
markloom ./documents -r --merge combined.md

# Filter extensions, exclude patterns, and include YAML frontmatter
markloom ./documents -r --ext pdf,docx,xlsx --exclude "draft,temp" --frontmatter

# Preview what would be converted without writing files
markloom ./documents -r --dry-run

# Machine-readable JSON summary report
markloom ./documents -r -o ./markdown --json
```

### Common Options

| Flag | Description |
| :--- | :--- |
| `-o, --output <PATH>` | Output file (single input), output directory (folder/multi), or `-` for stdout |
| `--stdout` | Write converted Markdown to stdout (single file only) |
| `-r, --recursive` | Recurse into subdirectories when converting folders |
| `--flat` | Flatten directory hierarchy into `--output` directory |
| `--merge <FILE>` | Merge all converted documents into one Markdown file with a TOC |
| `--ext <EXTS>` | Only convert comma-separated extensions (e.g. `pdf,docx,xlsx`) |
| `--exclude <PATTERNS>` | Skip paths containing any comma-separated pattern |
| `--overwrite` | Overwrite existing output files |
| `--skip-existing` | Skip files whose output `.md` already exists |
| `--dry-run` | Show planned conversions without writing anything |
| `--frontmatter` | Prepend YAML metadata frontmatter |
| `--page-markers` | Insert `<!-- page N -->` markers for PDFs |
| `--no-notes` | Omit speaker notes from presentations |
| `--no-footnotes` | Omit footnotes/endnotes from DOCX files |
| `--omit-running-heads` | Attempt to omit running headers/footers in PDFs |
| `--password <PASSWORD>` | Password for encrypted PDFs |
| `--no-external-tools` | Restrict to pure-Rust converters only |
| `-j, --jobs <N>` | Maximum parallel worker threads |
| `--ignore-errors` | Exit with code `0` even if some files fail |
| `--json` | Emit conversion summary as JSON |
| `-q, --quiet` | Suppress non-error output |
| `-v, --verbose` | Print per-file timings and warnings |
| `--no-progress` | Disable progress bar |

## Library Usage

```rust
use markloom::{convert_file, ConvertOptions};
use std::path::Path;

let output = convert_file(Path::new("report.pdf"), &ConvertOptions::default())?;
println!("{}", output.markdown);
```

## Development

```bash
cargo test
cargo clippy --all-targets
```
