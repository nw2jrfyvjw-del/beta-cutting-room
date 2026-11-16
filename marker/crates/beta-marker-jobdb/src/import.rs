//! Legacy intake is additive and transactional. Original source payloads survive export.
use crate::*;
use anyhow::{Context, Result, ensure};
use beta_marker_floor::intake::{self, Kind, Mapping};
use serde_json::{Value, json};
pub fn preview(bytes: &[u8], format: &str, mapping: &Mapping) -> Result<intake::Preview> {
    intake::preview(bytes, format, Kind::Orders, mapping)
}
pub fn template(format: &str) -> Result<Vec<u8>> {
    intake::template(Kind::Orders, format)
}
/// Caller reviews records, then commits them with an atomic project open.
/// Existing IDs are never silently overwritten by legacy imports.
pub fn records(p: &Project, records: Vec<Record>, user: &str, now: u64) -> Result<Project> {
    ensure!(!user.trim().is_empty(), "Import user is required");
    let mut next = p.clone();
    for mut r in records {
        r.created_at = now;
        r.updated_at = now;
        r.user = user.into();
        r.history = vec![History::new(now, user, "import")];
        next.audit
            .push(History::new(now, user, format!("import:{}", r.id)));
        ensure!(
            !next.records.contains_key(&r.id),
            "Import id already exists: {}",
            r.id
        );
        next.records.insert(r.id.clone(), r);
    }
    next.revision += 1;
    validate(&next)?;
    // fix16a (C16-01): imported lays, cut plans, bundles and floor records keep the
    // cutting-room rules like records made in the app.
    crate::guard::check_changes(p, &next, crate::guard::Source::Command)?;
    Ok(next)
}
pub fn style(id: &str, bytes: &[u8]) -> Result<Record> {
    let doc: beta_pattern_core::Document = serde_json::from_slice(bytes)?;
    ensure!(
        doc.format == beta_pattern_core::DOC_FORMAT,
        "Unknown style file"
    );
    let pieces = doc.pieces.iter().map(|p| p.id.clone()).collect();
    let chart = json!({"sizes":doc.sizes,"measurements":doc.measurements});
    Ok(crate::sample::record(
        id,
        "draft",
        Entity::Style {
            name: doc.name.clone(),
            piece_ids: pieces,
            size_chart: chart,
            style_file: serde_json::to_value(doc)?,
        },
    ))
}
pub fn rolls(bytes: &[u8], fabric_group_id: &str, colour: &str) -> Result<Vec<Record>> {
    let reg: beta_marker_roll::RollRegister = serde_json::from_slice(bytes)?;
    reg.validate()?;
    Ok(reg
        .rolls
        .into_iter()
        .map(|roll| {
            crate::sample::record(
                roll.id.clone(),
                "available",
                Entity::Roll {
                    fabric_group_id: fabric_group_id.into(),
                    colour: colour.into(),
                    roll,
                },
            )
        })
        .collect())
}
/// v2 supplies no order identity, colour, width or lay mode. Require these from the linked order/group.
pub fn cut_plan(
    p: &Project,
    id: &str,
    order_id: &str,
    group_id: &str,
    colour: &str,
    bytes: &[u8],
) -> Result<Vec<Record>> {
    let v: Value = serde_json::from_slice(bytes)?;
    ensure!(
        v["format"] == "beta-marker.cutplan/v2",
        "Expected cut plan v2"
    );
    let order = p.records.get(order_id).context("Select existing order")?;
    let f = if let Entity::Order { fabric_groups, .. } = &order.entity {
        fabric_groups
            .iter()
            .find(|f| f.id == group_id)
            .context("Missing group")?
    } else {
        anyhow::bail!("Select an order")
    };
    let mut out = vec![crate::sample::record(
        id,
        "draft",
        Entity::CutPlan {
            order_id: order_id.into(),
            name: v["order_name"].as_str().unwrap_or("Imported plan").into(),
            legacy_v2: Some(v.clone()),
        },
    )];
    for (n, lay) in v["lays"]
        .as_array()
        .context("Missing lays")?
        .iter()
        .enumerate()
    {
        let mo = format!("{id}-mo{n}");
        let m = format!("{id}-marker{n}");
        let ratio: Ratio = serde_json::from_value(lay["ratio"].clone())?;
        out.push(crate::sample::record(
            &mo,
            "draft",
            Entity::MarkerOrder {
                order_id: order_id.into(),
                fabric_group_id: group_id.into(),
                size_ratio: ratio,
                width_mm: f.width_mm,
                lay_type: f.lay_type.clone(),
                rules: json!({}),
                quality_preset: "imported".into(),
            },
        ));
        out.push(crate::sample::record(
            &m,
            "draft",
            Entity::Marker {
                name: m.clone(),
                marker_order_id: mo,
                result: lay["result"].clone(),
                length_m: lay["marker_length_mm"]
                    .as_f64()
                    .context("Missing marker length")?
                    / 1000.,
                efficiency: lay["efficiency"].as_f64().context("Missing efficiency")?,
                version: 1,
            },
        ));
        out.push(crate::sample::record(
            format!("{id}-lay{n}"),
            "planned",
            Entity::Lay {
                cut_plan_id: id.into(),
                marker_id: m,
                plies: serde_json::from_value(lay["plies"].clone())?,
                colour: colour.into(),
                assigned_rolls: vec![],
            },
        ));
    }
    Ok(out)
}
/// Preserve the full validated floor ledger on import. Map its bundle IDs explicitly;
/// a floor part bundle is not a garment kit and must not inflate garment totals.
pub fn floor_record(
    id: &str,
    bundle_id: &str,
    stage: &str,
    quantity: u32,
    date: &str,
    legacy: Value,
) -> Record {
    crate::sample::record(
        id,
        "recorded",
        Entity::FloorRecord {
            bundle_id: bundle_id.into(),
            stage: stage.into(),
            quantity,
            date: date.into(),
            legacy_record: Some(legacy),
        },
    )
}
#[cfg_attr(not(feature = "startup"), wasm_bindgen::prelude::wasm_bindgen)]
pub fn jobdb_preview(
    bytes: &[u8],
    format: &str,
    mapping: &str,
) -> Result<String, wasm_bindgen::JsValue> {
    crate::panic_hook::install();
    (|| -> Result<String> {
        Ok(serde_json::to_string(&preview(
            bytes,
            format,
            &serde_json::from_str(mapping)?,
        )?)?)
    })()
    .map_err(|e| wasm_bindgen::JsValue::from_str(&e.to_string()))
}
#[cfg_attr(not(feature = "startup"), wasm_bindgen::prelude::wasm_bindgen)]
pub fn jobdb_template(format: &str) -> Result<Vec<u8>, wasm_bindgen::JsValue> {
    crate::panic_hook::install();
    template(format).map_err(|e| wasm_bindgen::JsValue::from_str(&e.to_string()))
}

