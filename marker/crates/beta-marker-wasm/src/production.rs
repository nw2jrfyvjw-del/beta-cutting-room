use super::{read, read_job, write};
use beta_marker_export::production as p;
use wasm_bindgen::prelude::*;
#[wasm_bindgen]
pub fn production_name(template: &str, fields: &str) -> Result<String, String> {
    p::marker_name(template, &read(fields)?).map_err(|e| e.to_string())
}
#[wasm_bindgen]
pub fn production_parse_length(text: &str, unit: &str) -> Result<f64, String> {
    p::parse_length(text, unit).map_err(|e| e.to_string())
}
#[wasm_bindgen]
pub fn production_format_inches(mm: f64, denominator: u32) -> Result<String, String> {
    p::format_inches(mm, denominator).map_err(|e| e.to_string())
}
#[wasm_bindgen]
pub fn production_plot_preview(job: &str, result: &str, options: &str) -> Result<String, String> {
    write(
        &p::plot_preview(&read_job(job)?, &read(result)?, &read(options)?)
            .map_err(|e| e.to_string())?,
    )
}
#[wasm_bindgen]
pub fn production_notch(
    kind: &str,
    anchor: &str,
    direction: &str,
    depth: f64,
    width: f64,
) -> Result<String, String> {
    write(
        &p::notch(kind, read(anchor)?, read(direction)?, depth, width)
            .map_err(|e| e.to_string())?,
    )
}
#[wasm_bindgen]
pub fn production_drill(anchor: &str, offset: &str, radius: f64) -> Result<String, String> {
    write(&p::drill(read(anchor)?, read(offset)?, radius).map_err(|e| e.to_string())?)
}
#[wasm_bindgen]
pub fn production_batch_step(state: &str, command: &str) -> Result<String, String> {
    write(
        &beta_marker_export::production_batch::batch_step(read(state)?, read(command)?)
            .map_err(|e| e.to_string())?,
    )
}
#[wasm_bindgen]
pub fn production_calibrate(
    profile: &str,
    expected: f64,
    measured: &str,
) -> Result<String, String> {
    let mut p: beta_marker_export::plotter::PlotterProfile = read(profile)?;
    p.calibrate(expected, read(measured)?)
        .map_err(|e| e.to_string())?;
    write(&p)
}
#[wasm_bindgen]
pub fn production_calibration_square(mm: f64) -> Result<String, String> {
    beta_marker_export::plotter::calibration_square(mm).map_err(|e| e.to_string())
}
#[wasm_bindgen]
pub fn production_plotter_hpgl(
    job: &str,
    result: &str,
    options: &str,
    profile: &str,
) -> Result<String, String> {
    beta_marker_export::plotter::plotter_hpgl(
        &read_job(job)?,
        &read(result)?,
        &read(options)?,
        &read(profile)?,
    )
    .map_err(|e| e.to_string())
}
#[wasm_bindgen]
pub fn production_hpgl_cutter(job: &str, result: &str) -> Result<String, String> {
    let (hpgl, travel) = beta_marker_export::cutter::hpgl_cutter(&read_job(job)?, &read(result)?)
        .map_err(|e| e.to_string())?;
    write(&serde_json::json!({"hpgl":hpgl,"travel":travel}))
}
#[wasm_bindgen]
pub fn production_batch_rows(state: &str) -> Result<String, String> {
    write(&beta_marker_export::production_batch::batch_rows(&read(
        state,
    )?))
}
#[wasm_bindgen]
pub fn production_format_length(mm: f64, unit: &str, decimals: usize) -> Result<String, String> {
    p::format_length(mm, unit, decimals).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn production_exports_match_native() {
        let f: serde_json::Value = serde_json::from_str(include_str!(
            "../../../packages/marker-wasm/test/fixtures/contract.json"
        ))
        .unwrap();
        let mut job: beta_marker_core::Job = read(&f["job"].to_string()).unwrap();
        let result: beta_marker_core::MarkerResult = read(&f["result"].to_string()).unwrap();
        job.meta.insert(
            "beta_title".into(),
            serde_json::json!({"order":"PO-parity"}),
        );
        for kind in ["slit", "v", "t", "box", "u"] {
            job.pieces[0]
                .marks
                .push(p::notch(kind, [5., 0.], [0., 1.], 2., 2.).unwrap());
        }
        job.pieces[0]
            .marks
            .push(p::drill([5., 5.], [0., 0.], 1.).unwrap());
        for format in ["svg", "plt", "pdf", "dxf", "iso"] {
            let options = r#"{"pdf_tile_mm":80}"#;
            assert_eq!(
                crate::export_marker(
                    &write(&job).unwrap(),
                    &write(&result).unwrap(),
                    format,
                    options
                )
                .unwrap(),
                beta_marker_export::export(format, &job, &result, &read(options).unwrap())
                    .unwrap()
                    .0
            );
        }
        let state = serde_json::json!({"paused":false,"items":[]}).to_string();
        let state = production_batch_step(
            &state,
            &serde_json::json!({"kind":"add","id":"a","job":job,"options":{}}).to_string(),
        )
        .unwrap();
        let state = production_batch_step(&state, r#"{"kind":"begin","id":"a"}"#).unwrap();
        assert!(production_batch_step(&state, r#"{"kind":"approve","id":"a"}"#).is_err());
        let recovered = production_batch_step(&state, r#"{"kind":"recover"}"#).unwrap();
        assert!(recovered.contains("queued"));
        assert!(recovered.contains("\"paused\":true"));
    }
}
