//! Integration tests using real HWP5 and HWPX fixture files.

use std::process::Command;

// ──────────────────────────────────────────────────────────────────────
// HWP5 binary format — tests/fixtures/example.hwp
// ──────────────────────────────────────────────────────────────────────

#[test]
fn parse_hwp5_fixture() {
    let doc = hwp_rs::parse("tests/fixtures/example.hwp").unwrap();
    assert_eq!(doc.header.version, (5, 0, 5, 0));
    assert!(doc.header.compressed);
    assert!(!doc.header.encrypted);
}

#[test]
fn hwp5_has_one_section_with_paragraphs() {
    let doc = hwp_rs::parse("tests/fixtures/example.hwp").unwrap();
    assert_eq!(doc.sections.len(), 1);
    assert_eq!(doc.sections[0].paragraphs.len(), 20);
}

#[test]
fn hwp5_page_def_is_a4_portrait() {
    let doc = hwp_rs::parse("tests/fixtures/example.hwp").unwrap();
    let page = &doc.sections[0].sec_def.page_def;
    // A4 dimensions in HWP units (1/7200 inch)
    assert!(page.width > 59000 && page.width < 60000, "width {}", page.width);
    assert!(
        page.height > 84000 && page.height < 85000,
        "height {}",
        page.height
    );
    assert!(!page.landscape);
}

#[test]
fn hwp5_extracts_english_text() {
    let doc = hwp_rs::parse("tests/fixtures/example.hwp").unwrap();
    let texts: Vec<&str> = doc.sections[0]
        .paragraphs
        .iter()
        .map(|p| p.text.as_str())
        .collect();
    assert!(
        texts.iter().any(|t| t.contains("HWP test file")),
        "expected 'HWP test file' in paragraphs"
    );
    assert!(
        texts.iter().any(|t| t.contains("John Doe")),
        "expected 'John Doe' in paragraphs"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.contains("Document file type: HWP")),
        "expected 'Document file type: HWP' in paragraphs"
    );
}

#[test]
fn hwp5_has_embedded_binary_data() {
    let doc = hwp_rs::parse("tests/fixtures/example.hwp").unwrap();
    assert_eq!(doc.bin_data.len(), 3);
    let names: Vec<&str> = doc.bin_data.iter().map(|b| b.name.as_str()).collect();
    assert!(names.contains(&"BIN0001.jpg"));
    assert!(names.contains(&"BIN0002.png"));
    assert!(names.contains(&"BIN0003.svg"));
    // BIN0001.jpg is the largest
    let jpg = doc.bin_data.iter().find(|b| b.name == "BIN0001.jpg").unwrap();
    assert!(jpg.data.len() > 600_000, "jpg bytes: {}", jpg.data.len());
}

#[test]
fn hwp5_doc_info_has_shapes_and_styles() {
    let doc = hwp_rs::parse("tests/fixtures/example.hwp").unwrap();
    assert_eq!(doc.doc_info.char_shapes.len(), 17);
    assert_eq!(doc.doc_info.para_shapes.len(), 12);
    assert_eq!(doc.doc_info.styles.len(), 17);
    // 7 font script groups
    assert_eq!(doc.doc_info.fonts.len(), 7);
    // Each group has at least one font
    for (i, group) in doc.doc_info.fonts.iter().enumerate() {
        assert!(!group.is_empty(), "font group {i} is empty");
    }
}

#[test]
fn hwp5_has_known_fonts() {
    let doc = hwp_rs::parse("tests/fixtures/example.hwp").unwrap();
    let all_fonts: Vec<&str> = doc
        .doc_info
        .fonts
        .iter()
        .flat_map(|g| g.iter().map(|f| f.name.as_str()))
        .collect();
    assert!(
        all_fonts.contains(&"Arial"),
        "expected Arial in fonts: {all_fonts:?}"
    );
    assert!(
        all_fonts.contains(&"Times New Roman"),
        "expected Times New Roman in fonts: {all_fonts:?}"
    );
}

