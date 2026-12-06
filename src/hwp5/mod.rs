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
    let meta = parse_summary_info(&mut cfb);

    Ok(HwpDocument {
        header: file_header,
        doc_info,
        sections,
        bin_data,
        meta,
    })
}

/// Parse `\x05HwpSummaryInformation` OLE property set stream for metadata.
///
/// This is a Microsoft OLE Property Set Stream. We extract UTF-16LE string
/// properties (title, subject, author, date, keywords, description) using
/// the property set offset table.
fn parse_summary_info<R: Read + Seek>(
    cfb: &mut cfb::CompoundFile<R>,
) -> crate::model::DocumentMeta {
    let mut meta = crate::model::DocumentMeta::default();

    let stream_name = "\x05HwpSummaryInformation";
    let mut data = Vec::new();
    if let Ok(mut stream) = cfb.open_stream(stream_name) {
        if stream.read_to_end(&mut data).is_err() || data.len() < 48 {
            return meta;
        }
    } else {
        return meta;
    }

    // OLE Property Set format:
    // Header (28 bytes): ByteOrder(2) + Version(2) + SysId(4) + CLSID(16) + NumSets(4)
    // Then for each set: FMTID(16) + Offset(4)
    // At offset: Size(4) + NumProps(4) + [PropID(4) + Offset(4)]* + PropertyData
    if data.len() < 28 + 20 {
        return meta;
    }

    let num_sets = u32::from_le_bytes([data[24], data[25], data[26], data[27]]) as usize;
    if num_sets == 0 {
        return meta;
    }

    // First property set offset
    let set_offset = if data.len() >= 48 {
        u32::from_le_bytes([data[44], data[45], data[46], data[47]]) as usize
    } else {
        return meta;
    };

    if set_offset + 8 > data.len() {
        return meta;
    }

    let num_props =
        u32::from_le_bytes([data[set_offset + 4], data[set_offset + 5], data[set_offset + 6], data[set_offset + 7]])
            as usize;

    // Read property ID/offset pairs
    // HWP uses: 2=Title, 3=Subject, 4=Author, 5=Keywords, 6=Description,
    //           7=LastSavedBy, 8=Date, 12=CreatingApp, etc.
    let prop_table_start = set_offset + 8;
    for i in 0..num_props {
        let entry_off = prop_table_start + i * 8;
        if entry_off + 8 > data.len() {
            break;
        }
        let prop_id = u32::from_le_bytes([data[entry_off], data[entry_off + 1], data[entry_off + 2], data[entry_off + 3]]);
        let prop_off = u32::from_le_bytes([data[entry_off + 4], data[entry_off + 5], data[entry_off + 6], data[entry_off + 7]]) as usize;

        let abs_off = set_offset + prop_off;
        if abs_off + 8 > data.len() {
            continue;
        }

        // Property type at abs_off (4 bytes), then data
        let prop_type = u32::from_le_bytes([data[abs_off], data[abs_off + 1], data[abs_off + 2], data[abs_off + 3]]);

        // VT_LPWSTR = 0x001F — UTF-16LE string with size prefix
        if prop_type == 0x001F {
            let str_len = u32::from_le_bytes([data[abs_off + 4], data[abs_off + 5], data[abs_off + 6], data[abs_off + 7]]) as usize;
            let str_start = abs_off + 8;
            let byte_len = str_len * 2;
            if str_start + byte_len <= data.len() {
                let s = read_utf16le(&data[str_start..str_start + byte_len]);
                match prop_id {
                    2 => meta.title = s,
                    3 => meta.subject = s,
                    4 => meta.author = s,
                    5 => meta.keywords = s,
                    6 => meta.description = s,
                    _ => {}
                }
            }
        }
        // VT_LPSTR = 0x001E — ASCII/codepage string
        else if prop_type == 0x001E {
            let str_len = u32::from_le_bytes([data[abs_off + 4], data[abs_off + 5], data[abs_off + 6], data[abs_off + 7]]) as usize;
            let str_start = abs_off + 8;
            if str_start + str_len <= data.len() {
                let s = String::from_utf8_lossy(&data[str_start..str_start + str_len])
                    .trim_end_matches('\0')
                    .to_string();
                match prop_id {
                    2 => meta.title = s,
                    3 => meta.subject = s,
                    4 => meta.author = s,
                    5 => meta.keywords = s,
                    6 => meta.description = s,
                    _ => {}
                }
            }
        }
    }

    meta
}

fn read_utf16le(data: &[u8]) -> String {
    let u16s: Vec<u16> = data
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&u16s)
        .trim_end_matches('\0')
        .to_string()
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
                    let mut decompressed = Vec::with_capacity(raw.len() * 2);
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
