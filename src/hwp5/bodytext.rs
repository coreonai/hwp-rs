use std::io::{Cursor, Read, Seek};

use byteorder::{LittleEndian, ReadBytesExt};

use crate::error::Result;
use crate::model::control::Control;
use crate::model::shape::ShapeObject;
use crate::model::table::{Cell, Table};
use crate::model::{
    CharRun, DocInfo, FileHeader, PageDef, Paragraph, Section,
};

use super::decompress::decompress_stream;
use super::record::{parse_records, Record};

// Section tag IDs (HWPTAG_BEGIN=16, section tags start at HWPTAG_BEGIN+50=66)
const TAG_PARA_HEADER: u16 = 66;     // HWPTAG_PARA_HEADER
const TAG_PARA_TEXT: u16 = 67;       // HWPTAG_PARA_TEXT
const TAG_PARA_CHAR_SHAPE: u16 = 68; // HWPTAG_PARA_CHAR_SHAPE
#[allow(dead_code)]
const TAG_PARA_LINE_SEG: u16 = 69;   // HWPTAG_PARA_LINE_SEG
#[allow(dead_code)]
const TAG_PARA_RANGE_TAG: u16 = 70;  // HWPTAG_PARA_RANGE_TAG
const TAG_CTRL_HEADER: u16 = 71;     // HWPTAG_CTRL_HEADER
const TAG_LIST_HEADER: u16 = 72;     // HWPTAG_LIST_HEADER
const TAG_PAGE_DEF: u16 = 73;        // HWPTAG_PAGE_DEF
const TAG_SHAPE_COMPONENT: u16 = 76; // HWPTAG_SHAPE_COMPONENT
const TAG_TABLE: u16 = 77;           // HWPTAG_TABLE (HWPTAG_BEGIN + 61)
const TAG_SHAPE_COMPONENT_PICTURE: u16 = 85; // HWPTAG_BEGIN + 69
#[allow(dead_code)]
const TAG_SHAPE_COMPONENT_PICTURE_ALT: u16 = 89; // HWPTAG_BEGIN + 73 (alternate)
#[allow(dead_code)]
const TAG_EQUATION: u16 = 92;        // HWPTAG_SHAPE_COMPONENT_EQUATION

/// Parse all BodyText sections from an OLE2 compound file.
pub fn parse_body_text<R: Read + Seek>(
    cfb: &mut cfb::CompoundFile<R>,
    header: &FileHeader,
    doc_info: &DocInfo,
) -> Result<Vec<Section>> {
    let mut sections = Vec::new();
    let mut section_idx = 0u32;

    loop {
        let stream_name = format!("/BodyText/Section{}", section_idx);
        let mut stream = match cfb.open_stream(&stream_name) {
            Ok(s) => s,
            Err(_) => break,
        };
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw)?;

        let data = if header.compressed {
            decompress_stream(&raw)?
        } else {
            raw
        };

        let records = parse_records(&data)?;
        let mut section = parse_section_records(&records)?;

        // Resolve cell borders from BorderFill definitions
        resolve_cell_borders(&mut section, &doc_info.border_fills);

        sections.push(section);
        section_idx += 1;
    }

    Ok(sections)
}

