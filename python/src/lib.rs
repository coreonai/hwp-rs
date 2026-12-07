use pyo3::prelude::*;
use pyo3::exceptions::PyValueError;

/// Parse an HWP or HWPX file and return the document as a JSON string.
#[pyfunction]
fn parse(path: &str) -> PyResult<String> {
    let doc = hwp_parser::parse(path).map_err(|e| PyValueError::new_err(e.to_string()))?;
    serde_json::to_string(&doc).map_err(|e| PyValueError::new_err(e.to_string()))
}

/// Parse HWP/HWPX from bytes and return the document as a JSON string.
#[pyfunction]
fn parse_bytes(data: &[u8]) -> PyResult<String> {
    let doc = hwp_parser::parse_bytes(data).map_err(|e| PyValueError::new_err(e.to_string()))?;
    serde_json::to_string(&doc).map_err(|e| PyValueError::new_err(e.to_string()))
}

/// Parse and return a Python dict (deserialized JSON).
#[pyfunction]
fn parse_to_dict(py: Python<'_>, path: &str) -> PyResult<PyObject> {
    let json_str = parse(path)?;
    let json_mod = py.import("json")?;
    json_mod.call_method1("loads", (json_str,)).map(|v| v.into())
}

/// Parse bytes and return a Python dict.
#[pyfunction]
fn parse_bytes_to_dict(py: Python<'_>, data: &[u8]) -> PyResult<PyObject> {
    let json_str = parse_bytes(data)?;
    let json_mod = py.import("json")?;
    json_mod.call_method1("loads", (json_str,)).map(|v| v.into())
}

/// Extract plain text from an HWP/HWPX file.
#[pyfunction]
fn extract_text(path: &str) -> PyResult<String> {
    let doc = hwp_parser::parse(path).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let mut text = String::new();
    for section in &doc.sections {
        for para in &section.paragraphs {
            if !para.text.is_empty() {
                text.push_str(&para.text);
                text.push('\n');
            }
        }
    }
    Ok(text)
}

/// Generate table of contents from document headings.
/// Returns a list of dicts with keys: level, text, section, paragraph.
#[pyfunction]
fn generate_toc(py: Python<'_>, path: &str) -> PyResult<PyObject> {
    let doc = hwp_parser::parse(path).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let toc = hwp_parser::toc::generate_toc(&doc);
    let json = serde_json::to_string(&toc).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let json_mod = py.import("json")?;
    json_mod.call_method1("loads", (json,)).map(|v| v.into())
}

/// Get document metadata (title, author, subject, etc.).
/// Returns a dict with available metadata fields.
#[pyfunction]
fn get_metadata(py: Python<'_>, path: &str) -> PyResult<PyObject> {
    let doc = hwp_parser::parse(path).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let json = serde_json::to_string(&doc.meta).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let json_mod = py.import("json")?;
    json_mod.call_method1("loads", (json,)).map(|v| v.into())
}

/// Get document statistics (characters, words, tables, images, etc.).
/// Returns a dict with counts.
#[pyfunction]
fn get_stats(py: Python<'_>, path: &str) -> PyResult<PyObject> {
    let doc = hwp_parser::parse(path).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let stats = hwp_parser::stats::compute_stats(&doc);
    let json = serde_json::to_string(&stats).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let json_mod = py.import("json")?;
    json_mod.call_method1("loads", (json,)).map(|v| v.into())
}

/// Search for text in an HWP/HWPX file. Returns matching paragraph texts.
#[pyfunction]
fn search_text(path: &str, query: &str) -> PyResult<Vec<String>> {
    let doc = hwp_parser::parse(path).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let query_lower = query.to_lowercase();
    let mut results = Vec::new();
    for section in &doc.sections {
        for para in &section.paragraphs {
            if para.text.to_lowercase().contains(&query_lower) {
                results.push(para.text.clone());
            }
        }
    }
    Ok(results)
}

#[pymodule]
fn hwp_rs(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(parse, m)?)?;
    m.add_function(wrap_pyfunction!(parse_bytes, m)?)?;
    m.add_function(wrap_pyfunction!(parse_to_dict, m)?)?;
    m.add_function(wrap_pyfunction!(parse_bytes_to_dict, m)?)?;
    m.add_function(wrap_pyfunction!(extract_text, m)?)?;
    m.add_function(wrap_pyfunction!(generate_toc, m)?)?;
    m.add_function(wrap_pyfunction!(get_metadata, m)?)?;
    m.add_function(wrap_pyfunction!(get_stats, m)?)?;
    m.add_function(wrap_pyfunction!(search_text, m)?)?;
    Ok(())
}
