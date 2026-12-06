# hwp-rs

[![Crates.io](https://img.shields.io/crates/v/hwp-rs.svg)](https://crates.io/crates/hwp-rs)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

Rust parser for Hancom Office HWP5 (`.hwp`) and HWPX (`.hwpx`) documents.

Parses both the legacy OLE2-based binary format and the modern ZIP/XML-based format into a unified `HwpDocument` model.

## Features

- **HWP5 Binary** (`.hwp`): OLE2/CFB container, deflate decompression, record bitfield decoding
- **HWPX XML** (`.hwpx`): ZIP + OPF manifest, namespaced HWPML XML parsing
- **Unified Model**: Both formats map to the same `HwpDocument` struct
- **HWPX Writer**: Save back to HWPX format with full round-trip support
- **PDF Export**: Convert HWP documents to PDF with images, tables, shapes, footnotes, multi-column layout (`pdf` feature)
- **DOCX Export**: Convert to Word format with images, tables, hyperlinks (`docx` feature)
- **Encrypted Documents**: Password-based decryption of HWP5 files
- **Document Metadata**: Title, author, subject, keywords from OLE Property Set
- **Table of Contents**: Auto-generate TOC from heading styles and font sizes
- **Header/Footer**: Parse and render document headers and footers
- **Hyperlinks**: Inline hyperlink rendering in PDF and DOCX
- **WebAssembly**: Parse HWP files directly in the browser (`wasm` feature)
- **Web Editor**: Built-in browser editor with AI assistant (`editor` feature)

## Installation

```toml
[dependencies]
hwp-rs = "0.2"
```

Library-only (no editor/server dependencies):
```toml
[dependencies]
hwp-rs = { version = "0.2", default-features = false }
```

With DOCX export:
```toml
[dependencies]
hwp-rs = { version = "0.2", features = ["docx"] }
```

## Quick Start

```rust
use hwp_rs::parse;

let doc = parse("document.hwp")?;

for section in &doc.sections {
    for para in &section.paragraphs {
        println!("{}", para.text);
    }
}
```

### Parse from bytes

```rust
use hwp_rs::parse_bytes;

let data = std::fs::read("document.hwp")?;
let doc = parse_bytes(&data)?;
```

### Save as HWPX

```rust
let file = std::fs::File::create("output.hwpx")?;
hwp_rs::hwpx_writer::write_hwpx(&doc, file)?;
```

### Export to PDF

```rust
hwp_rs::pdf_writer::write_pdf(&doc, "output.pdf", None, None)?;
```

## CLI Tools

### `json_dump` — Dump document as JSON

```bash
cargo run --bin json_dump -- document.hwp
cargo run --bin json_dump -- document.hwpx
```

### `hwp2pdf` — Convert HWP to PDF

```bash
cargo run --bin hwp2pdf -- document.hwp
cargo run --bin hwp2pdf -- document.hwp output.pdf --font-dir /path/to/fonts --font-name NotoSansKR
```

### `hwp2docx` — Convert HWP to DOCX

```bash
cargo run --features docx --bin hwp2docx -- document.hwp output.docx
```

### `hwp_info` — Display document metadata and structure

```bash
cargo run --bin hwp_info -- document.hwp
```

### `hwp_grep` — Search text in HWP/HWPX files

```bash
cargo run --bin hwp_grep -- "search term" *.hwp
```

### `hwp2text` — Extract plain text

```bash
cargo run --bin hwp2text -- document.hwp
```

### `hwp_edit` — Browser-based editor

```bash
ANTHROPIC_API_KEY=sk-ant-... cargo run --bin hwp_edit -- document.hwp
```

Opens a browser editor with:
- Rich text editing (bold, italic, underline, font size, alignment)
- Table viewing and cell editing
- Image paste and drag-and-drop
- Save to HWPX format
- PDF export
- AI assistant (Claude API) for report generation, data aggregation, market research

## WebAssembly

Build for the browser:

```bash
wasm-pack build --target web --no-default-features --features wasm
```

Use in JavaScript:

```javascript
import init, { parse_hwp_bytes } from './pkg/hwp_rs.js';
await init();

const buf = await file.arrayBuffer();
const json = parse_hwp_bytes(new Uint8Array(buf));
const doc = JSON.parse(json);
```

See `examples/wasm_demo.html` for a complete demo.

## Document Model

```
HwpDocument
+-- header: FileHeader        (version, compression/encryption flags)
+-- doc_info: DocInfo
|   +-- char_shapes[]         (font, size, color, bold, italic, underline, ...)
|   +-- para_shapes[]         (alignment, spacing, margins, indent, ...)
|   +-- fonts[7][]            (per script: Korean, English, Hanja, Japanese, Other, Symbol, User)
|   +-- styles[]              (named styles referencing char/para shapes)
|   +-- border_fills[]
|   +-- bin_data_defs[]
+-- sections[]
|   +-- sec_def               (page dimensions, margins, columns)
|   +-- paragraphs[]
|       +-- text: String
|       +-- char_runs[]       (position -> char_shape_id mapping)
|       +-- para_shape_id
|       +-- style_id
|       +-- controls[]        (Table, Picture, Equation, Field, Bookmark, FootnoteEndnote, ...)
+-- bin_data[]                (embedded images, OLE objects)
+-- meta: DocumentMeta        (title, author, subject, keywords, description)
```

## Supported Formats

### HWP5 Binary (`.hwp`)

- OLE2/Compound File Binary container (via `cfb` crate)
- Raw deflate decompression (wbits=-15) with CRC32 trailer verification
- Record header bitfield decoding (tag/level/size, extended size)
- DocInfo stream: font faces (7 script types), char shapes, para shapes, styles, border fills
- BodyText sections: paragraphs, UTF-16LE text, char shape runs, tables/cells with captions, inline controls
- BinData extraction (embedded images)

### HWPX XML (`.hwpx`)

- ZIP container with OPF manifest resolution
- Namespaced HWPML XML parsing (`hp:p`, `hp:t`, `hp:tbl`, `hs:sec`, ...)
- Section/paragraph/table/cell/caption extraction
- BinData extraction from ZIP entries

## Limitations

- Encrypted documents require the correct password (password-based decryption supported)
- Distributed/DRM documents are not supported
- Complex drawing shapes (OLE, connectors) are rendered as placeholders
- PDF export requires a Korean TrueType font for CJK text display

## License

MIT