/// Parse records from a single section stream into a Section.
fn parse_section_records(records: &[Record]) -> Result<Section> {
    let mut section = Section::default();
    let mut paragraphs: Vec<Paragraph> = Vec::new();
    let mut current_para: Option<Paragraph> = None;

    // Table parsing state
    let mut table_stack: Vec<TableBuildState> = Vec::new();
    let mut table_ctrl_level: Option<u16> = None;
    // When true, we're between CTRL_HEADER "tbl " and TAG_TABLE — paragraphs are caption
    let mut in_table_caption: bool = false;
    let mut caption_paragraphs: Vec<Paragraph> = Vec::new();
    // The paragraph that hosts the table control (contains the anchor char 0x000B)
    let mut table_host_para: Option<Paragraph> = None;
    // GSO (picture) parsing state
    let mut gso_state: Option<GsoBuildState> = None;
    // Position map from most recent PARA_TEXT (u16 stream index → text char index)
    let mut current_pos_map: Option<Vec<u32>> = None;
    // Footnote/endnote parsing state
    let mut footnote_state: Option<FootnoteBuildState> = None;
    // Header/footer parsing state
    let mut hf_state: Option<HeaderFooterBuildState> = None;

    let mut i = 0;
    while i < records.len() {
        let record = &records[i];
        match record.header.tag {
            TAG_PAGE_DEF => {
                if let Ok(pd) = parse_page_def(&record.payload) {
                    section.sec_def.page_def = pd;
                }
            }
            TAG_PARA_HEADER => {
                // Flush pending non-picture shape before moving to next paragraph
                flush_non_picture_gso(&mut gso_state, &mut current_para);

                // If we were inside a table and this paragraph is at the body
                // level (level <= ctrl level), the table content is done.
                while let Some(tbs) = table_stack.last() {
                    if record.header.level <= tbs.ctrl_level {
                        // Finalize table: flush current para into the table first
                        if let Some(para) = current_para.take() {
                            push_paragraph(&mut paragraphs, &mut table_stack, para);
                        }
                        // Pop completed table and merge into host paragraph
                        let mut tbs = table_stack.pop().unwrap();
                        tbs.table.caption = std::mem::take(&mut caption_paragraphs);
                        tbs.table.compute_col_widths();
                        let mut host = table_host_para.take().unwrap_or_default();
                        host.controls.push(Control::Table(tbs.table));
                        paragraphs.push(host);
                    } else {
                        break;
                    }
                }

                // If we were inside a header/footer and this paragraph is at the
                // body level (level <= ctrl level), the header/footer content is done.
                if let Some(ref hs) = hf_state {
                    if record.header.level <= hs.ctrl_level {
                        let mut hs = hf_state.take().unwrap();
                        if let Some(para) = current_para.take() {
                            hs.paragraphs.push(para);
                        }
                        if hs.is_footer {
                            section.footer = hs.paragraphs;
                        } else {
                            section.header = hs.paragraphs;
                        }
                    }
                }

                // If we were inside a footnote and this paragraph is at the
                // body level (level <= ctrl level), the footnote content is done.
                if let Some(ref fs) = footnote_state {
                    if record.header.level <= fs.ctrl_level {
                        // Finalize footnote: flush current footnote para, attach to parent
                        let mut fs = footnote_state.take().unwrap();
                        if let Some(para) = current_para.take() {
                            fs.paragraphs.push(para);
                        }
                        // Restore parent paragraph and attach footnote control
                        current_para = fs.parent_para;
                        if let Some(ref mut para) = current_para {
                            para.controls.push(Control::FootnoteEndnote(
                                crate::model::control::FootnoteEndnote {
                                    is_endnote: fs.is_endnote,
                                    number: fs.number,
                                    paragraphs: fs.paragraphs,
                                },
                            ));
                        }
                    }
                }

                // Flush previous paragraph
                if let Some(para) = current_para.take() {
                    if hf_state.is_some() {
                        // Inside header/footer — collect paragraphs
                        if let Some(ref mut hf) = hf_state { hf.paragraphs.push(para); }
                    } else if footnote_state.is_some() {
                        // Inside footnote — collect into footnote paragraphs
                        footnote_state.as_mut().unwrap().paragraphs.push(para);
                    } else if in_table_caption {
                        // Between CTRL_HEADER "tbl " and TAG_TABLE — caption paragraph, discard
                        caption_paragraphs.push(para);
                    } else {
                        push_paragraph(&mut paragraphs, &mut table_stack, para);
                    }
                }
                current_para = Some(parse_para_header(&record.payload).unwrap_or_default());
                current_pos_map = None;
            }
            TAG_PARA_TEXT => {
                if let Some(ref mut para) = current_para {
                    if let Ok((text, map)) = parse_para_text(&record.payload) {
                        para.text = text;
                        // Stash pos_map temporarily in char_count (will be used
                        // when PARA_CHAR_SHAPE is processed below)
                        // Store the map in a side channel
                        current_pos_map = Some(map);
                    }
                }
            }
            TAG_PARA_CHAR_SHAPE => {
                if let Some(ref mut para) = current_para {
                    if let Ok(mut runs) = parse_para_char_shape(&record.payload) {
                        // Remap start_pos from u16 stream indices to text char indices
                        if let Some(ref map) = current_pos_map {
                            for run in &mut runs {
                                let pos = run.start_pos as usize;
                                run.start_pos = if pos < map.len() {
                                    map[pos]
                                } else {
                                    // Beyond stream end — clamp to text length
                                    map.last().copied().unwrap_or(0)
                                };
                            }
                        }
                        para.char_runs = runs;
                    }
                }
            }
            TAG_CTRL_HEADER => {
                // Flush pending non-picture shape before starting a new control
                flush_non_picture_gso(&mut gso_state, &mut current_para);
                if let Some(ref mut para) = current_para {
                    if record.payload.len() >= 4 {
                        let ctrl_id = u32::from_le_bytes([
                            record.payload[0],
                            record.payload[1],
                            record.payload[2],
                            record.payload[3],
                        ]);
                        // "tbl " = table control
                        if ctrl_id == u32::from_le_bytes(*b" lbt") {
                            // Table detected — store ctrl level; table data comes from TAG_TABLE
                            table_ctrl_level = Some(record.header.level);
                            in_table_caption = true;
                            caption_paragraphs.clear();
                            // Save current paragraph as the host (it contains the table anchor)
                            table_host_para = current_para.take();
                        } else if ctrl_id == u32::from_le_bytes(*b" osg") {
                            // GSO (GeneralShapeObject) — picture, drawing, etc.
                            // Width/height from CTRL_HEADER at bytes 16-23
                            let width = if record.payload.len() >= 20 {
                                u32::from_le_bytes([
                                    record.payload[16], record.payload[17],
                                    record.payload[18], record.payload[19],
                                ])
                            } else { 0 };
                            let height = if record.payload.len() >= 24 {
                                u32::from_le_bytes([
                                    record.payload[20], record.payload[21],
                                    record.payload[22], record.payload[23],
                                ])
                            } else { 0 };
                            gso_state = Some(GsoBuildState {
                                shape_type: 0,
                                width,
                                height,
                            });
                        } else if ctrl_id == u32::from_le_bytes(*b"klh%") {
                            // Hyperlink field (%hlk) — extract URL from payload
                            if let Some(field) = parse_hyperlink_field(&record.payload) {
                                para.controls.push(Control::Field(field));
                            }
                        } else if ctrl_id == u32::from_le_bytes(*b"dces")
                            || ctrl_id == u32::from_le_bytes(*b"dloc")
                        {
                            // Section def / column def — structural controls, skip
                        } else if ctrl_id == u32::from_le_bytes(*b"kbgp") {
                            para.controls.push(Control::PageBreak);
                        } else if ctrl_id == u32::from_le_bytes(*b"kbcs") {
                            para.controls.push(Control::SectionBreak);
                        } else if ctrl_id == u32::from_le_bytes(*b"kblc") {
                            para.controls.push(Control::ColumnBreak);
                        } else if ctrl_id == u32::from_le_bytes(*b"  nf")
                            || ctrl_id == u32::from_le_bytes(*b"  ne")
                        {
                            // Footnote (fn  ) or Endnote (en  )
                            // Save current paragraph; subsequent records at deeper
                            // levels contain the footnote content paragraphs.
                            let is_endnote = ctrl_id == u32::from_le_bytes(*b"  ne");
                            footnote_state = Some(FootnoteBuildState {
                                is_endnote,
                                number: 0,
                                paragraphs: Vec::new(),
                                parent_para: current_para.take(),
                                ctrl_level: record.header.level,
                            });
                        } else if ctrl_id == u32::from_le_bytes(*b"daeh")
                            || ctrl_id == u32::from_le_bytes(*b"toof")
                        {
                            // Header (daeh) or Footer (toof)
                            let is_footer = ctrl_id == u32::from_le_bytes(*b"toof");
                            hf_state = Some(HeaderFooterBuildState {
                                is_footer,
                                paragraphs: Vec::new(),
                                ctrl_level: record.header.level,
                            });
                        } else if ctrl_id == u32::from_le_bytes(*b" np%") {
                            // Page number field (%pn )
                            para.controls.push(Control::Field(
                                crate::model::control::Field::PageNumber,
                            ));
                        } else if ctrl_id == u32::from_le_bytes(*b" cp%") {
                            // Page count field (%pc )
                            para.controls.push(Control::Field(
                                crate::model::control::Field::PageCount,
                            ));
                        } else if ctrl_id == u32::from_le_bytes(*b" nf%") {
                            // Filename field (%fn )
                            para.controls.push(Control::Field(
                                crate::model::control::Field::FileName,
                            ));
                        } else if ctrl_id == u32::from_le_bytes(*b"etd%") {
                            // Date field (%dte reversed)
                            let format_str = extract_utf16_field(&record.payload);
                            para.controls.push(Control::Field(
                                crate::model::control::Field::Date {
                                    format: format_str,
                                },
                            ));
                        } else if ctrl_id == u32::from_le_bytes(*b"rrc%") {
                            // Cross-reference (%crr reversed)
                            let target = extract_utf16_field(&record.payload);
                            para.controls.push(Control::Field(
                                crate::model::control::Field::CrossRef { target },
                            ));
                        } else if ctrl_id == u32::from_le_bytes(*b"fft%") {
                            // Text form field (%tff reversed)
                            let name = extract_utf16_field(&record.payload);
                            para.controls.push(Control::Field(
                                crate::model::control::Field::TextFormField {
                                    name,
                                    default_value: String::new(),
                                },
                            ));
                        } else if ctrl_id == u32::from_le_bytes(*b"fbc%") {
                            // Checkbox form field (%cbf reversed)
                            let name = extract_utf16_field(&record.payload);
                            para.controls.push(Control::Field(
                                crate::model::control::Field::Other {
                                    field_type: 0x40, // checkbox
                                    command: format!("CHECKBOX:{}", name),
                                },
                            ));
                        } else if ctrl_id == u32::from_le_bytes(*b"tmct") {
                            // Comment/memo (tcmt reversed)
                            let mut comment = crate::model::control::Comment::default();
                            // Parse author from payload if available
                            // Payload structure: varies, but typically contains
                            // author name as null-terminated UTF-16LE string
                            if record.payload.len() >= 4 {
                                // Try to extract author name (UTF-16LE)
                                let name_len = u16::from_le_bytes(
                                    [record.payload[0], record.payload[1]]
                                ) as usize;
                                if name_len > 0 && record.payload.len() >= 2 + name_len * 2 {
                                    let name_bytes = &record.payload[2..2 + name_len * 2];
                                    let u16s: Vec<u16> = name_bytes
                                        .chunks_exact(2)
                                        .map(|c| u16::from_le_bytes([c[0], c[1]]))
                                        .collect();
                                    comment.author = String::from_utf16_lossy(&u16s);
                                }
                            }
                            para.controls.push(Control::Comment(comment));
                        } else if ctrl_id == u32::from_le_bytes(*b"onta") {
                            // Auto number (atno reversed)
                            let num_type = if record.payload.len() >= 4 {
                                record.payload[0]
                            } else {
                                0
                            };
                            let number = if record.payload.len() >= 6 {
                                u16::from_le_bytes([record.payload[4], record.payload[5]])
                            } else {
                                0
                            };
                            para.controls.push(Control::AutoNumber(
                                crate::model::control::AutoNumber { num_type, number },
                            ));
                        } else {
                            para.controls.push(Control::Unknown {
                                ctrl_id,
                                data: record.payload.clone(),
                            });
                        }
                    }
                }
            }
            TAG_TABLE => {
                // Flush any pending caption paragraph before switching to cell mode
                if in_table_caption {
                    if let Some(para) = current_para.take() {
                        caption_paragraphs.push(para);
                    }
                }
                in_table_caption = false; // caption phase is over
                if let Ok(table) = parse_table_record(&record.payload) {
                    let level = table_ctrl_level.take().unwrap_or(record.header.level);
                    table_stack.push(TableBuildState {
                        table,
                        cells_collected: 0,
                        ctrl_level: level,
                        cell_para_remaining: 0,
                    });
                }
            }
            TAG_SHAPE_COMPONENT => {
                // Detect shape type from first 4 bytes of SHAPE_COMPONENT
                if let Some(ref mut gso) = gso_state {
                    if record.payload.len() >= 4 {
                        let st = u32::from_le_bytes([
                            record.payload[0], record.payload[1],
                            record.payload[2], record.payload[3],
                        ]);
                        gso.shape_type = st;
                        // Update width/height from bytes 20-27 when available
                        if record.payload.len() >= 28 {
                            gso.width = u32::from_le_bytes([
                                record.payload[20], record.payload[21],
                                record.payload[22], record.payload[23],
                            ]);
                            gso.height = u32::from_le_bytes([
                                record.payload[24], record.payload[25],
                                record.payload[26], record.payload[27],
                            ]);
                        }
                    }
                }
            }
            TAG_SHAPE_COMPONENT_PICTURE | TAG_SHAPE_COMPONENT_PICTURE_ALT => {
                // Picture sub-record — extract bin_data_id
                if let Some(ref gso) = gso_state {
                    if gso.shape_type == 0x24706963 { // $pic
                        if let Some(ref mut para) = current_para {
                            if let Some(pic) = parse_picture_shape(
                                &record.payload,
                                gso.width,
                                gso.height,
                            ) {
                                para.controls.push(Control::Picture(pic));
                            }
                        }
                        gso_state = None;
                    }
                }
            }
            TAG_LIST_HEADER
                // Inside a table, LIST_HEADER records after TAG_TABLE are cell definitions.
                // Cell data starts at offset 8 (after 2-byte para_count + 4-byte properties + 2 extra bytes).
                if !table_stack.is_empty() && record.payload.len() >= 30 => {
                    // Flush current paragraph into the previous cell before starting a new cell
                    if let Some(para) = current_para.take() {
                        push_paragraph(&mut paragraphs, &mut table_stack, para);
                    }
                    // Read para_count from first 2 bytes
                    let para_count = u16::from_le_bytes([record.payload[0], record.payload[1]]);
                    if let Ok(cell) = parse_cell_from_list_header(&record.payload) {
                        if let Some(tbs) = table_stack.last_mut() {
                            tbs.table.cells.push(cell);
                            tbs.cells_collected += 1;
                            tbs.cell_para_remaining = para_count;
                        }
                    }
                }
            _ => {
                // Other tags: line seg, range tag, shapes, etc.
            }
        }
        i += 1;
    }

    // Flush any remaining non-picture shape at end of section
    flush_non_picture_gso(&mut gso_state, &mut current_para);

    // Finalize any open header/footer
    if let Some(mut hs) = hf_state.take() {
        if let Some(para) = current_para.take() {
            hs.paragraphs.push(para);
        }
        if hs.is_footer {
            section.footer = hs.paragraphs;
        } else {
            section.header = hs.paragraphs;
        }
    }

    // Finalize any open footnote
    if let Some(mut fs) = footnote_state.take() {
        if let Some(para) = current_para.take() {
            fs.paragraphs.push(para);
        }
        current_para = fs.parent_para;
        if let Some(ref mut para) = current_para {
            para.controls.push(Control::FootnoteEndnote(
                crate::model::control::FootnoteEndnote {
                    is_endnote: fs.is_endnote,
                    number: fs.number,
                    paragraphs: fs.paragraphs,
                },
            ));
        }
    }

    // Flush last paragraph
    if let Some(para) = current_para.take() {
        push_paragraph(&mut paragraphs, &mut table_stack, para);
    }

    // Flush remaining tables
    while let Some(mut tbs) = table_stack.pop() {
        tbs.table.caption = std::mem::take(&mut caption_paragraphs);
        tbs.table.compute_col_widths();
        let mut host = table_host_para.take().unwrap_or_default();
        host.controls.push(Control::Table(tbs.table));
        paragraphs.push(host);
    }

    section.paragraphs = paragraphs;
    Ok(section)
}

