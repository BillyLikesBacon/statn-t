use crate::errors::ProcessorError;
use calamine::{open_workbook_auto, Reader};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct XlsxSummary {
    pub file: String,
    pub sheets: Vec<(String, usize)>,
}

pub fn inspect_xlsx_file(path: &Path) -> Result<XlsxSummary, ProcessorError> {
    let mut workbook = open_workbook_auto(path).map_err(|e| ProcessorError::XlsxParse {
        file: path.display().to_string(),
        message: e.to_string(),
    })?;

    let sheet_names = workbook.sheet_names().to_vec();
    let mut sheets = Vec::new();
    for name in sheet_names {
        let row_count = match workbook.worksheet_range(&name) {
            Ok(range) => range.height(),
            Err(_) => 0,
        };
        sheets.push((name, row_count));
    }

    Ok(XlsxSummary {
        file: path.display().to_string(),
        sheets,
    })
}