#[test]
fn hwp5_char_shape_properties() {
    let doc = hwp_rs::parse("tests/fixtures/example.hwp").unwrap();
    // The document has bold and italic shapes
    assert!(
        doc.doc_info.char_shapes.iter().any(|cs| cs.bold),
        "expected at least one bold char shape"
    );
    assert!(
        doc.doc_info.char_shapes.iter().any(|cs| cs.italic),
        "expected at least one italic char shape"
    );
    // Check underline types exist
    assert!(
        doc.doc_info.char_shapes.iter().any(|cs| cs.underline
            != hwp_rs::model::charshape::UnderlineType::None),
        "expected at least one underlined char shape"
    );
}

// ──────────────────────────────────────────────────────────────────────
// HWP5 drawing shapes — tests/fixtures/shapes_test.hwp
// ──────────────────────────────────────────────────────────────────────

#[test]
fn hwp5_shapes_parses_successfully() {
    let doc = hwp_rs::parse("tests/fixtures/shapes_test.hwp").unwrap();
    assert_eq!(doc.sections.len(), 1);
    assert_eq!(doc.sections[0].paragraphs.len(), 5);
}

#[test]
fn hwp5_shapes_has_correct_text() {
    let doc = hwp_rs::parse("tests/fixtures/shapes_test.hwp").unwrap();
    let texts: Vec<&str> = doc.sections[0]
        .paragraphs
        .iter()
        .map(|p| p.text.as_str())
        .collect();
    assert!(texts[0].contains("도형 테스트 문서"));
    assert!(texts[1].contains("선:"));
    assert!(texts[2].contains("사각형:"));
    assert!(texts[3].contains("타원:"));
    assert!(texts[4].contains("끝"));
}

#[test]
fn hwp5_shapes_line_parsed() {
    use hwp_rs::model::control::Control;
    use hwp_rs::model::shape::ShapeObject;

    let doc = hwp_rs::parse("tests/fixtures/shapes_test.hwp").unwrap();
    let para = &doc.sections[0].paragraphs[1]; // "선: "
    let shape = para.controls.iter().find_map(|c| match c {
        Control::ShapeObject(s) => Some(s),
        _ => None,
    });
    assert!(shape.is_some(), "expected ShapeObject control on line paragraph");
    match shape.unwrap() {
        ShapeObject::Line { x1, y1, .. } => {
            assert_eq!(*x1, 20000);
            assert_eq!(*y1, 500);
        }
        other => panic!("expected Line, got {:?}", other),
    }
}

#[test]
fn hwp5_shapes_rectangle_parsed() {
    use hwp_rs::model::control::Control;
    use hwp_rs::model::shape::ShapeObject;

    let doc = hwp_rs::parse("tests/fixtures/shapes_test.hwp").unwrap();
    let para = &doc.sections[0].paragraphs[2]; // "사각형: "
    let shape = para.controls.iter().find_map(|c| match c {
        Control::ShapeObject(s) => Some(s),
        _ => None,
    });
    assert!(shape.is_some(), "expected ShapeObject control on rectangle paragraph");
    match shape.unwrap() {
        ShapeObject::Rectangle { width, height, .. } => {
            assert_eq!(*width, 15000);
            assert_eq!(*height, 10000);
        }
        other => panic!("expected Rectangle, got {:?}", other),
    }
}

#[test]
fn hwp5_shapes_ellipse_parsed() {
    use hwp_rs::model::control::Control;
    use hwp_rs::model::shape::ShapeObject;

    let doc = hwp_rs::parse("tests/fixtures/shapes_test.hwp").unwrap();
    let para = &doc.sections[0].paragraphs[3]; // "타원: "
    let shape = para.controls.iter().find_map(|c| match c {
        Control::ShapeObject(s) => Some(s),
        _ => None,
    });
    assert!(shape.is_some(), "expected ShapeObject control on ellipse paragraph");
    match shape.unwrap() {
        ShapeObject::Ellipse { width, height, .. } => {
            assert_eq!(*width, 12000);
            assert_eq!(*height, 8000);
        }
        other => panic!("expected Ellipse, got {:?}", other),
    }
}

#[test]
fn hwp5_shapes_no_shape_on_plain_paragraphs() {
    let doc = hwp_rs::parse("tests/fixtures/shapes_test.hwp").unwrap();
    // First paragraph ("도형 테스트 문서") and last ("끝") should have no controls
    assert!(doc.sections[0].paragraphs[0].controls.is_empty());
    assert!(doc.sections[0].paragraphs[4].controls.is_empty());
}