struct TableBuildState {
    table: Table,
    cells_collected: u32,
    /// Record nesting level of the CTRL_HEADER that started this table.
    ctrl_level: u16,
    /// How many paragraphs the current (last) cell still expects.
    /// When 0, no more paragraphs should be added to the current cell.
    cell_para_remaining: u16,
}

/// State for building a footnote/endnote from HWP5 records.
struct FootnoteBuildState {
    is_endnote: bool,
    number: u16,
    paragraphs: Vec<Paragraph>,
    /// The paragraph that contained the footnote anchor.
    parent_para: Option<Paragraph>,
    /// Level of the CTRL_HEADER record that started this footnote.
    ctrl_level: u16,
}

/// State for building a header or footer from HWP5 records.
struct HeaderFooterBuildState {
    is_footer: bool,
    paragraphs: Vec<Paragraph>,
    /// Level of the CTRL_HEADER record that started this header/footer.
    ctrl_level: u16,
}

/// State for building a GSO (GeneralShapeObject) control.
struct GsoBuildState {
    /// Shape type tag from TAG_SHAPE_COMPONENT (e.g. 0x24706963 for `$pic`).
    /// 0 means not yet identified.
    shape_type: u32,
    width: u32,
    height: u32,
}

/// If gso_state holds a non-picture shape, create the appropriate ShapeObject
/// and push it onto the paragraph's controls, then clear gso_state.
fn flush_non_picture_gso(
    gso_state: &mut Option<GsoBuildState>,
    current_para: &mut Option<Paragraph>,
) {
    if let Some(ref gso) = *gso_state {
        // Skip $pic — those are handled by TAG_SHAPE_COMPONENT_PICTURE
        if gso.shape_type == 0x24706963 || gso.shape_type == 0 {
            return;
        }
        if let Some(ref mut para) = *current_para {
            let shape = match gso.shape_type {
                0x246C696E => ShapeObject::Line { // $lin
                    x0: 0, y0: 0,
                    x1: gso.width as i32, y1: gso.height as i32,
                },
                0x24726563 => ShapeObject::Rectangle { // $rec
                    x: 0, y: 0,
                    width: gso.width, height: gso.height,
                    round_rate: 0,
                },
                0x24656C6C => ShapeObject::Ellipse { // $ell
                    x: 0, y: 0,
                    width: gso.width, height: gso.height,
                },
                0x24706F6C => ShapeObject::Polygon { // $pol
                    points: vec![
                        (0, 0),
                        (gso.width as i32, 0),
                        (gso.width as i32, gso.height as i32),
                        (0, gso.height as i32),
                    ],
                },
                0x24637572 => ShapeObject::Curve { // $cur
                    points: vec![
                        (0, 0),
                        (gso.width as i32 / 2, gso.height as i32),
                        (gso.width as i32, 0),
                    ],
                },
                0x246F6C65 => ShapeObject::Ole { // $ole
                    bin_data_id: 0, x: 0, y: 0,
                    width: gso.width, height: gso.height,
                },
                0x24636F6E => ShapeObject::Container { // $con
                    children: vec![],
                },
                _ => ShapeObject::Rectangle {
                    x: 0, y: 0,
                    width: gso.width, height: gso.height,
                    round_rate: 0,
                },
            };
            para.controls.push(Control::ShapeObject(shape));
        }
        *gso_state = None;
    }
}

