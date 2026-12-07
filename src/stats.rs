//! Document statistics for HWP documents.

use serde::Serialize;

use crate::model::{Control, HwpDocument, Paragraph};

/// Statistics for an HWP document.
#[derive(Debug, Clone, Default, Serialize)]
pub struct DocumentStats {
    /// Total number of sections.
    pub sections: usize,
    /// Total number of paragraphs (excluding empty ones).
    pub paragraphs: usize,
    /// Total character count (excluding whitespace control chars).
    pub characters: usize,
    /// Total character count including spaces.
    pub characters_with_spaces: usize,
    /// Approximate word count.
    pub words: usize,
    /// Number of lines (paragraphs with text).
    pub lines: usize,
    /// Number of tables.
    pub tables: usize,
    /// Number of images/pictures.
    pub images: usize,
    /// Number of equations.
    pub equations: usize,
    /// Number of drawing shapes (lines, rectangles, ellipses, etc.).
    pub shapes: usize,
    /// Number of footnotes + endnotes.
    pub footnotes: usize,
    /// Number of embedded binary data entries.
    pub bin_data_entries: usize,
}

/// Compute document statistics.
pub fn compute_stats(doc: &HwpDocument) -> DocumentStats {
    let mut stats = DocumentStats {
        sections: doc.sections.len(),
        bin_data_entries: doc.bin_data.len(),
        ..Default::default()
    };

    for section in &doc.sections {
        count_paragraphs(&section.paragraphs, &mut stats);
    }

    stats
}

fn count_paragraphs(paragraphs: &[Paragraph], stats: &mut DocumentStats) {
    for para in paragraphs {
        if !para.text.is_empty() {
            stats.paragraphs += 1;
            stats.lines += 1;
            let text = &para.text;
            stats.characters_with_spaces += text.chars().count();
            stats.characters += text.chars().filter(|c| !c.is_whitespace()).count();
            // Word count: split on whitespace, count non-empty segments.
            // For CJK text, each character is roughly one word.
            let mut word_count = 0usize;
            for segment in text.split_whitespace() {
                // Count CJK characters individually, Latin words as one
                let mut has_latin = false;
                for ch in segment.chars() {
                    if is_cjk(ch) {
                        if has_latin {
                            word_count += 1;
                            has_latin = false;
                        }
                        word_count += 1;
                    } else {
                        has_latin = true;
                    }
                }
                if has_latin {
                    word_count += 1;
                }
            }
            stats.words += word_count;
        }

        for ctrl in &para.controls {
            match ctrl {
                Control::Table(table) => {
                    stats.tables += 1;
                    for cell in &table.cells {
                        count_paragraphs(&cell.paragraphs, stats);
                    }
                }
                Control::Picture(_) => stats.images += 1,
                Control::ShapeObject(_) => stats.shapes += 1,
                Control::Equation(_) => stats.equations += 1,
                Control::FootnoteEndnote(fne) => {
                    stats.footnotes += 1;
                    count_paragraphs(&fne.paragraphs, stats);
                }
                _ => {}
            }
        }
    }
}

/// Check if a character is CJK (Chinese/Japanese/Korean).
fn is_cjk(ch: char) -> bool {
    let cp = ch as u32;
    // CJK Unified Ideographs + extensions + Hangul Syllables + Hiragana + Katakana
    (0x4E00..=0x9FFF).contains(&cp)
        || (0x3400..=0x4DBF).contains(&cp)
        || (0xAC00..=0xD7AF).contains(&cp) // Hangul Syllables
        || (0x3040..=0x309F).contains(&cp) // Hiragana
        || (0x30A0..=0x30FF).contains(&cp) // Katakana
        || (0x20000..=0x2A6DF).contains(&cp) // CJK Extension B
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    #[test]
    fn test_basic_stats() {
        let doc = HwpDocument {
            sections: vec![Section {
                paragraphs: vec![
                    Paragraph {
                        text: "Hello world".into(),
                        ..Default::default()
                    },
                    Paragraph {
                        text: "안녕하세요".into(),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }],
            ..Default::default()
        };
        let stats = compute_stats(&doc);
        assert_eq!(stats.sections, 1);
        assert_eq!(stats.paragraphs, 2);
        assert_eq!(stats.words, 7); // "Hello" + "world" + 5 Hangul chars
        assert_eq!(stats.lines, 2);
    }

    #[test]
    fn test_empty_doc() {
        let doc = HwpDocument::default();
        let stats = compute_stats(&doc);
        assert_eq!(stats.sections, 0);
        assert_eq!(stats.paragraphs, 0);
        assert_eq!(stats.words, 0);
    }
}
