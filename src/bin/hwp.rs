//! Unified CLI for hwp-rs — info, text, grep, diff, stats, toc.
//!
//! Usage:
//!   hwp info <file>          Show document metadata and structure
//!   hwp text <file>          Extract plain text
//!   hwp grep <pattern> <files...>  Search text in documents
//!   hwp diff <file1> <file2> Compare two documents
//!   hwp stats <file>         Show document statistics
//!   hwp toc <file>           Generate table of contents
//!   hwp json <file>          Dump document as JSON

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
        eprintln!("Usage: hwp diff <file1> <file2>");
        std::process::exit(1);
    }
    let doc1 = parse_or_exit(&args[0]);
    let doc2 = parse_or_exit(&args[1]);

    let texts1: Vec<&str> = doc1.sections.iter()
        .flat_map(|s| s.paragraphs.iter().map(|p| p.text.as_str()))
        .filter(|t| !t.is_empty())
        .collect();
    let texts2: Vec<&str> = doc2.sections.iter()
        .flat_map(|s| s.paragraphs.iter().map(|p| p.text.as_str()))
        .filter(|t| !t.is_empty())
        .collect();

    // Simple LCS-based diff
    let n = texts1.len();
    let m = texts2.len();
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in 1..=n {
        for j in 1..=m {
            if texts1[i - 1] == texts2[j - 1] {
                dp[i][j] = dp[i - 1][j - 1] + 1;
            } else {
                dp[i][j] = dp[i - 1][j].max(dp[i][j - 1]);
            }
        }
    }

    // Backtrack
    let mut result = Vec::new();
    let (mut i, mut j) = (n, m);
    while i > 0 || j > 0 {
        if i > 0 && j > 0 && texts1[i - 1] == texts2[j - 1] {
            result.push((' ', texts1[i - 1]));
            i -= 1;
            j -= 1;
        } else if j > 0 && (i == 0 || dp[i][j - 1] >= dp[i - 1][j]) {
            result.push(('+', texts2[j - 1]));
            j -= 1;
        } else {
            result.push(('-', texts1[i - 1]));
            i -= 1;
        }
    }
    result.reverse();

    for (op, text) in &result {
        match op {
            '-' => println!("- {}", text),
            '+' => println!("+ {}", text),
            _ => println!("  {}", text),
        }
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
