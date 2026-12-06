pub mod bodytext;
pub mod decompress;
pub mod decrypt;
pub mod docinfo;
pub mod header;
pub mod record;

use std::io::{Read, Seek};

use flate2::read::DeflateDecoder;

use crate::error::{HwpError, Result};
use crate::model::{BinEntry, HwpDocument};

/// Parse an HWP5 binary document from a reader.
pub fn parse_hwp5<R: Read + Seek>(reader: R) -> Result<HwpDocument> {
    parse_hwp5_impl(reader, None)
}

/// Parse an HWP5 binary document with a password for encrypted documents.
pub fn parse_hwp5_with_password<R: Read + Seek>(
    reader: R,
    password: &str,
) -> Result<HwpDocument> {
    parse_hwp5_impl(reader, Some(password))
}

fn parse_hwp5_impl<R: Read + Seek>(
    reader: R,
    password: Option<&str>,
) -> Result<HwpDocument> {
    let mut cfb = cfb::CompoundFile::open(reader)?;

    let file_header = header::parse_file_header(&mut cfb)?;

    if file_header.encrypted && password.is_none() {
        return Err(HwpError::Encrypted);
    }

    // Store decryption key if document is encrypted
    let _decrypt_key = if file_header.encrypted {
        let pw = password.unwrap();
        // Try to verify password by reading DocInfo header
        let mut docinfo_stream = cfb
            .open_stream("/DocInfo")
            .map_err(|_| HwpError::InvalidFormat("Missing DocInfo stream".into()))?;
        let mut docinfo_data = Vec::new();
        docinfo_stream.read_to_end(&mut docinfo_data)?;
        drop(docinfo_stream);

        match decrypt::verify_password(&docinfo_data, pw) {
            Some(key) => Some(key),
            None => {
                return Err(HwpError::InvalidFormat(
                    "Invalid password for encrypted document".into(),
                ));
            }
        }
    } else {
        None
    };

    let doc_info = docinfo::parse_doc_info(&mut cfb, &file_header)?;
    let sections = bodytext::parse_body_text(&mut cfb, &file_header, &doc_info)?;
    let bin_data = parse_bin_data(&mut cfb)?;

    Ok(HwpDocument {
        header: file_header,
        doc_info,
        sections,
        bin_data,
    })
}

/// Extract binary data entries (images, etc.) from BinData storage.
///
/// BinData streams are always raw-deflate compressed regardless of the
/// FileHeader compressed flag, so we unconditionally attempt decompression
/// and fall back to the raw bytes on failure (for already-uncompressed data).
fn parse_bin_data<R: Read + Seek>(cfb: &mut cfb::CompoundFile<R>) -> Result<Vec<BinEntry>> {
    let mut entries = Vec::new();

    // List entries under /BinData/
    let bin_entries: Vec<String> = {
        let mut names = Vec::new();
        for entry in cfb.walk() {
            let path = entry.path().to_string_lossy().to_string();
            if path.starts_with("/BinData/") && entry.is_stream() {
                names.push(path);
            }
        }
        names
    };

    for name in &bin_entries {
        if let Ok(mut stream) = cfb.open_stream(name) {
            let mut raw = Vec::new();
            if stream.read_to_end(&mut raw).is_ok() {
                // Always attempt raw deflate decompression; fall back to raw bytes
                let data = {
                    let mut decoder = DeflateDecoder::new(&raw[..]);
                    let mut decompressed = Vec::new();
                    match decoder.read_to_end(&mut decompressed) {
                        Ok(_) if !decompressed.is_empty() => decompressed,
                        _ => raw,
                    }
                };
                let entry_name = name
                    .strip_prefix("/BinData/")
                    .unwrap_or(name)
                    .to_string();
                entries.push(BinEntry {
                    name: entry_name,
                    data,
                });
            }
        }
    }

    Ok(entries)
}
