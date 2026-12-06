//! PDF export for HWP documents using `printpdf`.

use crate::model::{Control, HwpDocument, Paragraph};
use printpdf::*;
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

const A4_W: f32 = 210.0; // mm
const A4_H: f32 = 297.0;
const MARGIN: f32 = 20.0;
const LINE_HEIGHT_FACTOR: f32 = 1.6;

struct PdfState {
    doc: PdfDocumentReference,
    font: IndirectFontRef,
    page_idx: PdfPageIndex,
    layer: PdfLayerReference,
    y: f32, // current y position (mm from bottom)
}

impl PdfState {
    fn new_page(&mut self) {
        let (page_idx, layer_idx) =
            self.doc.add_page(Mm(A4_W), Mm(A4_H), "Page");
        self.page_idx = page_idx;
        self.layer = self.doc.get_page(page_idx).get_layer(layer_idx);
        self.y = A4_H - MARGIN;
    }

    fn check_page(&mut self, needed: f32) {
        if self.y - needed < MARGIN {
            self.new_page();
        }
    }

    fn write_text(&mut self, text: &str, font_size: f32, bold: bool) {
        let line_h = font_size * LINE_HEIGHT_FACTOR / 2.8; // approx mm per line
        let max_width = A4_W - 2.0 * MARGIN;
        // Rough chars per line (Korean chars ~= 2x width of Latin)
        let chars_per_line = (max_width / (font_size * 0.35)).max(10.0) as usize;

        let lines = wrap_text(text, chars_per_line);

        for line in &lines {
            self.check_page(line_h);
            self.layer.use_text(line.as_str(), font_size, Mm(MARGIN), Mm(self.y), &self.font);
            self.y -= line_h;
        }
    }

    fn write_break(&mut self, lines: f32) {
        let h = 10.0 * LINE_HEIGHT_FACTOR / 2.8 * lines;
        self.y -= h;
    }
}

/// Simple word-wrap for mixed Korean/Latin text.
fn wrap_text(text: &str, max_chars: usize) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }

    let mut lines = Vec::new();
    let mut current = String::new();
    let mut char_count = 0;

    for ch in text.chars() {
        // CJK characters count as ~2 width units
        let w = if ch > '\u{2E80}' { 2 } else { 1 };
        if char_count + w > max_chars && !current.is_empty() {
            lines.push(std::mem::take(&mut current));
            char_count = 0;
        }
        current.push(ch);
        char_count += w;
    }

    if !current.is_empty() {
        lines.push(current);
    }

    lines
}

/// Export an HWP document to a PDF file.
pub fn write_pdf(
    hwp: &HwpDocument,
    output: impl AsRef<Path>,
    font_dir: Option<&Path>,
    _font_name: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    let font_path = resolve_font(font_dir)?;

    let (doc, page_idx, layer_idx) =
        PdfDocument::new("HWP Document", Mm(A4_W), Mm(A4_H), "Page 1");

    let font_bytes = std::fs::read(&font_path)?;
    let font = doc.add_external_font(&*font_bytes)?;

    let layer = doc.get_page(page_idx).get_layer(layer_idx);

    let mut state = PdfState {
        doc,
        font,
        page_idx,
        layer,
        y: A4_H - MARGIN,
    };

    for section in &hwp.sections {
        for para in &section.paragraphs {
            render_paragraph(&mut state, para, &hwp.doc_info);
        }
    }

    let file = File::create(output.as_ref())?;
    state.doc.save(&mut BufWriter::new(file))?;
    Ok(())
}

fn render_paragraph(state: &mut PdfState, para: &Paragraph, doc_info: &crate::model::DocInfo) {
    // Handle controls
    for ctrl in &para.controls {
        match ctrl {
            Control::Table(table) => {
                render_table(state, table);
                return;
            }
            Control::Picture(_) => {
                state.write_text("[Image]", 9.0, false);
                return;
            }
            Control::Equation(eq) => {
                state.write_text(&format!("[Equation: {}]", eq.script), 9.0, false);
                return;
            }
            Control::PageBreak => {
                state.new_page();
                return;
            }
            _ => {}
        }
    }

    let text = &para.text;
    if text.trim().is_empty() {
        state.write_break(0.5);
        return;
    }

    // Get font size from first char run
    let mut font_size = 10.0f32;
    let mut bold = false;
    if let Some(cr) = para.char_runs.first() {
        if let Some(cs) = doc_info.char_shapes.get(cr.char_shape_id as usize) {
            let sz = cs.height as f32 / 100.0;
            if sz >= 6.0 && sz <= 72.0 {
                font_size = sz;
            }
            bold = cs.bold;
        }
    }

    state.write_text(text, font_size, bold);
}

