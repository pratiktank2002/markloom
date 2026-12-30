use crate::converters::ConvertOutput;
use crate::error::MarkloomError;
use crate::formats::Format;
use crate::markdown::{code_fence, decode_text_bytes, finalize_markdown, DocumentMetadata};
use crate::options::ConvertOptions;
use std::fs;
use std::path::Path;

pub fn convert_text(
    path: &Path,
    format: Format,
    opts: &ConvertOptions,
) -> Result<ConvertOutput, MarkloomError> {
    let bytes = fs::read(path).map_err(|e| MarkloomError::io(path, e))?;
    let content = decode_text_bytes(&bytes);
    let meta = DocumentMetadata {
        title: path.file_stem().map(|s| s.to_string_lossy().into_owned()),
        ..Default::default()
    }
    .with_source(path, format.as_str());

    Ok(ConvertOutput {
        markdown: finalize_markdown(content, &meta, opts),
        format,
        metadata: meta,
        warnings: Vec::new(),
    })
}

pub fn convert_code(
    path: &Path,
    lang: &str,
    format: Format,
    opts: &ConvertOptions,
) -> Result<ConvertOutput, MarkloomError> {
    let bytes = fs::read(path).map_err(|e| MarkloomError::io(path, e))?;
    let content = decode_text_bytes(&bytes);
    let fence = code_fence(&content);
    let body = format!("{fence}{lang}\n{}\n{fence}\n", content.trim_end());
    let meta = DocumentMetadata {
        title: path.file_stem().map(|s| s.to_string_lossy().into_owned()),
        ..Default::default()
    }
    .with_source(path, format.as_str());

    Ok(ConvertOutput {
        markdown: finalize_markdown(body, &meta, opts),
        format,
        metadata: meta,
        warnings: Vec::new(),
    })
}

pub fn convert_json(path: &Path, opts: &ConvertOptions) -> Result<ConvertOutput, MarkloomError> {
    let bytes = fs::read(path).map_err(|e| MarkloomError::io(path, e))?;
    let raw = decode_text_bytes(&bytes);
    let formatted = serde_json::from_str::<serde_json::Value>(&raw)
        .and_then(|v| serde_json::to_string_pretty(&v))
        .unwrap_or(raw);
    let fence = code_fence(&formatted);
    let body = format!("{fence}json\n{}\n{fence}\n", formatted.trim_end());
    let meta = DocumentMetadata {
        title: path.file_stem().map(|s| s.to_string_lossy().into_owned()),
        ..Default::default()
    }
    .with_source(path, Format::Json.as_str());

    Ok(ConvertOutput {
        markdown: finalize_markdown(body, &meta, opts),
        format: Format::Json,
        metadata: meta,
        warnings: Vec::new(),
    })
}
