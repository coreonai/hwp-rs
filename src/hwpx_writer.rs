//! HWPX writer — serialize [`HwpDocument`] to ZIP/XML HWPX format.

use std::io::{Seek, Write};

use quick_xml::events::{BytesDecl, BytesEnd, BytesStart, BytesText, Event};
use quick_xml::Writer;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use crate::model::charshape::{CharShape, StrikeoutType, UnderlineType};
use crate::model::control::Control;
use crate::model::parashape::{Alignment, ParaShape, SpacingType};
use crate::model::shape::ShapeObject;
use crate::model::table::{Cell, Table};
use crate::model::{DocInfo, HwpDocument, Paragraph, Section};

const NS_HH: &str = "http://www.hancom.co.kr/hwpml/2011/head";
const NS_HP: &str = "http://www.hancom.co.kr/hwpml/2011/paragraph";
const NS_HS: &str = "http://www.hancom.co.kr/hwpml/2011/section";
const NS_HC: &str = "http://www.hancom.co.kr/hwpml/2011/core";
const NS_HA: &str = "http://www.hancom.co.kr/hwpml/2011/app";
const NS_OPF: &str = "http://www.idpf.org/2007/opf/";

/// Write an [`HwpDocument`] as an HWPX ZIP archive.
pub fn write_hwpx<W: Write + Seek>(doc: &HwpDocument, writer: W) -> crate::Result<()> {
    // Ensure DocInfo has at least one CharShape and ParaShape so Hancom can render text
    let mut doc_info = doc.doc_info.clone();
    if doc_info.char_shapes.is_empty() {
        let mut cs = CharShape::default();
        cs.height = 1000; // 10pt in HWP units (100 = 1pt)
        doc_info.char_shapes.push(cs);
    }
    // Fix charshapes with broken values
    for cs in &mut doc_info.char_shapes {
        if cs.height == 0 {
            cs.height = 1000;
        }
        // Ensure font ratios are non-zero (0 means invisible text)
        for r in &mut cs.font_ratios {
            if *r == 0 {
                *r = 100;
            }
        }
        // Ensure relative sizes are non-zero
        for r in &mut cs.font_rel_sizes {
            if *r == 0 {
                *r = 100;
            }
        }
    }
    // Ensure all 7 font scripts have at least one font
    {
        use crate::model::FontFace;
        while doc_info.fonts.len() < 7 {
            doc_info.fonts.push(Vec::new());
        }
        // HANGUL (index 0) must have a Korean-capable font
        const KOREAN_FALLBACK: &str = "맑은 고딕";
        let has_korean_font = doc_info.fonts[0].iter().any(|f| {
            let n = f.name.as_str();
            // Common Korean-capable fonts
            n.contains("고딕") || n.contains("명조") || n.contains("바탕") || n.contains("돋움")
                || n.contains("굴림") || n.contains("궁서") || n.contains("함초롬")
                || n.starts_with("Malgun") || n.starts_with("Nanum") || n.starts_with("본")
                || n.starts_with("Noto Sans KR") || n.starts_with("Noto Serif KR")
                || n.starts_with("KoPub") || n.starts_with("Pretendard")
        });
        if doc_info.fonts[0].is_empty() || !has_korean_font {
            doc_info.fonts[0].insert(0, FontFace {
                name: KOREAN_FALLBACK.to_string(),
                ..Default::default()
            });
        }
        // For other scripts, use any existing font or "맑은 고딕"
        let fallback_name = doc_info.fonts.iter()
            .flat_map(|f| f.iter())
            .map(|f| f.name.clone())
            .next()
            .unwrap_or_else(|| KOREAN_FALLBACK.to_string());
        for fonts in &mut doc_info.fonts[1..] {
            if fonts.is_empty() {
                fonts.push(FontFace {
                    name: fallback_name.clone(),
                    ..Default::default()
                });
            }
        }
    }
    if doc_info.para_shapes.is_empty() {
        let mut ps = ParaShape::default();
        ps.line_spacing = 160;
        ps.line_spacing_type = SpacingType::Percent;
        doc_info.para_shapes.push(ps);
    }
    // Sanitize parashapes with broken/garbage values
    for ps in &mut doc_info.para_shapes {
        // line_spacing=0 with Percent type means invisible text
        if ps.line_spacing <= 0 && matches!(ps.line_spacing_type, SpacingType::Percent) {
            ps.line_spacing = 160;
        }
        // Clamp clearly garbage values (> 10 million HWP units ≈ >70cm)
        const MAX_HWP: i32 = 10_000_000;
        if ps.indent.abs() > MAX_HWP { ps.indent = 0; }
        if ps.space_before.abs() > MAX_HWP { ps.space_before = 0; }
        if ps.space_after.abs() > MAX_HWP { ps.space_after = 0; }
        if ps.margin_left.abs() > MAX_HWP { ps.margin_left = 0; }
        if ps.margin_right.abs() > MAX_HWP { ps.margin_right = 0; }
        // tab_def_id and border_fill_id should be small indices
        if ps.tab_def_id > 1000 { ps.tab_def_id = 0; }
        if ps.border_fill_id > 1000 { ps.border_fill_id = 0; }
    }

    let mut zip = ZipWriter::new(writer);

    // 1. mimetype (uncompressed)
    zip.start_file("mimetype", SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored))?;
    zip.write_all(b"application/hwp+zip")?;

    let deflated = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    // 2. version.xml
    zip.start_file("version.xml", deflated)?;
    write_version_xml(&mut zip)?;

    // 3. META-INF/container.xml
    zip.add_directory("META-INF", deflated)?;
    zip.start_file("META-INF/container.xml", deflated)?;
    write_container_xml(&mut zip)?;

    // 4. Contents/content.hpf
    zip.add_directory("Contents", deflated)?;
    zip.start_file("Contents/content.hpf", deflated)?;
    write_content_hpf(&mut zip, doc)?;

    // 5. Contents/header.xml
    zip.start_file("Contents/header.xml", deflated)?;
    write_header_xml(&mut zip, &doc_info, doc.sections.len())?;

    // 6. Contents/section*.xml
    for (i, section) in doc.sections.iter().enumerate() {
        zip.start_file(format!("Contents/section{}.xml", i), deflated)?;
        write_section_xml(&mut zip, section, &doc_info, i == 0)?;
    }

    // 7. settings.xml
    zip.start_file("settings.xml", deflated)?;
    write_settings_xml(&mut zip)?;

    // 8. META-INF/manifest.xml
    zip.start_file("META-INF/manifest.xml", deflated)?;
    write_manifest_xml(&mut zip)?;

    // 9. BinData/*
    if !doc.bin_data.is_empty() {
        zip.add_directory("BinData", deflated)?;
        for entry in &doc.bin_data {
            zip.start_file(format!("BinData/{}", entry.name), deflated)?;
            zip.write_all(&entry.data)?;
        }
    }

    zip.finish()?;
    Ok(())
}

// ── Helpers ──────────────────────────────────────────────────────────

fn xml_header<W: Write>(w: &mut W) -> crate::Result<()> {
    let mut xw = Writer::new(w);
    xw.write_event(Event::Decl(BytesDecl::new("1.0", Some("UTF-8"), Some("yes"))))?;
    Ok(())
}

