//! Convert an HWP5 document to HWPX format.
//!
//! Usage: cargo run --example convert_hwpx -- input.hwp output.hwpx

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("Usage: convert_hwpx <input.hwp> <output.hwpx>");
        std::process::exit(1);
    }

    let doc = hwp_rs::parse(&args[1]).expect("Failed to parse input");
    println!(
        "Parsed: {} sections, {} paragraphs total",
        doc.sections.len(),
        doc.sections.iter().map(|s| s.paragraphs.len()).sum::<usize>()
    );

    let file = std::fs::File::create(&args[2]).expect("Failed to create output file");
    hwp_rs::hwpx_writer::write_hwpx(&doc, file).expect("Failed to write HWPX");
    println!("Written: {}", args[2]);
}