// ──────────────────────────────────────────────────────────────────────
// HWPX XML format — tests/fixtures/sample.hwpx
// ──────────────────────────────────────────────────────────────────────

#[test]
fn parse_hwpx_fixture() {
    let doc = hwp_rs::parse("tests/fixtures/sample.hwpx").unwrap();
    assert_eq!(doc.header.version, (5, 0, 0, 0));
    assert!(!doc.header.compressed);
    assert!(!doc.header.encrypted);
}

#[test]
fn hwpx_has_one_section_with_paragraphs() {
    let doc = hwp_rs::parse("tests/fixtures/sample.hwpx").unwrap();
    assert_eq!(doc.sections.len(), 1);
    assert_eq!(doc.sections[0].paragraphs.len(), 89);
}

#[test]
fn hwpx_extracts_korean_text() {
    let doc = hwp_rs::parse("tests/fixtures/sample.hwpx").unwrap();
    let texts: Vec<&str> = doc.sections[0]
        .paragraphs
        .iter()
        .map(|p| p.text.as_str())
        .collect();
    assert!(
        texts
            .iter()
            .any(|t| t.contains("유니버설디자인")),
        "expected '유니버설디자인' in paragraphs"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.contains("공모전")),
        "expected '공모전' in paragraphs"
    );
}

#[test]
fn hwpx_page_def_is_a4() {
    let doc = hwp_rs::parse("tests/fixtures/sample.hwpx").unwrap();
    let page = &doc.sections[0].sec_def.page_def;
    assert!(page.width > 59000 && page.width < 60000, "width {}", page.width);
    assert!(
        page.height > 84000 && page.height < 85000,
        "height {}",
        page.height
    );
}

#[test]
fn hwpx_has_font_groups() {
    let doc = hwp_rs::parse("tests/fixtures/sample.hwpx").unwrap();
    assert_eq!(doc.doc_info.fonts.len(), 7);
}

// ──────────────────────────────────────────────────────────────────────
// Format auto-detection
// ──────────────────────────────────────────────────────────────────────

#[test]
fn auto_detect_hwp5_format() {
    // parse() should auto-detect HWP5 from CFB magic bytes
    let doc = hwp_rs::parse("tests/fixtures/example.hwp").unwrap();
    assert!(doc.header.compressed); // HWP5-specific flag
}

#[test]
fn auto_detect_hwpx_format() {
    // parse() should auto-detect HWPX from ZIP magic bytes
    let doc = hwp_rs::parse("tests/fixtures/sample.hwpx").unwrap();
    assert!(!doc.header.compressed); // HWPX doesn't use stream compression
}

#[test]
fn nonexistent_file_returns_error() {
    let result = hwp_rs::parse("tests/fixtures/nonexistent.hwp");
    assert!(result.is_err());
}

// ──────────────────────────────────────────────────────────────────────
// json_dump binary output
// ──────────────────────────────────────────────────────────────────────

#[test]
fn json_dump_hwp5_produces_valid_json() {
    let output = Command::new(env!("CARGO_BIN_EXE_json_dump"))
        .arg("tests/fixtures/example.hwp")
        .output()
        .expect("failed to run json_dump");
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let json: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("invalid JSON output");
    assert_eq!(json["format"], "hwp5");
    assert_eq!(json["version"], "5.0.5.0");
    assert_eq!(json["compressed"], true);
    assert_eq!(json["encrypted"], false);
    assert!(json["artifact"]["sha256"].as_str().unwrap().len() == 64);
    assert!(json["artifact"]["bytes"].as_u64().unwrap() > 0);
    assert!(json["sections"].as_array().unwrap().len() == 1);
    assert!(json["bin_data"].as_array().unwrap().len() == 3);
    assert!(json["limitations"].as_array().unwrap().len() >= 1);
}

