//! PDF export for HWP documents using `printpdf`.

use crate::model::{Control, HwpDocument, Paragraph};
use printpdf::image_crate;
use printpdf::*;
use printpdf::path::{PaintMode, WindingOrder};
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

const LINE_HEIGHT_FACTOR: f32 = 1.6;

/// Text styling attributes for PDF rendering.
#[derive(Default)]
struct TextStyle {
    bold: bool,
    underline: bool,
    underline_color: u32,
    strikeout: bool,
    color: u32,
    align: crate::model::parashape::Alignment,
    /// Left margin in mm (from ParaShape).
    margin_left: f32,
    /// Right margin in mm (from ParaShape).
    margin_right: f32,
    /// First-line indent in mm (positive = indent, negative = hanging).
    indent: f32,
}
/// HWP unit = 1/7200 inch.  1 inch = 25.4 mm → 1 HWP unit = 25.4/7200 mm.
const HWP_TO_MM: f32 = 25.4 / 7200.0;

/// Page geometry derived from SecDef / PageDef.
#[derive(Clone)]
struct PageGeom {
    width: f32,  // mm
    height: f32, // mm
    margin_left: f32,
    margin_right: f32,
    margin_top: f32,
    margin_bottom: f32,
}

impl PageGeom {
    fn from_page_def(pd: &crate::model::PageDef) -> Self {
        Self {
            width: pd.width as f32 * HWP_TO_MM,
            height: pd.height as f32 * HWP_TO_MM,
            margin_left: pd.margin_left as f32 * HWP_TO_MM,
            margin_right: pd.margin_right as f32 * HWP_TO_MM,
            margin_top: pd.margin_top as f32 * HWP_TO_MM,
            margin_bottom: pd.margin_bottom as f32 * HWP_TO_MM,
        }
    }

    fn content_width(&self) -> f32 {
        self.width - self.margin_left - self.margin_right
    }
}

impl Default for PageGeom {
    fn default() -> Self {
        Self {
            width: 210.0,
            height: 297.0,
            margin_left: 30.0,
            margin_right: 30.0,
            margin_top: 20.0,
            margin_bottom: 15.0,
        }
    }
}

struct PdfState {
    doc: PdfDocumentReference,
    font: IndirectFontRef,
    page_idx: PdfPageIndex,
    layer: PdfLayerReference,
    y: f32, // current y position (mm from bottom)
    geom: PageGeom,
    page_number: u32,
    /// Starting page number for the current section.
    page_start_number: u32,
    /// Total page count (set after first pass or estimated).
    total_pages: u32,
    /// Footnotes collected on current page, rendered before page break.
    footnotes: Vec<(u16, String)>,
    /// Endnotes collected across all pages, rendered at the end.
    endnotes: Vec<(u16, String)>,
    /// Header text for current section.
    header_text: String,
    /// Footer text for current section.
    footer_text: String,
    /// Multi-column layout state.
    num_columns: u16,
    column_spacing: f32, // mm
    current_column: u16, // 0-based
    /// Bookmarks: (level, name, page_index) collected during rendering.
    bookmarks: Vec<(u8, String, PdfPageIndex)>,
}

impl PdfState {
    fn new_page(&mut self) {
        self.page_number += 1;
        self.current_column = 0;
        let (page_idx, layer_idx) = self
            .doc
            .add_page(Mm(self.geom.width), Mm(self.geom.height), "Page");
        self.page_idx = page_idx;
        self.layer = self.doc.get_page(page_idx).get_layer(layer_idx);
        self.y = self.geom.height - self.geom.margin_top;
        self.render_header_footer();
    }

    /// Width of a single column (content_width divided by columns).
    fn column_width(&self) -> f32 {
        if self.num_columns <= 1 {
            return self.geom.content_width();
        }
        let total_spacing = self.column_spacing * (self.num_columns - 1) as f32;
        (self.geom.content_width() - total_spacing) / self.num_columns as f32
    }

    /// Left X offset for the current column.
    fn column_left(&self) -> f32 {
        if self.num_columns <= 1 {
            return self.geom.margin_left;
        }
        let col_w = self.column_width();
        self.geom.margin_left + self.current_column as f32 * (col_w + self.column_spacing)
    }

    /// Advance to the next column, or new page if at last column.
    fn next_column(&mut self) {
        if self.num_columns > 1 && self.current_column + 1 < self.num_columns {
            self.current_column += 1;
            self.y = self.geom.height - self.geom.margin_top;
        } else {
            self.flush_footnotes();
            self.render_page_number();
            self.new_page();
        }
    }