fn write_version_xml<W: Write>(w: &mut W) -> crate::Result<()> {
    xml_header(w)?;
    w.write_all(b"\n<hv:HCFVersion xmlns:hv=\"http://www.hancom.co.kr/hwpml/2011/version\" tagetApplication=\"WORDPROCESSOR\" major=\"5\" minor=\"1\" micro=\"1\" buildNumber=\"0\" os=\"1\" xmlVersion=\"1.5\" application=\"hwp-rs\" appVersion=\"0.2.0\"/>")?;
    Ok(())
}

fn write_settings_xml<W: Write>(w: &mut W) -> crate::Result<()> {
    xml_header(w)?;
    w.write_all(br#"
<ha:ApplicationSetting xmlns:ha="http://www.hancom.co.kr/hwpml/2011/app">
  <ha:CaretPosition listId="0" paraId="0" pos="0"/>
</ha:ApplicationSetting>"#)?;
    Ok(())
}

fn write_manifest_xml<W: Write>(w: &mut W) -> crate::Result<()> {
    xml_header(w)?;
    w.write_all(br#"
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0">
  <manifest:file-entry manifest:full-path="/" manifest:media-type="application/hwp+zip"/>
</manifest:manifest>"#)?;
    Ok(())
}

fn write_container_xml<W: Write>(w: &mut W) -> crate::Result<()> {
    xml_header(w)?;
    w.write_all(br#"
<ocf:container xmlns:ocf="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:hpf="http://www.hancom.co.kr/schema/2011/hpf">
  <ocf:rootfiles>
    <ocf:rootfile full-path="Contents/content.hpf" media-type="application/hwpml-package+xml"/>
  </ocf:rootfiles>
</ocf:container>"#)?;
    Ok(())
}

fn write_content_hpf<W: Write>(w: &mut W, doc: &HwpDocument) -> crate::Result<()> {
    xml_header(w)?;
    let mut xw = Writer::new_with_indent(w, b' ', 2);

    let mut pkg = BytesStart::new("opf:package");
    pkg.push_attribute(("xmlns:opf", NS_OPF));
    pkg.push_attribute(("xmlns:hh", NS_HH));
    pkg.push_attribute(("xmlns:hp", NS_HP));
    pkg.push_attribute(("xmlns:hs", NS_HS));
    pkg.push_attribute(("xmlns:hc", NS_HC));
    pkg.push_attribute(("xmlns:ha", NS_HA));
    pkg.push_attribute(("version", "1.5"));
    pkg.push_attribute(("unique-identifier", "bookid"));
    xw.write_event(Event::Start(pkg))?;

    // metadata
    xw.write_event(Event::Start(BytesStart::new("opf:metadata")))?;
    xw.write_event(Event::Start(BytesStart::new("opf:title")))?;
    xw.write_event(Event::Text(BytesText::new("Untitled")))?;
    xw.write_event(Event::End(BytesEnd::new("opf:title")))?;
    xw.write_event(Event::Start(BytesStart::new("opf:language")))?;
    xw.write_event(Event::Text(BytesText::new("ko")))?;
    xw.write_event(Event::End(BytesEnd::new("opf:language")))?;
    xw.write_event(Event::End(BytesEnd::new("opf:metadata")))?;

    // manifest
    xw.write_event(Event::Start(BytesStart::new("opf:manifest")))?;
    write_manifest_item(&mut xw, "header", "Contents/header.xml")?;
    for i in 0..doc.sections.len() {
        write_manifest_item(&mut xw, &format!("section{}", i), &format!("Contents/section{}.xml", i))?;
    }
    write_manifest_item(&mut xw, "settings", "settings.xml")?;
    for entry in &doc.bin_data {
        let mut item = BytesStart::new("opf:item");
        item.push_attribute(("id", entry.name.as_str()));
        item.push_attribute(("href", format!("BinData/{}", entry.name).as_str()));
        // Guess media type from extension
        let media = guess_media_type(&entry.name);
        item.push_attribute(("media-type", media));
        xw.write_event(Event::Empty(item))?;
    }
    xw.write_event(Event::End(BytesEnd::new("opf:manifest")))?;

    // spine
    xw.write_event(Event::Start(BytesStart::new("opf:spine")))?;
    let mut header_ref = BytesStart::new("opf:itemref");
    header_ref.push_attribute(("idref", "header"));
    header_ref.push_attribute(("linear", "yes"));
    xw.write_event(Event::Empty(header_ref))?;
    for i in 0..doc.sections.len() {
        let mut sec_ref = BytesStart::new("opf:itemref");
        sec_ref.push_attribute(("idref", &*format!("section{}", i)));
        sec_ref.push_attribute(("linear", "yes"));
        xw.write_event(Event::Empty(sec_ref))?;
    }
    xw.write_event(Event::End(BytesEnd::new("opf:spine")))?;

    xw.write_event(Event::End(BytesEnd::new("opf:package")))?;
    Ok(())
}

fn guess_media_type(name: &str) -> &'static str {
    let lower = name.to_lowercase();
    if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".gif") {
        "image/gif"
    } else if lower.ends_with(".bmp") {
        "image/bmp"
    } else if lower.ends_with(".tif") || lower.ends_with(".tiff") {
        "image/tiff"
    } else if lower.ends_with(".wmf") {
        "application/x-wmf"
    } else if lower.ends_with(".emf") {
        "application/x-emf"
    } else {
        "application/octet-stream"
    }
}

fn write_manifest_item<W: Write>(xw: &mut Writer<W>, id: &str, href: &str) -> crate::Result<()> {
    let mut item = BytesStart::new("opf:item");
    item.push_attribute(("id", id));
    item.push_attribute(("href", href));
    item.push_attribute(("media-type", "application/xml"));
    xw.write_event(Event::Empty(item))?;
    Ok(())
}

// ── header.xml ───────────────────────────────────────────────────────

fn write_header_xml<W: Write>(w: &mut W, di: &DocInfo, sec_count: usize) -> crate::Result<()> {
    xml_header(w)?;
    let mut xw = Writer::new_with_indent(w, b' ', 2);

    let mut head = BytesStart::new("hh:head");
    head.push_attribute(("xmlns:hh", NS_HH));
    head.push_attribute(("xmlns:hc", NS_HC));
    head.push_attribute(("xmlns:hp", NS_HP));
    head.push_attribute(("xmlns:hs", NS_HS));
    head.push_attribute(("xmlns:ha", NS_HA));
    head.push_attribute(("version", "1.5"));
    head.push_attribute(("secCnt", &*sec_count.max(1).to_string()));
    xw.write_event(Event::Start(head))?;

    // beginNum
    let mut bn = BytesStart::new("hh:beginNum");
    bn.push_attribute(("page", "1"));
    bn.push_attribute(("footnote", "1"));
    bn.push_attribute(("endnote", "1"));
    bn.push_attribute(("pic", "1"));
    bn.push_attribute(("tbl", "1"));
    bn.push_attribute(("equation", "1"));
    xw.write_event(Event::Empty(bn))?;

    xw.write_event(Event::Start(BytesStart::new("hh:refList")))?;

    // fontfaces
    write_fontfaces(&mut xw, di)?;

    // borderFills
    write_border_fills(&mut xw, di)?;

    // charShapes
    write_char_shapes(&mut xw, di)?;

    // paraShapes
    write_para_shapes(&mut xw, di)?;

    // styles
    write_styles(&mut xw, di)?;

    // binDataDefs
    if !di.bin_data_defs.is_empty() {
        let mut bd = BytesStart::new("hh:binDataDefs");
        bd.push_attribute(("itemCnt", &*di.bin_data_defs.len().to_string()));
        xw.write_event(Event::Start(bd))?;
        for (i, def) in di.bin_data_defs.iter().enumerate() {
            let mut el = BytesStart::new("hh:binDataDef");
            el.push_attribute(("id", &*(i + 1).to_string()));
            el.push_attribute(("storageType", if def.storage_type == 0 { "EMBEDDING" } else { "LINK" }));
            if !def.extension.is_empty() {
                el.push_attribute(("extension", def.extension.as_str()));
            }
            xw.write_event(Event::Empty(el))?;
        }
        xw.write_event(Event::End(BytesEnd::new("hh:binDataDefs")))?;
    }

    xw.write_event(Event::End(BytesEnd::new("hh:refList")))?;
    xw.write_event(Event::End(BytesEnd::new("hh:head")))?;
    Ok(())
}

const SCRIPT_NAMES: [&str; 7] = ["HANGUL", "LATIN", "HANJA", "JAPANESE", "OTHER", "SYMBOL", "USER"];
const SCRIPT_ATTRS: [&str; 7] = ["hangul", "latin", "hanja", "japanese", "other", "symbol", "user"];

fn write_fontfaces<W: Write>(xw: &mut Writer<W>, di: &DocInfo) -> crate::Result<()> {
    let mut ff = BytesStart::new("hh:fontfaces");
    ff.push_attribute(("itemCnt", "7"));
    xw.write_event(Event::Start(ff))?;

    for (si, script) in SCRIPT_NAMES.iter().enumerate() {
        let fonts = di.fonts.get(si);
        let count = fonts.map(|f| f.len()).unwrap_or(0);

        let mut face = BytesStart::new("hh:fontface");
        face.push_attribute(("lang", *script));
        face.push_attribute(("fontCnt", &*count.to_string()));

        if count == 0 {
            xw.write_event(Event::Empty(face))?;
        } else {
            xw.write_event(Event::Start(face))?;
            for (fi, font) in fonts.unwrap().iter().enumerate() {
                let mut f = BytesStart::new("hh:font");
                f.push_attribute(("id", &*fi.to_string()));
                f.push_attribute(("face", font.name.as_str()));
                f.push_attribute(("type", "TTF"));
                f.push_attribute(("isEmbedded", "0"));
                xw.write_event(Event::Empty(f))?;
            }
            xw.write_event(Event::End(BytesEnd::new("hh:fontface")))?;
        }
    }

    xw.write_event(Event::End(BytesEnd::new("hh:fontfaces")))?;
    Ok(())
}

fn write_border_fills<W: Write>(xw: &mut Writer<W>, di: &DocInfo) -> crate::Result<()> {
    let mut bf = BytesStart::new("hh:borderFills");
    bf.push_attribute(("itemCnt", &*di.border_fills.len().to_string()));
    xw.write_event(Event::Start(bf))?;

    for (i, fill) in di.border_fills.iter().enumerate() {
        let mut el = BytesStart::new("hh:borderFill");
        el.push_attribute(("id", &*(i + 1).to_string()));
        el.push_attribute(("threeD", "0"));
        el.push_attribute(("shadow", "0"));
        el.push_attribute(("centerLine", "NONE"));
        el.push_attribute(("breakCellSeparateLine", "0"));
        xw.write_event(Event::Start(el))?;

        // borders
        for (name, btype, bwidth, color) in [
            ("hh:leftBorder", fill.border_type_left, fill.border_width_left, fill.border_color_left),
            ("hh:rightBorder", fill.border_type_right, fill.border_width_right, fill.border_color_right),
            ("hh:topBorder", fill.border_type_top, fill.border_width_top, fill.border_color_top),
            ("hh:bottomBorder", fill.border_type_bottom, fill.border_width_bottom, fill.border_color_bottom),
        ] {
            let mut b = BytesStart::new(name);
            b.push_attribute(("type", border_type_str(btype)));
            b.push_attribute(("width", border_width_str(bwidth)));
            b.push_attribute(("color", &*format!("#{:06X}", color)));
            xw.write_event(Event::Empty(b))?;
        }

        // fill
        if let Some(fc) = fill.fill_color {
            xw.write_event(Event::Start(BytesStart::new("hc:fillBrush")))?;
            let mut wb = BytesStart::new("hc:winBrush");
            wb.push_attribute(("faceColor", &*format!("#{:06X}", fc)));
            wb.push_attribute(("hatchColor", "#000000"));
            wb.push_attribute(("alpha", "0"));
            xw.write_event(Event::Empty(wb))?;
            xw.write_event(Event::End(BytesEnd::new("hc:fillBrush")))?;
        }

        xw.write_event(Event::End(BytesEnd::new("hh:borderFill")))?;
    }

    xw.write_event(Event::End(BytesEnd::new("hh:borderFills")))?;
    Ok(())
}

fn border_type_str(t: u8) -> &'static str {
    match t {
        0 => "NONE",
        1 => "SOLID",
        2 => "DASH",
        3 => "DOT",
        4 => "DASH_DOT",
        5 => "DASH_DOT_DOT",
        6 => "LONG_DASH",
        7 => "CIRCLE",
        8 => "DOUBLE_SLIM",
        _ => "NONE",
    }
}