fn render_table(state: &mut PdfState, table: &crate::model::table::Table) {
    if table.cells.is_empty() || table.cols == 0 {
        return;
    }

    // Build grid text
    let mut grid: Vec<Vec<String>> =
        vec![vec![String::new(); table.cols as usize]; table.rows as usize];

    for cell in &table.cells {
        let r = cell.row_addr as usize;
        let c = cell.col_addr as usize;
        if r < grid.len() && c < grid[0].len() {
            grid[r][c] = cell
                .paragraphs
                .iter()
                .map(|p| p.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
        }
    }

    let col_w = (A4_W - 2.0 * MARGIN) / table.cols as f32;
    let row_h = 5.0; // mm per row

    // Check if table fits
    let table_h = grid.len() as f32 * row_h + 2.0;
    state.check_page(table_h);

    // Draw table borders and text
    let start_y = state.y;
    let font_size = 8.0;

    for (ri, row) in grid.iter().enumerate() {
        let cell_y = start_y - (ri as f32 * row_h);

        // Draw row border
        let points = vec![
            (Point::new(Mm(MARGIN), Mm(cell_y)), false),
            (Point::new(Mm(A4_W - MARGIN), Mm(cell_y)), false),
        ];
        let line = Line {
            points,
            is_closed: false,
        };
        state.layer.add_line(line);

        for (ci, cell_text) in row.iter().enumerate() {
            let cell_x = MARGIN + ci as f32 * col_w;

            // Cell text
            if !cell_text.is_empty() {
                let truncated: String = cell_text.chars().take(20).collect();
                state.layer.use_text(
                    &truncated,
                    font_size,
                    Mm(cell_x + 1.0),
                    Mm(cell_y - row_h + 1.5),
                    &state.font,
                );
            }

            // Vertical border
            let vline = Line {
                points: vec![
                    (Point::new(Mm(cell_x), Mm(start_y)), false),
                    (Point::new(Mm(cell_x), Mm(start_y - grid.len() as f32 * row_h)), false),
                ],
                is_closed: false,
            };
            state.layer.add_line(vline);
        }
    }

    // Bottom and right borders
    let bottom_y = start_y - grid.len() as f32 * row_h;
    state.layer.add_line(Line {
        points: vec![
            (Point::new(Mm(MARGIN), Mm(bottom_y)), false),
            (Point::new(Mm(A4_W - MARGIN), Mm(bottom_y)), false),
        ],
        is_closed: false,
    });
    state.layer.add_line(Line {
        points: vec![
            (Point::new(Mm(A4_W - MARGIN), Mm(start_y)), false),
            (Point::new(Mm(A4_W - MARGIN), Mm(bottom_y)), false),
        ],
        is_closed: false,
    });

    state.y = bottom_y - 2.0;

    // Caption
    let caption: String = table
        .caption
        .iter()
        .map(|p| p.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    if !caption.trim().is_empty() {
        state.write_text(&caption, 9.0, false);
    }
}

// ── Font resolution ──

fn resolve_font(font_dir: Option<&Path>) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    if let Some(dir) = font_dir {
        // Look for any .ttf file in the directory
        for entry in std::fs::read_dir(dir)? {
            let p = entry?.path();
            if p.extension().map(|e| e == "ttf").unwrap_or(false) {
                return Ok(p);
            }
        }
        return Err(format!("No .ttf font found in {}", dir.display()).into());
    }

    // System font candidates
    let candidates = [
        "/Library/Fonts/NotoSansKR-Regular.ttf",
        "/Library/Fonts/AppleGothic.ttf",
        "/System/Library/Fonts/AppleSDGothicNeo.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
    ];
    for path in &candidates {
        if Path::new(path).exists() {
            return Ok(std::path::PathBuf::from(path));
        }
    }

    // Try cache
    let cache = font_cache_dir();
    let cached = cache.join("NotoSansKR-Regular.ttf");
    if cached.exists() {
        return Ok(cached);
    }

    // Auto-download
    eprintln!("Korean font not found. Downloading NotoSansKR...");
    download_noto_sans_kr(&cache)?;
    eprintln!("Font cached at {}", cache.display());
    Ok(cached)
}

fn font_cache_dir() -> std::path::PathBuf {
    let base = dirs_cache().unwrap_or_else(|| std::env::temp_dir());
    let dir = base.join("hwp-rs").join("fonts");
    std::fs::create_dir_all(&dir).ok();
    dir
}

fn dirs_cache() -> Option<std::path::PathBuf> {
    if let Ok(v) = std::env::var("XDG_CACHE_HOME") {
        return Some(std::path::PathBuf::from(v));
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            return Some(std::path::PathBuf::from(home).join("Library/Caches"));
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(home) = std::env::var("HOME") {
            return Some(std::path::PathBuf::from(home).join(".cache"));
        }
    }
    None
}

fn download_noto_sans_kr(dest: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let url = "https://github.com/google/fonts/raw/main/ofl/notosanskr/NotoSansKR%5Bwght%5D.ttf";
    let regular = dest.join("NotoSansKR-Regular.ttf");
    if !regular.exists() {
        eprintln!("  Downloading NotoSansKR-Regular.ttf...");
        let data = curl_get(url)?;
        std::fs::write(&regular, &data)?;
    }
    Ok(())
}

fn curl_get(url: &str) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let output = std::process::Command::new("curl")
        .args(["-fsSL", "--max-time", "30", "-o", "-", url])
        .output()?;
    if !output.status.success() {
        return Err(format!("curl failed: {}", String::from_utf8_lossy(&output.stderr)).into());
    }
    Ok(output.stdout)
}
