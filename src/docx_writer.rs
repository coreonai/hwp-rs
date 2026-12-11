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
        // Render header text if present
        if !section.header.is_empty() {
            let hdr_text: String = section
                .header
                .iter()
                .map(|p| p.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            if !hdr_text.trim().is_empty() {
                let p = Paragraph::new()
                    .add_run(Run::new().add_text(&hdr_text).size(16).italic().color("888888"))
                    .align(AlignmentType::Center);
                docx = docx.add_paragraph(p);
                docx = docx.add_paragraph(Paragraph::new());
            }
        }

        for para in &section.paragraphs {
            docx = render_paragraph(docx, para, hwp);
        }

        // Render footer text if present
        if !section.footer.is_empty() {
            let ftr_text: String = section
                .footer
                .iter()
                .map(|p| p.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            if !ftr_text.trim().is_empty() {
                docx = docx.add_paragraph(Paragraph::new());
                let p = Paragraph::new()
                    .add_run(Run::new().add_text(&ftr_text).size(16).italic().color("888888"))
                    .align(AlignmentType::Center);
                docx = docx.add_paragraph(p);
            }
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
    hwp: &HwpDocument,
) -> Docx {
    let doc_info = &hwp.doc_info;
    // Handle controls
    for ctrl in &para.controls {
        match ctrl {
            Control::Table(table) => {
                return render_table(docx, table);
            }
            Control::Picture(shape) | Control::ShapeObject(shape) => {
                return render_shape(docx, shape, hwp);
            }
            Control::Equation(eq) => {
                let p = Paragraph::new().add_run(
                    Run::new().add_text(format!("[Equation: {}]", eq.script)).italic(),
                );
                return docx.add_paragraph(p);
            }
            Control::FootnoteEndnote(fn_en) => {
                let label = if fn_en.is_endnote { "Endnote" } else { "Footnote" };
                let text: String = fn_en
                    .paragraphs
                    .iter()
                    .map(|p| p.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                // Superscript reference number + footnote text below
                let ref_run = Run::new()
                    .add_text(format!("{}", fn_en.number))
                    .size(14)
                    .vanish(); // mark reference
                let note_p = Paragraph::new()
                    .add_run(ref_run)
                    .add_run(
                        Run::new()
                            .add_text(format!(" [{} {}] {}", label, fn_en.number, text))
                            .size(16)
                            .italic()
                            .color("666666"),
                    );
                return docx.add_paragraph(note_p);
            }
            Control::PageBreak => {
                let p = Paragraph::new().page_break_before(true);
                return docx.add_paragraph(p);
            }
            Control::Field(field) => {
                match field {
                    crate::model::control::Field::Hyperlink { url, text } => {
                        let display = if text.is_empty() { url } else { text };
                        let link = Hyperlink::new(url, HyperlinkType::External)
                            .add_run(Run::new().add_text(display).color("0563C1").underline("single"));
                        let p = Paragraph::new().add_hyperlink(link);
                        return docx.add_paragraph(p);
                    }
                    crate::model::control::Field::TextFormField { name, default_value } => {
                        let display = if default_value.is_empty() {
                            format!("[Form: {}]", name)
                        } else {
                            format!("[Form: {} = {}]", name, default_value)
                        };
                        let p = Paragraph::new().add_run(
                            Run::new().add_text(&display).italic().color("666666"),
                        );
                        return docx.add_paragraph(p);
                    }
                    crate::model::control::Field::Date { format } => {
                        let p = Paragraph::new().add_run(
                            Run::new().add_text(format!("[Date: {}]", format)).italic().color("666666"),
                        );
                        return docx.add_paragraph(p);
                    }
                    _ => {}
                }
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
                    let p = Paragraph::new().add_run(
                        Run::new().add_text(&label).size(16).italic().color("888888"),
                    );
                    return docx.add_paragraph(p);
                }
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
    let mut is_underline = false;
    let mut is_strikeout = false;
    let mut text_color = String::from("000000");

    if let Some(cr) = para.char_runs.first() {
        if let Some(cs) = doc_info.char_shapes.get(cr.char_shape_id as usize) {
            // height is in HWP units (1/7200 inch * 100), convert to half-points
            // 1pt = 1/72 inch, half-point = 1/144 inch
            // hwp_height / 100 = points, * 2 = half-points
            font_size = (cs.height as usize / 50).max(12);
            is_bold = cs.bold;
            is_italic = cs.italic;
            is_underline = cs.underline != crate::model::charshape::UnderlineType::None;
            is_strikeout = cs.strikeout != crate::model::charshape::StrikeoutType::None;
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

    // Prepend bullet/numbering prefix
    let display_text = if let Some(ps) = doc_info.para_shapes.get(para.para_shape_id as usize) {
        match ps.heading_type {
            2 => format!("{}. {}", ps.heading_level + 1, text),
            3 => {
                let bullet_char = hwp.doc_info.bullets.first().map(|b| b.char).unwrap_or('•');
                format!("{} {}", bullet_char, text)
            }
            _ => text.to_string(),
        }
    } else {
        text.to_string()
    };

    let mut run = Run::new().add_text(&display_text).size(font_size).color(&text_color);
    if is_bold {
        run = run.bold();
    }
    if is_italic {
        run = run.italic();
    }
    if is_underline {
        run = run.underline("single");
    }
    if is_strikeout {
        run = run.strike();
    }

    let mut p = Paragraph::new().add_run(run);
    if let Some(align) = alignment {
        p = p.align(align);
    }

    docx.add_paragraph(p)
}

fn render_shape(docx: Docx, shape: &crate::model::shape::ShapeObject, hwp: &HwpDocument) -> Docx {
    use crate::model::shape::ShapeObject;
    match shape {
        ShapeObject::Picture {
            bin_data_id, ..
        } => {
            // Resolve image bytes and embed into DOCX
            if let Some(bytes) = resolve_bin_data(hwp, *bin_data_id) {
                // docx-rs Pic::new may panic on unsupported formats; guard with catch
                let pic_result = std::panic::catch_unwind(|| Pic::new(&bytes));
                if let Ok(pic) = pic_result {
                    let p = Paragraph::new().add_run(Run::new().add_image(pic));
                    return docx.add_paragraph(p);
                }
            }
            // Fallback
            let p = Paragraph::new().add_run(
                Run::new().add_text("[Image]").italic().color("888888"),
            );
            docx.add_paragraph(p)
        }
        ShapeObject::Line { .. } => {
            let p = Paragraph::new().add_run(
                Run::new().add_text("[Line]").italic().color("888888"),
            );
            docx.add_paragraph(p)
        }
        ShapeObject::Rectangle { width, height, .. } => {
            let w_mm = *width as f32 * 25.4 / 7200.0;
            let h_mm = *height as f32 * 25.4 / 7200.0;
            let p = Paragraph::new().add_run(
                Run::new()
                    .add_text(format!("[Rectangle {:.0}x{:.0}mm]", w_mm, h_mm))
                    .italic()
                    .color("888888"),
            );
            docx.add_paragraph(p)
        }
        ShapeObject::Ellipse { width, height, .. } => {
            let w_mm = *width as f32 * 25.4 / 7200.0;
            let h_mm = *height as f32 * 25.4 / 7200.0;
            let p = Paragraph::new().add_run(
                Run::new()
                    .add_text(format!("[Ellipse {:.0}x{:.0}mm]", w_mm, h_mm))
                    .italic()
                    .color("888888"),
            );
            docx.add_paragraph(p)
        }
        ShapeObject::Container { children } => {
            let mut d = docx;
            for child in children {
                d = render_shape(d, child, hwp);
            }
            d
        }
        _ => {
            let p = Paragraph::new().add_run(
                Run::new().add_text("[Shape]").italic().color("888888"),
            );
            docx.add_paragraph(p)
        }
    }
}

fn resolve_bin_data<'a>(hwp: &'a HwpDocument, bin_data_id: u16) -> Option<&'a [u8]> {
    let idx = bin_data_id.checked_sub(1)? as usize;
    let _def = hwp.doc_info.bin_data_defs.get(idx)?;
    if let Some(entry) = hwp.bin_data.get(idx) {
        if !entry.data.is_empty() {
            return Some(&entry.data);
        }
    }
    let id_str = format!("{}", bin_data_id);
    for entry in &hwp.bin_data {
        if entry.name.contains(&id_str) && !entry.data.is_empty() {
            return Some(&entry.data);
        }
    }
    None
}

fn render_table(mut docx: Docx, table: &crate::model::table::Table) -> Docx {
    if table.cells.is_empty() || table.cols == 0 {
        return docx;
    }

    let rows = table.rows as usize;
    let cols = table.cols as usize;

    // Build a cell lookup: (row, col) → cell data
    use std::collections::HashMap;
    let mut cell_map: HashMap<(usize, usize), &crate::model::table::Cell> = HashMap::new();
    let mut merged: Vec<Vec<bool>> = vec![vec![false; cols]; rows];
    for cell in &table.cells {
        let r = cell.row_addr as usize;
        let c = cell.col_addr as usize;
        cell_map.insert((r, c), cell);
        let rs = cell.row_span.max(1) as usize;
        let cs = cell.col_span.max(1) as usize;
        for dr in 0..rs {
            for dc in 0..cs {
                if (dr > 0 || dc > 0) && r + dr < rows && c + dc < cols {
                    merged[r + dr][c + dc] = true;
                }
            }
        }
    }

    let mut docx_rows = Vec::new();
    for ri in 0..rows {
        let mut cells: Vec<TableCell> = Vec::new();
        for ci in 0..cols {
            if merged[ri][ci] {
                continue; // Skip cells covered by a span
            }
            let text = if let Some(cell) = cell_map.get(&(ri, ci)) {
                cell.paragraphs
                    .iter()
                    .map(|p| p.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            } else {
                String::new()
            };
            let mut tc = TableCell::new().add_paragraph(
                Paragraph::new().add_run(Run::new().add_text(text.as_str()).size(18)),
            );
            if let Some(cell) = cell_map.get(&(ri, ci)) {
                if cell.col_span > 1 {
                    tc = tc.grid_span(cell.col_span as usize);
                }
                if cell.row_span > 1 {
                    tc = tc.vertical_merge(docx_rs::VMergeType::Restart);
                }
                // Cell width (HWP units → twips: 1 HWP unit = 1/7200 inch, 1 twip = 1/1440 inch)
                if cell.width > 0 {
                    let twips = (cell.width as f64 * 1440.0 / 7200.0) as usize;
                    tc = tc.width(twips, WidthType::Dxa);
                }
                // Cell borders
                let make_docx_border = |b: &crate::model::table::CellBorder, pos: TableCellBorderPosition| -> TableCellBorder {
                    let color_hex = format!("{:06X}", b.color & 0xFFFFFF);
                    let sz = match b.width {
                        0 => 2, 1 => 3, 2 => 4, 3 => 5, 4 => 6, 5 => 7, 6 => 8, _ => 12,
                    };
                    TableCellBorder::new(pos)
                        .color(color_hex)
                        .size(sz)
                        .border_type(BorderType::Single)
                };
                if let Some(ref b) = cell.border_top {
                    tc = tc.set_border(make_docx_border(b, TableCellBorderPosition::Top));
                }
                if let Some(ref b) = cell.border_bottom {
                    tc = tc.set_border(make_docx_border(b, TableCellBorderPosition::Bottom));
                }
                if let Some(ref b) = cell.border_left {
                    tc = tc.set_border(make_docx_border(b, TableCellBorderPosition::Left));
                }
                if let Some(ref b) = cell.border_right {
                    tc = tc.set_border(make_docx_border(b, TableCellBorderPosition::Right));
                }
                // Cell background fill color
                if let Some(color) = cell.fill_color {
                    if color != 0xFFFFFFFF && color != 0 {
                        let fill_hex = format!("{:06X}", color & 0xFFFFFF);
                        tc = tc.shading(Shading::new().fill(fill_hex).color("auto".to_string()).shd_type(ShdType::Clear));
                    }
                }
            }
            cells.push(tc);
        }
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
