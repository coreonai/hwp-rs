//! Search for a text pattern across multiple HWP/HWPX files.
//!
//! Usage: cargo run --example search_documents -- "pattern" file1.hwp file2.hwpx

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("Usage: search_documents <pattern> <file1> [file2 ...]");
        std::process::exit(1);
    }

    let pattern = args[1].to_lowercase();
    let mut total_matches = 0;

    for file in &args[2..] {
        match hwp_rs::parse(file) {
            Ok(doc) => {
                for (si, section) in doc.sections.iter().enumerate() {
                    for (pi, para) in section.paragraphs.iter().enumerate() {
                        if para.text.to_lowercase().contains(&pattern) {
                            total_matches += 1;
                            println!(
                                "{}:S{}:P{}: {}",
                                file,
                                si + 1,
                                pi + 1,
                                para.text.trim()
                            );
                        }
                    }
                }
            }
            Err(e) => eprintln!("{}: error: {}", file, e),
        }
    }

    println!("\n{} match(es) found.", total_matches);
}
