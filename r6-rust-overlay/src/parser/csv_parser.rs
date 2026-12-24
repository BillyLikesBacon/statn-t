use crate::models::RawRecord;
use csv::ReaderBuilder;
use log::warn;
use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

#[derive(Debug, Default)]
pub struct CsvParseOutput {
    pub headers: Vec<String>,
    pub records: Vec<RawRecord>,
    pub malformed_count: usize,
}

pub fn parse_csv_file(path: &Path) -> Result<CsvParseOutput, std::io::Error> {
    let file = File::open(path)?;
    let reader = BufReader::new(file);
    let mut rdr = ReaderBuilder::new()
        .flexible(true)
        .has_headers(true)
        .from_reader(reader);

    let source_file = path.display().to_string();
    let headers: Vec<String> = match rdr.headers() {
        Ok(h) => h.iter().map(|s| s.trim().to_string()).collect(),
        Err(e) => {
            warn!("Failed to read CSV headers in {}: {}", source_file, e);
            return Ok(CsvParseOutput {
                headers: Vec::new(),
                records: Vec::new(),
                malformed_count: 1,
            });
        }
    };

    let mut records = Vec::new();
    let mut malformed_count = 0;

    for (idx, result) in rdr.records().enumerate() {
        let row_number = idx + 2; // 1-based including header
        match result {
            Ok(rec) => {
                let mut fields = HashMap::new();
                for (col_idx, header) in headers.iter().enumerate() {
                    let val = rec.get(col_idx).unwrap_or("").to_string();
                    fields.insert(header.clone(), val);
                }
                // Preserve any extra columns beyond header length
                for col_idx in headers.len()..rec.len() {
                    let key = format!("__extra_col_{}", col_idx);
                    let val = rec.get(col_idx).unwrap_or("").to_string();
                    fields.insert(key, val);
                }
                records.push(RawRecord {
                    source_file: source_file.clone(),
                    row_number,
                    fields,
                });
            }
            Err(e) => {
                malformed_count += 1;
                warn!(
                    "Malformed CSV record in {} at row {}: {}",
                    source_file, row_number, e
                );
            }
        }
    }

    Ok(CsvParseOutput {
        headers,
        records,
        malformed_count,
    })
}
