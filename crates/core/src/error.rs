use std::path::PathBuf;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("I/O error on {}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("required tool not found: {0}")]
    ToolMissing(&'static str),

    #[error("{tool} failed: {detail}")]
    ToolFailed { tool: &'static str, detail: String },

    #[error("invalid case: {0}")]
    BadCase(String),

    #[error("cannot export: {0}")]
    Export(String),

    #[error("no source files")]
    NoSources,

    #[error("stopped before it finished")]
    Cancelled,
}
