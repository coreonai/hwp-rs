//! WebAssembly bindings for hwp-rs.
//!
//! Provides JavaScript-callable functions to parse HWP/HWPX documents
//! from byte arrays and return JSON.

use wasm_bindgen::prelude::*;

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
    let cursor = std::io::Cursor::new(data);

    // Detect format by magic bytes
    let doc = if data.len() >= 4 && &data[..4] == b"PK\x03\x04" {
        crate::parse_hwpx(cursor)
    } else {
        crate::parse_hwp5(cursor)
    };

    match doc {
        Ok(d) => serde_json::to_string(&d).map_err(|e| JsValue::from_str(&e.to_string())),
        Err(e) => Err(JsValue::from_str(&e.to_string())),
    }
}

/// Parse an HWP/HWPX document and return an EditorDoc JSON string.
///
/// This is the format used by the HWP editor UI.
#[wasm_bindgen]
pub fn parse_hwp_to_editor_doc(data: &[u8], title: &str) -> Result<String, JsValue> {
    let cursor = std::io::Cursor::new(data);

    let doc = if data.len() >= 4 && &data[..4] == b"PK\x03\x04" {
        crate::parse_hwpx(cursor)
    } else {
        crate::parse_hwp5(cursor)
    };

    match doc {
        Ok(d) => {
            let editor_doc = crate::editor_doc::hwp_doc_to_editor_doc(&d, title);
            serde_json::to_string(&editor_doc).map_err(|e| JsValue::from_str(&e.to_string()))
        }
        Err(e) => Err(JsValue::from_str(&e.to_string())),
    }
}
