//! DOCX export for HWP documents using `docx-rs`.

use crate::model::{Control, HwpDocument, Paragraph as HwpParagraph};
use docx_rs::*;
use std::fs::File;
use std::io::Write;
use std::path::Path;

/// Export an HWP document to a DOCX file.
pub fn write_docx(
    hwp: &HwpDocument,
    output: impl AsRef<Path>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut docx = Docx::new();

    for section in &hwp.sections {
        for para in &section.paragraphs {
            docx = render_paragraph(docx, para, &hwp.doc_info);
        }
    }

    let file = File::create(output.as_ref())?;
    let mut writer = std::io::BufWriter::new(file);
    docx.pack(&mut writer)?;
    writer.flush()?;
    Ok(())
}

fn render_paragraph(
    docx: Docx,
    para: &HwpParagraph,
    doc_info: &crate::model::DocInfo,
) -> Docx {
    // Handle controls
    for ctrl in &para.controls {
        match ctrl {
            Control::Table(table) => {
                return render_table(docx, table);
            }
            Control::Equation(eq) => {
                let p = Paragraph::new().add_run(
                    Run::new().add_text(format!("[Equation: {}]", eq.script)).italic(),
                );
                return docx.add_paragraph(p);
            }
            Control::FootnoteEndnote(fn_en) => {
                // Add footnote reference inline
                let text: String = fn_en
                    .paragraphs
                    .iter()
                    .map(|p| p.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                let p = Paragraph::new().add_run(
                    Run::new()
                        .add_text(format!("[{}] {}", fn_en.number, text))
                        .size(16) // 8pt in half-points
                        .italic(),
                );
                return docx.add_paragraph(p);
            }
            Control::PageBreak => {
                let p = Paragraph::new().page_break_before(true);
                return docx.add_paragraph(p);
            }
            _ => {}
        }
    }

    let text = &para.text;
    if text.trim().is_empty() {
        return docx.add_paragraph(Paragraph::new());
    }

    // Get char shape for formatting
    let mut font_size = 20usize; // 10pt in half-points
    let mut is_bold = false;
    let mut is_italic = false;
    let mut text_color = String::from("000000");

    if let Some(cr) = para.char_runs.first() {
        if let Some(cs) = doc_info.char_shapes.get(cr.char_shape_id as usize) {
            // height is in HWP units (1/7200 inch * 100), convert to half-points
            // 1pt = 1/72 inch, half-point = 1/144 inch
            // hwp_height / 100 = points, * 2 = half-points
            font_size = (cs.height as usize / 50).max(12);
            is_bold = cs.bold;
            is_italic = cs.italic;
            text_color = format!("{:06X}", cs.text_color);
        }
    }

    // Get alignment from para shape
    let alignment = if let Some(ps) = doc_info.para_shapes.get(para.para_shape_id as usize) {
        match ps.align {
            crate::model::parashape::Alignment::Center => Some(AlignmentType::Center),
            crate::model::parashape::Alignment::Right => Some(AlignmentType::Right),
            crate::model::parashape::Alignment::Justify => Some(AlignmentType::Both),
            crate::model::parashape::Alignment::Distribute => Some(AlignmentType::Distribute),
            _ => None,
        }
    } else {
        None
    };

    let mut run = Run::new().add_text(text.as_str()).size(font_size).color(&text_color);
    if is_bold {
        run = run.bold();
    }
    if is_italic {
        run = run.italic();
    }

    let mut p = Paragraph::new().add_run(run);
    if let Some(align) = alignment {
        p = p.align(align);
    }

    docx.add_paragraph(p)
}

fn render_table(mut docx: Docx, table: &crate::model::table::Table) -> Docx {
    if table.cells.is_empty() || table.cols == 0 {
        return docx;
    }

    // Build grid
    let rows = table.rows as usize;
    let cols = table.cols as usize;
    let mut grid: Vec<Vec<String>> = vec![vec![String::new(); cols]; rows];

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

    let mut docx_rows = Vec::new();
    for row in &grid {
        let cells: Vec<TableCell> = row
            .iter()
            .map(|text| {
                TableCell::new().add_paragraph(
                    Paragraph::new().add_run(Run::new().add_text(text.as_str()).size(18)),
                )
            })
            .collect();
        docx_rows.push(TableRow::new(cells));
    }

    docx = docx.add_table(Table::new(docx_rows));

    // Caption
    let caption: String = table
        .caption
        .iter()
        .map(|p| p.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    if !caption.trim().is_empty() {
        docx = docx.add_paragraph(
            Paragraph::new()
                .add_run(Run::new().add_text(&caption).size(18).italic())
                .align(AlignmentType::Center),
        );
    }

    docx
}
