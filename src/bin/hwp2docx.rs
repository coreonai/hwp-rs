//! Convert HWP/HWPX documents to DOCX format.

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: hwp2docx <input.hwp|hwpx> [output.docx]");
        std::process::exit(1);
    }

    let input = &args[1];
    let output = if args.len() > 2 {
        args[2].clone()
    } else {
        let stem = std::path::Path::new(input)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy();
        format!("{}.docx", stem)
    };

    eprintln!("Parsing {}...", input);
    let doc = match hwp_rs::parse(input) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("Error parsing: {}", e);
            std::process::exit(1);
        }
    };

    eprintln!("Exporting to {}...", output);
    if let Err(e) = hwp_rs::docx_writer::write_docx(&doc, &output) {
        eprintln!("Error writing DOCX: {}", e);
        std::process::exit(1);
    }

    eprintln!("Done: {}", output);
}
