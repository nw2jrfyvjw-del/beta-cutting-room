//! Generate synthetic production examples. Pass an output directory explicitly.
fn main() -> anyhow::Result<()> {
    use beta_marker_export::{ExportOptions, plotter, production};
    let out = std::path::PathBuf::from(std::env::args().nth(1).expect("output directory"));
    std::fs::create_dir_all(&out)?;
    let mut job: beta_marker_core::Job = serde_json::from_value(
        serde_json::json!({"format":"beta-marker.job/v1","name":"Demo-Cotton-M-1500","fabric":{"width":1500},"pieces":[{"id":"panel","name":"Demo panel","size":"M","quantity":2,"outline":[[0,0],[400,0],[400,600],[0,600]]}],"order":{"sizes":{"M":1}}}),
    )?;
    let mut result: beta_marker_core::MarkerResult = serde_json::from_value(
        serde_json::json!({"format":"beta-marker.result/v1","job_name":"Demo-Cotton-M-1500","width":1500,"length":400,"piece_area":480000,"efficiency":0.8,"engine":"synthetic","runtime_s":0,"placements":[{"piece_id":"panel","copy":0,"translate":[0,0],"rotation_deg":0,"mirrored":false,"bundle":0},{"piece_id":"panel","copy":1,"translate":[0,650],"rotation_deg":0,"mirrored":false,"bundle":0}]}),
    )?;
    let metrics = beta_marker_core::compute_metrics(&job, &result.placements);
    result.useful_piece_area = metrics.useful_piece_area;
    result.useful_yield = metrics.useful_yield;
    result.surplus_copies = metrics.surplus_copies;
    job.meta.insert("beta_title".into(),serde_json::json!({"style":"Demo","order":"PO-100","fabric":"Cotton","sizes":"M:1","plies":10,"date":"2026-10-30","units":"mm","version":"0.9"}));
    for (index, kind) in ["slit", "v", "t", "castle", "u"].iter().enumerate() {
        job.pieces[0].marks.push(production::notch(
            kind,
            [40. + index as f64 * 60., 0.],
            [0., 1.],
            4.,
            3.,
        )?);
    }
    job.pieces[0]
        .marks
        .push(production::drill([200., 200.], [2., 3.], 2.)?);
    for format in ["svg", "plt", "pdf", "dxf", "iso"] {
        let (bytes, _, ext) =
            beta_marker_export::export(format, &job, &result, &ExportOptions::default())?;
        std::fs::write(out.join(format!("production.{ext}")), bytes)?;
    }
    let opts = ExportOptions {
        pdf_tile_mm: Some(210.),
        ..Default::default()
    };
    std::fs::write(
        out.join("tiles.pdf"),
        beta_marker_export::to_pdf(&job, &result, &opts)?,
    )?;
    std::fs::write(
        out.join("preview.json"),
        serde_json::to_vec_pretty(&production::plot_preview(&job, &result, &opts)?)?,
    )?;
    std::fs::write(
        out.join("calibration-100mm.plt"),
        plotter::calibration_square(100.)?,
    )?;
    std::fs::write(
        out.join("profile.json"),
        serde_json::to_vec_pretty(&plotter::PlotterProfile::default())?,
    )?;
    let travel = beta_marker_export::cutter::optimise(
        &[
            ([0., 0.], [0., 0.]),
            ([100., 0.], [100., 0.]),
            ([10., 0.], [10., 0.]),
            ([90., 0.], [90., 0.]),
        ],
        [0., 0.],
    );
    std::fs::write(out.join("travel.json"), serde_json::to_vec_pretty(&travel)?)?;
    std::fs::write(out.join("job.json"), serde_json::to_vec_pretty(&job)?)?;
    std::fs::write(out.join("result.json"), serde_json::to_vec_pretty(&result)?)?;
    std::fs::write(
        out.join("profiled.plt"),
        plotter::plotter_hpgl(
            &job,
            &result,
            &Default::default(),
            &plotter::PlotterProfile::default(),
        )?,
    )?;
    let (cutter, travel) = beta_marker_export::cutter::hpgl_cutter(&job, &result)?;
    std::fs::write(out.join("cutter.plt"), cutter)?;
    std::fs::write(
        out.join("cutter-travel.json"),
        serde_json::to_vec_pretty(&travel)?,
    )?;
    Ok(())
}
