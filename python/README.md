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

```python
# Extract plain text
text = hwp_rs.extract_text("document.hwp")
print(text)

# Get document metadata
meta = hwp_rs.get_metadata("document.hwp")
print(f"Title: {meta.get('title', 'N/A')}")
print(f"Author: {meta.get('author', 'N/A')}")

# Generate table of contents
toc = hwp_rs.generate_toc("document.hwp")
for entry in toc:
    indent = "  " * (entry["level"] - 1)
    print(f"{indent}{entry['text']}")

# Search for text
matches = hwp_rs.search_text("document.hwp", "검색어")
for m in matches:
    print(m)
```

## API

| Function | Input | Output |
|----------|-------|--------|
| `parse(path)` | File path | JSON string |
| `parse_bytes(data)` | `bytes` | JSON string |
| `parse_to_dict(path)` | File path | Python `dict` |
| `parse_bytes_to_dict(data)` | `bytes` | Python `dict` |
| `extract_text(path)` | File path | Plain text string |
| `get_metadata(path)` | File path | Metadata `dict` |
| `generate_toc(path)` | File path | List of TOC entries |
| `search_text(path, query)` | File path + query | List of matching texts |

## License

MIT