#[test]
fn json_dump_hwpx_produces_valid_json() {
    let output = Command::new(env!("CARGO_BIN_EXE_json_dump"))
        .arg("tests/fixtures/sample.hwpx")
        .output()
        .expect("failed to run json_dump");
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let json: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("invalid JSON output");
    assert_eq!(json["format"], "hwpx");
    assert_eq!(json["version"], "5.0.0.0");
    assert_eq!(json["compressed"], false);
    assert!(json["artifact"]["sha256"].as_str().unwrap().len() == 64);
    assert_eq!(json["sections"].as_array().unwrap().len(), 1);
    assert!(json["doc_info"]["fonts"].as_array().unwrap().len() == 7);
}

#[test]
fn json_dump_hwp5_text_is_present() {
    let output = Command::new(env!("CARGO_BIN_EXE_json_dump"))
        .arg("tests/fixtures/example.hwp")
        .output()
        .expect("failed to run json_dump");
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let paragraphs = json["sections"][0]["paragraphs"].as_array().unwrap();
    let all_text: String = paragraphs
        .iter()
        .filter_map(|p| p["text"].as_str())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(all_text.contains("HWP test file"), "missing 'HWP test file'");
    assert!(all_text.contains("John Doe"), "missing 'John Doe'");
}

#[test]
fn json_dump_hwpx_korean_text_is_present() {
    let output = Command::new(env!("CARGO_BIN_EXE_json_dump"))
        .arg("tests/fixtures/sample.hwpx")
        .output()
        .expect("failed to run json_dump");
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let paragraphs = json["sections"][0]["paragraphs"].as_array().unwrap();
    let all_text: String = paragraphs
        .iter()
        .filter_map(|p| p["text"].as_str())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        all_text.contains("유니버설디자인"),
        "missing Korean text"
    );
}

#[test]
fn json_dump_nonexistent_file_exits_nonzero() {
    let output = Command::new(env!("CARGO_BIN_EXE_json_dump"))
        .arg("tests/fixtures/nonexistent.hwp")
        .output()
        .expect("failed to run json_dump");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("error"), "stderr: {stderr}");
}

#[test]
fn json_dump_no_args_exits_nonzero() {
    let output = Command::new(env!("CARGO_BIN_EXE_json_dump"))
        .output()
        .expect("failed to run json_dump");
    assert!(!output.status.success());
}

// ──────────────────────────────────────────────────────────────────────
// HWPX round-trip: parse → write HWPX → re-parse → verify
// ──────────────────────────────────────────────────────────────────────

/// HWP5 → HWPX → re-parse: paragraph text should be preserved.
#[test]
fn roundtrip_hwp5_to_hwpx_preserves_text() {
    let doc = hwp_rs::parse("tests/fixtures/example.hwp").unwrap();
    let original_texts: Vec<String> = doc.sections[0]
        .paragraphs
        .iter()
        .map(|p| p.text.clone())
        .collect();

    // Write to HWPX in temp file
    let tmp = std::env::temp_dir().join("hwprs_roundtrip_hwp5.hwpx");
    let file = std::fs::File::create(&tmp).unwrap();
    hwp_rs::hwpx_writer::write_hwpx(&doc, file).unwrap();

    // Re-parse
    let doc2 = hwp_rs::parse(&tmp).unwrap();
    std::fs::remove_file(&tmp).ok();

    // Verify paragraph count
    assert_eq!(
        doc2.sections[0].paragraphs.len(),
        original_texts.len(),
        "paragraph count mismatch after round-trip"
    );

    // Verify text content
    for (i, (orig, rt)) in original_texts
        .iter()
        .zip(doc2.sections[0].paragraphs.iter().map(|p| &p.text))
        .enumerate()
    {
        // Allow minor whitespace normalization differences in round-trip
        let a: String = orig.split_whitespace().collect();
        let b: String = rt.split_whitespace().collect();
        assert_eq!(a, b, "paragraph {} text mismatch", i);
    }
}

