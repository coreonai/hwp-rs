/**
 * @coreonai/hwp-rs — WASM-powered HWP/HWPX parser
 *
 * High-level wrapper around the raw WASM bindings.
 */

import wasmInit, {
  parse_hwp_bytes,
  extract_text,
  get_metadata,
  generate_toc,
  get_stats,
  parse_hwp_to_editor_doc,
} from './hwp_rs.js';

let initialized = false;

/** Initialize the WASM module. Must be called once before other functions. */
export default async function init(input) {
  if (!initialized) {
    await wasmInit(input);
    initialized = true;
  }
}

/** Parse an HWP/HWPX file and return the full document structure. */
export function parseHwp(data) {
  return JSON.parse(parse_hwp_bytes(data));
}

/** Extract plain text from an HWP/HWPX file. */
export function extractText(data) {
  return extract_text(data);
}

/** Get document metadata. */
export function getMetadata(data) {
  return JSON.parse(get_metadata(data));
}

/** Generate table of contents. */
export function generateToc(data) {
  return JSON.parse(generate_toc(data));
}

/** Get document statistics. */
export function getStats(data) {
  return JSON.parse(get_stats(data));
}

/** Parse to EditorDoc format (for editor UI). */
export function parseToEditorDoc(data, title) {
  return JSON.parse(parse_hwp_to_editor_doc(data, title));
}
