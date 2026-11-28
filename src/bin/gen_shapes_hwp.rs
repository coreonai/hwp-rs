//! Generate a minimal HWP5 file containing drawing shapes (line, rectangle, ellipse).
//! Usage: cargo run --bin gen_shapes_hwp -- <output.hwp>

use std::io::Write;
use std::fs;
use byteorder::{LittleEndian, WriteBytesExt};
use flate2::write::DeflateEncoder;
use flate2::Compression;

const HWPTAG_BEGIN: u16 = 16;

fn make_record(tag: u16, level: u16, payload: &[u8]) -> Vec<u8> {
    let size = payload.len();
    let mut out = Vec::new();
    if size < 4096 {
        let header = (tag as u32 & 0x3FF)
            | (((level as u32) & 0x3FF) << 10)
            | (((size as u32) & 0xFFF) << 20);
        out.extend_from_slice(&header.to_le_bytes());
    } else {
        let header = (tag as u32 & 0x3FF)
            | (((level as u32) & 0x3FF) << 10)
            | (0xFFF << 20);
        out.extend_from_slice(&header.to_le_bytes());
        out.extend_from_slice(&(size as u32).to_le_bytes());
    }
    out.extend_from_slice(payload);
    out
}

fn build_doc_info() -> Vec<u8> {
    let mut records = Vec::new();

    // DOCUMENT_PROPERTIES (tag 16)
    let mut props = Vec::new();
    for _ in 0..7 { props.write_u16::<LittleEndian>(1).unwrap(); }
    for _ in 0..3 { props.write_u32::<LittleEndian>(0).unwrap(); }
    records.extend(make_record(HWPTAG_BEGIN, 0, &props));

    // ID_MAPPINGS (tag 17)
    let mut ids = vec![0u32; 24];
    ids[1] = 1; ids[2] = 1; ids[8] = 1; ids[9] = 1; ids[13] = 1; ids[14] = 1;
    let mut id_buf = Vec::new();
    for v in &ids { id_buf.write_u32::<LittleEndian>(*v).unwrap(); }
    records.extend(make_record(HWPTAG_BEGIN + 1, 0, &id_buf));

    // Korean font (tag 18)
    let font_name: Vec<u16> = "Haansoft Batang".encode_utf16().collect();
    let mut fb = Vec::new();
    fb.write_u8(0).unwrap();
    fb.write_u16::<LittleEndian>(font_name.len() as u16).unwrap();
    for ch in &font_name { fb.write_u16::<LittleEndian>(*ch).unwrap(); }
    fb.write_u8(2).unwrap(); fb.write_u8(0).unwrap();
    records.extend(make_record(HWPTAG_BEGIN + 2, 1, &fb));

    // English font (tag 19)
    let font_name2: Vec<u16> = "Arial".encode_utf16().collect();
    let mut fb2 = Vec::new();
    fb2.write_u8(0).unwrap();
    fb2.write_u16::<LittleEndian>(font_name2.len() as u16).unwrap();
    for ch in &font_name2 { fb2.write_u16::<LittleEndian>(*ch).unwrap(); }
    fb2.write_u8(2).unwrap(); fb2.write_u8(0).unwrap();
    records.extend(make_record(HWPTAG_BEGIN + 3, 1, &fb2));

    // BorderFill (tag 24)
    records.extend(make_record(HWPTAG_BEGIN + 8, 1, &[0u8; 24]));

    // CharShape (tag 25)
    let mut cs = Vec::new();
    for _ in 0..7 { cs.write_u16::<LittleEndian>(0).unwrap(); } // font IDs
    cs.extend_from_slice(&[100u8; 7]); // ratios
    cs.extend_from_slice(&[0u8; 7]);   // spacings
    cs.extend_from_slice(&[100u8; 7]); // rel sizes
    cs.extend_from_slice(&[0u8; 7]);   // offsets
    cs.write_i32::<LittleEndian>(1200).unwrap(); // height
    cs.write_u32::<LittleEndian>(0).unwrap();    // properties
    cs.write_i32::<LittleEndian>(0).unwrap();    // shadow gap
    cs.write_u32::<LittleEndian>(0).unwrap();    // shadow color
    cs.write_u32::<LittleEndian>(0).unwrap();    // underline color
    cs.write_u16::<LittleEndian>(1).unwrap();    // borderFillId
    cs.write_u32::<LittleEndian>(0).unwrap();    // strikeout color
    records.extend(make_record(HWPTAG_BEGIN + 9, 1, &cs));

    // ParaShape (tag 29)
    records.extend(make_record(HWPTAG_BEGIN + 13, 1, &[0u8; 54]));

    // Style (tag 30)
    let sn: Vec<u16> = "Normal".encode_utf16().collect();
    let mut st = Vec::new();
    st.write_u16::<LittleEndian>(sn.len() as u16).unwrap();
    for ch in &sn { st.write_u16::<LittleEndian>(*ch).unwrap(); }
    st.write_u16::<LittleEndian>(sn.len() as u16).unwrap();
    for ch in &sn { st.write_u16::<LittleEndian>(*ch).unwrap(); }
    st.extend_from_slice(&[0u8; 7]); // type, next, paraShapeId, charShapeId, langId
    records.extend(make_record(HWPTAG_BEGIN + 14, 1, &st));

    records
}

