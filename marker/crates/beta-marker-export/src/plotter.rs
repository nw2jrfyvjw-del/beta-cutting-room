//! Portable saved plotter settings. Store JSON in the job library or a local file.
use anyhow::{Result, ensure};
use beta_marker_core::{Job, MarkerResult};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PlotterProfile {
    pub name: String,
    pub paper_width_mm: f64,
    pub origin_mm: [f64; 2],
    pub scale_xy: [f64; 2],
    /// Cut, marks/text, guides. HPGL pen numbers 1..255.
    pub pens: [u8; 3],
    pub rotate: bool,
    pub pdf_tile_mm: Option<f64>,
}
impl Default for PlotterProfile {
    fn default() -> Self {
        Self {
            name: "Default".into(),
            paper_width_mm: 1600.,
            origin_mm: [0., 0.],
            scale_xy: [1., 1.],
            pens: [1, 2, 3],
            rotate: true,
            pdf_tile_mm: None,
        }
    }
}
impl PlotterProfile {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.paper_width_mm.is_finite() && self.paper_width_mm > 10.,
            "Paper width must exceed 10 mm."
        );
        ensure!(
            self.origin_mm.iter().all(|x| x.is_finite())
                && self.scale_xy.iter().all(|x| x.is_finite() && *x > 0.)
                && self.pens.iter().all(|x| *x > 0),
            "Invalid plotter origin, scale or pens."
        );
        ensure!(
            self.pdf_tile_mm.is_none_or(|x| x.is_finite() && x > 10.),
            "Tile must exceed 10 mm."
        );
        Ok(())
    }
    /// Update an existing calibration after printing with this profile.
    pub fn calibrate(&mut self, expected_mm: f64, measured_mm: [f64; 2]) -> Result<()> {
        self.validate()?;
        ensure!(
            expected_mm.is_finite()
                && expected_mm > 0.
                && measured_mm.iter().all(|x| x.is_finite() && *x > 0.),
            "Square dimensions must be positive and finite."
        );
        let scales = [
            self.scale_xy[0] * expected_mm / measured_mm[0],
            self.scale_xy[1] * expected_mm / measured_mm[1],
        ];
        ensure!(
            scales.iter().all(|x| x.is_finite() && *x > 0.),
            "Calibration is out of range."
        );
        self.scale_xy = scales;
        Ok(())
    }
}
pub fn plotter_hpgl(
    job: &Job,
    result: &MarkerResult,
    options: &crate::ExportOptions,
    profile: &PlotterProfile,
) -> Result<String> {
    profile.validate()?;
    let scene = crate::scene::build(job, result, options)?;
    let width = if profile.rotate {
        scene.height
    } else {
        scene.canvas_length
    };
    ensure!(
        profile.origin_mm[0] >= 0.
            && profile.origin_mm[0] + width * profile.scale_xy[0] <= profile.paper_width_mm,
        "Drawing exceeds calibrated paper width. Use a wider profile or tiled PDF."
    );
    crate::hpgl::render_profile(&scene, profile)
}
/// Test square has no calibration. Apply expected/measured to a fresh profile.
pub fn calibration_square(mm: f64) -> Result<String> {
    ensure!(
        mm.is_finite() && mm > 0. && mm < 10000.,
        "Square side must be in (0,10000) mm."
    );
    let n = (mm * 40.).round() as i32;
    Ok(format!(
        "IN;PA;SP1;PU0,0;PD{n},0,{n},{n},0,{n},0,0;PU;SP0;\n"
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calibrate() {
        let mut p = PlotterProfile::default();
        p.calibrate(100., [99., 101.]).unwrap();
        assert!((p.scale_xy[0] * 99. - 100.).abs() < 1e-9);
        assert!(p.calibrate(100., [0., 100.]).is_err());
        assert!(calibration_square(100.).unwrap().contains("4000,4000"));
    }
}
