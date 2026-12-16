use zeus_core::{tf, Diagnostic, Lang, ToolError};

#[derive(Debug, thiserror::Error)]
pub enum BoardError {
    #[error(transparent)]
    Tool(#[from] ToolError),
    #[error("could not read arduino-cli output: {0}")]
    Parse(String),
    #[error("compilation failed with {} problem(s)", .0.len())]
    Compile(Vec<Diagnostic>),
    #[error("compilation failed: {0}")]
    CompileRaw(String),
    #[error("sketch folder '{folder}' has no '{folder}.ino' (found '{ino}')")]
    SketchNameMismatch { folder: String, ino: String },
    #[error("board on {0} not recognized: pick it by hand")]
    UnknownBoard(String),
    #[error("board tools setup failed: {0}")]
    Setup(String),
    #[error("upload failed: {0}")]
    Upload(String),
}

impl BoardError {
    /// Text for the user, in their language.
    pub fn message(&self, lang: Lang) -> String {
        match self {
            BoardError::Tool(e) => e.message(lang),
            BoardError::Parse(d) => tf(lang, "board.parse", &[("detail", d.trim())]),
            BoardError::Compile(v) => tf(lang, "compile.failed", &[("n", &v.len().to_string())]),
            BoardError::CompileRaw(d) => tf(lang, "compile.raw", &[("detail", d.trim())]),
            BoardError::SketchNameMismatch { folder, ino } if ino.is_empty() => {
                tf(lang, "sketch.none", &[("folder", folder)])
            }
            BoardError::SketchNameMismatch { folder, ino } => {
                tf(lang, "sketch.name_mismatch", &[("folder", folder), ("ino", ino)])
            }
            BoardError::UnknownBoard(port) => tf(lang, "board.unknown_port", &[("port", port)]),
            BoardError::Setup(d) => tf(lang, "board.setup_failed", &[("detail", d.trim())]),
            BoardError::Upload(d) => tf(lang, "upload.failed", &[("detail", d.trim())]),
        }
    }
}