#[allow(clippy::ptr_arg)]
fn push_paragraph(
    paragraphs: &mut Vec<Paragraph>,
    table_stack: &mut Vec<TableBuildState>,
    para: Paragraph,
) {
    if let Some(tbs) = table_stack.last_mut() {
        // Only add to current cell if it still expects paragraphs
        if tbs.cell_para_remaining > 0 {
            if let Some(cell) = tbs.table.cells.last_mut() {
                cell.paragraphs.push(para);
                tbs.cell_para_remaining -= 1;
                return;
            }
        }
    }
    paragraphs.push(para);
}

#[allow(clippy::field_reassign_with_default)]
fn parse_page_def(data: &[u8]) -> Result<PageDef> {
    if data.len() < 40 {
        return Ok(PageDef::default());
    }
    let mut c = Cursor::new(data);
    let mut pd = PageDef::default();

    pd.width = c.read_u32::<LittleEndian>()?;
    pd.height = c.read_u32::<LittleEndian>()?;
    pd.margin_left = c.read_u32::<LittleEndian>()?;
    pd.margin_right = c.read_u32::<LittleEndian>()?;
    pd.margin_top = c.read_u32::<LittleEndian>()?;
    pd.margin_bottom = c.read_u32::<LittleEndian>()?;
    pd.margin_header = c.read_u32::<LittleEndian>()?;
    pd.margin_footer = c.read_u32::<LittleEndian>()?;
    pd.margin_gutter = c.read_u32::<LittleEndian>()?;

    // Landscape flag
    let flags = c.read_u32::<LittleEndian>()?;
    pd.landscape = flags & 1 != 0;

    Ok(pd)
}