    fn render_header_footer(&self) {
        let hdr_y = self.geom.height - self.geom.margin_top / 2.0;
        if !self.header_text.is_empty() {
            let cx = self.geom.width / 2.0;
            let approx_w = self.header_text.len() as f32 * 1.8;
            self.layer.use_text(
                &self.header_text,
                8.0,
                Mm(cx - approx_w / 2.0),
                Mm(hdr_y),
                &self.font,
            );
        }
        if !self.footer_text.is_empty() {
            let cx = self.geom.width / 2.0;
            let approx_w = self.footer_text.len() as f32 * 1.8;
            let ftr_y = self.geom.margin_bottom / 2.0 + 4.0;
            self.layer.use_text(
                &self.footer_text,
                8.0,
                Mm(cx - approx_w / 2.0),
                Mm(ftr_y),
                &self.font,
            );
        }
    }

    fn check_page(&mut self, needed: f32) {
        let fn_space = self.footnote_block_height();
        if self.y - needed < self.geom.margin_bottom + fn_space + 8.0 {
            self.next_column();
        }
    }

    fn footnote_block_height(&self) -> f32 {
        if self.footnotes.is_empty() {
            return 0.0;
        }
        // 2mm gap + 0.5mm line + 1.5mm gap + N*4mm per note
        4.0 + self.footnotes.len() as f32 * 4.0
    }

    fn flush_footnotes(&mut self) {
        if self.footnotes.is_empty() {
            return;
        }
        // Draw separator line (1/3 of content width)
        let sep_y = self.y - 2.0;
        let left = self.column_left();
        let sep_width = self.column_width() / 3.0;
        self.layer.add_line(Line {
            points: vec![
                (Point::new(Mm(left), Mm(sep_y)), false),
                (Point::new(Mm(left + sep_width), Mm(sep_y)), false),
            ],
            is_closed: false,
        });
        self.y = sep_y - 2.0;

        let notes = std::mem::take(&mut self.footnotes);
        let indent = 4.0; // hanging indent for multi-line
        for (num, text) in &notes {
            // Superscript-style number + text
            let num_str = format!("{})", num);
            self.layer.use_text(
                &num_str,
                6.0,
                Mm(left),
                Mm(self.y + 0.5), // slightly raised
                &self.font,
            );
            self.layer.use_text(
                text,
                7.5,
                Mm(left + indent),
                Mm(self.y),
                &self.font,
            );
            self.y -= 4.0;
        }
    }

    fn render_page_number(&self) {
        let num_str = format!("- {} -", self.page_number);
        let cx = self.geom.width / 2.0;
        // Approximate text width for centering
        let approx_w = num_str.len() as f32 * 2.0;
        self.layer.use_text(
            &num_str,
            8.0,
            Mm(cx - approx_w / 2.0),
            Mm(self.geom.margin_bottom / 2.0),
            &self.font,
        );
    }

    fn write_text(&mut self, text: &str, font_size: f32, bold: bool) {
        self.write_styled_text(text, font_size, &TextStyle { bold, ..Default::default() });
    }

    fn write_styled_text(&mut self, text: &str, font_size: f32, style: &TextStyle) {
        let line_h = font_size * LINE_HEIGHT_FACTOR / 2.8;
        let avail_width = self.column_width() - style.margin_left - style.margin_right;
        let chars_per_line = (avail_width / (font_size * 0.35)).max(10.0) as usize;

        let lines = wrap_text(text, chars_per_line);

        // Set text color
        if style.color != 0x000000 {
            let r = ((style.color >> 16) & 0xFF) as f32 / 255.0;
            let g = ((style.color >> 8) & 0xFF) as f32 / 255.0;
            let b = (style.color & 0xFF) as f32 / 255.0;
            self.layer.set_fill_color(Color::Rgb(Rgb::new(r, g, b, None)));
        }

        for (line_idx, line) in lines.iter().enumerate() {
            self.check_page(line_h);
            let col_left = self.column_left() + style.margin_left;
            let col_w = avail_width;
            // First-line indent (only on first line)
            let extra_indent = if line_idx == 0 { style.indent } else { 0.0 };
            // Approximate text width
            let text_w = line.chars().count() as f32 * font_size * 0.35;
            let x = match style.align {
                crate::model::parashape::Alignment::Center => {
                    col_left + (col_w - text_w).max(0.0) / 2.0
                }
                crate::model::parashape::Alignment::Right => {
                    col_left + (col_w - text_w - style.margin_right).max(0.0)
                }
                _ => col_left + extra_indent, // Left, Justify, Distribute
            };
            self.layer
                .use_text(line.as_str(), font_size, Mm(x), Mm(self.y), &self.font);
            // Simulate bold by drawing text again with slight offset
            if style.bold {
                self.layer.use_text(
                    line.as_str(),
                    font_size,
                    Mm(x + 0.1),
                    Mm(self.y),
                    &self.font,
                );
            }
            // Underline: draw line below text
            if style.underline {
                let text_w = line.chars().count() as f32 * font_size * 0.35;
                let ul_y = self.y - line_h * 0.15;
                let ul_color = if style.underline_color != 0 {
                    let r = ((style.underline_color >> 16) & 0xFF) as f32 / 255.0;
                    let g = ((style.underline_color >> 8) & 0xFF) as f32 / 255.0;
                    let b = (style.underline_color & 0xFF) as f32 / 255.0;
                    Color::Rgb(Rgb::new(r, g, b, None))
                } else if style.color != 0x000000 {
                    let r = ((style.color >> 16) & 0xFF) as f32 / 255.0;
                    let g = ((style.color >> 8) & 0xFF) as f32 / 255.0;
                    let b = (style.color & 0xFF) as f32 / 255.0;
                    Color::Rgb(Rgb::new(r, g, b, None))
                } else {
                    Color::Rgb(Rgb::new(0.0, 0.0, 0.0, None))
                };
                self.layer.set_outline_color(ul_color);
                self.layer.set_outline_thickness(0.2);
                self.layer.add_line(Line {
                    points: vec![
                        (Point::new(Mm(x), Mm(ul_y)), false),
                        (Point::new(Mm(x + text_w), Mm(ul_y)), false),
                    ],
                    is_closed: false,
                });
                self.layer.set_outline_color(Color::Rgb(Rgb::new(0.0, 0.0, 0.0, None)));
                self.layer.set_outline_thickness(0.1);
            }
            // Strikethrough: draw line through middle of text
            if style.strikeout {
                let text_w = line.chars().count() as f32 * font_size * 0.35;
                let st_y = self.y + line_h * 0.25;
                self.layer.set_outline_thickness(0.2);
                self.layer.add_line(Line {
                    points: vec![
                        (Point::new(Mm(x), Mm(st_y)), false),
                        (Point::new(Mm(x + text_w), Mm(st_y)), false),
                    ],
                    is_closed: false,
                });
                self.layer.set_outline_thickness(0.1);
            }
            self.y -= line_h;
        }

        // Reset fill color to black
        if style.color != 0x000000 {
            self.layer.set_fill_color(Color::Rgb(Rgb::new(0.0, 0.0, 0.0, None)));
        }
    }

