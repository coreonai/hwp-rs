//! `hwp-rs` — Rust parser for Hancom Office HWP5 (`.hwp`) and HWPX (`.hwpx`) documents.
//!
//! Parses both the legacy OLE2-based HWP5 binary format and the modern
//! ZIP/XML-based HWPX format into a unified [`HwpDocument`] model.
//!
//! # Quick Start
//!
//! ```no_run
//! use hwp_rs::parse;
//!
//! let doc = parse("document.hwp").unwrap();
//! println!("Sections: {}", doc.sections.len());
//! for (i, sec) in doc.sections.iter().enumerate() {
//!     println!("  Section {}: {} paragraphs", i, sec.paragraphs.len());
//! }
//! ```
//!
//! # Parse from bytes
//!
//! ```no_run
//! let data = std::fs::read("document.hwp").unwrap();
//! let doc = hwp_rs::parse_bytes(&data).unwrap();
//! ```
//!
//! # Save as HWPX
//!
//! ```no_run
//! # let doc = hwp_rs::parse("document.hwp").unwrap();
//! let file = std::fs::File::create("output.hwpx").unwrap();
//! hwp_rs::hwpx_writer::write_hwpx(&doc, file).unwrap();
//! ```
//!
//! # Export to PDF
//!
//! Requires the `pdf` feature (enabled by default).
//!
//! ```no_run,ignore
//! # let doc = hwp_rs::parse("document.hwp").unwrap();
//! hwp_rs::pdf_writer::write_pdf(&doc, "output.pdf", None, None).unwrap();
//! ```
//!
//! # Features
//!
//! | Feature  | Description | Default |
//! |----------|-------------|---------|
//! | `editor` | Web-based editor with AI assistant | Yes |
//! | `pdf`    | PDF export via `printpdf` | Yes |
//! | `wasm`   | WebAssembly bindings | No |

/// Convert [`HwpDocument`] to/from a browser-friendly JSON structure.
pub mod editor_doc;
/// Error types for HWP parsing.
pub mod error;
/// HWP5 binary format parser (OLE2/CFB container).
pub mod hwp5;
/// HWPX XML format parser (ZIP/OPF container).
pub mod hwpx;
/// HWPX writer — serialize [`HwpDocument`] back to ZIP/XML.
pub mod hwpx_writer;
/// Markdown-to-HWP paragraph conversion utilities.
pub mod markdown;
/// Unified document model shared by both HWP5 and HWPX formats.
pub mod model;
/// Document statistics (character/word/element counts).
pub mod stats;
/// Structural document diff.
pub mod diff;
/// Table of Contents generation from document headings.
pub mod toc;

/// PDF export via `printpdf`. Requires the `pdf` feature.
#[cfg(feature = "pdf")]
pub mod pdf_writer;

/// DOCX export via `docx-rs`. Requires the `docx` feature.
#[cfg(feature = "docx")]
pub mod docx_writer;

/// WebAssembly bindings. Requires the `wasm` feature.
#[cfg(feature = "wasm")]
pub mod wasm;

pub use error::{HwpError, Result};
pub use model::HwpDocument;

use std::fs::File;
use std::io::{BufReader, Read, Seek};
use std::path::Path;

/// Parse an HWP document from a file path, auto-detecting the format.
///
/// Returns an [`HwpDocument`] on success, or an [`HwpError`] on failure.
pub fn parse<P: AsRef<Path>>(path: P) -> Result<HwpDocument> {
    let path = path.as_ref();
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);

    // Read magic bytes to detect format
    let mut magic = [0u8; 4];
    reader.read_exact(&mut magic)?;
    reader.seek(std::io::SeekFrom::Start(0))?;

    if &magic == b"PK\x03\x04" {
        // ZIP file → HWPX
        parse_hwpx(reader)
    } else {
        // Try OLE2/CFB (HWP5)
        // CFB signature is D0 CF 11 E0
        parse_hwp5(reader)
    }
}

/// Parse an HWP5 binary document from a reader.
pub fn parse_hwp5<R: Read + Seek>(reader: R) -> Result<HwpDocument> {
    hwp5::parse_hwp5(reader)
}

/// Parse an HWPX (ZIP/XML) document from a reader.
pub fn parse_hwpx<R: Read + Seek>(reader: R) -> Result<HwpDocument> {
    hwpx::parse_hwpx(reader)
}

/// Parse an encrypted HWP5 document with a password.
pub fn parse_with_password<P: AsRef<Path>>(path: P, password: &str) -> Result<HwpDocument> {
    let file = File::open(path.as_ref())?;
    let reader = BufReader::new(file);
    hwp5::parse_hwp5_with_password(reader, password)
}

/// Parse an HWP document from a byte slice, auto-detecting the format.
pub fn parse_bytes(data: &[u8]) -> Result<HwpDocument> {
    let cursor = std::io::Cursor::new(data);
    if data.len() >= 4 && &data[..4] == b"PK\x03\x04" {
        parse_hwpx(cursor)
    } else {
        parse_hwp5(cursor)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn test_detect_zip_magic() {
        let magic = b"PK\x03\x04";
        assert_eq!(magic[0], 0x50); // 'P'
        assert_eq!(magic[1], 0x4B); // 'K'
    }

    #[test]
    fn test_detect_cfb_magic() {
        let magic: [u8; 4] = [0xD0, 0xCF, 0x11, 0xE0];
        assert_ne!(&magic, b"PK\x03\x04");
    }
}