fn parse_para_header(data: &[u8]) -> Result<Paragraph> {
    let mut para = Paragraph::default();

    if data.len() >= 24 {
        let mut c = Cursor::new(data);
        // Number of characters in text
        let _text_len = c.read_u32::<LittleEndian>()?;
        // Control mask
        let _ctrl_mask = c.read_u32::<LittleEndian>()?;
        // Paragraph shape ID
        para.para_shape_id = c.read_u32::<LittleEndian>()?;
        // Style ID
        para.style_id = c.read_u16::<LittleEndian>()?;
        // Column dividing
        let _col_div = c.read_u8()?;
        // Number of char shape changes
        let _char_shape_cnt = c.read_u16::<LittleEndian>()?;
        // Number of range tags
        let _range_cnt = c.read_u16::<LittleEndian>()?;
        // Number of line alignment
        let _align_cnt = c.read_u16::<LittleEndian>()?;
        // Instance ID
        let _instance_id = c.read_u32::<LittleEndian>()?;
    }

    Ok(para)
}

/// Parse PARA_TEXT record: UTF-16LE text with special character codes.
///
/// Returns `(text, pos_map)` where `pos_map[stream_index]` gives the character
/// index in the output text. This mapping is needed because extended control
/// characters occupy 8 positions in the stream but produce 0-1 output chars.
fn parse_para_text(data: &[u8]) -> Result<(String, Vec<u32>)> {
    let u16_count = data.len() / 2;
    let mut text = String::with_capacity(u16_count);
    let u16s: Vec<u16> = data
        .chunks_exact(2)
        .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
        .collect();

    // pos_map[i] = index of the output char at u16 stream position i.
    // For positions that don't produce output, it maps to the index of the
    // next char that will be produced (i.e., current text.len()).
    let mut pos_map: Vec<u32> = Vec::with_capacity(u16s.len());
    let mut char_idx: u32 = 0;

    let mut i = 0;
    while i < u16s.len() {
        let ch = u16s[i];

        // Record the mapping for position i before processing
        pos_map.push(char_idx);

        match ch {
            // 8-position extended controls: occupy 8 u16 slots (1 header + 7 data)
            0x0001 | // Reserved
            0x0003 | // Field begin
            0x0004 | // Field end (also 8-position extended)
            0x0008 | // Inline control anchor (table, picture, etc.)
            0x000B | // Drawing object anchor
            0x000C | // Reserved extended
            0x0010 | // Footnote/endnote
            0x0011 | // Auto number
            0x0015   // Page/section/column break control
            => {
                // Fill pos_map for the 7 data positions
                for _ in 0..7 {
                    i += 1;
                    if i < u16s.len() {
                        pos_map.push(char_idx);
                    }
                }
            }
            0x0002 => {
                // Section/column definition — 8 positions, emit newline
                text.push('\n');
                char_idx += 1;
                for _ in 0..7 {
                    i += 1;
                    if i < u16s.len() {
                        pos_map.push(char_idx);
                    }
                }
            }
            // Single-position controls that produce no output
            0x0000 | // NULL
            0x0005..=0x0007 |
            0x000D | // Paragraph end
            0x000E | 0x000F | // Reserved single-position
            0x0012..=0x0014 | // Reserved single-position
            0x0016 | 0x0017 | // Reserved single-position
            0x0019..=0x001D   // Reserved single-position
            => {}
            // Single-position controls that produce output
            0x0009 => { text.push('\t'); char_idx += 1; }
            0x000A => { text.push('\n'); char_idx += 1; }
            0x0018 => { text.push('-'); char_idx += 1; }  // Hyphen
            0x001E => { text.push(' '); char_idx += 1; }  // Non-breaking space
            0x001F => { text.push(' '); char_idx += 1; }  // Fixed-width space
            _ => {
                // Regular character
                if let Some(c) = char::from_u32(ch as u32) {
                    text.push(c);
                    char_idx += 1;
                }
            }
        }
        i += 1;
    }

    Ok((text, pos_map))
}

