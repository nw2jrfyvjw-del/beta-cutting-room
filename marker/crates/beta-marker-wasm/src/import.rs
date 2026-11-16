//! The browser uses the same DXF and optional rule-table importer as the CLI.
use super::{read, write};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn import_dxf(bytes: &[u8], options: &str, rules: Option<String>) -> Result<String, String> {
    let options = read(options)?;
    let result = if let Some(rules) = rules {
        let table =
            beta_marker_dxf::GradeTable::parse(rules.as_bytes()).map_err(|e| format!("{e:#}"))?;
        beta_marker_dxf::import_dxf_with_rules(bytes, &options, &table)
    } else {
        beta_marker_dxf::import_dxf(bytes, &options)
    };
    write(&result.map_err(|e| format!("{e:#}"))?)
}

/// One import request body, the same as `POST /api/import?format=dxf&rules_bytes=N` on the
/// server and desktop: the first `rules_bytes` bytes are a .RUL file, the rest the DXF.
/// Errors are JSON `{"error": plain sentence, "detail": technical text}`.
#[wasm_bindgen]
pub fn import_dxf_request(
    body: &[u8],
    options: &str,
    rules_bytes: Option<u32>,
) -> Result<String, String> {
    let fail = |error: anyhow::Error| {
        serde_json::json!({
            "error": beta_marker_dxf::plain_error(&error, body.len()),
            "detail": format!("{error:#}"),
        })
        .to_string()
    };
    let options = read(options)?;
    let report = beta_marker_dxf::import_dxf_body(body, &options, rules_bytes.map(|n| n as usize))
        .map_err(fail)?;
    write(&report)
}

/// Import, export in the same units, import again and compare in millimetres.
#[wasm_bindgen]
pub fn dxf_roundtrip(
    bytes: &[u8],
    options: &str,
    rules: Option<String>,
    tolerance_mm: f64,
) -> Result<String, String> {
    let options = read(options)?;
    let table = rules
        .map(|r| beta_marker_dxf::GradeTable::parse(r.as_bytes()))
        .transpose()
        .map_err(|e| format!("{e:#}"))?;
    let check = beta_marker_dxf::roundtrip_check(bytes, &options, table.as_ref(), tolerance_mm)
        .map_err(|e| format!("{e:#}"))?;
    write(&check)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browser_import_preserves_native_report_and_grade_rules() {
        for bytes in [
            include_bytes!("../../../testdata/dxf/shirt-aama-mm.dxf").as_slice(),
            include_bytes!("../../../testdata/dxf/grade-base-mm.dxf").as_slice(),
        ] {
            let expected = beta_marker_dxf::import_dxf(bytes, &Default::default()).unwrap();
            let actual: serde_json::Value = read(&import_dxf(bytes, "{}", None).unwrap()).unwrap();
            assert_eq!(actual, serde_json::to_value(expected).unwrap());
        }
        let rules = include_str!("../../../testdata/dxf/grade-cumulative.rul");
        let actual: serde_json::Value = read(
            &import_dxf(
                include_bytes!("../../../testdata/dxf/grade-base-mm.dxf"),
                "{}",
                Some(rules.into()),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(actual["sizes"], serde_json::json!(["S", "M", "L"]));
        assert!(import_dxf(b"bad", "{}", None).is_err());
    }

    #[test]
    fn one_body_carries_rul_and_dxf_and_errors_are_plain() {
        let rules = include_bytes!("../../../testdata/dxf/grade-cumulative.rul");
        let dxf = include_bytes!("../../../testdata/dxf/grade-base-mm.dxf");
        let body = [rules.as_slice(), dxf.as_slice()].concat();
        let report: serde_json::Value =
            read(&import_dxf_request(&body, "{}", Some(rules.len() as u32)).unwrap()).unwrap();
        assert_eq!(report["sizes"], serde_json::json!(["S", "M", "L"]));
        let base: serde_json::Value = read(&import_dxf_request(dxf, "{}", None).unwrap()).unwrap();
        assert_eq!(base["sizes"].as_array().unwrap().len(), 1);
        let error: serde_json::Value =
            serde_json::from_str(&import_dxf_request(b"", "{}", None).unwrap_err()).unwrap();
        assert_eq!(
            error["error"],
            "This file is empty. Choose a DXF pattern file."
        );
        assert!(error["detail"].as_str().unwrap().contains("SECTION"));
    }
}
