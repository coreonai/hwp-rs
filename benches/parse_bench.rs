use criterion::{criterion_group, criterion_main, Criterion};
use std::io::Cursor;

fn bench_parse_hwp5(c: &mut Criterion) {
    let data = std::fs::read("tests/fixtures/example.hwp").expect("fixture missing");
    c.bench_function("parse_hwp5", |b| {
        b.iter(|| {
            let cursor = Cursor::new(&data);
            hwp_rs::parse_hwp5(cursor).unwrap();
        })
    });
}

fn bench_parse_hwpx(c: &mut Criterion) {
    let data = std::fs::read("tests/fixtures/sample.hwpx").expect("fixture missing");
    c.bench_function("parse_hwpx", |b| {
        b.iter(|| {
            let cursor = Cursor::new(&data);
            hwp_rs::parse_hwpx(cursor).unwrap();
        })
    });
}

fn bench_parse_bytes_hwp5(c: &mut Criterion) {
    let data = std::fs::read("tests/fixtures/example.hwp").expect("fixture missing");
    c.bench_function("parse_bytes_hwp5", |b| {
        b.iter(|| {
            hwp_rs::parse_bytes(&data).unwrap();
        })
    });
}

fn bench_hwpx_roundtrip(c: &mut Criterion) {
    let data = std::fs::read("tests/fixtures/sample.hwpx").expect("fixture missing");
    let doc = hwp_rs::parse_bytes(&data).unwrap();
    c.bench_function("hwpx_write", |b| {
        b.iter(|| {
            let buf = Vec::new();
            let cursor = Cursor::new(buf);
            hwp_rs::hwpx_writer::write_hwpx(&doc, cursor).unwrap();
        })
    });
}

criterion_group!(
    benches,
    bench_parse_hwp5,
    bench_parse_hwpx,
    bench_parse_bytes_hwp5,
    bench_hwpx_roundtrip,
);
criterion_main!(benches);