fn build_section0() -> Vec<u8> {
    let tag_para_header: u16 = HWPTAG_BEGIN + 50;
    let tag_para_text: u16 = HWPTAG_BEGIN + 51;
    let tag_para_char_shape: u16 = HWPTAG_BEGIN + 52;
    let tag_page_def: u16 = HWPTAG_BEGIN + 57;
    let tag_ctrl_header: u16 = HWPTAG_BEGIN + 55;
    let tag_shape_component: u16 = HWPTAG_BEGIN + 60;

    let mut records = Vec::new();

    // PAGE_DEF — A4
    let mut pd = Vec::new();
    for v in &[59528u32, 84188, 5670, 5670, 3600, 3600, 2070, 2070, 0, 0] {
        pd.write_u32::<LittleEndian>(*v).unwrap();
    }
    records.extend(make_record(tag_page_def, 0, &pd));

    // Helper: make para text (UTF-16LE + paragraph end)
    let make_text = |s: &str| -> Vec<u8> {
        let mut buf = Vec::new();
        for ch in s.encode_utf16() { buf.write_u16::<LittleEndian>(ch).unwrap(); }
        buf.write_u16::<LittleEndian>(0x000D).unwrap();
        buf
    };

    // Helper: make para text with drawing object anchor
    let make_text_with_obj = |before: &str| -> Vec<u8> {
        let mut buf = Vec::new();
        for ch in before.encode_utf16() { buf.write_u16::<LittleEndian>(ch).unwrap(); }
        buf.write_u16::<LittleEndian>(0x000B).unwrap(); // drawing object anchor
        for _ in 0..7 { buf.write_u16::<LittleEndian>(0).unwrap(); }
        buf.write_u16::<LittleEndian>(0x000D).unwrap();
        buf
    };

    let make_para_header = |text_u16_count: u16| -> Vec<u8> {
        let mut buf = Vec::new();
        buf.write_u32::<LittleEndian>(text_u16_count as u32).unwrap();
        buf.write_u32::<LittleEndian>(0).unwrap(); // ctrl mask
        buf.write_u32::<LittleEndian>(0).unwrap(); // para shape id
        buf.write_u16::<LittleEndian>(0).unwrap(); // style id
        buf.write_u8(0).unwrap(); // col divide
        buf.write_u16::<LittleEndian>(1).unwrap(); // char shape count
        buf.write_u16::<LittleEndian>(0).unwrap(); // range tag count
        buf.write_u16::<LittleEndian>(0).unwrap(); // line align count
        buf.write_u16::<LittleEndian>(0).unwrap(); // reserved
        buf.write_u32::<LittleEndian>(0).unwrap(); // instance id
        buf
    };

    let make_char_ref = || -> Vec<u8> {
        let mut buf = Vec::new();
        buf.write_u32::<LittleEndian>(0).unwrap();
        buf.write_u32::<LittleEndian>(0).unwrap();
        buf
    };

    let make_gso_ctrl = |width: u32, height: u32| -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(&u32::from_le_bytes(*b" osg").to_le_bytes());
        buf.extend_from_slice(&[0u8; 12]); // bytes 4-15
        buf.write_u32::<LittleEndian>(width).unwrap();
        buf.write_u32::<LittleEndian>(height).unwrap();
        buf.extend_from_slice(&[0u8; 8]);
        buf
    };

    let make_shape_comp = |tag: &[u8; 4], width: u32, height: u32| -> Vec<u8> {
        let mut buf = Vec::new();
        // HWP5 stores shape type as big-endian 4CC: "$lin" -> [0x24,0x6C,0x69,0x6E]
        // but when read as u32 LE it becomes 0x6E696C24.
        // However the existing parser uses 0x24706963 for "$pic", which means
        // HWP5 actually stores it reversed: "cip$" in memory -> LE read = 0x24706963.
        // So we must write the tag bytes reversed.
        let reversed = [tag[3], tag[2], tag[1], tag[0]];
        buf.extend_from_slice(&reversed);
        buf.extend_from_slice(&[0u8; 16]); // bytes 4-19
        buf.write_u32::<LittleEndian>(width).unwrap();
        buf.write_u32::<LittleEndian>(height).unwrap();
        buf
    };

    // Para 1: title
    let t1 = make_text("도형 테스트 문서");
    records.extend(make_record(tag_para_header, 0, &make_para_header((t1.len() / 2) as u16)));
    records.extend(make_record(tag_para_text, 1, &t1));
    records.extend(make_record(tag_para_char_shape, 1, &make_char_ref()));

    // Para 2: LINE
    let t2 = make_text_with_obj("선: ");
    records.extend(make_record(tag_para_header, 0, &make_para_header((t2.len() / 2) as u16)));
    records.extend(make_record(tag_para_text, 1, &t2));
    records.extend(make_record(tag_para_char_shape, 1, &make_char_ref()));
    records.extend(make_record(tag_ctrl_header, 1, &make_gso_ctrl(20000, 500)));
    records.extend(make_record(tag_shape_component, 2, &make_shape_comp(b"$lin", 20000, 500)));

    // Para 3: RECTANGLE
    let t3 = make_text_with_obj("사각형: ");
    records.extend(make_record(tag_para_header, 0, &make_para_header((t3.len() / 2) as u16)));
    records.extend(make_record(tag_para_text, 1, &t3));
    records.extend(make_record(tag_para_char_shape, 1, &make_char_ref()));
    records.extend(make_record(tag_ctrl_header, 1, &make_gso_ctrl(15000, 10000)));
    records.extend(make_record(tag_shape_component, 2, &make_shape_comp(b"$rec", 15000, 10000)));

    // Para 4: ELLIPSE
    let t4 = make_text_with_obj("타원: ");
    records.extend(make_record(tag_para_header, 0, &make_para_header((t4.len() / 2) as u16)));
    records.extend(make_record(tag_para_text, 1, &t4));
    records.extend(make_record(tag_para_char_shape, 1, &make_char_ref()));
    records.extend(make_record(tag_ctrl_header, 1, &make_gso_ctrl(12000, 8000)));
    records.extend(make_record(tag_shape_component, 2, &make_shape_comp(b"$ell", 12000, 8000)));

    // Para 5: end
    let t5 = make_text("끝");
    records.extend(make_record(tag_para_header, 0, &make_para_header((t5.len() / 2) as u16)));
    records.extend(make_record(tag_para_text, 1, &t5));
    records.extend(make_record(tag_para_char_shape, 1, &make_char_ref()));

    records
}