/// Parse PARA_CHAR_SHAPE record: array of (position_u32, charShapeID_u32) pairs.
fn parse_para_char_shape(data: &[u8]) -> Result<Vec<CharRun>> {
    let mut runs = Vec::with_capacity(data.len() / 8);
    let mut c = Cursor::new(data);

    while (c.position() as usize) + 8 <= data.len() {
        let start_pos = c.read_u32::<LittleEndian>()?;
        let char_shape_id = c.read_u32::<LittleEndian>()?;
        runs.push(CharRun {
            start_pos,
            char_shape_id,
        });
    }

    Ok(runs)
}

fn parse_table_record(data: &[u8]) -> Result<Table> {
    let mut table = Table::default();
    if data.len() >= 8 {
        let mut c = Cursor::new(data);
        // Flags
        let _flags = c.read_u32::<LittleEndian>()?;
        table.rows = c.read_u16::<LittleEndian>()?;
        table.cols = c.read_u16::<LittleEndian>()?;
        if data.len() >= 10 {
            table.cell_spacing = c.read_u16::<LittleEndian>()?;
        }
        // Padding: left, right, top, bottom
        for pad in &mut table.padding {
            if (c.position() as usize) + 2 <= data.len() {
                *pad = c.read_u16::<LittleEndian>()?;
            }
        }
        // Border fill ID
        if (c.position() as usize) + 2 <= data.len() {
            table.border_fill_id = c.read_u16::<LittleEndian>()?;
        }
        // Note: col_widths will be computed from cells after table is fully parsed
    }
    Ok(table)
}

/// Parse picture shape sub-record (tag 85 or 89) to extract bin_data_id and dimensions.
///
/// Binary layout (90 bytes typical):
///   0-11:  border info (color, thickness, property)
///  12-19:  reserved/flags
///  20-43:  image rect and crop rect
///  44-51:  reserved
///  52-55:  original width (u32 LE)
///  56-59:  original height (u32 LE)
///  60-70:  additional flags
///  71-72:  bin_data_id (u16 LE) — 1-based index into BinData
fn parse_picture_shape(data: &[u8], width: u32, height: u32) -> Option<ShapeObject> {
    if data.len() < 73 {
        return None;
    }

    let bin_data_id = u16::from_le_bytes([data[71], data[72]]);
    if bin_data_id == 0 {
        return None;
    }

    let orig_width = if data.len() >= 56 {
        u32::from_le_bytes([data[52], data[53], data[54], data[55]])
    } else {
        width
    };
    let orig_height = if data.len() >= 60 {
        u32::from_le_bytes([data[56], data[57], data[58], data[59]])
    } else {
        height
    };

    Some(ShapeObject::Picture {
        bin_data_id,
        x: 0,
        y: 0,
        width,
        height,
        orig_width,
        orig_height,
        crop: [0; 4],
    })
}