fn border_width_str(w: u8) -> &'static str {
    match w {
        0 => "0.1 mm",
        1 => "0.12 mm",
        2 => "0.12 mm",
        3 => "0.15 mm",
        4 => "0.2 mm",
        5 => "0.25 mm",
        6 => "0.4 mm",
        7 => "0.5 mm",
        8 => "0.7 mm",
        _ => "1.0 mm",
    }
}

fn write_char_shapes<W: Write>(xw: &mut Writer<W>, di: &DocInfo) -> crate::Result<()> {
    let mut cs_el = BytesStart::new("hh:charProperties");
    cs_el.push_attribute(("itemCnt", &*di.char_shapes.len().to_string()));
    xw.write_event(Event::Start(cs_el))?;

    for (i, cs) in di.char_shapes.iter().enumerate() {
        let mut el = BytesStart::new("hh:charPr");
        el.push_attribute(("id", &*i.to_string()));
        el.push_attribute(("height", &*cs.height.to_string()));
        el.push_attribute(("textColor", &*format!("#{:06X}", cs.text_color)));
        let shade = if cs.shade_color == 0xFFFFFF || cs.shade_color == 0 { "none".to_string() } else { format!("#{:06X}", cs.shade_color) };
        el.push_attribute(("shadeColor", &*shade));
        el.push_attribute(("useFontSpace", "0"));
        el.push_attribute(("useKerning", "0"));
        el.push_attribute(("symMark", "NONE"));
        el.push_attribute(("borderFillIDRef", &*cs.border_fill_id.to_string()));
        xw.write_event(Event::Start(el))?;

        // fontRef — single element with all scripts as attributes
        let mut fr = BytesStart::new("hh:fontRef");
        for (si, script) in SCRIPT_ATTRS.iter().enumerate() {
            fr.push_attribute((*script, &*cs.font_ids[si].to_string()));
        }
        xw.write_event(Event::Empty(fr))?;

        // ratio
        let mut ratio = BytesStart::new("hh:ratio");
        for (si, script) in SCRIPT_ATTRS.iter().enumerate() {
            ratio.push_attribute((*script, &*cs.font_ratios[si].to_string()));
        }
        xw.write_event(Event::Empty(ratio))?;

        // spacing
        let mut spacing = BytesStart::new("hh:spacing");
        for (si, script) in SCRIPT_ATTRS.iter().enumerate() {
            spacing.push_attribute((*script, &*cs.font_spacings[si].to_string()));
        }
        xw.write_event(Event::Empty(spacing))?;

        // relSz
        let mut relsz = BytesStart::new("hh:relSz");
        for (si, script) in SCRIPT_ATTRS.iter().enumerate() {
            relsz.push_attribute((*script, &*cs.font_rel_sizes[si].to_string()));
        }
        xw.write_event(Event::Empty(relsz))?;

        // offset
        let mut offset = BytesStart::new("hh:offset");
        for (si, script) in SCRIPT_ATTRS.iter().enumerate() {
            offset.push_attribute((*script, &*cs.font_offsets[si].to_string()));
        }
        xw.write_event(Event::Empty(offset))?;

        // underline
        let ul_type = match cs.underline {
            UnderlineType::None => "NONE",
            _ => "BOTTOM",
        };
        let ul_shape = match cs.underline {
            UnderlineType::None => "SOLID",
            UnderlineType::Single => "SOLID",
            UnderlineType::Double => "DOUBLE",
            UnderlineType::Thick => "THICK",
            UnderlineType::Dash => "DASH",
            UnderlineType::Dot => "DOT",
            UnderlineType::DashDot => "DASH_DOT",
            UnderlineType::DashDotDot => "DASH_DOT_DOT",
            UnderlineType::Long => "LONG_DASH",
            UnderlineType::DoubleWave => "DOUBLE_WAVE",
            UnderlineType::Other(_) => "SOLID",
        };
        let mut ul = BytesStart::new("hh:underline");
        ul.push_attribute(("type", ul_type));
        ul.push_attribute(("shape", ul_shape));
        ul.push_attribute(("color", "#000000"));
        xw.write_event(Event::Empty(ul))?;

        // strikeout
        let st_shape = match cs.strikeout {
            StrikeoutType::None => "NONE",
            StrikeoutType::Single => "SOLID",
            StrikeoutType::Other(_) => "SOLID",
        };
        let mut st = BytesStart::new("hh:strikeout");
        st.push_attribute(("shape", st_shape));
        st.push_attribute(("color", "#000000"));
        xw.write_event(Event::Empty(st))?;

        // outline
        let mut outline = BytesStart::new("hh:outline");
        outline.push_attribute(("type", "NONE"));
        xw.write_event(Event::Empty(outline))?;

        // shadow
        let mut shadow = BytesStart::new("hh:shadow");
        shadow.push_attribute(("type", "NONE"));
        shadow.push_attribute(("color", "#C0C0C0"));
        shadow.push_attribute(("offsetX", "10"));
        shadow.push_attribute(("offsetY", "10"));
        xw.write_event(Event::Empty(shadow))?;

        // bold
        if cs.bold {
            xw.write_event(Event::Empty(BytesStart::new("hh:bold")))?;
        }

        // italic
        if cs.italic {
            xw.write_event(Event::Empty(BytesStart::new("hh:italic")))?;
        }

        xw.write_event(Event::End(BytesEnd::new("hh:charPr")))?;
    }

    xw.write_event(Event::End(BytesEnd::new("hh:charProperties")))?;
    Ok(())
}

