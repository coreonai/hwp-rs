//! Extract plain text from HWP/HWPX documents.

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: hwp2text <input.hwp|hwpx>");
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

    for section in &doc.sections {
        for para in &section.paragraphs {
            if !para.text.is_empty() {
                println!("{}", para.text);
            }
            // Extract text from table cells
            for ctrl in &para.controls {
                if let hwp_rs::model::Control::Table(table) = ctrl {
                    for cell in &table.cells {
                        for cp in &cell.paragraphs {
                            if !cp.text.is_empty() {
                                print!("{}\t", cp.text);
                            }
                        }
                    }
                    println!();
                }
            }
        }
    }
}
