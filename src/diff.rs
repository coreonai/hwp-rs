//! Structural document diff — compares paragraphs, tables, and formatting.
//!
//! Produces a list of `DiffOp` items and can render them as plain text or HTML.

use crate::model::HwpDocument;
use serde::Serialize;

/// A single diff operation.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffOp {
    /// Paragraph unchanged.
    Equal { text: String },
    /// Paragraph added in doc2.
    Added { text: String },
    /// Paragraph removed from doc1.
    Removed { text: String },
    /// Paragraph modified (text changed).
    Modified { old: String, new: String },
    /// Table added.
    TableAdded { rows: u16, cols: u16 },
    /// Table removed.
    TableRemoved { rows: u16, cols: u16 },
    /// Section count changed.
    SectionCountChanged { old: usize, new: usize },
}

/// Summary statistics of a diff.
#[derive(Debug, Clone, Default, Serialize)]
pub struct DiffSummary {
    pub equal: usize,
    pub added: usize,
    pub removed: usize,
    pub modified: usize,
    pub tables_added: usize,
    pub tables_removed: usize,
}

/// Result of a document diff.
#[derive(Debug, Clone, Serialize)]
pub struct DiffResult {
    pub ops: Vec<DiffOp>,
    pub summary: DiffSummary,
}

/// Extracted paragraph info for comparison.
struct ParaInfo {
    text: String,
    has_table: bool,
    table_rows: u16,
    table_cols: u16,
}

fn extract_paras(doc: &HwpDocument) -> Vec<ParaInfo> {
    let mut paras = Vec::new();
    for section in &doc.sections {
        for para in &section.paragraphs {
            let has_table = para.controls.iter().any(|c| matches!(c, crate::model::Control::Table(_)));
            let (trows, tcols) = para.controls.iter().find_map(|c| {
                if let crate::model::Control::Table(t) = c {
                    Some((t.rows, t.cols))
                } else {
                    None
                }
            }).unwrap_or((0, 0));
            paras.push(ParaInfo {
                text: para.text.clone(),
                has_table,
                table_rows: trows,
                table_cols: tcols,
            });
        }
    }
    paras
}

/// Compare two HWP documents structurally.
pub fn diff_documents(doc1: &HwpDocument, doc2: &HwpDocument) -> DiffResult {
    let paras1 = extract_paras(doc1);
    let paras2 = extract_paras(doc2);

    let texts1: Vec<&str> = paras1.iter().map(|p| p.text.as_str()).collect();
    let texts2: Vec<&str> = paras2.iter().map(|p| p.text.as_str()).collect();

    // LCS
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

    // Backtrack to produce ops
    let mut ops = Vec::new();
    let (mut i, mut j) = (n, m);
    while i > 0 || j > 0 {
        if i > 0 && j > 0 && texts1[i - 1] == texts2[j - 1] {
            ops.push(DiffOp::Equal { text: texts1[i - 1].to_string() });
            // Check table changes even when text matches
            if paras1[i - 1].has_table != paras2[j - 1].has_table {
                if paras2[j - 1].has_table {
                    ops.push(DiffOp::TableAdded {
                        rows: paras2[j - 1].table_rows,
                        cols: paras2[j - 1].table_cols,
                    });
                } else {
                    ops.push(DiffOp::TableRemoved {
                        rows: paras1[i - 1].table_rows,
                        cols: paras1[i - 1].table_cols,
                    });
                }
            }
            i -= 1;
            j -= 1;
        } else if j > 0 && (i == 0 || dp[i][j - 1] >= dp[i - 1][j]) {
            if paras2[j - 1].has_table {
                ops.push(DiffOp::TableAdded {
                    rows: paras2[j - 1].table_rows,
                    cols: paras2[j - 1].table_cols,
                });
            }
            ops.push(DiffOp::Added { text: texts2[j - 1].to_string() });
            j -= 1;
        } else if i > 0 {
            if paras1[i - 1].has_table {
                ops.push(DiffOp::TableRemoved {
                    rows: paras1[i - 1].table_rows,
                    cols: paras1[i - 1].table_cols,
                });
            }
            ops.push(DiffOp::Removed { text: texts1[i - 1].to_string() });
            i -= 1;
        }
    }
    ops.reverse();

    // Build summary
    let mut summary = DiffSummary::default();
    for op in &ops {
        match op {
            DiffOp::Equal { .. } => summary.equal += 1,
            DiffOp::Added { .. } => summary.added += 1,
            DiffOp::Removed { .. } => summary.removed += 1,
            DiffOp::Modified { .. } => summary.modified += 1,
            DiffOp::TableAdded { .. } => summary.tables_added += 1,
            DiffOp::TableRemoved { .. } => summary.tables_removed += 1,
            DiffOp::SectionCountChanged { .. } => {}
        }
    }

    // Check section count difference
    if doc1.sections.len() != doc2.sections.len() {
        ops.insert(0, DiffOp::SectionCountChanged {
            old: doc1.sections.len(),
            new: doc2.sections.len(),
        });
    }

    DiffResult { ops, summary }
}

