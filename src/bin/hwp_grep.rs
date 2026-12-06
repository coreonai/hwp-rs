//! Search for text patterns inside HWP/HWPX documents.
//!
//! Usage: hwp_grep <pattern> <file1.hwp> [file2.hwpx ...]

use std::env;
use std::process;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("Usage: {} <pattern> <file1.hwp> [file2.hwpx ...]", args[0]);
        process::exit(1);
    }

    let pattern = &args[1];
    let pattern_lower = pattern.to_lowercase();
    let files = &args[2..];
    let multi = files.len() > 1;
    let mut found_any = false;

    for file in files {
        let doc = match hwp_rs::parse(file) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("{}: error: {}", file, e);
                continue;
            }
        };

        for (si, section) in doc.sections.iter().enumerate() {
            for (pi, para) in section.paragraphs.iter().enumerate() {
                if para.text.to_lowercase().contains(&pattern_lower) {
                    found_any = true;
                    if multi {
                        print!("{}:", file);
                    }
                    println!("S{}:P{}: {}", si + 1, pi + 1, para.text.trim());
                }
            }

            // Also search header/footer
            for (pi, para) in section.header.iter().enumerate() {
                if para.text.to_lowercase().contains(&pattern_lower) {
                    found_any = true;
                    if multi {
                        print!("{}:", file);
                    }
                    println!("S{}:Header:P{}: {}", si + 1, pi + 1, para.text.trim());
                }
            }
            for (pi, para) in section.footer.iter().enumerate() {
                if para.text.to_lowercase().contains(&pattern_lower) {
                    found_any = true;
                    if multi {
                        print!("{}:", file);
                    }
                    println!("S{}:Footer:P{}: {}", si + 1, pi + 1, para.text.trim());
                }
            }
        }
    }

    if !found_any {
        process::exit(1);
    }
}
