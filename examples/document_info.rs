//! Print document structure information.
//!
//! Usage: cargo run --example document_info -- document.hwp

fn main() {
    let path = std::env::args().nth(1).expect("Usage: document_info <file.hwp>");
    let doc = hwp_rs::parse(&path).expect("Failed to parse document");

    println!("Document: {}", path);
    println!(
        "  Version: {}.{}.{}.{}",
        doc.header.version.0, doc.header.version.1, doc.header.version.2, doc.header.version.3
    );
    println!("  Sections: {}", doc.sections.len());
    println!("  Fonts: {}", doc.doc_info.fonts.len());
    println!("  Char shapes: {}", doc.doc_info.char_shapes.len());
    println!("  Para shapes: {}", doc.doc_info.para_shapes.len());
    println!("  Binary data: {} entries", doc.bin_data.len());
    println!();

    for (i, sec) in doc.sections.iter().enumerate() {
        let pd = &sec.sec_def.page_def;
        println!(
            "  Section {}: {} paragraphs, page {:.0}x{:.0}mm",
            i + 1,
            sec.paragraphs.len(),
            pd.width as f64 * 25.4 / 7200.0,
            pd.height as f64 * 25.4 / 7200.0,
        );
        if !sec.header.is_empty() {
            println!("    Header: {} paragraphs", sec.header.len());
        }
        if !sec.footer.is_empty() {
            println!("    Footer: {} paragraphs", sec.footer.len());
        }

        // Count controls
        let mut tables = 0;
        let mut images = 0;
        let mut shapes = 0;
        for para in &sec.paragraphs {
            for ctrl in &para.controls {
                match ctrl {
                    hwp_rs::model::Control::Table(_) => tables += 1,
                    hwp_rs::model::Control::Picture(_) => images += 1,
                    hwp_rs::model::Control::ShapeObject(_) => shapes += 1,
                    _ => {}
                }
            }
        }
        if tables > 0 {
            println!("    Tables: {}", tables);
        }
        if images > 0 {
            println!("    Images: {}", images);
        }
        if shapes > 0 {
            println!("    Shapes: {}", shapes);
        }
    }
}
