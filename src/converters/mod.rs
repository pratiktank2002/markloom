pub mod docx;
pub mod eml;
pub mod epub;
pub mod html;
pub mod legacy;
pub mod odt;
pub mod pdf;
pub mod pptx;
pub mod rtf;
pub mod spreadsheet;
pub mod text;

use crate::error::MarkloomError;
use crate::formats::Format;
use crate::markdown::DocumentMetadata;
use crate::options::ConvertOptions;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct ConvertOutput {
    pub markdown: String,
    pub format: Format,
    pub metadata: DocumentMetadata,
    pub warnings: Vec<String>,
}

pub fn convert_file(path: &Path, opts: &ConvertOptions) -> Result<ConvertOutput, MarkloomError> {
    if !path.exists() {
        return Err(MarkloomError::NotFound(path.to_path_buf()));
    }
    let format = Format::detect(path).ok_or_else(|| MarkloomError::UnsupportedFormat {
        path: path.to_path_buf(),
    })?;
    convert_file_as(path, format, opts)
}

pub fn convert_file_as(
    path: &Path,
    format: Format,
    opts: &ConvertOptions,
) -> Result<ConvertOutput, MarkloomError> {
    match format {
        Format::Pdf => pdf::convert(path, opts),
        Format::Docx => docx::convert(path, opts),
        Format::Doc | Format::Wps | Format::Wpd | Format::Sxw => {
            legacy::convert_word_legacy(path, format, opts)
        }
        Format::Odt => odt::convert_odt(path, opts),
        Format::Rtf => rtf::convert(path, opts),
        Format::Xlsx | Format::Xlsm | Format::Xlsb | Format::Xls | Format::Ods => {
            spreadsheet::convert_workbook(path, format, opts)
        }
        Format::Sxc => legacy::convert_spreadsheet_legacy(path, format, opts),
        Format::Csv => spreadsheet::convert_delimited(path, b',', Format::Csv, opts),
        Format::Tsv => spreadsheet::convert_delimited(path, b'\t', Format::Tsv, opts),
        Format::Pptx => pptx::convert(path, opts),
        Format::Ppt | Format::Sxi => legacy::convert_presentation_legacy(path, format, opts),
        Format::Odp => odt::convert_odp(path, opts),
        Format::Html => html::convert(path, opts),
        Format::Epub => epub::convert(path, opts),
        Format::Eml => eml::convert(path, opts),
        Format::Txt | Format::Rst | Format::Markdown => text::convert_text(path, format, opts),
        Format::Xml => text::convert_code(path, "xml", Format::Xml, opts),
        Format::Json => text::convert_json(path, opts),
    }
}
