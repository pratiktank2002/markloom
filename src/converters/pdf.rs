use crate::converters::ConvertOutput;
use crate::error::MarkloomError;
use crate::formats::Format;
use crate::markdown::{finalize_markdown, DocumentMetadata};
use crate::options::ConvertOptions;
use std::path::Path;
use std::process::Command;
use unpdf::render::{PageMarkerStyle, RenderOptions};
use unpdf::ParseOptions;

pub fn convert(path: &Path, opts: &ConvertOptions) -> Result<ConvertOutput, MarkloomError> {
    let mut warnings = Vec::new();
    let mut parse_opts = ParseOptions::new()
        .with_omit_running_heads(opts.omit_running_heads)
        .with_error_mode(unpdf::ErrorMode::Lenient);

    if let Some(ref pw) = opts.password {
        parse_opts = parse_opts.with_password(pw.clone());
    }

    match unpdf::parse_file_with_options(path, parse_opts) {
        Ok(doc) => {
            let meta = DocumentMetadata {
                title: doc.metadata.title.clone(),
                author: doc.metadata.author.clone(),
                subject: doc.metadata.subject.clone(),
                keywords: doc.metadata.keywords.clone(),
                created: doc.metadata.created.as_ref().map(|t| t.to_string()),
                modified: doc.metadata.modified.as_ref().map(|t| t.to_string()),
                pages: Some(doc.page_count() as usize),
                ..Default::default()
            }
            .with_source(path, Format::Pdf.as_str());

            let mut render_opts = RenderOptions::default().with_frontmatter(false);

            if opts.page_markers {
                render_opts = render_opts.with_page_markers(PageMarkerStyle::Comment);
            }

            let raw_md = unpdf::render::to_markdown(&doc, &render_opts)
                .map_err(|e| MarkloomError::conversion(path, e.to_string()))?;

            if raw_md.trim().is_empty() && doc.page_count() > 0 {
                if opts.allow_external_tools
                    && let Some(fallback_md) = try_pdftotext(path)
                    && !fallback_md.trim().is_empty()
                {
                    warnings.push(
                        "unpdf extracted empty text; used pdftotext fallback".to_string(),
                    );
                    return Ok(ConvertOutput {
                        markdown: finalize_markdown(fallback_md, &meta, opts),
                        format: Format::Pdf,
                        metadata: meta,
                        warnings,
                    });
                }
                warnings.push(
                    "PDF produced no extractable text (it may be scanned/image-only and require OCR)"
                        .to_string(),
                );
            }

            let markdown = finalize_markdown(raw_md, &meta, opts);
            Ok(ConvertOutput {
                markdown,
                format: Format::Pdf,
                metadata: meta,
                warnings,
            })
        }
        Err(unpdf_err) => {
            if opts.allow_external_tools
                && let Some(fallback_md) = try_pdftotext(path)
            {
                let meta = DocumentMetadata::default().with_source(path, Format::Pdf.as_str());
                warnings.push(format!(
                    "unpdf failed ({unpdf_err}); used pdftotext fallback"
                ));
                return Ok(ConvertOutput {
                    markdown: finalize_markdown(fallback_md, &meta, opts),
                    format: Format::Pdf,
                    metadata: meta,
                    warnings,
                });
            }
            Err(MarkloomError::conversion(path, unpdf_err.to_string()))
        }
    }
}

fn try_pdftotext(path: &Path) -> Option<String> {
    let output = Command::new("pdftotext")
        .arg("-layout")
        .arg(path)
        .arg("-")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}
