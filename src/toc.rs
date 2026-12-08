//! Table of Contents generation from HWP document structure.
//!
//! Detects headings by style name patterns (e.g., "개요 1", "Heading 1")
//! and font size thresholds, then produces a structured TOC.

use crate::model::{HwpDocument, Paragraph};
use serde::Serialize;

/// A single entry in the table of contents.
#[derive(Debug, Clone, Serialize)]
pub struct TocEntry {
    /// Heading level (1 = top-level, 2 = sub-heading, etc.)
    pub level: u8,
    /// Heading text.
    pub text: String,
    /// Section index (0-based).
    pub section: usize,
    /// Paragraph index within the section (0-based).
    pub paragraph: usize,
}

/// Generate a table of contents from the document.
///
/// Heading detection strategy:
/// 1. Style name matching: "개요 N", "Heading N", "제목", "Title"
/// 2. Font size heuristic: bold text >= 14pt → level 1, >= 12pt → level 2
pub fn generate_toc(doc: &HwpDocument) -> Vec<TocEntry> {
    let mut entries = Vec::new();

    for (si, section) in doc.sections.iter().enumerate() {
        for (pi, para) in section.paragraphs.iter().enumerate() {
            if para.text.trim().is_empty() {
                continue;
            }
            if let Some(level) = detect_heading_level(para, doc) {
                entries.push(TocEntry {
                    level,
                    text: para.text.trim().to_string(),
                    section: si,
                    paragraph: pi,
                });
            }
        }
    }

    entries
}

/// Detect heading level from style name or font properties.
fn detect_heading_level(para: &Paragraph, doc: &HwpDocument) -> Option<u8> {
    let di = &doc.doc_info;

    // 1. Check style name
    if let Some(style) = di.styles.get(para.style_id as usize) {
        if let Some(level) = match_heading_style(&style.name) {
            return Some(level);
        }
        if let Some(level) = match_heading_style(&style.english_name) {
            return Some(level);
        }
    }

    // 2. Font size + bold heuristic
    if let Some(cr) = para.char_runs.first() {
        if let Some(cs) = di.char_shapes.get(cr.char_shape_id as usize) {
            let pt = cs.height as f32 / 100.0; // HWP units to points
            if cs.bold {
                if pt >= 18.0 {
                    return Some(1);
                } else if pt >= 14.0 {
                    return Some(2);
                } else if pt >= 12.0 {
                    return Some(3);
                }
            } else if pt >= 20.0 {
                // Very large non-bold text is likely a title
                return Some(1);
            }
        }
    }

    None
}

/// Check if a style name indicates a heading (any level).
pub fn is_heading_style(name: &str) -> bool {
    match_heading_style(name).is_some()
}

/// Match Korean/English heading style names → level (public for PDF bookmark use).
pub fn match_heading_style_pub(name: &str) -> Option<u8> {
    match_heading_style(name)
}

/// Match Korean/English heading style names → level.
fn match_heading_style(name: &str) -> Option<u8> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }

    // Korean: "개요 1" ~ "개요 10", "제목"
    if name.starts_with("개요") {
        let rest = name.strip_prefix("개요").unwrap().trim();
        if let Ok(n) = rest.parse::<u8>() {
            return Some(n.min(9));
        }
        return Some(1);
    }
    if name == "제목" || name == "표제목" {
        return Some(1);
    }
    if name == "부제목" {
        return Some(2);
    }

    // English: "Heading 1" ~ "Heading 9", "Title", "Subtitle"
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("heading") {
        let rest = lower.strip_prefix("heading").unwrap().trim();
        if let Ok(n) = rest.parse::<u8>() {
            return Some(n.min(9));
        }
        return Some(1);
    }
    if lower == "title" {
        return Some(1);
    }
    if lower == "subtitle" {
        return Some(2);
    }

    None
}

/// Format TOC entries as a plain text string.
pub fn format_toc(entries: &[TocEntry]) -> String {
    let mut out = String::new();
    for entry in entries {
        let indent = "  ".repeat((entry.level.saturating_sub(1)) as usize);
        out.push_str(&format!("{}{}\n", indent, entry.text));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_match_heading_style_korean() {
        assert_eq!(match_heading_style("개요 1"), Some(1));
        assert_eq!(match_heading_style("개요 3"), Some(3));
        assert_eq!(match_heading_style("제목"), Some(1));
        assert_eq!(match_heading_style("부제목"), Some(2));
        assert_eq!(match_heading_style("본문"), None);
    }

    #[test]
    fn test_match_heading_style_english() {
        assert_eq!(match_heading_style("Heading 1"), Some(1));
        assert_eq!(match_heading_style("Heading 2"), Some(2));
        assert_eq!(match_heading_style("Title"), Some(1));
        assert_eq!(match_heading_style("Subtitle"), Some(2));
        assert_eq!(match_heading_style("Normal"), None);
    }

    #[test]
    fn test_format_toc() {
        let entries = vec![
            TocEntry { level: 1, text: "Chapter 1".into(), section: 0, paragraph: 0 },
            TocEntry { level: 2, text: "Section 1.1".into(), section: 0, paragraph: 2 },
            TocEntry { level: 1, text: "Chapter 2".into(), section: 1, paragraph: 0 },
        ];
        let result = format_toc(&entries);
        assert_eq!(result, "Chapter 1\n  Section 1.1\nChapter 2\n");
    }
}