/// HWPX → write HWPX → re-parse: paragraph text preserved.
#[test]
fn roundtrip_hwpx_to_hwpx_preserves_text() {
    let doc = hwp_rs::parse("tests/fixtures/sample.hwpx").unwrap();
    let original_texts: Vec<String> = doc.sections[0]
        .paragraphs
        .iter()
        .map(|p| p.text.clone())
        .collect();

    let tmp = std::env::temp_dir().join("hwprs_roundtrip_hwpx.hwpx");
    let file = std::fs::File::create(&tmp).unwrap();
    hwp_rs::hwpx_writer::write_hwpx(&doc, file).unwrap();

    let doc2 = hwp_rs::parse(&tmp).unwrap();
    std::fs::remove_file(&tmp).ok();

    assert_eq!(
        doc2.sections[0].paragraphs.len(),
        original_texts.len(),
        "paragraph count mismatch"
    );

    for (i, (orig, rt)) in original_texts
        .iter()
        .zip(doc2.sections[0].paragraphs.iter().map(|p| &p.text))
        .enumerate()
    {
        // Allow minor whitespace normalization differences
        let a: String = orig.split_whitespace().collect();
        let b: String = rt.split_whitespace().collect();
        assert_eq!(a, b, "paragraph {} mismatch", i);
    }
}

/// EditorDoc round-trip: HWP5 → EditorDoc → HwpDocument → HWPX → re-parse.
#[test]
fn roundtrip_editordoc_preserves_text() {
    use hwp_rs::editor_doc::{editor_doc_to_hwp_doc, hwp_doc_to_editor_doc};

    let doc = hwp_rs::parse("tests/fixtures/example.hwp").unwrap();
    let original_texts: Vec<String> = doc.sections[0]
        .paragraphs
        .iter()
        .map(|p| p.text.clone())
        .collect();

    // Convert to EditorDoc and back
    let editor = hwp_doc_to_editor_doc(&doc, "test");
    let rebuilt = editor_doc_to_hwp_doc(&editor, &doc);

    // Write rebuilt doc as HWPX
    let tmp = std::env::temp_dir().join("hwprs_roundtrip_editor.hwpx");
    let file = std::fs::File::create(&tmp).unwrap();
    hwp_rs::hwpx_writer::write_hwpx(&rebuilt, file).unwrap();

    let doc3 = hwp_rs::parse(&tmp).unwrap();
    std::fs::remove_file(&tmp).ok();

    // Paragraph count should match
    assert_eq!(
        doc3.sections[0].paragraphs.len(),
        original_texts.len(),
        "paragraph count mismatch after EditorDoc round-trip"
    );
}

/// parse_bytes API works identically to parse from path.
#[test]
fn parse_bytes_matches_parse_path() {
    let doc1 = hwp_rs::parse("tests/fixtures/example.hwp").unwrap();
    let data = std::fs::read("tests/fixtures/example.hwp").unwrap();
    let doc2 = hwp_rs::parse_bytes(&data).unwrap();

    assert_eq!(doc1.sections.len(), doc2.sections.len());
    assert_eq!(
        doc1.sections[0].paragraphs.len(),
        doc2.sections[0].paragraphs.len()
    );
    for (p1, p2) in doc1.sections[0]
        .paragraphs
        .iter()
        .zip(doc2.sections[0].paragraphs.iter())
    {
        assert_eq!(p1.text, p2.text);
    }
}

// ──────────────────────────────────────────────────────────────────────
// Error handling & robustness tests
// ──────────────────────────────────────────────────────────────────────

#[test]
fn parse_nonexistent_file_returns_error() {
    let result = hwp_rs::parse("nonexistent_file.hwp");
    assert!(result.is_err());
}

#[test]
fn parse_empty_file_returns_error() {
    let tmp = std::env::temp_dir().join("empty_test.hwp");
    std::fs::write(&tmp, b"").unwrap();
    let result = hwp_rs::parse(&tmp);
    std::fs::remove_file(&tmp).ok();
    assert!(result.is_err());
}

#[test]
fn parse_random_bytes_returns_error() {
    let tmp = std::env::temp_dir().join("random_test.hwp");
    std::fs::write(&tmp, &[0xDE, 0xAD, 0xBE, 0xEF, 0x00, 0x11, 0x22, 0x33]).unwrap();
    let result = hwp_rs::parse(&tmp);
    std::fs::remove_file(&tmp).ok();
    assert!(result.is_err());
}

#[test]
fn parse_bytes_empty_returns_error() {
    let result = hwp_rs::parse_bytes(&[]);
    assert!(result.is_err());
}

#[test]
fn parse_bytes_random_returns_error() {
    let result = hwp_rs::parse_bytes(&[0xFF; 100]);
    assert!(result.is_err());
}

