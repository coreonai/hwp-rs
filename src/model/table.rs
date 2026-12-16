use serde::Serialize;

use super::{BorderFill, Paragraph};

/// Table control.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Table {
    pub rows: u16,
    pub cols: u16,
    pub border_fill_id: u16,
    pub cells: Vec<Cell>,
    /// Cell spacing in HWP units.
    pub cell_spacing: u16,
    /// Left/right/top/bottom padding.
    pub padding: [u16; 4],
    /// Caption paragraphs (displayed below or above the table).
    pub caption: Vec<Paragraph>,
    /// Column widths in HWP units (one per logical column).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub col_widths: Vec<u32>,
}

/// Cell border style.
#[derive(Debug, Clone, Default, Serialize)]
pub struct CellBorder {
    /// Border type (0=none, 1=solid, 2=dash, 3=dot, etc.)
    #[serde(skip_serializing_if = "is_zero_u8")]
    pub border_type: u8,
    /// Border width (0=0.1mm, 1=0.12mm, 2=0.15mm, 3=0.2mm, 4=0.25mm, 5=0.3mm, 6=0.4mm, 7=0.5mm)
    #[serde(skip_serializing_if = "is_zero_u8")]
    pub width: u8,
    /// Border color (RRGGBB).
    #[serde(skip_serializing_if = "is_zero_u32")]
    pub color: u32,
}

fn is_zero_u8(v: &u8) -> bool { *v == 0 }
fn is_zero_u32(v: &u32) -> bool { *v == 0 }

/// A single cell in a table.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Cell {
    /// Column address (0-based).
    pub col_addr: u16,
    /// Row address (0-based).
    pub row_addr: u16,
    /// Column span.
    pub col_span: u16,
    /// Row span.
    pub row_span: u16,
    /// Cell width in HWP units.
    pub width: u32,
    /// Cell height in HWP units.
    pub height: u32,
    /// Cell padding (left, right, top, bottom).
    pub padding: [u16; 4],
    /// Border fill ID.
    pub border_fill_id: u16,
    /// Individual cell borders (left, right, top, bottom).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_left: Option<CellBorder>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_right: Option<CellBorder>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_top: Option<CellBorder>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_bottom: Option<CellBorder>,
    /// Background fill color (AARRGGBB, None = transparent).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill_color: Option<u32>,
    /// Paragraphs within the cell.
    pub paragraphs: Vec<Paragraph>,
}

impl Cell {
    /// Resolve cell borders from a BorderFill definition.
    /// Call this after parsing to populate border_left/right/top/bottom and fill_color.
    pub fn resolve_borders(&mut self, bf: &BorderFill) {
        let make = |btype: u8, width: u8, color: u32| -> Option<CellBorder> {
            if btype == 0 {
                None
            } else {
                Some(CellBorder {
                    border_type: btype,
                    width,
                    color,
                })
            }
        };
        self.border_left = make(bf.border_type_left, bf.border_width_left, bf.border_color_left);
        self.border_right = make(bf.border_type_right, bf.border_width_right, bf.border_color_right);
        self.border_top = make(bf.border_type_top, bf.border_width_top, bf.border_color_top);
        self.border_bottom = make(bf.border_type_bottom, bf.border_width_bottom, bf.border_color_bottom);
        self.fill_color = bf.fill_color;
    }
}

impl Table {
    /// Compute `col_widths` from cell data if not already set.
    /// Uses cells with `col_span == 1` to determine each column's width.
    pub fn compute_col_widths(&mut self) {
        if !self.col_widths.is_empty() || self.cols == 0 {
            return;
        }
        let cols = self.cols as usize;
        let mut widths = vec![0u32; cols];
        // First pass: use single-span cells
        for cell in &self.cells {
            if cell.col_span == 1 {
                let c = cell.col_addr as usize;
                if c < cols && widths[c] == 0 {
                    widths[c] = cell.width;
                }
            }
        }
        // Second pass: use multi-span cells to fill remaining zeros
        // Repeat until no more progress
        for _ in 0..cols {
            let mut changed = false;
            for cell in &self.cells {
                if cell.col_span > 1 {
                    let start = cell.col_addr as usize;
                    let span = cell.col_span as usize;
                    let end = (start + span).min(cols);
                    let zeros: Vec<usize> = (start..end).filter(|&c| widths[c] == 0).collect();
                    if zeros.is_empty() {
                        continue;
                    }
                    let known: u32 = (start..end).map(|c| widths[c]).sum();
                    let remaining = cell.width.saturating_sub(known);
                    let per = remaining / zeros.len() as u32;
                    if per > 0 {
                        for c in zeros {
                            widths[c] = per;
                            changed = true;
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
        self.col_widths = widths;
    }
}
