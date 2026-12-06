# hwp-rs (Python)

Python bindings for [hwp-rs](https://github.com/coreonai/hwp-rs) — a Rust parser for Hancom Office HWP5 (`.hwp`) and HWPX (`.hwpx`) documents.

## Installation

```bash
pip install hwp-rs
```

## Usage

```python
import hwp_rs

# Parse and get a Python dict
doc = hwp_rs.parse_to_dict("document.hwp")
print(f"Sections: {len(doc['sections'])}")

for section in doc["sections"]:
    for para in section["paragraphs"]:
        print(para["text"])

# Parse and get raw JSON string
json_str = hwp_rs.parse("document.hwpx")

# Parse from bytes
with open("document.hwp", "rb") as f:
    data = f.read()
doc = hwp_rs.parse_bytes_to_dict(data)
```

## API

| Function | Input | Output |
|----------|-------|--------|
| `parse(path)` | File path | JSON string |
| `parse_bytes(data)` | `bytes` | JSON string |
| `parse_to_dict(path)` | File path | Python `dict` |
| `parse_bytes_to_dict(data)` | `bytes` | Python `dict` |

## License

MIT
