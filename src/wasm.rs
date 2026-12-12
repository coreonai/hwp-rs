//! WebAssembly bindings for hwp-rs.
//!
//! Provides JavaScript-callable functions to parse HWP/HWPX documents
//! from byte arrays and return JSON.

use wasm_bindgen::prelude::*;

fn parse_doc(data: &[u8]) -> Result<crate::model::HwpDocument, JsValue> {
    let cursor = std::io::Cursor::new(data);
    let doc = if data.len() >= 4 && &data[..4] == b"PK\x03\x04" {
        crate::parse_hwpx(cursor)
    } else {
        crate::parse_hwp5(cursor)
    };
    doc.map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Parse an HWP or HWPX document from bytes and return JSON string.
///
/// Accepts a `Uint8Array` from JavaScript and returns the parsed
/// document as a JSON string, or throws an error.
///
/// # Example (JavaScript)
/// ```js
/// import init, { parse_hwp_bytes } from './pkg/hwp_rs.js';
/// await init();
///
/// const buf = await file.arrayBuffer();
/// const json = parse_hwp_bytes(new Uint8Array(buf));
/// const doc = JSON.parse(json);
/// ```
#[wasm_bindgen]
pub fn parse_hwp_bytes(data: &[u8]) -> Result<String, JsValue> {
    let doc = parse_doc(data)?;
    serde_json::to_string(&doc).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Extract plain text from an HWP/HWPX document.
#[wasm_bindgen]
pub fn extract_text(data: &[u8]) -> Result<String, JsValue> {
    let doc = parse_doc(data)?;
    let mut text = String::new();
    for section in &doc.sections {
        for para in &section.paragraphs {
            if !para.text.is_empty() {
                text.push_str(&para.text);
                text.push('\n');
            }
        }
    }
    Ok(text)
}

/// Get document metadata as JSON.
#[wasm_bindgen]
pub fn get_metadata(data: &[u8]) -> Result<String, JsValue> {
    let doc = parse_doc(data)?;
    serde_json::to_string(&doc.meta).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Generate table of contents as JSON.
#[wasm_bindgen]
pub fn generate_toc(data: &[u8]) -> Result<String, JsValue> {
    let doc = parse_doc(data)?;
    let toc = crate::toc::generate_toc(&doc);
    serde_json::to_string(&toc).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Get document statistics as JSON.
#[wasm_bindgen]
pub fn get_stats(data: &[u8]) -> Result<String, JsValue> {
    let doc = parse_doc(data)?;
    let stats = crate::stats::compute_stats(&doc);
    serde_json::to_string(&stats).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Parse an HWP/HWPX document and return an EditorDoc JSON string.
///
/// This is the format used by the HWP editor UI.
#[wasm_bindgen]
pub fn parse_hwp_to_editor_doc(data: &[u8], title: &str) -> Result<String, JsValue> {
    let doc = parse_doc(data)?;
    let editor_doc = crate::editor_doc::hwp_doc_to_editor_doc(&doc, title);
    serde_json::to_string(&editor_doc).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Convert an HWP/HWPX document to HWPX format and return the ZIP bytes.
#[wasm_bindgen]
pub fn export_hwpx(data: &[u8]) -> Result<Vec<u8>, JsValue> {
    let doc = parse_doc(data)?;
    let mut buf = std::io::Cursor::new(Vec::new());
    crate::hwpx_writer::write_hwpx(&doc, &mut buf)
        .map_err(|e| JsValue::from_str(&e.to_string()))?;
    Ok(buf.into_inner())
}
