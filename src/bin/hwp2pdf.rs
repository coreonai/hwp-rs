use std::path::{Path, PathBuf};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: hwp2pdf <input.hwp|hwpx> [output.pdf] [--font-dir DIR] [--font-name NAME]");
        std::process::exit(1);
    }

    let input = PathBuf::from(&args[1]);
    if !input.exists() {
        eprintln!("File not found: {}", input.display());
        std::process::exit(1);
    }

    // Parse optional args
    let mut output = input.with_extension("pdf");
    let mut font_dir: Option<PathBuf> = None;
    let mut font_name: Option<String> = None;

    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--font-dir" if i + 1 < args.len() => {
                font_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--font-name" if i + 1 < args.len() => {
                font_name = Some(args[i + 1].clone());
                i += 2;
            }
            other if !other.starts_with('-') && i == 2 => {
                output = PathBuf::from(other);
                i += 1;
            }
            _ => {
                eprintln!("Unknown argument: {}", args[i]);
                std::process::exit(1);
            }
        }
    }

    eprintln!("Parsing {}...", input.display());
    let doc = match hwp_rs::parse(&input) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("Failed to parse: {}", e);
            std::process::exit(1);
        }
    };

    eprintln!("Exporting to {}...", output.display());
    match hwp_rs::pdf_writer::write_pdf(
        &doc,
        &output,
        font_dir.as_deref(),
        font_name.as_deref(),
    ) {
        Ok(()) => eprintln!("Done: {}", output.display()),
        Err(e) => {
            eprintln!("PDF export failed: {}", e);
            std::process::exit(1);
        }
    }
}