/// Parse a hyperlink field from CTRL_HEADER payload.
///
/// Layout:
///   0-3: ctrl_id (%hlk / klh%)
///   4-7: properties (u32)
///   8:   extra flag (u8)
///   9-10: command string length in u16 chars (u16 LE)
///   11+: command string (UTF-16LE)
///
/// The command string is semicolon-separated: `url;param1;param2;...`
/// URLs may have backslash-escaped colons (`\:` → `:`).
fn parse_hyperlink_field(data: &[u8]) -> Option<crate::model::control::Field> {
    if data.len() < 11 {
        return None;
    }

    let cmd_len = u16::from_le_bytes([data[9], data[10]]) as usize;
    if cmd_len == 0 || data.len() < 11 + cmd_len * 2 {
        // Fallback: scan for URL patterns in full payload
        return scan_payload_for_url(data);
    }

    let utf16: Vec<u16> = data[11..11 + cmd_len * 2]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let cmd = String::from_utf16_lossy(&utf16);

    // Extract URL: first semicolon-separated part, unescape `\:`
    let url = cmd
        .split(';')
        .next()
        .unwrap_or("")
        .replace("\\:", ":")
        .to_string();

    Some(crate::model::control::Field::Hyperlink {
        url,
        text: String::new(),
    })
}

/// Fallback: scan payload bytes for URL-like patterns in UTF-16LE.
fn scan_payload_for_url(data: &[u8]) -> Option<crate::model::control::Field> {
    if data.len() <= 8 {
        return None;
    }
    let utf16: Vec<u16> = data[4..]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let full = String::from_utf16_lossy(&utf16);
    for part in full.split('\0').filter(|s| !s.is_empty()) {
        let cleaned = part.replace("\\:", ":");
        if cleaned.starts_with("http://") || cleaned.starts_with("https://") {
            return Some(crate::model::control::Field::Hyperlink {
                url: cleaned,
                text: String::new(),
            });
        }
    }
    Some(crate::model::control::Field::Hyperlink {
        url: String::new(),
        text: String::new(),
    })
}

/// Parse cell data from a LIST_HEADER record payload.
/// Layout: 2-byte para_count + 4-byte properties + 2 extra bytes, then cell fields.
fn parse_cell_from_list_header(data: &[u8]) -> Result<Cell> {
    if data.len() < 30 {
        return Ok(Cell::default());
    }
    parse_cell_record(&data[8..])
}

fn parse_cell_record(data: &[u8]) -> Result<Cell> {
    let mut cell = Cell::default();
    if data.len() >= 22 {
        let mut c = Cursor::new(data);
        cell.col_addr = c.read_u16::<LittleEndian>()?;
        cell.row_addr = c.read_u16::<LittleEndian>()?;
        cell.col_span = c.read_u16::<LittleEndian>()?;
        cell.row_span = c.read_u16::<LittleEndian>()?;
        cell.width = c.read_u32::<LittleEndian>()?;
        cell.height = c.read_u32::<LittleEndian>()?;
        // Padding
        for pad in &mut cell.padding {
            if (c.position() as usize) + 2 <= data.len() {
                *pad = c.read_u16::<LittleEndian>()?;
            }
        }
        if (c.position() as usize) + 2 <= data.len() {
            cell.border_fill_id = c.read_u16::<LittleEndian>()?;
        }
    }
    Ok(cell)
}

