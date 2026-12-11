//! Unified CLI for hwp-rs — info, text, grep, diff, stats, toc, index.
//!
//! Usage:
//!   hwp info <file>          Show document metadata and structure
//!   hwp text <file>          Extract plain text
//!   hwp grep <pattern> <files...>  Search text in documents
//!   hwp diff <file1> <file2> Compare two documents
//!   hwp stats <file>         Show document statistics
//!   hwp toc <file>           Generate table of contents
//!   hwp json <file>          Dump document as JSON
//!   hwp index <dir>          Build search index for all HWP/HWPX files

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        print_usage();
        std::process::exit(1);
    }

    let cmd = args[1].as_str();
    match cmd {
        "info" => cmd_info(&args[2..]),
        "text" => cmd_text(&args[2..]),
        "grep" => cmd_grep(&args[2..]),
        "diff" => cmd_diff(&args[2..]),
        "stats" => cmd_stats(&args[2..]),
        "toc" => cmd_toc(&args[2..]),
        "json" => cmd_json(&args[2..]),
        "index" => cmd_index(&args[2..]),
        "--help" | "-h" | "help" => print_usage(),
        _ => {
            eprintln!("Unknown command: {}", cmd);
            print_usage();
            std::process::exit(1);
        }
    }
}

fn print_usage() {
    eprintln!("hwp-rs CLI — Hancom Office HWP/HWPX document toolkit\n");
    eprintln!("Usage: hwp <command> [args...]\n");
    eprintln!("Commands:");
    eprintln!("  info  <file>              Show document metadata and structure");
    eprintln!("  text  <file>              Extract plain text");
    eprintln!("  grep  <pattern> <files..> Search text in documents");
    eprintln!("  diff  <file1> <file2>     Compare two documents");
    eprintln!("  stats <file>              Show document statistics");
    eprintln!("  toc   <file>              Generate table of contents");
    eprintln!("  json  <file>              Dump document as JSON");
    eprintln!("  index <dir> [-o out.json] Build search index for directory");
}

fn parse_or_exit(path: &str) -> hwp_rs::HwpDocument {
    match hwp_rs::parse(path) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("Error parsing {}: {}", path, e);
            std::process::exit(1);
        }
    }
}

fn cmd_info(args: &[String]) {
    if args.is_empty() {
        eprintln!("Usage: hwp info <file>");
        std::process::exit(1);
    }
    let doc = parse_or_exit(&args[0]);
    let h = &doc.header;
    println!("=== File Header ===");
    println!("  Version: {}.{}.{}.{}", h.version.0, h.version.1, h.version.2, h.version.3);
    println!("  Compressed: {}", h.compressed);
    println!("  Encrypted: {}", h.encrypted);

    if !doc.meta.is_empty() {
        println!("\n=== Metadata ===");
        if !doc.meta.title.is_empty() { println!("  Title: {}", doc.meta.title); }
        if !doc.meta.subject.is_empty() { println!("  Subject: {}", doc.meta.subject); }
        if !doc.meta.author.is_empty() { println!("  Author: {}", doc.meta.author); }
        if !doc.meta.date.is_empty() { println!("  Date: {}", doc.meta.date); }
        if !doc.meta.keywords.is_empty() { println!("  Keywords: {}", doc.meta.keywords); }
    }

    let di = &doc.doc_info;
    println!("\n=== DocInfo ===");
    println!("  Char shapes: {}", di.char_shapes.len());
    println!("  Para shapes: {}", di.para_shapes.len());
    println!("  Styles: {}", di.styles.len());
    println!("  Border fills: {}", di.border_fills.len());
    println!("  BinData defs: {}", di.bin_data_defs.len());

    let stats = hwp_rs::stats::compute_stats(&doc);
    println!("\n=== Statistics ===");
    println!("  Sections: {}", stats.sections);
    println!("  Paragraphs: {}", stats.paragraphs);
    println!("  Characters: {} (with spaces: {})", stats.characters, stats.characters_with_spaces);
    println!("  Words: {}", stats.words);
    println!("  Tables: {}", stats.tables);
    println!("  Images: {}", stats.images);
    println!("  Equations: {}", stats.equations);

    if !doc.bin_data.is_empty() {
        println!("\n=== BinData ({}) ===", doc.bin_data.len());
        for entry in &doc.bin_data {
            println!("  {} ({} bytes)", entry.name, entry.data.len());
        }
    }
}

fn cmd_text(args: &[String]) {
    if args.is_empty() {
        eprintln!("Usage: hwp text <file>");
        std::process::exit(1);
    }
    let doc = parse_or_exit(&args[0]);
    for section in &doc.sections {
        for para in &section.paragraphs {
            if !para.text.is_empty() {
                println!("{}", para.text);
            }
        }
    }
}

fn cmd_grep(args: &[String]) {
    if args.len() < 2 {
        eprintln!("Usage: hwp grep <pattern> <files...>");
        std::process::exit(1);
    }
    let pattern = args[0].to_lowercase();
    for path in &args[1..] {
        let doc = match hwp_rs::parse(path) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("{}: error: {}", path, e);
                continue;
            }
        };
        let multi = args.len() > 2;
        for section in &doc.sections {
            for para in &section.paragraphs {
                if para.text.to_lowercase().contains(&pattern) {
                    if multi {
                        println!("{}:{}", path, para.text);
                    } else {
                        println!("{}", para.text);
                    }
                }
            }
        }
    }
}