/// Convert reviewed order lines into linked orders. Style text must match a style
/// record ID. Fabric groups are explicit because order sheets rarely specify them.
pub fn orders(
    p: &Project,
    preview: &intake::Preview,
    groups: &[FabricGroup],
) -> Result<Vec<Record>> {
    ensure!(
        preview.errors.is_empty(),
        "Fix all preview errors before import"
    );
    orders_from_lines(p, &preview.orders, groups)
}
/// The fabric groups an imported order starts with: the given ones, else the fabrics saved
/// with its style (Make a style), else one main fabric.
fn style_groups(p: &Project, style_id: &str, groups: &[FabricGroup]) -> Vec<FabricGroup> {
    if !groups.is_empty() {
        return groups.to_vec();
    }
    if let Some(Entity::Style { size_chart, .. }) = p.records.get(style_id).map(|r| &r.entity)
        && let Ok(saved) = serde_json::from_value::<Vec<FabricGroup>>(size_chart["fabrics"].clone())
        && !saved.is_empty()
    {
        return saved;
    }
    // A repeat order of the style shares the fabric groups of its latest order.
    if let Some(Entity::Order { fabric_groups, .. }) = p
        .records
        .values()
        .filter(|r| matches!(&r.entity, Entity::Order { style_id: s, .. } if s == style_id))
        .max_by_key(|r| r.updated_at)
        .map(|r| &r.entity)
    {
        return fabric_groups.clone();
    }
    serde_json::from_value(
        json!([{"id":"main","name":"Main fabric","width_mm":1500.0,"gsm":0.0,
        "lay_type":"open","price":0.0,"price_unit":"per_m"}]),
    )
    .unwrap_or_default()
}
/// Order lines (already checked by the import preview) to linked orders (fix12, C12-10:
/// the Cutting floor import writes job-database orders, not floor-only lines).
pub fn orders_from_lines(
    p: &Project,
    lines: &[intake::OrderLine],
    groups: &[FabricGroup],
) -> Result<Vec<Record>> {
    let mut grouped: std::collections::BTreeMap<(&str, &str), Vec<&intake::OrderLine>> =
        Default::default();
    for line in lines {
        grouped
            .entry((&line.purchase_order, &line.style))
            .or_default()
            .push(line);
    }
    let mut out = vec![];
    for ((po, style), lines) in grouped {
        // A style column may hold the style code or its name (fix12, C12-01).
        let styles: Vec<(&String, &String)> = p
            .records
            .values()
            .filter_map(|r| match &r.entity {
                Entity::Style { name, .. } => Some((&r.id, name)),
                _ => None,
            })
            .collect();
        let found = styles
            .iter()
            .find(|(id, name)| *id == style || name.trim().eq_ignore_ascii_case(style.trim()))
            .map(|(id, _)| (*id).clone());
        let Some(style_id) = found else {
            let known = styles
                .iter()
                .map(|(_, n)| n.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            anyhow::bail!(
                "Style {style} is not in the job database. Make it first (Style and pattern, or save a marker as a style){}.",
                if known.is_empty() {
                    String::new()
                } else {
                    format!(", or use one of these styles: {known}")
                }
            );
        };
        let first = lines[0];
        ensure!(
            lines
                .iter()
                .all(|l| l.buyer == first.buyer && l.due_date == first.due_date),
            "PO has conflicting buyer or due date"
        );
        ensure!(
            !p.records
                .values()
                .any(|r| matches!(&r.entity, Entity::Order { po_number, .. } if po_number == po)),
            "Order {po} is already in the job database. Change its quantities on the order screen, or import it under another PO."
        );
        let id = format!("order-import-{}", first.external_id);
        out.push(crate::sample::record(
            id,
            "draft",
            Entity::Order {
                po_number: po.into(),
                buyer_ref: (!first.buyer.is_empty()).then(|| first.buyer.clone()),
                delivery_date: first.due_date.clone(),
                style_id: style_id.clone(),
                quantities: lines
                    .iter()
                    .map(|l| Quantity {
                        colour: l.colour.clone(),
                        size: l.size.clone(),
                        quantity: l.quantity,
                    })
                    .collect(),
                fabric_groups: style_groups(p, &style_id, groups),
            },
        ));
    }
    Ok(out)
}
/// Review legacy conversion outside the UI, then open the returned project.
#[cfg_attr(not(feature = "startup"), wasm_bindgen::prelude::wasm_bindgen)]
pub fn jobdb_import(
    project: &str,
    kind: &str,
    bytes: &[u8],
    context: &str,
) -> Result<String, wasm_bindgen::JsValue> {
    crate::panic_hook::install();
    (|| -> Result<String> {
        let p = open(project.as_bytes())?;
        let c: Value = serde_json::from_str(context)?;
        let field = |key: &str| -> Result<&str> {
            c[key]
                .as_str()
                .with_context(|| format!("Missing import context {key}"))
        };
        let imported = match kind {
            "style" => vec![style(field("id")?, bytes)?],
            "rolls" => rolls(bytes, field("fabric_group_id")?, field("colour")?)?,
            "cut_plan" => cut_plan(
                &p,
                field("id")?,
                field("order_id")?,
                field("fabric_group_id")?,
                field("colour")?,
                bytes,
            )?,
            "orders" => {
                let preview = preview(
                    bytes,
                    field("format")?,
                    &serde_json::from_value(c.get("mapping").cloned().unwrap_or(json!({})))?,
                )?;
                orders(
                    &p,
                    &preview,
                    &serde_json::from_value::<Vec<FabricGroup>>(c["fabric_groups"].clone())?,
                )?
            }
            "floor_record" => vec![floor_record(
                field("id")?,
                field("bundle_id")?,
                field("stage")?,
                serde_json::from_value(c["quantity"].clone())?,
                field("date")?,
                serde_json::from_slice(bytes)?,
            )],
            _ => anyhow::bail!("Unknown import format"),
        };
        Ok(serde_json::to_string(&records(
            &p,
            imported,
            c["user"].as_str().unwrap_or("local"),
            c["now"]
                .as_u64()
                .context("Import context needs Unix milliseconds in now")?,
        )?)?)
    })()
    .map_err(|e| wasm_bindgen::JsValue::from_str(&e.to_string()))
}
