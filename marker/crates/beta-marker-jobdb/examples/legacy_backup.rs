//! Write a synthetic old floor-records backup (beta-floor-v1.json) for trying the
//! History import screen. It uses the sample factory's T-shirt marker; all data is fictional.
//!
//! `cargo run -p beta-marker-jobdb --example legacy_backup -- <out.json>`
use anyhow::{Context, Result};
use beta_marker_floor::floor::FloorState;
use beta_marker_jobdb::{Entity, sample};
use serde_json::{Value, json};

fn floor(state: FloorState, op: &str, data: Value) -> Result<FloorState> {
    Ok(
        beta_marker_floor::api::execute(beta_marker_floor::api::Request {
            op: op.into(),
            state,
            data,
        })
        .with_context(|| op.to_string())?
        .state,
    )
}
fn main() -> Result<()> {
    let out = std::env::args()
        .nth(1)
        .context("Give the output file path")?;
    let p = sample::factory()?;
    let Entity::Marker { result, .. } = &p.records["marker0"].entity else {
        anyhow::bail!("sample marker")
    };
    let job: beta_marker_core::Job = serde_json::from_value(result["job"].clone())?;
    let layout: beta_marker_core::MarkerResult = serde_json::from_value(result["result"].clone())?;
    let mut s = FloorState::default();
    let sizes: Vec<String> = job
        .order
        .as_ref()
        .context("ratio")?
        .sizes
        .keys()
        .cloned()
        .collect();
    for size in &sizes {
        s.orders.push(beta_marker_floor::intake::OrderLine {
            external_id: format!("OLD-7-{size}"),
            purchase_order: "PO-OLD-7".into(),
            buyer: "Harbour Retail (fictional)".into(),
            style: "TS-101".into(),
            colour: "Navy".into(),
            size: size.clone(),
            quantity: 40,
            due_date: "2026-09-30".into(),
        });
        s.orders.push(beta_marker_floor::intake::OrderLine {
            external_id: format!("OLD-9-{size}"),
            purchase_order: "PO-OLD-9".into(),
            buyer: "Harbour Retail (fictional)".into(),
            style: "KD-310".into(),
            colour: "White".into(),
            size: size.clone(),
            quantity: 25,
            due_date: "2026-10-05".into(),
        });
    }
    let base = p
        .records
        .values()
        .find_map(|r| match &r.entity {
            Entity::Roll { roll, .. } => Some(roll.clone()),
            _ => None,
        })
        .context("roll")?;
    let rolls: Vec<_> = (1..=2)
        .map(|n| {
            let mut roll = base.clone();
            roll.id = format!("OLD-R{n}");
            roll.lot = "OLD-LOT".into();
            roll.measured_length_m = 80.;
            roll.ticket_length_m = 80.;
            roll.usable_width_mm = job.fabric.width.max(roll.usable_width_mm);
            roll.defects.clear();
            roll.shrinkage.length_pct = 0.;
            roll.shrinkage.width_pct = 0.;
            roll
        })
        .collect();
    s = floor(s, "sync_register", json!({"rolls": rolls}))?;
    for n in 1..=2 {
        let id = format!("OLD-LAY-{n}");
        s = floor(
            s,
            "prepare",
            json!({"id":id,"order":"PO-OLD-7","colour":"Navy","date":format!("2026-09-1{n}"),"table":"T1","job":job,"marker":layout,"plies":2,"end_allowance_mm":0,"roll_ids":[format!("OLD-R{n}")],"pieces_per_bundle":20}),
        )?;
        let used = s
            .lays
            .iter()
            .find(|l| l.id == id)
            .context("lay")?
            .spread
            .total_used_m;
        let actuals = json!({"plies":2,"rolls":[{"roll_id":format!("OLD-R{n}"),"issued_m":used,"returned_m":0.0}],"note":"Measured"});
        for status in ["spread", "cut", "bundled"] {
            s = floor(
                s,
                "advance",
                json!({"id":id,"status":status,"date":format!("2026-09-1{n}"),"operator":"Ravi","note":"","actuals":if status == "spread" { actuals.clone() } else { Value::Null }}),
            )?;
        }
        let lay = s.lays.iter().find(|l| l.id == id).context("lay")?.clone();
        for b in &lay.bundles[..lay.bundles.len() / 2] {
            let payload = beta_marker_floor::tickets::ScanPayload::bundle(b)?.encode()?;
            s = floor(
                s,
                "issue",
                json!({"payload":payload,"event_id":format!("{id}-ISSUE-{}",b.number),"date":format!("2026-09-1{}", n + 2),"line":"L1","operator":"Ravi"}),
            )?;
        }
        if n == 1 {
            let b = lay.bundles.last().context("bundle")?;
            s = floor(
                s,
                "damage",
                json!({"lay":id,"id":"DMG-1","bundle":b.number,"piece":b.stickers[0].piece,"reason":"Hole"}),
            )?;
        }
    }
    std::fs::write(&out, serde_json::to_vec_pretty(&s)?)?;
    println!(
        "wrote {out}: {} order lines, {} lays",
        s.orders.len(),
        s.lays.len()
    );
    Ok(())
}
