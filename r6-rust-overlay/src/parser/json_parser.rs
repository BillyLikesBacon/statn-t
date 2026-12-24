use crate::errors::ProcessorError;
use serde_json::Value;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

pub fn parse_json_file(path: &Path) -> Result<Value, ProcessorError> {
    let file = File::open(path)?;
    let reader = BufReader::new(file);
    serde_json::from_reader(reader).map_err(|e| ProcessorError::JsonParse {
        file: path.display().to_string(),
        message: e.to_string(),
    })
}
