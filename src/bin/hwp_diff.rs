//! Compare two HWP/HWPX documents and show text differences.

use std::fmt;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("Usage: hwp_diff <file_a.hwp|hwpx> <file_b.hwp|hwpx>");
        std::process::exit(1);
    }

    let doc_a = match hwp_rs::parse(&args[1]) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("Error parsing {}: {}", args[1], e);
            std::process::exit(1);
        }
    };
    let doc_b = match hwp_rs::parse(&args[2]) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("Error parsing {}: {}", args[2], e);
            std::process::exit(1);
        }
    };

    let lines_a = extract_lines(&doc_a);
    let lines_b = extract_lines(&doc_b);

    // Compare metadata
    compare_meta(&doc_a, &doc_b);

    // Compare structure
    println!("=== Structure ===");
    if doc_a.sections.len() != doc_b.sections.len() {
        println!("  Sections: {} → {}", doc_a.sections.len(), doc_b.sections.len());
    }
    for (i, (sa, sb)) in doc_a.sections.iter().zip(doc_b.sections.iter()).enumerate() {
        if sa.paragraphs.len() != sb.paragraphs.len() {
            println!(
                "  Section {}: {} → {} paragraphs",
                i,
                sa.paragraphs.len(),
                sb.paragraphs.len()
            );
        }
    }

    // Text diff using longest common subsequence
    println!("\n=== Text Diff ===");
    let diffs = compute_diff(&lines_a, &lines_b);
    let mut has_diff = false;
    for diff in &diffs {
        match diff {
            DiffOp::Equal(line) => {
                // Skip equal lines for compact output
                let _ = line;
            }
            DiffOp::Remove(line) => {
                has_diff = true;
                println!("- {}", line);
            }
            DiffOp::Add(line) => {
                has_diff = true;
                println!("+ {}", line);
            }
        }
    }
    if !has_diff {
        println!("  (no text differences)");
    }

    // Summary
    let removed = diffs.iter().filter(|d| matches!(d, DiffOp::Remove(_))).count();
    let added = diffs.iter().filter(|d| matches!(d, DiffOp::Add(_))).count();
    let equal = diffs.iter().filter(|d| matches!(d, DiffOp::Equal(_))).count();
    println!(
        "\n=== Summary ===\n  {} equal, {} removed, {} added lines",
        equal, removed, added
    );
}

fn compare_meta(a: &hwp_rs::HwpDocument, b: &hwp_rs::HwpDocument) {
    println!("=== Metadata ===");
    let mut any = false;
    if a.meta.title != b.meta.title {
        println!("  Title: {:?} → {:?}", a.meta.title, b.meta.title);
        any = true;
    }
    if a.meta.author != b.meta.author {
        println!("  Author: {:?} → {:?}", a.meta.author, b.meta.author);
        any = true;
    }
    if !any {
        println!("  (no metadata differences)");
    }
}

fn extract_lines(doc: &hwp_rs::HwpDocument) -> Vec<String> {
    let mut lines = Vec::new();
    for section in &doc.sections {
        for para in &section.paragraphs {
            let text = para.text.trim();
            if !text.is_empty() {
                lines.push(text.to_string());
            }
        }
    }
    lines
}

#[derive(Debug)]
enum DiffOp {
    Equal(String),
    Remove(String),
    Add(String),
}

impl fmt::Display for DiffOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DiffOp::Equal(s) => write!(f, "  {}", s),
            DiffOp::Remove(s) => write!(f, "- {}", s),
            DiffOp::Add(s) => write!(f, "+ {}", s),
        }
    }
}

/// Simple Myers-like diff using LCS.
fn compute_diff(a: &[String], b: &[String]) -> Vec<DiffOp> {
    let n = a.len();
    let m = b.len();

    // LCS table
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in 1..=n {
        for j in 1..=m {
            if a[i - 1] == b[j - 1] {
                dp[i][j] = dp[i - 1][j - 1] + 1;
            } else {
                dp[i][j] = dp[i - 1][j].max(dp[i][j - 1]);
            }
        }
    }

    // Backtrack to produce diff
    let mut ops = Vec::new();
    let mut i = n;
    let mut j = m;
    while i > 0 || j > 0 {
        if i > 0 && j > 0 && a[i - 1] == b[j - 1] {
            ops.push(DiffOp::Equal(a[i - 1].clone()));
            i -= 1;
            j -= 1;
        } else if j > 0 && (i == 0 || dp[i][j - 1] >= dp[i - 1][j]) {
            ops.push(DiffOp::Add(b[j - 1].clone()));
            j -= 1;
        } else {
            ops.push(DiffOp::Remove(a[i - 1].clone()));
            i -= 1;
        }
    }

    ops.reverse();
    ops
}