fn write_para_shapes<W: Write>(xw: &mut Writer<W>, di: &DocInfo) -> crate::Result<()> {
    let mut ps_el = BytesStart::new("hh:paraProperties");
    ps_el.push_attribute(("itemCnt", &*di.para_shapes.len().to_string()));
    xw.write_event(Event::Start(ps_el))?;

    for (i, ps) in di.para_shapes.iter().enumerate() {
        let mut el = BytesStart::new("hh:paraPr");
        el.push_attribute(("id", &*i.to_string()));
        el.push_attribute(("tabPrIDRef", &*ps.tab_def_id.to_string()));
        el.push_attribute(("condense", "0"));
        el.push_attribute(("fontLineHeight", "0"));
        el.push_attribute(("snapToGrid", "1"));
        el.push_attribute(("suppressLineNumbers", "0"));
        el.push_attribute(("checked", "0"));
        xw.write_event(Event::Start(el))?;

        // align
        let mut align = BytesStart::new("hh:align");
        align.push_attribute(("horizontal", align_str(ps.align)));
        align.push_attribute(("vertical", "BASELINE"));
        xw.write_event(Event::Empty(align))?;

        // heading
        let mut heading = BytesStart::new("hh:heading");
        heading.push_attribute(("type", heading_type_str(ps.heading_type as u32)));
        heading.push_attribute(("idRef", "0"));
        heading.push_attribute(("level", &*ps.heading_level.to_string()));
        xw.write_event(Event::Empty(heading))?;

        // breakSetting
        let mut brk = BytesStart::new("hh:breakSetting");
        brk.push_attribute(("breakLatinWord", "KEEP_WORD"));
        brk.push_attribute(("breakNonLatinWord", "KEEP_WORD"));
        brk.push_attribute(("widowOrphan", if ps.widow_orphan { "1" } else { "0" }));
        brk.push_attribute(("keepWithNext", if ps.keep_with_next { "1" } else { "0" }));
        brk.push_attribute(("keepLines", if ps.keep_together { "1" } else { "0" }));
        brk.push_attribute(("pageBreakBefore", if ps.page_break_before { "1" } else { "0" }));
        brk.push_attribute(("lineWrap", "BREAK"));
        xw.write_event(Event::Empty(brk))?;

        // autoSpacing
        let mut auto_sp = BytesStart::new("hh:autoSpacing");
        auto_sp.push_attribute(("eAsianEng", "0"));
        auto_sp.push_attribute(("eAsianNum", "0"));
        xw.write_event(Event::Empty(auto_sp))?;

        // margin (indent, left, right, prev=spaceBefore, next=spaceAfter)
        xw.write_event(Event::Start(BytesStart::new("hh:margin")))?;
        write_unit_el(xw, "hc:intent", ps.indent as i32)?;
        write_unit_el(xw, "hc:left", ps.margin_left as i32)?;
        write_unit_el(xw, "hc:right", ps.margin_right as i32)?;
        write_unit_el(xw, "hc:prev", ps.space_before as i32)?;
        write_unit_el(xw, "hc:next", ps.space_after as i32)?;
        xw.write_event(Event::End(BytesEnd::new("hh:margin")))?;

        // lineSpacing
        let mut ls = BytesStart::new("hh:lineSpacing");
        ls.push_attribute(("type", spacing_type_str(ps.line_spacing_type)));
        ls.push_attribute(("value", &*ps.line_spacing.to_string()));
        ls.push_attribute(("unit", "HWPUNIT"));
        xw.write_event(Event::Empty(ls))?;

        // border (using borderFillId)
        let mut border = BytesStart::new("hh:border");
        border.push_attribute(("borderFillIDRef", &*ps.border_fill_id.to_string()));
        border.push_attribute(("offsetLeft", "0"));
        border.push_attribute(("offsetRight", "0"));
        border.push_attribute(("offsetTop", "0"));
        border.push_attribute(("offsetBottom", "0"));
        xw.write_event(Event::Empty(border))?;

        xw.write_event(Event::End(BytesEnd::new("hh:paraPr")))?;
    }

    xw.write_event(Event::End(BytesEnd::new("hh:paraProperties")))?;
    Ok(())
}

