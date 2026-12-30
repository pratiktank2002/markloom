use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum MarkloomError {
    #[error("path does not exist: {0}")]
    NotFound(PathBuf),

    #[error("unsupported file format: {path}")]
    UnsupportedFormat { path: PathBuf },

    #[error("conversion failed for {path}: {message}")]
    Conversion { path: PathBuf, message: String },

    #[error(
        "external tool required for legacy format '{format}' ({path}): {hint}"
    )]
    MissingExternalTool {
        format: String,
        path: PathBuf,
        hint: String,
    },

    #[error("I/O error on {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

impl MarkloomError {
    pub fn conversion(path: impl Into<PathBuf>, message: impl Into<String>) -> Self {
        Self::Conversion {
            path: path.into(),
            message: message.into(),
        }
    }

    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}
