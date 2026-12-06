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

#[pymodule]
fn hwp_rs(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(parse, m)?)?;
    m.add_function(wrap_pyfunction!(parse_bytes, m)?)?;
    m.add_function(wrap_pyfunction!(parse_to_dict, m)?)?;
    m.add_function(wrap_pyfunction!(parse_bytes_to_dict, m)?)?;
    Ok(())
}
