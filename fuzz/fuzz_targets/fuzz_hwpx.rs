#![no_main]
use libfuzzer_sys::fuzz_target;
use std::io::Cursor;

fuzz_target!(|data: &[u8]| {
    // Fuzz the HWPX parser with arbitrary bytes.
    let cursor = Cursor::new(data);
    let _ = hwp_rs::parse_hwpx(cursor);
});