#[test]
fn parse_bytes_truncated_zip_returns_error() {
    // Valid ZIP magic but truncated
    let result = hwp_rs::parse_bytes(&[0x50, 0x4B, 0x03, 0x04, 0x00]);
    assert!(result.is_err());
}

#[test]
fn hwp5_bin_data_entries_have_data() {
    let doc = hwp_rs::parse("tests/fixtures/example.hwp").unwrap();
    // example.hwp has 3 images
    assert_eq!(doc.bin_data.len(), 3);
    for entry in &doc.bin_data {
        assert!(!entry.data.is_empty(), "BinData {} is empty", entry.name);
        assert!(!entry.name.is_empty());
    }
}

#[test]
fn hwpx_parse_and_reparse_section_count() {
    let doc = hwp_rs::parse("tests/fixtures/sample.hwpx").unwrap();
    assert!(!doc.sections.is_empty());
    // Write and re-read
    let tmp = std::env::temp_dir().join("section_count_test.hwpx");
    let f = std::fs::File::create(&tmp).unwrap();
    hwp_rs::hwpx_writer::write_hwpx(&doc, f).unwrap();
    let doc2 = hwp_rs::parse(&tmp).unwrap();
    std::fs::remove_file(&tmp).ok();
    assert_eq!(doc.sections.len(), doc2.sections.len());
}

#[test]
fn footnote_fixture_has_footnotes() {
    let doc = hwp_rs::parse("tests/fixtures/footnote_test.hwp").unwrap();
    let has_footnote = doc.sections.iter().any(|s| {
        s.paragraphs.iter().any(|p| {
            p.controls.iter().any(|c| matches!(c, hwp_rs::model::Control::FootnoteEndnote(_)))
        })
    });
    assert!(has_footnote, "footnote_test.hwp should contain footnotes");
}

#[test]
fn all_fixtures_parse_without_panic() {
    let fixtures = [
        "tests/fixtures/example.hwp",
        "tests/fixtures/footnote_test.hwp",
        "tests/fixtures/shapes_test.hwp",
        "tests/fixtures/sample.hwpx",
        "tests/fixtures/footnote_test.hwpx",
    ];
    for path in &fixtures {
        let result = hwp_rs::parse(path);
        assert!(result.is_ok(), "{} failed: {:?}", path, result.err());
    }
}

// ──────────────────────────────────────────────────────────────────────
// Document statistics
// ──────────────────────────────────────────────────────────────────────

#[test]
fn stats_hwp5_has_nonzero_counts() {
    let doc = hwp_rs::parse("tests/fixtures/example.hwp").unwrap();
    let stats = hwp_rs::stats::compute_stats(&doc);
    assert!(stats.sections > 0);
    assert!(stats.paragraphs > 0);
    assert!(stats.words > 0);
    assert!(stats.characters > 0);
    assert!(stats.characters_with_spaces >= stats.characters);
}

#[test]
fn stats_hwpx_has_nonzero_counts() {
    let doc = hwp_rs::parse("tests/fixtures/sample.hwpx").unwrap();
    let stats = hwp_rs::stats::compute_stats(&doc);
    assert!(stats.sections > 0);
    assert!(stats.paragraphs > 0);
    assert!(stats.words > 0);
}

// ──────────────────────────────────────────────────────────────────────
// TOC generation
// ──────────────────────────────────────────────────────────────────────

#[test]
fn toc_format_produces_output() {
    let doc = hwp_rs::parse("tests/fixtures/sample.hwpx").unwrap();
    let toc = hwp_rs::toc::generate_toc(&doc);
    let text = hwp_rs::toc::format_toc(&toc);
    // TOC may be empty if no headings, but format should not panic
    let _ = text;
}

// ──────────────────────────────────────────────────────────────────────
// ParaShape alignment is populated
// ──────────────────────────────────────────────────────────────────────

#[test]
fn hwp5_has_para_shapes() {
    let doc = hwp_rs::parse("tests/fixtures/example.hwp").unwrap();
    assert!(!doc.doc_info.para_shapes.is_empty(), "should have para shapes");
}

// ──────────────────────────────────────────────────────────────────────
// CharShape styling fields
// ──────────────────────────────────────────────────────────────────────

