/**
 * @coreonai/hwp-rs — WASM-powered HWP/HWPX parser for JavaScript/TypeScript
 *
 * Parse Hancom Office documents (.hwp, .hwpx) in the browser or Node.js.
 */

/** Document metadata. */
export interface HwpMetadata {
  title: string;
  author: string;
  date: string;
  description: string;
  keywords: string[];
}

/** Table of contents entry. */
export interface TocEntry {
  level: number;
  text: string;
  section: number;
  paragraph: number;
}

/** Document statistics. */
export interface DocumentStats {
  sections: number;
  paragraphs: number;
  characters: number;
  words: number;
  tables: number;
  images: number;
  equations: number;
  footnotes: number;
}

/** A parsed HWP paragraph. */
export interface Paragraph {
  text: string;
  controls: unknown[];
  char_runs: unknown[];
  style_id: number;
  para_shape_id: number;
}

/** A parsed HWP section. */
export interface Section {
  paragraphs: Paragraph[];
  sec_def: unknown;
  header: Paragraph[];
  footer: Paragraph[];
}

/** Full parsed HWP document. */
export interface HwpDocument {
  header: unknown;
  doc_info: unknown;
  sections: Section[];
  meta: HwpMetadata;
  bin_data: unknown[];
}

/**
 * Initialize the WASM module. Must be called before any other function.
 *
 * @example
 * ```ts
 * import init, { parseHwp, extractText } from '@coreonai/hwp-rs';
 * await init();
 *
 * const response = await fetch('document.hwp');
 * const bytes = new Uint8Array(await response.arrayBuffer());
 * const doc = parseHwp(bytes);
 * console.log(doc.sections[0].paragraphs[0].text);
 * ```
 */
export default function init(): Promise<void>;

/** Parse an HWP/HWPX file and return the full document structure. */
export function parseHwp(data: Uint8Array): HwpDocument;

/** Extract plain text from an HWP/HWPX file. */
export function extractText(data: Uint8Array): string;

/** Get document metadata. */
export function getMetadata(data: Uint8Array): HwpMetadata;

/** Generate table of contents. */
export function generateToc(data: Uint8Array): TocEntry[];

/** Get document statistics. */
export function getStats(data: Uint8Array): DocumentStats;

/** Parse to EditorDoc format (for editor UI). */
export function parseToEditorDoc(data: Uint8Array, title: string): unknown;