fn heading_type_str(t: u32) -> &'static str {
    match t {
        0 => "NONE",
        1 => "OUTLINE",
        2 => "NUMBER",
        3 => "BULLET",
        _ => "NONE",
    }
}

fn write_unit_el<W: Write>(xw: &mut Writer<W>, tag: &str, value: i32) -> crate::Result<()> {
    let mut el = BytesStart::new(tag);
    el.push_attribute(("value", &*value.to_string()));
    el.push_attribute(("unit", "HWPUNIT"));
    xw.write_event(Event::Empty(el))?;
    Ok(())
}

fn align_str(a: Alignment) -> &'static str {
    match a {
        Alignment::Justify => "JUSTIFY",
        Alignment::Left => "LEFT",
        Alignment::Right => "RIGHT",
        Alignment::Center => "CENTER",
        Alignment::Distribute => "DISTRIBUTE",
        Alignment::DistributeSpace => "DISTRIBUTE_SPACE",
        Alignment::Other(_) => "LEFT",
    }
}

fn spacing_type_str(st: SpacingType) -> &'static str {
    match st {
        SpacingType::Percent => "PERCENT",
        SpacingType::Fixed => "FIXED",
        SpacingType::BetweenLines => "BETWEEN_LINES",
        SpacingType::AtLeast => "AT_LEAST",
    }
}

fn write_styles<W: Write>(xw: &mut Writer<W>, di: &DocInfo) -> crate::Result<()> {
    let mut s_el = BytesStart::new("hh:styles");
    s_el.push_attribute(("itemCnt", &*di.styles.len().to_string()));
    xw.write_event(Event::Start(s_el))?;

    for (i, style) in di.styles.iter().enumerate() {
        let mut el = BytesStart::new("hh:style");
        el.push_attribute(("id", &*i.to_string()));
        el.push_attribute(("name", style.name.as_str()));
        el.push_attribute(("engName", style.english_name.as_str()));
        el.push_attribute(("type", &*style.style_type.to_string()));
        el.push_attribute(("nextStyleId", &*style.next_style_id.to_string()));
        el.push_attribute(("charShapeId", &*style.char_shape_id.to_string()));
        el.push_attribute(("paraShapeId", &*style.para_shape_id.to_string()));
        xw.write_event(Event::Empty(el))?;
    }

    xw.write_event(Event::End(BytesEnd::new("hh:styles")))?;
    Ok(())
}

// ── section*.xml ─────────────────────────────────────────────────────

fn write_section_xml<W: Write>(
    w: &mut W,
    section: &Section,
    di: &DocInfo,
    is_first: bool,
) -> crate::Result<()> {
    xml_header(w)?;
    let mut xw = Writer::new_with_indent(w, b' ', 2);

    let mut sec = BytesStart::new("hs:sec");
    sec.push_attribute(("xmlns:hs", NS_HS));
    sec.push_attribute(("xmlns:hp", NS_HP));
    sec.push_attribute(("xmlns:ha", NS_HA));
    sec.push_attribute(("xmlns:hc", NS_HC));
    sec.push_attribute(("xmlns:hh", NS_HH));
    xw.write_event(Event::Start(sec))?;

    for (pi, para) in section.paragraphs.iter().enumerate() {
        let include_sec_pr = is_first && pi == 0;
        write_paragraph(&mut xw, para, di, section, include_sec_pr)?;
    }

    xw.write_event(Event::End(BytesEnd::new("hs:sec")))?;
    Ok(())
}

fn write_paragraph<W: Write>(
    xw: &mut Writer<W>,
    para: &Paragraph,
    di: &DocInfo,
    section: &Section,
    include_sec_pr: bool,
) -> crate::Result<()> {
    let mut p = BytesStart::new("hp:p");
    p.push_attribute(("paraPrIDRef", &*para.para_shape_id.to_string()));
    p.push_attribute(("styleIDRef", &*para.style_id.to_string()));
    p.push_attribute(("pageBreak", "0"));
    p.push_attribute(("columnBreak", "0"));
    p.push_attribute(("merged", "0"));
    xw.write_event(Event::Start(p))?;

    // Write text runs
    let chars: Vec<char> = para.text.chars().collect();

    // Check if this paragraph has table/picture controls
    let has_object_controls = para.controls.iter().any(|c| matches!(c,
        Control::Table(_) | Control::Picture(_) | Control::ShapeObject(_)));

    if chars.is_empty() && has_object_controls {
        // Empty text paragraph with object controls — still need a run
        // Use first char_run's charPrIDRef if available
        let cpr_id = para.char_runs.first().map(|r| r.char_shape_id).unwrap_or(0);
        let mut run_el = BytesStart::new("hp:run");
        run_el.push_attribute(("charPrIDRef", &*cpr_id.to_string()));
        xw.write_event(Event::Start(run_el))?;
        if include_sec_pr {
            write_sec_pr(xw, section, di)?;
        }
        write_object_controls(xw, para, di)?;
        xw.write_event(Event::End(BytesEnd::new("hp:run")))?;
    } else if para.char_runs.is_empty() && !chars.is_empty() {
        // Single run for entire text
        xw.write_event(Event::Start(BytesStart::new("hp:run")))?;
        if include_sec_pr {
            write_sec_pr(xw, section, di)?;
        }
        write_object_controls(xw, para, di)?;
        xw.write_event(Event::Start(BytesStart::new("hp:t")))?;
        xw.write_event(Event::Text(BytesText::new(&para.text)))?;
        xw.write_event(Event::End(BytesEnd::new("hp:t")))?;
        xw.write_event(Event::End(BytesEnd::new("hp:run")))?;
    } else {
        for (ri, run) in para.char_runs.iter().enumerate() {
            let start = run.start_pos as usize;
            let end = if ri + 1 < para.char_runs.len() {
                (para.char_runs[ri + 1].start_pos as usize).min(chars.len())
            } else {
                chars.len()
            };
            if start >= chars.len() {
                break;
            }
            let end = end.min(chars.len());
            let text: String = chars[start..end].iter().collect();

            let mut run_el = BytesStart::new("hp:run");
            run_el.push_attribute(("charPrIDRef", &*run.char_shape_id.to_string()));
            xw.write_event(Event::Start(run_el))?;

            if include_sec_pr && ri == 0 {
                write_sec_pr(xw, section, di)?;
            }

            // Write object controls in the first run
            if ri == 0 {
                write_object_controls(xw, para, di)?;
            }

            if !text.is_empty() {
                xw.write_event(Event::Start(BytesStart::new("hp:t")))?;
                xw.write_event(Event::Text(BytesText::new(&text)))?;
                xw.write_event(Event::End(BytesEnd::new("hp:t")))?;
            }

            xw.write_event(Event::End(BytesEnd::new("hp:run")))?;
        }
    }

    // Write non-object controls outside the run (fields, footnotes, etc.)
    for ctrl in &para.controls {
        match ctrl {
            Control::Equation(eq) => write_equation(xw, eq)?,
            Control::Field(field) => write_field(xw, field)?,
            Control::FootnoteEndnote(fne) => write_footnote(xw, fne, di)?,
            Control::AutoNumber(an) => write_autonumber(xw, an)?,
            Control::Comment(comment) => write_comment(xw, comment)?,
            Control::Bookmark(bm) => write_bookmark(xw, bm)?,
            Control::PageBreak => {
                xw.write_event(Event::Empty(BytesStart::new("hp:colBreak")))?;
            }
            Control::ColumnBreak => {
                xw.write_event(Event::Empty(BytesStart::new("hp:colBreak")))?;
            }
            _ => {} // Table, Picture, ShapeObject handled inside run
        }
    }

    // Add linesegarray for paragraphs with object controls (tables, pictures)
    if has_object_controls {
        xw.write_event(Event::Start(BytesStart::new("hp:linesegarray")))?;
        let mut ls = BytesStart::new("hp:lineseg");
        ls.push_attribute(("textpos", "0"));
        ls.push_attribute(("vertpos", "0"));
        ls.push_attribute(("vertsize", "1000"));
        ls.push_attribute(("textheight", "1000"));
        ls.push_attribute(("baseline", "850"));
        ls.push_attribute(("spacing", "600"));
        ls.push_attribute(("horzpos", "0"));
        ls.push_attribute(("horzsize", "42520"));
        ls.push_attribute(("flags", "393216"));
        xw.write_event(Event::Empty(ls))?;
        xw.write_event(Event::End(BytesEnd::new("hp:linesegarray")))?;
    }

    xw.write_event(Event::End(BytesEnd::new("hp:p")))?;
    Ok(())
}

