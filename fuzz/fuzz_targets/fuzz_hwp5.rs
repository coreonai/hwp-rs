#![no_main]
use libfuzzer_sys::fuzz_target;
use std::io::Cursor;

fuzz_target!(|data: &[u8]| {
    // Fuzz the HWP5 parser with arbitrary bytes.
    // Should never panic — all errors should be handled gracefully.
    let cursor = Cursor::new(data);
    let _ = hwp_rs::parse_hwp5(cursor);
});
