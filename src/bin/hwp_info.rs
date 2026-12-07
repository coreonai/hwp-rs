//! Display metadata and structure of HWP/HWPX documents.

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: hwp_info <input.hwp|hwpx>");
        std::process::exit(1);
    }

    let path = &args[1];
    let doc = match hwp_rs::parse(path) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("Error: {}", e);
            std::process::exit(1);
        }
    };

    // Header
    let h = &doc.header;
    println!("=== File Header ===");
    println!("  Version: {}.{}.{}.{}", h.version.0, h.version.1, h.version.2, h.version.3);
    println!("  Compressed: {}", h.compressed);
    println!("  Encrypted: {}", h.encrypted);

    // Metadata
    if !doc.meta.is_empty() {
        println!("\n=== Metadata ===");
        if !doc.meta.title.is_empty() { println!("  Title: {}", doc.meta.title); }
        if !doc.meta.subject.is_empty() { println!("  Subject: {}", doc.meta.subject); }
        if !doc.meta.author.is_empty() { println!("  Author: {}", doc.meta.author); }
        if !doc.meta.date.is_empty() { println!("  Date: {}", doc.meta.date); }
        if !doc.meta.keywords.is_empty() { println!("  Keywords: {}", doc.meta.keywords); }
        if !doc.meta.description.is_empty() { println!("  Description: {}", doc.meta.description); }
    }

    // DocInfo
    let di = &doc.doc_info;
    println!("\n=== DocInfo ===");
    println!("  Fonts: {} script groups", di.fonts.len());
    for (i, fonts) in di.fonts.iter().enumerate() {
        let names: Vec<&str> = fonts.iter().map(|f| f.name.as_str()).collect();
        if !names.is_empty() {
            let script = ["Korean", "English", "Hanja", "Japanese", "Other", "Symbol", "User"];
            println!("    {}: {}", script.get(i).unwrap_or(&"?"), names.join(", "));
        }
    }
    println!("  Char shapes: {}", di.char_shapes.len());
    println!("  Para shapes: {}", di.para_shapes.len());
    println!("  Styles: {}", di.styles.len());
    println!("  Border fills: {}", di.border_fills.len());
    println!("  BinData defs: {}", di.bin_data_defs.len());

    // Sections
    println!("\n=== Sections ({}) ===", doc.sections.len());
    for (si, sec) in doc.sections.iter().enumerate() {
        let pd = &sec.sec_def.page_def;
        let w_mm = pd.width as f32 * 25.4 / 7200.0;
        let h_mm = pd.height as f32 * 25.4 / 7200.0;
        println!("  Section {}: {} paragraphs, page {:.0}×{:.0}mm{}",
            si, sec.paragraphs.len(), w_mm, h_mm,
            if pd.landscape { " (landscape)" } else { "" });

        // Count controls
        let mut tables = 0u32;
        let mut pictures = 0u32;
        let mut equations = 0u32;
        let mut total_chars = 0usize;
        for para in &sec.paragraphs {
            total_chars += para.text.len();
            for ctrl in &para.controls {
                match ctrl {
                    hwp_rs::model::Control::Table(_) => tables += 1,
                    hwp_rs::model::Control::Picture(_) => pictures += 1,
                    hwp_rs::model::Control::Equation(_) => equations += 1,
                    _ => {}
                }
            }
        }
        println!("    Characters: {}", total_chars);
        if tables > 0 { println!("    Tables: {}", tables); }
        if pictures > 0 { println!("    Pictures: {}", pictures); }
        if equations > 0 { println!("    Equations: {}", equations); }
    }

    // Statistics
    let stats = hwp_rs::stats::compute_stats(&doc);
    println!("\n=== Statistics ===");
    println!("  Characters: {} (with spaces: {})", stats.characters, stats.characters_with_spaces);
    println!("  Words: {}", stats.words);
    println!("  Paragraphs: {}", stats.paragraphs);
    println!("  Tables: {}", stats.tables);
    println!("  Images: {}", stats.images);
    println!("  Equations: {}", stats.equations);
    println!("  Shapes: {}", stats.shapes);
    println!("  Footnotes: {}", stats.footnotes);

    // BinData
    if !doc.bin_data.is_empty() {
        println!("\n=== BinData ({}) ===", doc.bin_data.len());
        for entry in &doc.bin_data {
            println!("  {} ({} bytes)", entry.name, entry.data.len());
        }
    }
}