/// Write object controls (table, picture, shape) inside an `<hp:run>`.
/// Each object is followed by an empty `<hp:t/>` anchor.
fn write_object_controls<W: Write>(
    xw: &mut Writer<W>,
    para: &Paragraph,
    di: &DocInfo,
) -> crate::Result<()> {
    for ctrl in &para.controls {
        match ctrl {
            Control::Table(table) => {
                write_table(xw, table, di)?;
                xw.write_event(Event::Empty(BytesStart::new("hp:t")))?;
            }
            Control::Picture(shape) | Control::ShapeObject(shape) => {
                write_picture(xw, shape)?;
                xw.write_event(Event::Empty(BytesStart::new("hp:t")))?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn write_sec_pr<W: Write>(xw: &mut Writer<W>, section: &Section, di: &DocInfo) -> crate::Result<()> {
    let pd = &section.sec_def.page_def;

    let mut sp = BytesStart::new("hp:secPr");
    sp.push_attribute(("id", ""));
    sp.push_attribute(("textDirection", "HORIZONTAL"));
    sp.push_attribute(("spaceColumns", &*section.sec_def.column_spacing.to_string()));
    sp.push_attribute(("tabStop", "8000"));
    sp.push_attribute(("outlineShapeIDRef", "1"));
    sp.push_attribute(("memoShapeIDRef", "0"));
    sp.push_attribute(("textVerticalWidthHead", "0"));
    sp.push_attribute(("masterPageCnt", "0"));
    xw.write_event(Event::Start(sp))?;

    // grid
    let mut grid = BytesStart::new("hp:grid");
    grid.push_attribute(("lineGrid", "0"));
    grid.push_attribute(("charGrid", "0"));
    grid.push_attribute(("wonggojiFormat", "0"));
    xw.write_event(Event::Empty(grid))?;

    // startNum
    let mut sn = BytesStart::new("hp:startNum");
    sn.push_attribute(("pageStartsOn", "BOTH"));
    sn.push_attribute(("page", "0"));
    sn.push_attribute(("pic", "0"));
    sn.push_attribute(("tbl", "0"));
    sn.push_attribute(("equation", "0"));
    xw.write_event(Event::Empty(sn))?;

    // visibility
    let mut vis = BytesStart::new("hp:visibility");
    vis.push_attribute(("hideFirstHeader", "0"));
    vis.push_attribute(("hideFirstFooter", "0"));
    vis.push_attribute(("hideFirstMasterPage", "0"));
    vis.push_attribute(("border", "SHOW_ALL"));
    vis.push_attribute(("fill", "SHOW_ALL"));
    vis.push_attribute(("hideFirstPageNum", "0"));
    vis.push_attribute(("hideFirstEmptyLine", "0"));
    vis.push_attribute(("showLineNumber", "0"));
    xw.write_event(Event::Empty(vis))?;

    // lineNumberShape
    let mut lns = BytesStart::new("hp:lineNumberShape");
    lns.push_attribute(("restartType", "0"));
    lns.push_attribute(("countBy", "0"));
    lns.push_attribute(("distance", "0"));
    lns.push_attribute(("startNumber", "0"));
    xw.write_event(Event::Empty(lns))?;

    let mut pp = BytesStart::new("hp:pagePr");
    pp.push_attribute(("landscape", if pd.landscape { "WIDELY" } else { "PORTRAIT" }));
    pp.push_attribute(("width", &*pd.width.to_string()));
    pp.push_attribute(("height", &*pd.height.to_string()));
    pp.push_attribute(("gutterType", "LEFT_ONLY"));
    xw.write_event(Event::Start(pp))?;

    let mut margin = BytesStart::new("hp:margin");
    margin.push_attribute(("header", &*pd.margin_header.to_string()));
    margin.push_attribute(("footer", &*pd.margin_footer.to_string()));
    margin.push_attribute(("gutter", &*pd.margin_gutter.to_string()));
    margin.push_attribute(("left", &*pd.margin_left.to_string()));
    margin.push_attribute(("right", &*pd.margin_right.to_string()));
    margin.push_attribute(("top", &*pd.margin_top.to_string()));
    margin.push_attribute(("bottom", &*pd.margin_bottom.to_string()));
    xw.write_event(Event::Empty(margin))?;

    xw.write_event(Event::End(BytesEnd::new("hp:pagePr")))?;

    // Write header if present
    if !section.header.is_empty() {
        xw.write_event(Event::Start(BytesStart::new("hp:header")))?;
        for para in &section.header {
            write_paragraph(xw, para, di, section, false)?;
        }
        xw.write_event(Event::End(BytesEnd::new("hp:header")))?;
    }

    // Write footer if present
    if !section.footer.is_empty() {
        xw.write_event(Event::Start(BytesStart::new("hp:footer")))?;
        for para in &section.footer {
            write_paragraph(xw, para, di, section, false)?;
        }
        xw.write_event(Event::End(BytesEnd::new("hp:footer")))?;
    }

    xw.write_event(Event::End(BytesEnd::new("hp:secPr")))?;
    Ok(())
}

fn write_table<W: Write>(xw: &mut Writer<W>, table: &Table, di: &DocInfo) -> crate::Result<()> {
    // Compute table total size from cells
    let total_width: u32 = if !table.col_widths.is_empty() {
        table.col_widths.iter().sum()
    } else {
        // Fallback: use first row cells
        table.cells.iter()
            .filter(|c| c.row_addr == 0)
            .map(|c| c.width)
            .sum()
    };
    // Height: sum of each row's max cell height
    let rows = table.rows as usize;
    let total_height: u32 = (0..rows).map(|r| {
        table.cells.iter()
            .filter(|c| c.row_addr as usize == r && c.row_span == 1)
            .map(|c| c.height)
            .max()
            .unwrap_or(0)
    }).sum();

    let mut tbl = BytesStart::new("hp:tbl");
    tbl.push_attribute(("id", "0"));
    tbl.push_attribute(("zOrder", "0"));
    tbl.push_attribute(("numberingType", "TABLE"));
    tbl.push_attribute(("textWrap", "TOP_AND_BOTTOM"));
    tbl.push_attribute(("textFlow", "BOTH_SIDES"));
    tbl.push_attribute(("lock", "0"));
    tbl.push_attribute(("dropcapstyle", "None"));
    tbl.push_attribute(("pageBreak", "CELL"));
    tbl.push_attribute(("repeatHeader", "0"));
    tbl.push_attribute(("rowCnt", &*table.rows.to_string()));
    tbl.push_attribute(("colCnt", &*table.cols.to_string()));
    tbl.push_attribute(("cellSpacing", &*table.cell_spacing.to_string()));
    tbl.push_attribute(("borderFillIDRef", &*table.border_fill_id.to_string()));
    tbl.push_attribute(("noAdjust", "0"));
    xw.write_event(Event::Start(tbl))?;

    // Size
    let mut sz = BytesStart::new("hp:sz");
    sz.push_attribute(("width", &*total_width.to_string()));
    sz.push_attribute(("widthRelTo", "ABSOLUTE"));
    sz.push_attribute(("height", &*total_height.to_string()));
    sz.push_attribute(("heightRelTo", "ABSOLUTE"));
    sz.push_attribute(("protect", "0"));
    xw.write_event(Event::Empty(sz))?;

    // Position — treat as inline character so table flows with text
    let mut pos = BytesStart::new("hp:pos");
    pos.push_attribute(("treatAsChar", "0"));
    pos.push_attribute(("affectLSpacing", "0"));
    pos.push_attribute(("flowWithText", "1"));
    pos.push_attribute(("allowOverlap", "0"));
    pos.push_attribute(("holdAnchorAndSO", "0"));
    pos.push_attribute(("vertRelTo", "PARA"));
    pos.push_attribute(("horzRelTo", "PARA"));
    pos.push_attribute(("vertAlign", "TOP"));
    pos.push_attribute(("horzAlign", "LEFT"));
    pos.push_attribute(("vertOffset", "0"));
    pos.push_attribute(("horzOffset", "0"));
    xw.write_event(Event::Empty(pos))?;

    // Outer margins
    let mut om = BytesStart::new("hp:outMargin");
    om.push_attribute(("left", "141"));
    om.push_attribute(("right", "141"));
    om.push_attribute(("top", "141"));
    om.push_attribute(("bottom", "141"));
    xw.write_event(Event::Empty(om))?;

    // Inner margins
    let mut im = BytesStart::new("hp:inMargin");
    im.push_attribute(("left", &*table.padding[0].to_string()));
    im.push_attribute(("right", &*table.padding[1].to_string()));
    im.push_attribute(("top", &*table.padding[2].to_string()));
    im.push_attribute(("bottom", &*table.padding[3].to_string()));
    xw.write_event(Event::Empty(im))?;

    // Cell zone / column sizes
    if !table.col_widths.is_empty() {
        for &w in &table.col_widths {
            let mut cs = BytesStart::new("hp:colSz");
            cs.push_attribute(("width", &*w.to_string()));
            xw.write_event(Event::Empty(cs))?;
        }
    } else {
        // Derive column widths from first row cells
        let row0: Vec<&Cell> = table.cells.iter().filter(|c| c.row_addr == 0).collect();
        for cell in &row0 {
            if cell.col_span == 1 {
                let mut cs = BytesStart::new("hp:colSz");
                cs.push_attribute(("width", &*cell.width.to_string()));
                xw.write_event(Event::Empty(cs))?;
            } else {
                // Distribute evenly for spanned cells
                let per_col = cell.width / cell.col_span as u32;
                for _ in 0..cell.col_span {
                    let mut cs = BytesStart::new("hp:colSz");
                    cs.push_attribute(("width", &*per_col.to_string()));
                    xw.write_event(Event::Empty(cs))?;
                }
            }
        }
    }

    // Group cells by row
    let rows = table.rows as usize;
    for r in 0..rows {
        xw.write_event(Event::Start(BytesStart::new("hp:tr")))?;

        let row_cells: Vec<&Cell> = table
            .cells
            .iter()
            .filter(|c| c.row_addr as usize == r)
            .collect();

        for cell in &row_cells {
            write_table_cell(xw, cell, di)?;
        }

        xw.write_event(Event::End(BytesEnd::new("hp:tr")))?;
    }

    // Caption
    if !table.caption.is_empty() {
        xw.write_event(Event::Start(BytesStart::new("hp:caption")))?;
        let mut sl = BytesStart::new("hp:subList");
        sl.push_attribute(("textDirection", "HORIZONTAL"));
        sl.push_attribute(("vertAlign", "CENTER"));
        xw.write_event(Event::Start(sl))?;
        for para in &table.caption {
            write_paragraph(xw, para, di, &Section::default(), false)?;
        }
        xw.write_event(Event::End(BytesEnd::new("hp:subList")))?;
        xw.write_event(Event::End(BytesEnd::new("hp:caption")))?;
    }

    xw.write_event(Event::End(BytesEnd::new("hp:tbl")))?;
    Ok(())
}

fn write_table_cell<W: Write>(
    xw: &mut Writer<W>,
    cell: &Cell,
    di: &DocInfo,
) -> crate::Result<()> {
    let mut tc = BytesStart::new("hp:tc");
    tc.push_attribute(("name", ""));
    tc.push_attribute(("header", "0"));
    tc.push_attribute(("hasMargin", "1"));
    tc.push_attribute(("protect", "0"));
    tc.push_attribute(("editable", "0"));
    tc.push_attribute(("dirty", "0"));
    tc.push_attribute(("borderFillIDRef", &*cell.border_fill_id.to_string()));
    xw.write_event(Event::Start(tc))?;

    // subList with cell paragraphs
    let mut sl = BytesStart::new("hp:subList");
    sl.push_attribute(("id", ""));
    sl.push_attribute(("textDirection", "HORIZONTAL"));
    sl.push_attribute(("lineWrap", "BREAK"));
    sl.push_attribute(("vertAlign", "CENTER"));
    sl.push_attribute(("linkListIDRef", "0"));
    sl.push_attribute(("linkListNextIDRef", "0"));
    sl.push_attribute(("textWidth", "0"));
    sl.push_attribute(("textHeight", "0"));
    sl.push_attribute(("hasTextRef", "0"));
    sl.push_attribute(("hasNumRef", "0"));
    xw.write_event(Event::Start(sl))?;

    for para in &cell.paragraphs {
        write_paragraph(xw, para, di, &Section::default(), false)?;
    }

    xw.write_event(Event::End(BytesEnd::new("hp:subList")))?;

    // cellAddr
    let mut addr = BytesStart::new("hp:cellAddr");
    addr.push_attribute(("colAddr", &*cell.col_addr.to_string()));
    addr.push_attribute(("rowAddr", &*cell.row_addr.to_string()));
    xw.write_event(Event::Empty(addr))?;

    // cellSpan
    let mut span = BytesStart::new("hp:cellSpan");
    span.push_attribute(("colSpan", &*cell.col_span.to_string()));
    span.push_attribute(("rowSpan", &*cell.row_span.to_string()));
    xw.write_event(Event::Empty(span))?;

    // cellSz
    let mut sz = BytesStart::new("hp:cellSz");
    sz.push_attribute(("width", &*cell.width.to_string()));
    sz.push_attribute(("height", &*cell.height.to_string()));
    xw.write_event(Event::Empty(sz))?;

    // cellMargin
    let mut cm = BytesStart::new("hp:cellMargin");
    cm.push_attribute(("left", &*cell.padding[0].to_string()));
    cm.push_attribute(("right", &*cell.padding[1].to_string()));
    cm.push_attribute(("top", &*cell.padding[2].to_string()));
    cm.push_attribute(("bottom", &*cell.padding[3].to_string()));
    xw.write_event(Event::Empty(cm))?;

    xw.write_event(Event::End(BytesEnd::new("hp:tc")))?;
    Ok(())
}

fn write_picture<W: Write>(xw: &mut Writer<W>, shape: &ShapeObject) -> crate::Result<()> {
    if let ShapeObject::Picture {
        bin_data_id,
        width,
        height,
        ..
    } = shape
    {
        xw.write_event(Event::Start(BytesStart::new("hp:run")))?;

        let mut pic = BytesStart::new("hp:pic");
        pic.push_attribute(("textWrap", "TOP_AND_BOTTOM"));
        xw.write_event(Event::Start(pic))?;

        let mut sz = BytesStart::new("hp:sz");
        sz.push_attribute(("width", &*width.to_string()));
        sz.push_attribute(("height", &*height.to_string()));
        xw.write_event(Event::Empty(sz))?;

        let mut bin_ref = BytesStart::new("hp:binItemIDRef");
        bin_ref.push_attribute(("id", &*bin_data_id.to_string()));
        xw.write_event(Event::Empty(bin_ref))?;

        xw.write_event(Event::End(BytesEnd::new("hp:pic")))?;
        xw.write_event(Event::End(BytesEnd::new("hp:run")))?;
    } else if let ShapeObject::Container { children } = shape {
        for child in children {
            write_picture(xw, child)?;
        }
    }
    Ok(())
}

fn write_equation<W: Write>(
    xw: &mut Writer<W>,
    eq: &crate::model::control::Equation,
) -> crate::Result<()> {
    xw.write_event(Event::Start(BytesStart::new("hp:run")))?;

    let mut eqn = BytesStart::new("hp:equation");
    eqn.push_attribute(("fontName", eq.font_name.as_str()));
    eqn.push_attribute(("fontSize", &*eq.font_size.to_string()));
    xw.write_event(Event::Start(eqn))?;

    xw.write_event(Event::Start(BytesStart::new("hp:script")))?;
    xw.write_event(Event::Text(BytesText::new(&eq.script)))?;
    xw.write_event(Event::End(BytesEnd::new("hp:script")))?;

    xw.write_event(Event::End(BytesEnd::new("hp:equation")))?;
    xw.write_event(Event::End(BytesEnd::new("hp:run")))?;
    Ok(())
}

fn write_field<W: Write>(
    xw: &mut Writer<W>,
    field: &crate::model::control::Field,
) -> crate::Result<()> {
    use crate::model::control::Field;
    match field {
        Field::Hyperlink { url, text: _ } => {
            // Write hyperlink as field markers — the display text is already
            // in the paragraph's text runs, so we only emit the field markers.
            let mut el = BytesStart::new("hp:fieldBegin");
            el.push_attribute(("fieldType", "HYPERLINK"));
            el.push_attribute(("command", url.as_str()));
            xw.write_event(Event::Empty(el))?;
            xw.write_event(Event::Empty(BytesStart::new("hp:fieldEnd")))?;
        }
        Field::PageNumber => {
            let mut el = BytesStart::new("hp:fieldBegin");
            el.push_attribute(("fieldType", "PAGENUMBER"));
            xw.write_event(Event::Empty(el))?;
            xw.write_event(Event::Empty(BytesStart::new("hp:fieldEnd")))?;
        }
        Field::PageCount => {
            let mut el = BytesStart::new("hp:fieldBegin");
            el.push_attribute(("fieldType", "PAGECOUNT"));
            xw.write_event(Event::Empty(el))?;
            xw.write_event(Event::Empty(BytesStart::new("hp:fieldEnd")))?;
        }
        Field::Date { format } => {
            let mut el = BytesStart::new("hp:fieldBegin");
            el.push_attribute(("fieldType", "DATE"));
            el.push_attribute(("command", format.as_str()));
            xw.write_event(Event::Empty(el))?;
            xw.write_event(Event::Empty(BytesStart::new("hp:fieldEnd")))?;
        }
        _ => {}
    }
    Ok(())
}

fn write_footnote<W: Write>(
    xw: &mut Writer<W>,
    fne: &crate::model::control::FootnoteEndnote,
    _di: &DocInfo,
) -> crate::Result<()> {
    let tag = if fne.is_endnote { "hp:endNote" } else { "hp:footNote" };
    let mut el = BytesStart::new(tag);
    el.push_attribute(("number", &*fne.number.to_string()));
    xw.write_event(Event::Start(el))?;

    // Write footnote paragraphs inside a subList
    xw.write_event(Event::Start(BytesStart::new("hp:subList")))?;
    for para in &fne.paragraphs {
        // Simple paragraph inside footnote (no secPr)
        xw.write_event(Event::Start(BytesStart::new("hp:p")))?;
        xw.write_event(Event::Start(BytesStart::new("hp:run")))?;
        xw.write_event(Event::Start(BytesStart::new("hp:t")))?;
        xw.write_event(Event::Text(BytesText::new(&para.text)))?;
        xw.write_event(Event::End(BytesEnd::new("hp:t")))?;
        xw.write_event(Event::End(BytesEnd::new("hp:run")))?;
        xw.write_event(Event::End(BytesEnd::new("hp:p")))?;
    }
    xw.write_event(Event::End(BytesEnd::new("hp:subList")))?;

    xw.write_event(Event::End(BytesEnd::new(tag)))?;
    Ok(())
}

fn write_autonumber<W: Write>(
    xw: &mut Writer<W>,
    an: &crate::model::control::AutoNumber,
) -> crate::Result<()> {
    let mut el = BytesStart::new("hp:autoNum");
    el.push_attribute(("numType", &*an.num_type.to_string()));
    el.push_attribute(("number", &*an.number.to_string()));
    xw.write_event(Event::Empty(el))?;
    Ok(())
}

fn write_comment<W: Write>(
    xw: &mut Writer<W>,
    comment: &crate::model::control::Comment,
) -> crate::Result<()> {
    let mut el = BytesStart::new("hp:tcmt");
    if !comment.author.is_empty() {
        el.push_attribute(("author", comment.author.as_str()));
    }
    if !comment.date.is_empty() {
        el.push_attribute(("date", comment.date.as_str()));
    }
    if comment.paragraphs.is_empty() {
        xw.write_event(Event::Empty(el))?;
    } else {
        xw.write_event(Event::Start(el))?;
        for para in &comment.paragraphs {
            xw.write_event(Event::Start(BytesStart::new("hp:t")))?;
            xw.write_event(Event::Text(BytesText::new(&para.text)))?;
            xw.write_event(Event::End(BytesEnd::new("hp:t")))?;
        }
        xw.write_event(Event::End(BytesEnd::new("hp:tcmt")))?;
    }
    Ok(())
}

fn write_bookmark<W: Write>(
    xw: &mut Writer<W>,
    bm: &crate::model::control::Bookmark,
) -> crate::Result<()> {
    let mut el = BytesStart::new("hp:bookmark");
    el.push_attribute(("name", bm.name.as_str()));
    xw.write_event(Event::Empty(el))?;
    Ok(())
}