/// Render diff result as plain text.
pub fn format_diff_text(result: &DiffResult) -> String {
    let mut out = String::new();
    for op in &result.ops {
        match op {
            DiffOp::Equal { text } => {
                if !text.is_empty() {
                    out.push_str(&format!("  {}\n", text));
                }
            }
            DiffOp::Added { text } => out.push_str(&format!("+ {}\n", text)),
            DiffOp::Removed { text } => out.push_str(&format!("- {}\n", text)),
            DiffOp::Modified { old, new } => {
                out.push_str(&format!("- {}\n+ {}\n", old, new));
            }
            DiffOp::TableAdded { rows, cols } => {
                out.push_str(&format!("+ [Table {}x{}]\n", rows, cols));
            }
            DiffOp::TableRemoved { rows, cols } => {
                out.push_str(&format!("- [Table {}x{}]\n", rows, cols));
            }
            DiffOp::SectionCountChanged { old, new } => {
                out.push_str(&format!("§ Sections: {} → {}\n", old, new));
            }
        }
    }
    out.push_str(&format!(
        "\n--- Summary: {} equal, {} added, {} removed, {} tables+, {} tables-\n",
        result.summary.equal,
        result.summary.added,
        result.summary.removed,
        result.summary.tables_added,
        result.summary.tables_removed,
    ));
    out
}

/// Render diff result as an HTML report.
pub fn format_diff_html(result: &DiffResult, name1: &str, name2: &str) -> String {
    let mut html = String::new();
    html.push_str("<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\">\n");
    html.push_str("<title>HWP Document Diff</title>\n<style>\n");
    html.push_str("body { font-family: 'Noto Sans KR', sans-serif; max-width: 900px; margin: 2em auto; }\n");
    html.push_str(".equal { color: #333; padding: 2px 0; }\n");
    html.push_str(".added { background: #d4edda; color: #155724; padding: 2px 4px; }\n");
    html.push_str(".removed { background: #f8d7da; color: #721c24; padding: 2px 4px; text-decoration: line-through; }\n");
    html.push_str(".modified-old { background: #fff3cd; color: #856404; padding: 2px 4px; text-decoration: line-through; }\n");
    html.push_str(".modified-new { background: #cce5ff; color: #004085; padding: 2px 4px; }\n");
    html.push_str(".table-op { background: #e2e3e5; color: #383d41; padding: 2px 4px; font-style: italic; }\n");
    html.push_str(".section-change { background: #d1ecf1; color: #0c5460; padding: 4px 8px; margin: 8px 0; border-radius: 4px; }\n");
    html.push_str(".summary { margin-top: 2em; padding: 1em; background: #f8f9fa; border-radius: 8px; }\n");
    html.push_str("h1 { font-size: 1.4em; }\n");
    html.push_str("</style></head><body>\n");
    html.push_str(&format!("<h1>Diff: {} ↔ {}</h1>\n", esc(name1), esc(name2)));
    html.push_str("<div class=\"diff\">\n");

    for op in &result.ops {
        match op {
            DiffOp::Equal { text } => {
                if !text.is_empty() {
                    html.push_str(&format!("<p class=\"equal\">{}</p>\n", esc(text)));
                }
            }
            DiffOp::Added { text } => {
                html.push_str(&format!("<p class=\"added\">+ {}</p>\n", esc(text)));
            }
            DiffOp::Removed { text } => {
                html.push_str(&format!("<p class=\"removed\">- {}</p>\n", esc(text)));
            }
            DiffOp::Modified { old, new } => {
                html.push_str(&format!("<p class=\"modified-old\">{}</p>\n", esc(old)));
                html.push_str(&format!("<p class=\"modified-new\">{}</p>\n", esc(new)));
            }
            DiffOp::TableAdded { rows, cols } => {
                html.push_str(&format!(
                    "<p class=\"table-op\">+ Table ({}×{})</p>\n", rows, cols
                ));
            }
            DiffOp::TableRemoved { rows, cols } => {
                html.push_str(&format!(
                    "<p class=\"table-op\">- Table ({}×{})</p>\n", rows, cols
                ));
            }
            DiffOp::SectionCountChanged { old, new } => {
                html.push_str(&format!(
                    "<div class=\"section-change\">Sections: {} → {}</div>\n", old, new
                ));
            }
        }
    }

    html.push_str("</div>\n");
    html.push_str("<div class=\"summary\">\n");
    html.push_str(&format!(
        "<strong>Summary:</strong> {} unchanged, {} added, {} removed, {} tables added, {} tables removed\n",
        result.summary.equal, result.summary.added, result.summary.removed,
        result.summary.tables_added, result.summary.tables_removed,
    ));
    html.push_str("</div>\n</body></html>");
    html
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    fn make_doc(texts: &[&str]) -> HwpDocument {
        let mut doc = HwpDocument::default();
        let mut section = Section::default();
        for t in texts {
            section.paragraphs.push(Paragraph {
                text: t.to_string(),
                ..Default::default()
            });
        }
        doc.sections.push(section);
        doc
    }

    #[test]
    fn test_diff_identical() {
        let doc = make_doc(&["Hello", "World"]);
        let result = diff_documents(&doc, &doc);
        assert_eq!(result.summary.equal, 2);
        assert_eq!(result.summary.added, 0);
        assert_eq!(result.summary.removed, 0);
    }

    #[test]
    fn test_diff_added_removed() {
        let doc1 = make_doc(&["A", "B", "C"]);
        let doc2 = make_doc(&["A", "D", "C"]);
        let result = diff_documents(&doc1, &doc2);
        assert_eq!(result.summary.equal, 2); // A, C
        assert_eq!(result.summary.added, 1); // D
        assert_eq!(result.summary.removed, 1); // B
    }

    #[test]
    fn test_diff_html_output() {
        let doc1 = make_doc(&["Hello"]);
        let doc2 = make_doc(&["Hello", "World"]);
        let result = diff_documents(&doc1, &doc2);
        let html = format_diff_html(&result, "a.hwp", "b.hwp");
        assert!(html.contains("class=\"added\""));
        assert!(html.contains("World"));
    }
}