    fn write_break(&mut self, lines: f32) {
        let h = 10.0 * LINE_HEIGHT_FACTOR / 2.8 * lines;
        self.y -= h;
    }
}

/// Simple word-wrap for mixed Korean/Latin text.
fn to_circle_num(n: u16) -> char {
    if (1..=20).contains(&n) {
        char::from_u32(0x2460 + (n - 1) as u32).unwrap_or('?')
    } else {
        '?'
    }
}

fn to_roman(n: u16) -> String {
    let values = [(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"),
                  (100, "C"), (90, "XC"), (50, "L"), (40, "XL"),
                  (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")];
    let mut result = String::new();
    let mut remaining = n as u32;
    for (val, sym) in &values {
        while remaining >= *val {
            result.push_str(sym);
            remaining -= val;
        }
    }
    result
}

fn to_alpha_upper(n: u16) -> char {
    if (1..=26).contains(&n) { (b'A' + (n - 1) as u8) as char } else { '?' }
}

fn to_alpha_lower(n: u16) -> char {
    if (1..=26).contains(&n) { (b'a' + (n - 1) as u8) as char } else { '?' }
}

fn wrap_text(text: &str, max_chars: usize) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }

    let mut lines = Vec::new();
    let mut current = String::new();
    let mut char_count = 0;

    for ch in text.chars() {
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

    // Determine page geometry from first section
    let geom = hwp
        .sections
        .first()
        .map(|s| PageGeom::from_page_def(&s.sec_def.page_def))
        .unwrap_or_default();

    let (doc, page_idx, layer_idx) =
        PdfDocument::new("HWP Document", Mm(geom.width), Mm(geom.height), "Page 1");

    let font_bytes = std::fs::read(&font_path)?;
    let font = doc.add_external_font(&*font_bytes)?;

    let layer = doc.get_page(page_idx).get_layer(layer_idx);

    let mut state = PdfState {
        doc,
        font,
        page_idx,
        layer,
        y: geom.height - geom.margin_top,
        geom,
        page_number: 1,
        page_start_number: 1,
        total_pages: 0,
        footnotes: Vec::new(),
        endnotes: Vec::new(),
        header_text: String::new(),
        footer_text: String::new(),
        num_columns: 1,
        column_spacing: 0.0,
        current_column: 0,
        bookmarks: Vec::new(),
    };

    // Estimate total pages (rough: 1 page per 40 paragraphs)
    let total_paras: usize = hwp.sections.iter().map(|s| s.paragraphs.len()).sum();
    state.total_pages = (total_paras / 40).max(1) as u32;

    for section in &hwp.sections {
        // Apply section's page start number if set
        if section.sec_def.page_start_number > 0 {
            state.page_start_number = section.sec_def.page_start_number as u32;
            state.page_number = state.page_start_number;
        }

        // Set column layout for this section
        state.num_columns = section.sec_def.columns.max(1);
        state.column_spacing = section.sec_def.column_spacing as f32 * HWP_TO_MM;
        state.current_column = 0;

        // Set header/footer text for this section
        state.header_text = section
            .header
            .iter()
            .map(|p| p.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        state.footer_text = section
            .footer
            .iter()
            .map(|p| p.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        // Render header/footer on the first page
        state.render_header_footer();

        for para in &section.paragraphs {
            render_paragraph(&mut state, para, hwp);
        }
    }

    // Flush remaining footnotes and render endnotes
    state.flush_footnotes();

    if !state.endnotes.is_empty() {
        state.render_page_number();
        state.new_page();
        state.write_text("Endnotes", 12.0, true);
        state.write_break(0.5);
        let endnotes = std::mem::take(&mut state.endnotes);
        for (num, text) in &endnotes {
            state.write_text(&format!("{}. {}", num, text), 8.0, false);
        }
    }

    // Update total_pages with actual count and render page number on last page
    state.total_pages = state.page_number;
    state.render_page_number();

    // Add PDF bookmarks from collected headings
    let bookmarks = std::mem::take(&mut state.bookmarks);
    if !bookmarks.is_empty() {
        // Render a TOC page at the end
        state.render_page_number();
        state.new_page();
        let toc_page = state.page_idx;

        // Title
        state.write_text("목차 (Table of Contents)", 14.0, true);
        state.write_break(1.5);

        // Render each TOC entry with indentation by level
        for (level, name, _page) in &bookmarks {
            let indent = "  ".repeat((*level as usize).saturating_sub(1));
            let entry_size = match level {
                1 => 11.0,
                2 => 10.0,
                _ => 9.0,
            };
            let bold = *level <= 1;
            state.write_text(&format!("{}{}", indent, name), entry_size, bold);
        }

        // Add bookmark for the TOC page itself
        state.doc.add_bookmark("목차", toc_page);

        // Add bookmarks for each heading
        for (_level, name, page) in &bookmarks {
            state.doc.add_bookmark(name, *page);
        }
    }

    let file = File::create(output.as_ref())?;
    state.doc.save(&mut BufWriter::new(file))?;
    Ok(())
}

fn render_paragraph(state: &mut PdfState, para: &Paragraph, hwp: &HwpDocument) {
    for ctrl in &para.controls {
        match ctrl {
            Control::Table(table) => {
                render_table(state, table);
                return;
            }
            Control::Picture(shape) => {
                render_picture(state, shape, hwp);
                return;
            }
            Control::ShapeObject(shape) => {
                render_shape(state, shape);
                return;
            }
            Control::Equation(eq) => {
                state.write_text(&format!("[Equation: {}]", eq.script), 9.0, false);
                return;
            }
            Control::FootnoteEndnote(fn_en) => {
                // Inline superscript number
                let num_str = format!("[{}]", fn_en.number);
                state.layer.use_text(
                    &num_str,
                    7.0,
                    Mm(state.geom.margin_left),
                    Mm(state.y),
                    &state.font,
                );
                // Collect footnote text
                let text: String = fn_en
                    .paragraphs
                    .iter()
                    .map(|p| p.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                if fn_en.is_endnote {
                    state.endnotes.push((fn_en.number, text));
                } else {
                    state.footnotes.push((fn_en.number, text));
                }
            }
            Control::PageBreak => {
                state.flush_footnotes();
                state.render_page_number();
                state.new_page();
                return;
            }
            Control::Field(field) => {
                match field {
                    crate::model::control::Field::Hyperlink { url, text } => {
                        // Render hyperlink text in blue
                        let display = if text.is_empty() { url } else { text };
                        let line_h = 10.0 * LINE_HEIGHT_FACTOR / 2.8;
                        state.check_page(line_h);
                        let x = state.column_left();
                        // Blue color text
                        state.layer.use_text(
                            display,
                            10.0,
                            Mm(x),
                            Mm(state.y),
                            &state.font,
                        );
                        state.y -= line_h;
                    }
                    crate::model::control::Field::PageNumber => {
                        let num_str = format!("{}", state.page_number);
                        state.write_text(&num_str, 10.0, false);
                    }
                    crate::model::control::Field::PageCount => {
                        let count_str = format!("{}", state.total_pages.max(state.page_number));
                        state.write_text(&count_str, 10.0, false);
                    }
                    _ => {}
                }
            }
            Control::AutoNumber(an) => {
                // Render auto number inline (bullet/numbering)
                let label = match an.num_type {
                    0 => format!("{}. ", an.number),       // digit
                    1 => format!("{}. ", to_circle_num(an.number)), // circle number
                    2 => format!("{}. ", to_roman(an.number)),      // roman
                    3 => format!("{}. ", to_alpha_upper(an.number)), // A, B, C
                    4 => format!("{}. ", to_alpha_lower(an.number)), // a, b, c
                    _ => format!("{}. ", an.number),
                };
                state.write_text(&label, 10.0, false);
            }
            Control::Comment(comment) => {
                let text: String = comment
                    .paragraphs
                    .iter()
                    .map(|p| p.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                if !text.is_empty() || !comment.author.is_empty() {
                    let label = if comment.author.is_empty() {
                        format!("[Comment: {}]", text)
                    } else {
                        format!("[Comment ({}): {}]", comment.author, text)
                    };
                    state.write_styled_text(&label, 8.0, &TextStyle {
                        color: 0x888888,
                        ..Default::default()
                    });
                }
            }
            _ => {}
        }
    }

    let text = &para.text;
    if text.trim().is_empty() {
        state.write_break(0.5);
        return;
    }

    let mut font_size = 10.0f32;
    let mut style = TextStyle::default();
    // Get paragraph alignment from ParaShape
    if let Some(ps) = hwp.doc_info.para_shapes.get(para.para_shape_id as usize) {
        style.align = ps.align;
        style.margin_left = ps.margin_left as f32 * HWP_TO_MM;
        style.margin_right = ps.margin_right as f32 * HWP_TO_MM;
        style.indent = ps.indent as f32 * HWP_TO_MM;
    }
    if let Some(cr) = para.char_runs.first() {
        if let Some(cs) = hwp.doc_info.char_shapes.get(cr.char_shape_id as usize) {
            let sz = cs.height as f32 / 100.0;
            if (6.0..=72.0).contains(&sz) {
                font_size = sz;
            }
            style.bold = cs.bold;
            style.color = cs.text_color;
            style.underline = cs.underline != crate::model::charshape::UnderlineType::None;
            style.underline_color = cs.underline_color;
            style.strikeout = cs.strikeout != crate::model::charshape::StrikeoutType::None;
        }
    }

    // Track headings for PDF bookmarks with level
    if !text.trim().is_empty() {
        let heading_level = detect_heading_level_inline(para, hwp, font_size, style.bold);
        if let Some(level) = heading_level {
            state.bookmarks.push((level, text.trim().to_string(), state.page_idx));
        }
    }

    // Prepend bullet or numbering prefix based on ParaShape heading_type
    let mut display_text = text.to_string();
    if let Some(ps) = hwp.doc_info.para_shapes.get(para.para_shape_id as usize) {
        match ps.heading_type {
            2 => {
                // Numbered list — use numbering definition if available
                let level = ps.heading_level as usize;
                let prefix = if let Some(num_def) = hwp.doc_info.numberings.first() {
                    if let Some(nl) = num_def.levels.get(level) {
                        // number_type: 0=digit, 1=circle, 2=roman, 3=alpha
                        if !nl.format.is_empty() {
                            nl.format.clone()
                        } else {
                            format!("{}.", level + 1)
                        }
                    } else {
                        format!("{}.", level + 1)
                    }
                } else {
                    format!("{}.", level + 1)
                };
                display_text = format!("{} {}", prefix, text);
            }
            3 => {
                // Bullet list
                let bullet_char = hwp.doc_info.bullets.first()
                    .map(|b| b.char)
                    .unwrap_or('•');
                display_text = format!("{} {}", bullet_char, text);
            }
            _ => {}
        }
    }

    state.write_styled_text(&display_text, font_size, &style);
}

/// Detect heading level inline (for PDF bookmark tracking).
fn detect_heading_level_inline(
    para: &Paragraph,
    hwp: &HwpDocument,
    font_size: f32,
    is_bold: bool,
) -> Option<u8> {
    // 1. Check style name
    if let Some(style) = hwp.doc_info.styles.get(para.style_id as usize) {
        if let Some(level) = crate::toc::match_heading_style_pub(&style.name) {
            return Some(level);
        }
        if let Some(level) = crate::toc::match_heading_style_pub(&style.english_name) {
            return Some(level);
        }
    }
    // 2. Font size heuristic
    if is_bold && font_size >= 14.0 {
        if font_size >= 20.0 { return Some(1); }
        if font_size >= 16.0 { return Some(2); }
        return Some(3);
    }
    if font_size >= 20.0 {
        return Some(1);
    }
    None
}

fn render_shape(state: &mut PdfState, shape: &crate::model::shape::ShapeObject) {
    use crate::model::shape::ShapeObject;
    match shape {
        ShapeObject::Line { x0, y0, x1, y1 } => {
            let w = (*x1 - *x0).unsigned_abs() as f32 * HWP_TO_MM;
            let h = (*y1 - *y0).unsigned_abs() as f32 * HWP_TO_MM;
            let needed = h.max(2.0);
            state.check_page(needed);
            let left = state.geom.margin_left;
            let top = state.y;
            state.layer.add_line(Line {
                points: vec![
                    (Point::new(Mm(left), Mm(top)), false),
                    (Point::new(Mm(left + w), Mm(top - h)), false),
                ],
                is_closed: false,
            });
            state.y -= needed + 1.0;
        }
        ShapeObject::Rectangle {
            width, height, ..
        } => {
            let w = *width as f32 * HWP_TO_MM;
            let h = *height as f32 * HWP_TO_MM;
            let cw = state.geom.content_width();
            let (rw, rh) = if w > cw {
                let s = cw / w;
                (cw, h * s)
            } else {
                (w, h)
            };
            state.check_page(rh + 1.0);
            let left = state.geom.margin_left;
            let top = state.y;
            state.layer.add_line(Line {
                points: vec![
                    (Point::new(Mm(left), Mm(top)), false),
                    (Point::new(Mm(left + rw), Mm(top)), false),
                    (Point::new(Mm(left + rw), Mm(top - rh)), false),
                    (Point::new(Mm(left), Mm(top - rh)), false),
                ],
                is_closed: true,
            });
            state.y -= rh + 1.0;
        }
        ShapeObject::Ellipse {
            width, height, ..
        } => {
            // Approximate ellipse with polygon segments
            let w = *width as f32 * HWP_TO_MM;
            let h = *height as f32 * HWP_TO_MM;
            let cw = state.geom.content_width();
            let (rw, rh) = if w > cw {
                let s = cw / w;
                (cw, h * s)
            } else {
                (w, h)
            };
            state.check_page(rh + 1.0);
            let cx = state.geom.margin_left + rw / 2.0;
            let cy = state.y - rh / 2.0;
            let segments = 24;
            let points: Vec<(Point, bool)> = (0..segments)
                .map(|i| {
                    let angle = 2.0 * std::f32::consts::PI * i as f32 / segments as f32;
                    let px = cx + (rw / 2.0) * angle.cos();
                    let py = cy + (rh / 2.0) * angle.sin();
                    (Point::new(Mm(px), Mm(py)), false)
                })
                .collect();
            state.layer.add_line(Line {
                points,
                is_closed: true,
            });
            state.y -= rh + 1.0;
        }
        ShapeObject::Polygon { points } => {
            if points.is_empty() {
                return;
            }
            let min_y = points.iter().map(|(_, y)| *y).min().unwrap_or(0);
            let max_y = points.iter().map(|(_, y)| *y).max().unwrap_or(0);
            let min_x = points.iter().map(|(x, _)| *x).min().unwrap_or(0);
            let h = (max_y - min_y) as f32 * HWP_TO_MM;
            state.check_page(h + 1.0);
            let left = state.geom.margin_left;
            let top = state.y;
            let pdf_points: Vec<(Point, bool)> = points
                .iter()
                .map(|(x, y)| {
                    let px = left + (*x - min_x) as f32 * HWP_TO_MM;
                    let py = top - (*y - min_y) as f32 * HWP_TO_MM;
                    (Point::new(Mm(px), Mm(py)), false)
                })
                .collect();
            state.layer.add_line(Line {
                points: pdf_points,
                is_closed: true,
            });
            state.y -= h + 1.0;
        }
        ShapeObject::Curve { points } => {
            if points.is_empty() {
                return;
            }
            let min_y = points.iter().map(|(_, y)| *y).min().unwrap_or(0);
            let max_y = points.iter().map(|(_, y)| *y).max().unwrap_or(0);
            let min_x = points.iter().map(|(x, _)| *x).min().unwrap_or(0);
            let h = (max_y - min_y) as f32 * HWP_TO_MM;
            state.check_page(h + 1.0);
            let left = state.geom.margin_left;
            let top = state.y;
            // Render curve as polyline (Bézier not supported by printpdf Line)
            let pdf_points: Vec<(Point, bool)> = points
                .iter()
                .map(|(x, y)| {
                    let px = left + (*x - min_x) as f32 * HWP_TO_MM;
                    let py = top - (*y - min_y) as f32 * HWP_TO_MM;
                    (Point::new(Mm(px), Mm(py)), false)
                })
                .collect();
            state.layer.add_line(Line {
                points: pdf_points,
                is_closed: false,
            });
            state.y -= h + 1.0;
        }
        ShapeObject::Container { children } => {
            for child in children {
                render_shape(state, child);
            }
        }
        _ => {
            // Ole and other unknown types: placeholder
            state.write_text("[Shape]", 9.0, false);
        }
    }
}

fn render_picture(
    state: &mut PdfState,
    shape: &crate::model::shape::ShapeObject,
    hwp: &HwpDocument,
) {
    if let crate::model::shape::ShapeObject::Picture {
        bin_data_id,
        width,
        height,
        ..
    } = shape
    {
        // Resolve image bytes
        let img_bytes = resolve_bin_data(hwp, *bin_data_id);
        if let Some(bytes) = img_bytes {
            let img_w = *width as f32 * HWP_TO_MM;
            let img_h = *height as f32 * HWP_TO_MM;

            // Clamp to content width
            let max_w = state.geom.content_width();
            let (render_w, render_h) = if img_w > max_w {
                let scale = max_w / img_w;
                (max_w, img_h * scale)
            } else {
                (img_w, img_h)
            };

            state.check_page(render_h + 2.0);

            // Try to decode and embed the image
            if let Ok(dyn_img) = image_crate::load_from_memory(bytes) {
                let image = Image::from_dynamic_image(&dyn_img);
                let transform = ImageTransform {
                    translate_x: Some(Mm(state.geom.margin_left)),
                    translate_y: Some(Mm(state.y - render_h)),
                    scale_x: Some(render_w / img_w),
                    scale_y: Some(render_h / img_h),
                    ..Default::default()
                };
                image.add_to_layer(state.layer.clone(), transform);
                state.y -= render_h + 2.0;
                return;
            }
        }
    }
    // Fallback: placeholder text
    state.write_text("[Image]", 9.0, false);
}

fn resolve_bin_data(hwp: &HwpDocument, bin_data_id: u16) -> Option<&[u8]> {
    // bin_data_id is 1-based index into bin_data_defs
    let idx = bin_data_id.checked_sub(1)? as usize;
    let _def = hwp.doc_info.bin_data_defs.get(idx)?;

    // Find matching entry in bin_data by index or name pattern
    if let Some(entry) = hwp.bin_data.get(idx) {
        if !entry.data.is_empty() {
            return Some(&entry.data);
        }
    }

    // Try matching by name containing the id
    let id_str = format!("{}", bin_data_id);
    for entry in &hwp.bin_data {
        if entry.name.contains(&id_str) && !entry.data.is_empty() {
            return Some(&entry.data);
        }
    }

    None
}

fn render_table(state: &mut PdfState, table: &crate::model::table::Table) {
    if table.cells.is_empty() || table.cols == 0 {
        return;
    }

    let rows = table.rows as usize;
    let cols = table.cols as usize;
    let font_size = 8.0;

    // Compute column widths and row heights from actual cell dimensions.
    // col_widths[c] = width of column c in mm; row_heights[r] = height of row r in mm.
    let mut col_widths = vec![0.0f32; cols];
    let mut row_heights = vec![5.0f32; rows]; // 5mm default
    for cell in &table.cells {
        let c = cell.col_addr as usize;
        let r = cell.row_addr as usize;
        if c < cols && cell.col_span <= 1 && cell.width > 0 {
            let w = cell.width as f32 * HWP_TO_MM;
            if w > col_widths[c] {
                col_widths[c] = w;
            }
        }
        if r < rows && cell.row_span <= 1 && cell.height > 0 {
            let h = cell.height as f32 * HWP_TO_MM;
            if h > row_heights[r] {
                row_heights[r] = h;
            }
        }
    }
    // Fallback: if no cell provided widths, use equal distribution
    let content_w = state.geom.content_width();
    let total_col_w: f32 = col_widths.iter().sum();
    if total_col_w < 1.0 {
        let eq_w = content_w / cols as f32;
        col_widths.fill(eq_w);
    } else if total_col_w > content_w * 1.05 {
        // Scale down to fit content width
        let scale = content_w / total_col_w;
        for w in &mut col_widths {
            *w *= scale;
        }
        for h in &mut row_heights {
            *h *= scale;
        }
    }
    // Clamp row heights to reasonable range
    for h in &mut row_heights {
        *h = (*h).clamp(3.0, 80.0);
    }

    // Precompute column X offsets and row Y offsets
    let mut col_x = vec![0.0f32; cols + 1];
    col_x[0] = 0.0;
    for c in 0..cols {
        col_x[c + 1] = col_x[c] + col_widths[c];
    }
    let mut row_y = vec![0.0f32; rows + 1];
    row_y[0] = 0.0;
    for r in 0..rows {
        row_y[r + 1] = row_y[r] + row_heights[r];
    }

    let table_h: f32 = row_heights.iter().sum::<f32>() + 2.0;
    state.check_page(table_h);

    let start_y = state.y;
    let left = state.geom.margin_left;

    // Render cell backgrounds and text
    for cell in &table.cells {
        let r = cell.row_addr as usize;
        let c = cell.col_addr as usize;
        if r >= rows || c >= cols {
            continue;
        }
        let cs = cell.col_span.max(1) as usize;
        let rs = cell.row_span.max(1) as usize;
        let cell_x = left + col_x[c];
        let cell_y = start_y - row_y[r];
        let c_end = (c + cs).min(cols);
        let r_end = (r + rs).min(rows);
        let cell_w = col_x[c_end] - col_x[c];
        let cell_h = row_y[r_end] - row_y[r];

        // Fill background color
        if let Some(color) = cell.fill_color {
            if color != 0xFFFFFFFF && color != 0 {
                let r_c = ((color >> 16) & 0xFF) as f32 / 255.0;
                let g_c = ((color >> 8) & 0xFF) as f32 / 255.0;
                let b_c = (color & 0xFF) as f32 / 255.0;
                state.layer.set_fill_color(Color::Rgb(Rgb::new(r_c, g_c, b_c, None)));
                state.layer.add_rect(printpdf::Rect {
                    ll: Point::new(Mm(cell_x), Mm(cell_y - cell_h)),
                    ur: Point::new(Mm(cell_x + cell_w), Mm(cell_y)),
                    mode: PaintMode::Fill,
                    winding: WindingOrder::NonZero,
                });
                // Reset fill to white
                state.layer.set_fill_color(Color::Rgb(Rgb::new(1.0, 1.0, 1.0, None)));
            }
        }

        // Render text
        let text: String = cell
            .paragraphs
            .iter()
            .map(|p| p.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        if !text.is_empty() {
            let truncated: String = text.chars().take(40).collect();
            state.layer.use_text(
                &truncated,
                font_size,
                Mm(cell_x + 1.0),
                Mm(cell_y - cell_h + 1.5),
                &state.font,
            );
        }
    }

    // Draw cell borders with per-cell styles
    let border_width_mm = |w: u8| -> f32 {
        match w {
            0 => 0.1, 1 => 0.12, 2 => 0.15, 3 => 0.2,
            4 => 0.25, 5 => 0.3, 6 => 0.4, _ => 0.5,
        }
    };
    let set_border_style = |layer: &PdfLayerReference, border: &crate::model::table::CellBorder| {
        let r = ((border.color >> 16) & 0xFF) as f32 / 255.0;
        let g = ((border.color >> 8) & 0xFF) as f32 / 255.0;
        let b = (border.color & 0xFF) as f32 / 255.0;
        layer.set_outline_color(Color::Rgb(Rgb::new(r, g, b, None)));
        layer.set_outline_thickness(border_width_mm(border.width));
    };
    let reset_border_style = |layer: &PdfLayerReference| {
        layer.set_outline_color(Color::Rgb(Rgb::new(0.0, 0.0, 0.0, None)));
        layer.set_outline_thickness(0.1);
    };
    // Per-cell borders
    for cell in &table.cells {
        let r = cell.row_addr as usize;
        let c = cell.col_addr as usize;
        if r >= rows || c >= cols { continue; }
        let cs = cell.col_span.max(1) as usize;
        let rs = cell.row_span.max(1) as usize;
        let cx = left + col_x[c];
        let cy = start_y - row_y[r];
        let c_end = (c + cs).min(cols);
        let r_end = (r + rs).min(rows);
        let cw = col_x[c_end] - col_x[c];
        let ch = row_y[r_end] - row_y[r];
        // Top border
        if let Some(ref b) = cell.border_top {
            set_border_style(&state.layer, b);
            state.layer.add_line(Line {
                points: vec![
                    (Point::new(Mm(cx), Mm(cy)), false),
                    (Point::new(Mm(cx + cw), Mm(cy)), false),
                ],
                is_closed: false,
            });
            reset_border_style(&state.layer);
        }
        // Bottom border
        if let Some(ref b) = cell.border_bottom {
            set_border_style(&state.layer, b);
            state.layer.add_line(Line {
                points: vec![
                    (Point::new(Mm(cx), Mm(cy - ch)), false),
                    (Point::new(Mm(cx + cw), Mm(cy - ch)), false),
                ],
                is_closed: false,
            });
            reset_border_style(&state.layer);
        }
        // Left border
        if let Some(ref b) = cell.border_left {
            set_border_style(&state.layer, b);
            state.layer.add_line(Line {
                points: vec![
                    (Point::new(Mm(cx), Mm(cy)), false),
                    (Point::new(Mm(cx), Mm(cy - ch)), false),
                ],
                is_closed: false,
            });
            reset_border_style(&state.layer);
        }
        // Right border
        if let Some(ref b) = cell.border_right {
            set_border_style(&state.layer, b);
            state.layer.add_line(Line {
                points: vec![
                    (Point::new(Mm(cx + cw), Mm(cy)), false),
                    (Point::new(Mm(cx + cw), Mm(cy - ch)), false),
                ],
                is_closed: false,
            });
            reset_border_style(&state.layer);
        }
        // If no borders at all, draw default thin black border
        if cell.border_top.is_none() && cell.border_bottom.is_none()
            && cell.border_left.is_none() && cell.border_right.is_none()
        {
            state.layer.add_line(Line {
                points: vec![
                    (Point::new(Mm(cx), Mm(cy)), false),
                    (Point::new(Mm(cx + cw), Mm(cy)), false),
                    (Point::new(Mm(cx + cw), Mm(cy - ch)), false),
                    (Point::new(Mm(cx), Mm(cy - ch)), false),
                ],
                is_closed: true,
            });
        }
    }

    let bottom_y = start_y - row_y[rows];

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
        for entry in std::fs::read_dir(dir)? {
            let p = entry?.path();
            if p.extension().map(|e| e == "ttf").unwrap_or(false) {
                return Ok(p);
            }
        }
        return Err(format!("No .ttf font found in {}", dir.display()).into());
    }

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

    let cache = font_cache_dir();
    let cached = cache.join("NotoSansKR-Regular.ttf");
    if cached.exists() {
        return Ok(cached);
    }

    eprintln!("Korean font not found. Downloading NotoSansKR...");
    download_noto_sans_kr(&cache)?;
    eprintln!("Font cached at {}", cache.display());
    Ok(cached)
}

fn font_cache_dir() -> std::path::PathBuf {
    let base = dirs_cache().unwrap_or_else(std::env::temp_dir);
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