/// Walk all paragraphs in a section and resolve cell borders from BorderFill defs.
fn resolve_cell_borders(section: &mut Section, border_fills: &[crate::model::BorderFill]) {
    for para in &mut section.paragraphs {
        for ctrl in &mut para.controls {
            if let Control::Table(ref mut table) = ctrl {
                for cell in &mut table.cells {
                    if cell.border_fill_id > 0 {
                        // border_fill_id is 1-based
                        if let Some(bf) = border_fills.get(cell.border_fill_id.wrapping_sub(1) as usize) {
                            cell.resolve_borders(bf);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_para_text_simple() {
        // "AB" in UTF-16LE, followed by paragraph end (0x000D)
        let data = [0x41, 0x00, 0x42, 0x00, 0x0D, 0x00];
        let (text, pos_map) = parse_para_text(&data).unwrap();
        assert_eq!(text, "AB");
        // pos_map: [0, 1, 2] — 'A' at 0, 'B' at 1, para-end maps to 2 (past end)
        assert_eq!(pos_map[0], 0); // 'A'
        assert_eq!(pos_map[1], 1); // 'B'
        assert_eq!(pos_map[2], 2); // paragraph end
    }

    #[test]
    fn test_parse_para_text_special_chars() {
        // Tab (0x0009), 'A', line break (0x000A), 'B', paragraph end (0x000D)
        let data = [
            0x09, 0x00, 0x41, 0x00, 0x0A, 0x00, 0x42, 0x00, 0x0D, 0x00,
        ];
        let (text, _) = parse_para_text(&data).unwrap();
        assert_eq!(text, "\tA\nB");
    }

    #[test]
    fn test_parse_para_text_korean() {
        // "한글" (U+D55C U+AE00) + paragraph end
        let data = [0x5C, 0xD5, 0x00, 0xAE, 0x0D, 0x00];
        let (text, _) = parse_para_text(&data).unwrap();
        assert_eq!(text, "한글");
    }

    #[test]
    fn test_parse_para_text_extended_control() {
        // Field begin (0x0003) + 7 data u16s + 'A' + paragraph end
        let mut data = Vec::new();
        data.extend_from_slice(&0x0003u16.to_le_bytes()); // field begin
        for _ in 0..7 {
            data.extend_from_slice(&0x6C6Bu16.to_le_bytes()); // extended data (garbage)
        }
        data.extend_from_slice(&0x0041u16.to_le_bytes()); // 'A'
        data.extend_from_slice(&0x000Du16.to_le_bytes()); // paragraph end

        let (text, pos_map) = parse_para_text(&data).unwrap();
        assert_eq!(text, "A"); // Only 'A', no garbage
        // Position 0-7 are the 8-position field begin control
        // Position 8 is 'A' → char index 0
        assert_eq!(pos_map[8], 0);
    }

    #[test]
    fn test_parse_para_char_shape() {
        let mut data = Vec::new();
        // Run 1: pos=0, shape=3
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(&3u32.to_le_bytes());
        // Run 2: pos=10, shape=5
        data.extend_from_slice(&10u32.to_le_bytes());
        data.extend_from_slice(&5u32.to_le_bytes());

        let runs = parse_para_char_shape(&data).unwrap();
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].start_pos, 0);
        assert_eq!(runs[0].char_shape_id, 3);
        assert_eq!(runs[1].start_pos, 10);
        assert_eq!(runs[1].char_shape_id, 5);
    }

    #[test]
    fn test_parse_page_def() {
        let mut data = vec![0u8; 44];
        let mut c = Cursor::new(&mut data[..]);
        use byteorder::WriteBytesExt;
        c.write_u32::<LittleEndian>(59528).unwrap(); // width
        c.write_u32::<LittleEndian>(84188).unwrap(); // height
        c.write_u32::<LittleEndian>(8504).unwrap(); // margin_left
        c.write_u32::<LittleEndian>(8504).unwrap(); // margin_right
        c.write_u32::<LittleEndian>(5668).unwrap(); // margin_top
        c.write_u32::<LittleEndian>(4252).unwrap(); // margin_bottom
        c.write_u32::<LittleEndian>(4252).unwrap(); // margin_header
        c.write_u32::<LittleEndian>(4252).unwrap(); // margin_footer
        c.write_u32::<LittleEndian>(0).unwrap(); // margin_gutter
        c.write_u32::<LittleEndian>(0).unwrap(); // flags (portrait)

        let pd = parse_page_def(&data).unwrap();
        assert_eq!(pd.width, 59528);
        assert_eq!(pd.height, 84188);
        assert!(!pd.landscape);
    }

    #[test]
    fn test_parse_table_record() {
        use byteorder::WriteBytesExt;
        let mut data = Vec::new();
        data.extend_from_slice(&0u32.to_le_bytes()); // flags
        data.extend_from_slice(&17u16.to_le_bytes()); // rows
        data.extend_from_slice(&19u16.to_le_bytes()); // cols
        data.extend_from_slice(&0u16.to_le_bytes()); // cell_spacing
        for _ in 0..4 {
            data.extend_from_slice(&141u16.to_le_bytes()); // padding
        }

        let table = parse_table_record(&data).unwrap();
        assert_eq!(table.rows, 17);
        assert_eq!(table.cols, 19);
        assert_eq!(table.cell_spacing, 0);
        assert_eq!(table.padding, [141, 141, 141, 141]);
    }

    #[test]
    fn test_push_paragraph_into_cell() {
        let mut paragraphs = Vec::new();
        let mut table_stack = vec![TableBuildState {
            table: Table {
                rows: 1,
                cols: 1,
                cells: vec![Cell::default()],
                ..Table::default()
            },
            cells_collected: 1,
            ctrl_level: 1,
            cell_para_remaining: 2,
        }];

        // Push first paragraph — should go into cell
        let p1 = Paragraph { text: "first".into(), ..Paragraph::default() };
        push_paragraph(&mut paragraphs, &mut table_stack, p1);
        assert_eq!(table_stack[0].cell_para_remaining, 1);
        assert_eq!(table_stack[0].table.cells[0].paragraphs.len(), 1);
        assert_eq!(table_stack[0].table.cells[0].paragraphs[0].text, "first");

        // Push second paragraph — should go into cell (remaining becomes 0)
        let p2 = Paragraph { text: "second".into(), ..Paragraph::default() };
        push_paragraph(&mut paragraphs, &mut table_stack, p2);
        assert_eq!(table_stack[0].cell_para_remaining, 0);
        assert_eq!(table_stack[0].table.cells[0].paragraphs.len(), 2);

        // Push third paragraph — remaining is 0, should go to section paragraphs
        let p3 = Paragraph { text: "overflow".into(), ..Paragraph::default() };
        push_paragraph(&mut paragraphs, &mut table_stack, p3);
        assert_eq!(table_stack[0].table.cells[0].paragraphs.len(), 2); // unchanged
        assert_eq!(paragraphs.len(), 1);
        assert_eq!(paragraphs[0].text, "overflow");
    }
}

/// Extract a UTF-16LE string from a field payload.
/// Tries to read a length-prefixed string (2-byte count + UTF-16LE chars).
/// Falls back to scanning for printable UTF-16 text.
fn extract_utf16_field(data: &[u8]) -> String {
    if data.len() < 4 {
        return String::new();
    }
    // Skip common header bytes (ctrl_id already consumed, but payload may have
    // additional header). Try reading a 2-byte length prefix at various offsets.
    for offset in [0usize, 4, 8, 12] {
        if offset + 2 > data.len() { break; }
        let len = u16::from_le_bytes([data[offset], data[offset + 1]]) as usize;
        if len > 0 && len < 256 && offset + 2 + len * 2 <= data.len() {
            let bytes = &data[offset + 2..offset + 2 + len * 2];
            let u16s: Vec<u16> = bytes
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            let s = String::from_utf16_lossy(&u16s);
            if s.chars().all(|c| !c.is_control() || c == '\n' || c == '\r') && !s.is_empty() {
                return s;
            }
        }
    }
    String::new()
}