fn cmd_diff(args: &[String]) {
    if args.len() < 2 {
        eprintln!("Usage: hwp diff [--html output.html] <file1> <file2>");
        std::process::exit(1);
    }

    let mut html_output: Option<String> = None;
    let mut files = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--html" && i + 1 < args.len() {
            html_output = Some(args[i + 1].clone());
            i += 2;
        } else {
            files.push(args[i].clone());
            i += 1;
        }
    }

    if files.len() < 2 {
        eprintln!("Usage: hwp diff [--html output.html] <file1> <file2>");
        std::process::exit(1);
    }

    let doc1 = parse_or_exit(&files[0]);
    let doc2 = parse_or_exit(&files[1]);
    let result = hwp_rs::diff::diff_documents(&doc1, &doc2);

    if let Some(html_path) = html_output {
        let html = hwp_rs::diff::format_diff_html(&result, &files[0], &files[1]);
        std::fs::write(&html_path, html).unwrap_or_else(|e| {
            eprintln!("Error writing HTML: {}", e);
            std::process::exit(1);
        });
        eprintln!("HTML diff written to {}", html_path);
    } else {
        print!("{}", hwp_rs::diff::format_diff_text(&result));
    }
}

fn cmd_stats(args: &[String]) {
    if args.is_empty() {
        eprintln!("Usage: hwp stats <file>");
        std::process::exit(1);
    }
    let doc = parse_or_exit(&args[0]);
    let stats = hwp_rs::stats::compute_stats(&doc);
    println!("{}", serde_json::to_string_pretty(&stats).unwrap());
}

fn cmd_toc(args: &[String]) {
    if args.is_empty() {
        eprintln!("Usage: hwp toc <file>");
        std::process::exit(1);
    }
    let doc = parse_or_exit(&args[0]);
    let toc = hwp_rs::toc::generate_toc(&doc);
    let formatted = hwp_rs::toc::format_toc(&toc);
    print!("{}", formatted);
}

fn cmd_json(args: &[String]) {
    if args.is_empty() {
        eprintln!("Usage: hwp json <file>");
        std::process::exit(1);
    }
    let doc = parse_or_exit(&args[0]);
    println!("{}", serde_json::to_string_pretty(&doc).unwrap());
}

fn cmd_index(args: &[String]) {
    if args.is_empty() {
        eprintln!("Usage: hwp index <dir> [-o output.json]");
        std::process::exit(1);
    }

    let dir = &args[0];
    let mut output_path: Option<String> = None;
    let mut i = 1;
    while i < args.len() {
        if args[i] == "-o" && i + 1 < args.len() {
            output_path = Some(args[i + 1].clone());
            i += 2;
        } else {
            i += 1;
        }
    }

    let mut entries: Vec<serde_json::Value> = Vec::new();
    let mut count = 0;
    let mut errors = 0;

    // Walk directory for .hwp and .hwpx files
    for entry in walkdir(dir) {
        let path = entry.clone();
        let ext = path.rsplit('.').next().unwrap_or("").to_lowercase();
        if ext != "hwp" && ext != "hwpx" {
            continue;
        }

        count += 1;
        eprint!("[{:4}] {} ... ", count, path);

        match hwp_rs::parse(&path) {
            Ok(doc) => {
                let stats = hwp_rs::stats::compute_stats(&doc);
                let toc = hwp_rs::toc::generate_toc(&doc);

                // Extract first 500 chars of text for preview
                let mut preview = String::new();
                'outer: for section in &doc.sections {
                    for para in &section.paragraphs {
                        if !para.text.trim().is_empty() {
                            if !preview.is_empty() { preview.push(' '); }
                            preview.push_str(para.text.trim());
                            if preview.len() > 500 { break 'outer; }
                        }
                    }
                }
                if preview.len() > 500 {
                    preview.truncate(500);
                    preview.push_str("...");
                }

                entries.push(serde_json::json!({
                    "path": path,
                    "format": ext,
                    "title": doc.meta.title,
                    "author": doc.meta.author,
                    "date": doc.meta.date,
                    "sections": stats.sections,
                    "paragraphs": stats.paragraphs,
                    "words": stats.words,
                    "characters": stats.characters,
                    "tables": stats.tables,
                    "images": stats.images,
                    "toc": toc.iter().map(|e| &e.text).collect::<Vec<_>>(),
                    "preview": preview,
                }));
                eprintln!("OK ({} words)", stats.words);
            }
            Err(e) => {
                errors += 1;
                eprintln!("ERROR: {}", e);
                entries.push(serde_json::json!({
                    "path": path,
                    "format": ext,
                    "error": e.to_string(),
                }));
            }
        }
    }

    let index = serde_json::json!({
        "version": 1,
        "total": count,
        "errors": errors,
        "documents": entries,
    });

    let json = serde_json::to_string_pretty(&index).unwrap();

    if let Some(ref out) = output_path {
        std::fs::write(out, &json).unwrap_or_else(|e| {
            eprintln!("Error writing {}: {}", out, e);
            std::process::exit(1);
        });
        eprintln!("\nIndex written to {} ({} docs, {} errors)", out, count, errors);
    } else {
        println!("{}", json);
    }
}

/// Simple recursive directory walker for .hwp/.hwpx files.
fn walkdir(dir: &str) -> Vec<String> {
    let mut files = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                files.extend(walkdir(&path.to_string_lossy()));
            } else if let Some(ext) = path.extension() {
                let ext_lower = ext.to_string_lossy().to_lowercase();
                if ext_lower == "hwp" || ext_lower == "hwpx" {
                    files.push(path.to_string_lossy().to_string());
                }
            }
        }
    }
    files.sort();
    files
}
