use thiserror::Error;

#[derive(Debug, Error)]
pub enum ProcessorError {
    #[error("Exporter executable not found at: {0}")]
    ExporterNotFound(String),

    #[error("Replay path does not exist or is invalid: {0}")]
    InvalidReplayPath(String),

    #[error("Exporter failed with exit code {code:?}: {stderr}")]
    ExporterFailed { code: Option<i32>, stderr: String },

    #[error("Exporter did not produce expected output in: {0}")]
    MissingExporterOutput(String),

    #[error("Exporter output directory is not empty: {0}")]
    OutputDirectoryNotEmpty(String),

    #[error("CSV parsing error in {file} at row {row}: {message}")]
    CsvParse {
        file: String,
        row: usize,
        message: String,
    },

    #[error("JSON parsing error in {file}: {message}")]
    JsonParse { file: String, message: String },

    #[error("XLSX parsing error in {file}: {message}")]
    XlsxParse { file: String, message: String },

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}
