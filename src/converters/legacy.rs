use crate::converters::{docx, odt, pptx, spreadsheet, ConvertOutput};
use crate::error::MarkloomError;
use crate::formats::Format;
use crate::markdown::{finalize_markdown, DocumentMetadata};
use crate::options::ConvertOptions;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

pub fn find_libreoffice() -> Option<String> {
    for bin in ["soffice", "libreoffice"] {
        if Command::new(bin)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
        {
            return Some(bin.to_string());
        }
    }
    None
}

pub fn find_tool(bin: &str) -> bool {
    Command::new("which")
        .arg(bin)
        .output()
        .is_ok_and(|o| o.status.success())
}

pub fn convert_word_legacy(
    path: &Path,
    format: Format,
    opts: &ConvertOptions,
) -> Result<ConvertOutput, MarkloomError> {
    if !opts.allow_external_tools {
        return Err(MarkloomError::MissingExternalTool {
            format: format.as_str().to_string(),
            path: path.to_path_buf(),
            hint: "external tools are disabled (--no-external-tools); enable them to convert legacy binary formats via LibreOffice".to_string(),
        });
    }

    if let Some(lo_bin) = find_libreoffice() {
        let (_tmp, converted_path) = run_libreoffice(&lo_bin, path, "docx")?;
        let mut out = docx::convert(&converted_path, opts)?;
        out.format = format;
        out.metadata.format = Some(format.as_str().to_string());
        out.metadata.source = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned());
        out.warnings.push(format!(
            "Converted legacy .{} via {lo_bin} -> docx",
            format.as_str()
        ));
        return Ok(out);
    }

    if format == Format::Doc {
        for tool in ["antiword", "catdoc"] {
            if let Ok(output) = Command::new(tool).arg(path).output()
                && output.status.success()
            {
                let text = String::from_utf8_lossy(&output.stdout).into_owned();
                let meta = DocumentMetadata::default().with_source(path, format.as_str());
                return Ok(ConvertOutput {
                    markdown: finalize_markdown(text, &meta, opts),
                    format,
                    metadata: meta,
                    warnings: vec![format!("Converted legacy .doc via {tool}")],
                });
            }
        }
    }

    Err(MarkloomError::MissingExternalTool {
        format: format.as_str().to_string(),
        path: path.to_path_buf(),
        hint: "install LibreOffice (`soffice`), `antiword`, or `catdoc` to convert legacy binary documents".to_string(),
    })
}

pub fn convert_presentation_legacy(
    path: &Path,
    format: Format,
    opts: &ConvertOptions,
) -> Result<ConvertOutput, MarkloomError> {
    if !opts.allow_external_tools {
        return Err(MarkloomError::MissingExternalTool {
            format: format.as_str().to_string(),
            path: path.to_path_buf(),
            hint: "external tools are disabled (--no-external-tools)".to_string(),
        });
    }

    let Some(lo_bin) = find_libreoffice() else {
        return Err(MarkloomError::MissingExternalTool {
            format: format.as_str().to_string(),
            path: path.to_path_buf(),
            hint: "install LibreOffice (`soffice`) to convert legacy presentations".to_string(),
        });
    };

    let (_tmp, converted_path) = run_libreoffice(&lo_bin, path, "pptx")?;
    let mut out = pptx::convert(&converted_path, opts)?;
    out.format = format;
    out.metadata.format = Some(format.as_str().to_string());
    out.metadata.source = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned());
    out.warnings.push(format!(
        "Converted legacy .{} via {lo_bin} -> pptx",
        format.as_str()
    ));
    Ok(out)
}

pub fn convert_spreadsheet_legacy(
    path: &Path,
    format: Format,
    opts: &ConvertOptions,
) -> Result<ConvertOutput, MarkloomError> {
    if !opts.allow_external_tools {
        return Err(MarkloomError::MissingExternalTool {
            format: format.as_str().to_string(),
            path: path.to_path_buf(),
            hint: "external tools are disabled (--no-external-tools)".to_string(),
        });
    }

    let Some(lo_bin) = find_libreoffice() else {
        return Err(MarkloomError::MissingExternalTool {
            format: format.as_str().to_string(),
            path: path.to_path_buf(),
            hint: "install LibreOffice (`soffice`) to convert legacy spreadsheets".to_string(),
        });
    };

    let (_tmp, converted_path) = run_libreoffice(&lo_bin, path, "xlsx")?;
    let mut out = spreadsheet::convert_workbook(&converted_path, format, opts)?;
    out.metadata.source = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned());
    out.warnings.push(format!(
        "Converted legacy .{} via {lo_bin} -> xlsx",
        format.as_str()
    ));
    Ok(out)
}

#[allow(dead_code)]
pub fn convert_via_odt(
    path: &Path,
    format: Format,
    opts: &ConvertOptions,
) -> Result<ConvertOutput, MarkloomError> {
    let Some(lo_bin) = find_libreoffice() else {
        return Err(MarkloomError::MissingExternalTool {
            format: format.as_str().to_string(),
            path: path.to_path_buf(),
            hint: "install LibreOffice (`soffice`)".to_string(),
        });
    };
    let (_tmp, converted_path) = run_libreoffice(&lo_bin, path, "odt")?;
    odt::convert_odt(&converted_path, opts)
}

/// Run LibreOffice headless with an isolated user profile directory so parallel
/// batch conversions never collide on profile locks.
fn run_libreoffice(
    lo_bin: &str,
    input: &Path,
    target_ext: &str,
) -> Result<(TempDir, PathBuf), MarkloomError> {
    let tmp = TempDir::new().map_err(|e| MarkloomError::io(input, e))?;
    let out_dir = tmp.path().join("out");
    let profile_dir = tmp.path().join("profile");
    std::fs::create_dir_all(&out_dir).map_err(|e| MarkloomError::io(input, e))?;
    std::fs::create_dir_all(&profile_dir).map_err(|e| MarkloomError::io(input, e))?;

    let profile_uri = format!("file://{}", profile_dir.to_string_lossy());
    let output = Command::new(lo_bin)
        .arg(format!("-env:UserInstallation={profile_uri}"))
        .arg("--headless")
        .arg("--norestore")
        .arg("--nolockcheck")
        .arg("--convert-to")
        .arg(target_ext)
        .arg("--outdir")
        .arg(&out_dir)
        .arg(input)
        .output()
        .map_err(|e| MarkloomError::conversion(input, format!("failed to spawn {lo_bin}: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(MarkloomError::conversion(
            input,
            format!("{lo_bin} exited with {}: {}", output.status, stderr.trim()),
        ));
    }

    let stem = input
        .file_stem()
        .ok_or_else(|| MarkloomError::conversion(input, "invalid input filename"))?;
    let expected = out_dir.join(format!("{}.{target_ext}", stem.to_string_lossy()));
    if expected.exists() {
        return Ok((tmp, expected));
    }

    // Fallback: locate any file with target_ext inside out_dir
    for entry in std::fs::read_dir(&out_dir).map_err(|e| MarkloomError::io(input, e))? {
        let p = entry.map_err(|e| MarkloomError::io(input, e))?.path();
        if p.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case(target_ext))
        {
            return Ok((tmp, p));
        }
    }

    Err(MarkloomError::conversion(
        input,
        format!("{lo_bin} succeeded but did not produce a .{target_ext} output file"),
    ))
}