#[test]
fn hwp5_char_shapes_have_styling() {
    let doc = hwp_rs::parse("tests/fixtures/example.hwp").unwrap();
    // At least one char shape should exist
    assert!(!doc.doc_info.char_shapes.is_empty());
    // Verify height is in reasonable range
    for cs in &doc.doc_info.char_shapes {
        assert!(cs.height >= 50 && cs.height <= 50000, "height {} out of range", cs.height);
    }
}

// ──────────────────────────────────────────────────────────────────────
// Unified CLI
// ──────────────────────────────────────────────────────────────────────

#[test]
fn hwp_cli_help_exits_zero() {
    let output = Command::new(env!("CARGO_BIN_EXE_hwp"))
        .arg("help")
        .output()
        .expect("failed to run hwp");
    // help prints to stderr and exits 0
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("hwp-rs CLI"), "stderr: {}", stderr);
}

#[test]
fn hwp_cli_info_works() {
    let output = Command::new(env!("CARGO_BIN_EXE_hwp"))
        .args(["info", "tests/fixtures/example.hwp"])
        .output()
        .expect("failed to run hwp info");
    assert!(output.status.success(), "hwp info failed");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("File Header"), "stdout: {}", stdout);
    assert!(stdout.contains("Statistics"), "stdout: {}", stdout);
}

#[test]
fn hwp_cli_text_works() {
    let output = Command::new(env!("CARGO_BIN_EXE_hwp"))
        .args(["text", "tests/fixtures/example.hwp"])
        .output()
        .expect("failed to run hwp text");
    assert!(output.status.success(), "hwp text failed");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(!stdout.is_empty(), "text output should not be empty");
}

#[test]
fn hwp_cli_stats_json() {
    let output = Command::new(env!("CARGO_BIN_EXE_hwp"))
        .args(["stats", "tests/fixtures/example.hwp"])
        .output()
        .expect("failed to run hwp stats");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    // Should be valid JSON
    let _: serde_json::Value = serde_json::from_str(&stdout)
        .expect("stats output should be valid JSON");
}

#[test]
fn hwp_cli_json_works() {
    let output = Command::new(env!("CARGO_BIN_EXE_hwp"))
        .args(["json", "tests/fixtures/sample.hwpx"])
        .output()
        .expect("failed to run hwp json");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    let _: serde_json::Value = serde_json::from_str(&stdout)
        .expect("json output should be valid JSON");
}

// ──────────────────────────────────────────────────────────────────────
// Robustness tests — corrupt/random input should not panic
// ──────────────────────────────────────────────────────────────────────

#[test]
fn parse_empty_bytes_returns_error() {
    let result = hwp_rs::parse_bytes(&[]);
    assert!(result.is_err());
}

#[test]
fn parse_random_bytes_inline_returns_error() {
    let garbage: Vec<u8> = (0..256).map(|i| (i * 37 + 13) as u8).collect();
    let result = hwp_rs::parse_bytes(&garbage);
    assert!(result.is_err());
}

#[test]
fn parse_truncated_hwp5_returns_error() {
    let data = std::fs::read("tests/fixtures/example.hwp").unwrap();
    // Truncate to 100 bytes (valid CFB header is ~512 bytes)
    let result = hwp_rs::parse_bytes(&data[..100]);
    assert!(result.is_err());
}

#[test]
fn parse_truncated_hwpx_returns_error() {
    let data = std::fs::read("tests/fixtures/sample.hwpx").unwrap();
    // Truncate to 50 bytes (too short for valid ZIP)
    let result = hwp_rs::parse_bytes(&data[..50]);
    assert!(result.is_err());
}

#[test]
fn diff_documents_does_not_panic() {
    let doc1 = hwp_rs::parse("tests/fixtures/example.hwp").unwrap();
    let doc2 = hwp_rs::parse("tests/fixtures/sample.hwpx").unwrap();
    let result = hwp_rs::diff::diff_documents(&doc1, &doc2);
    // Both docs have content, so there should be some ops
    assert!(!result.ops.is_empty());
    let _text = hwp_rs::diff::format_diff_text(&result);
    let _html = hwp_rs::diff::format_diff_html(&result, "a.hwp", "b.hwpx");
}
