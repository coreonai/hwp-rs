#![no_main]
use libfuzzer_sys::fuzz_target;
use std::io::Cursor;

fuzz_target!(|data: &[u8]| {
    // Fuzz text extraction — parse then extract text.
    let cursor = Cursor::new(data);
    if let Ok(doc) = hwp_rs::parse(cursor) {
        let _ = hwp_rs::extract_text(&doc);
        let _ = hwp_rs::toc::generate_toc(&doc);
        let _ = hwp_rs::stats::compute_stats(&doc);
    }
});
