//! PDF export for HWP documents.
//!
//! Converts an [`HwpDocument`] into a PDF file using `genpdf`.

use crate::model::{Control, HwpDocument, Paragraph};
use genpdf::elements::{self, TableLayout};
use genpdf::fonts;
use genpdf::style::{self, StyledString};
use genpdf::{Document, Element, Mm};
use std::path::Path;

/// Export an HWP document to a PDF file.
///
/// `font_dir` should contain a TrueType font family directory
/// (e.g., a directory with `NotoSansKR-Regular.ttf` and optionally bold/italic variants).
/// The `font_name` is the base name without extension (e.g., `"NotoSansKR"`).
///
/// If `font_dir` is `None`, attempts to use system fonts.
pub fn write_pdf(
    doc: &HwpDocument,
    output: impl AsRef<Path>,
    font_dir: Option<&Path>,
    font_name: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    let font_family = load_font(font_dir, font_name)?;

    let mut pdf = Document::new(font_family);
    pdf.set_title("HWP Document");

    let mut decorator = genpdf::SimplePageDecorator::new();
    decorator.set_margins(Mm::from(20));
    pdf.set_page_decorator(decorator);

    for section in &doc.sections {
        for para in &section.paragraphs {
            render_paragraph(&mut pdf, para, &doc.doc_info);
        }
    }

    pdf.render_to_file(output)?;
    Ok(())
}

fn load_font(
    font_dir: Option<&Path>,
    font_name: Option<&str>,
) -> Result<fonts::FontFamily<fonts::FontData>, Box<dyn std::error::Error>> {
    if let Some(dir) = font_dir {
        let name = font_name.unwrap_or("NotoSansKR");
        return Ok(fonts::from_files(dir, name, None)?);
    }

    // Try common system font directories
    let candidates: Vec<(&str, &str)> = vec![
        // macOS
        ("/Library/Fonts", "NotoSansKR"),
        ("/System/Library/Fonts/Supplemental", "AppleGothic"),
        // Linux
        ("/usr/share/fonts/truetype/noto", "NotoSansCJKkr"),
        ("/usr/share/fonts/opentype/noto", "NotoSansCJKkr"),
    ];

    for (dir, name) in &candidates {
        let p = Path::new(dir);
        if p.exists() {
            if let Ok(f) = fonts::from_files(p, name, None) {
                return Ok(f);
            }
        }
    }

    Err("Korean font not found. Install NotoSansKR or specify --font-dir and --font-name".into())
}

fn render_paragraph(
    pdf: &mut Document,
    para: &Paragraph,
    doc_info: &crate::model::DocInfo,
) {
    // Handle controls first (tables, etc.)
    for ctrl in &para.controls {
        match ctrl {
            Control::Table(table) => {
                render_table(pdf, table);
                return;
            }
            Control::Picture(_) => {
                pdf.push(elements::Paragraph::new("[Image]")
                    .styled(style::Style::new().with_font_size(9).italic()));
                return;
            }
            Control::Equation(eq) => {
                pdf.push(elements::Paragraph::new(format!("[Equation: {}]", eq.script))
                    .styled(style::Style::new().with_font_size(9)));
                return;
            }
            Control::PageBreak => {
                pdf.push(elements::PageBreak::new());
                return;
            }
            _ => {}
        }
    }

    let text = &para.text;

    // Skip empty paragraphs
    if text.trim().is_empty() {
        pdf.push(elements::Break::new(1));
        return;
    }

    // Determine style from first char run
    let mut font_size = 10u8;
    let mut is_bold = false;

    if let Some(cr) = para.char_runs.first() {
        if let Some(cs) = doc_info.char_shapes.get(cr.char_shape_id as usize) {
            // height is in HWP units: 1000 = 10pt
            let sz = (cs.height as f64 / 100.0).round() as u8;
            if sz >= 6 && sz <= 72 {
                font_size = sz;
            }
            is_bold = cs.bold;
        }
    }

    let s = if is_bold {
        style::Style::new().bold().with_font_size(font_size)
    } else {
        style::Style::new().with_font_size(font_size)
    };

    pdf.push(elements::Paragraph::new(StyledString::new(text.to_string(), s)));
}

fn render_table(
    pdf: &mut Document,
    table: &crate::model::table::Table,
) {
    if table.cells.is_empty() || table.cols == 0 {
        return;
    }

    let weights: Vec<usize> = vec![1; table.cols as usize];
    let mut layout = TableLayout::new(weights);
    layout.set_cell_decorator(elements::FrameCellDecorator::new(true, true, false));

    // Organize cells into a row-major grid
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
                .join("\n");
        }
    }

    let mut table_el = layout;
    for row in &grid {
        let mut row_el = table_el.row();
        for cell_text in row {
            row_el.push_element(
                elements::Paragraph::new(cell_text.as_str())
                    .styled(style::Style::new().with_font_size(9)),
            );
        }
        row_el.push().ok();
    }

    pdf.push(table_el);

    // Caption
    let caption_text: String = table
        .caption
        .iter()
        .map(|p| p.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    if !caption_text.trim().is_empty() {
        pdf.push(
            elements::Paragraph::new(caption_text)
                .styled(style::Style::new().with_font_size(9).italic()),
        );
    }
}
