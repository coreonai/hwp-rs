//! Extract plain text from an HWP/HWPX document.
//!
//! Usage: cargo run --example extract_text -- document.hwp

fn main() {
    let path = std::env::args().nth(1).expect("Usage: extract_text <file.hwp>");
    let doc = hwp_rs::parse(&path).expect("Failed to parse document");

    for (i, section) in doc.sections.iter().enumerate() {
        if doc.sections.len() > 1 {
            println!("=== Section {} ===", i + 1);
        }
        for para in &section.paragraphs {
            let text = para.text.trim();
            if !text.is_empty() {
                println!("{}", text);
            }
        }
    }
}