fn compress(data: &[u8]) -> Vec<u8> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data).unwrap();
    encoder.finish().unwrap()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let output_path = if args.len() > 1 {
        args[1].clone()
    } else {
        "tests/fixtures/shapes_test.hwp".to_string()
    };

    // Build FileHeader
    let mut file_header = vec![0u8; 256];
    let sig = b"HWP Document File";
    file_header[..sig.len()].copy_from_slice(sig);
    file_header[32..36].copy_from_slice(&[0, 5, 0, 5]); // version 5.0.5.0
    file_header[36..40].copy_from_slice(&1u32.to_le_bytes()); // compressed

    let doc_info_raw = build_doc_info();
    let section0_raw = build_section0();
    let doc_info = compress(&doc_info_raw);
    let section0 = compress(&section0_raw);

    // Create CFB file using cfb crate
    let file = fs::OpenOptions::new()
        .read(true).write(true).create(true).truncate(true)
        .open(&output_path).unwrap();
    let mut comp = cfb::CompoundFile::create(file).unwrap();
    comp.create_stream("/FileHeader").unwrap().write_all(&file_header).unwrap();
    comp.create_stream("/DocInfo").unwrap().write_all(&doc_info).unwrap();
    comp.create_storage("/BodyText").unwrap();
    comp.create_stream("/BodyText/Section0").unwrap().write_all(&section0).unwrap();
    comp.flush().unwrap();
    drop(comp);

    eprintln!("Generated: {}", output_path);
    eprintln!("  DocInfo: {} raw -> {} compressed", doc_info_raw.len(), doc_info.len());
    eprintln!("  Section0: {} raw -> {} compressed", section0_raw.len(), section0.len());
}
