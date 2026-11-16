use beta_marker_jobdb::*;
use std::time::Instant;
fn main() -> anyhow::Result<()> {
    let seed = sample::factory()?;
    let mut p = Project::default();
    let marker_length = if let Entity::Marker { length_m, .. } = &seed.records["marker0"].entity {
        *length_m
    } else {
        unreachable!()
    };
    p.records.insert("tee".into(), seed.records["tee"].clone());
    for i in 0..50 {
        let prefix = format!("p{i}");
        let replace = |r: &Record, id: String, entity: Entity| {
            let mut r = r.clone();
            r.id = id;
            r.entity = entity;
            r
        };
        let mut order = seed.records["order0"].clone();
        order.id = prefix.clone();
        if let Entity::Order { fabric_groups, .. } = &mut order.entity {
            fabric_groups[0].id = format!("g{i}");
        }
        p.records.insert(prefix.clone(), order);
        let mut mo = seed.records["mo0"].clone();
        mo.id = format!("mo{i}");
        if let Entity::MarkerOrder {
            order_id,
            fabric_group_id,
            rules,
            ..
        } = &mut mo.entity
        {
            *order_id = prefix.clone();
            *fabric_group_id = format!("g{i}");
            rules["beta_production_main_fabric"] = serde_json::json!(format!("g{i}"));
        }
        p.records.insert(mo.id.clone(), mo);
        let mut m = seed.records["marker0"].clone();
        m.id = format!("m{i}");
        if let Entity::Marker {
            marker_order_id, ..
        } = &mut m.entity
        {
            *marker_order_id = format!("mo{i}");
        }
        p.records.insert(m.id.clone(), m);
        let cp = replace(
            &seed.records["plan0"],
            format!("cp{i}"),
            Entity::CutPlan {
                order_id: prefix,
                name: "Bench".into(),
                legacy_v2: None,
            },
        );
        p.records.insert(cp.id.clone(), cp);
        for n in 0..4 {
            let mut roll = seed.records["RF-26-001"].clone();
            roll.id = format!("r{i}-{n}");
            if let Entity::Roll {
                roll: r,
                fabric_group_id,
                ..
            } = &mut roll.entity
            {
                r.id = roll.id.clone();
                *fabric_group_id = format!("g{i}");
            }
            p.records.insert(roll.id.clone(), roll);
        }
        let lay = replace(
            &seed.records["L-001"],
            format!("l{i}"),
            Entity::Lay {
                cut_plan_id: format!("cp{i}"),
                marker_id: format!("m{i}"),
                plies: 60,
                colour: "Navy".into(),
                assigned_rolls: (0..4)
                    .map(|n| RollUse {
                        roll_id: format!("r{i}-{n}"),
                        length_m: marker_length * 15.,
                    })
                    .collect(),
            },
        );
        p.records.insert(lay.id.clone(), lay);
        for n in 0..200 {
            let b = replace(
                &seed.records["bundle-0-S-0"],
                format!("b{i}-{n}"),
                Entity::Bundle {
                    lay_id: format!("l{i}"),
                    size: ["S", "M", "L", "XL", "XXL"][n % 5].into(),
                    quantity: 1,
                    legacy_bundle: None,
                },
            );
            p.records.insert(b.id.clone(), b);
        }
    }
    validate(&p)?;
    let start = Instant::now();
    let bytes = save(&p)?;
    let save_ms = start.elapsed().as_secs_f64() * 1000.;
    let start = Instant::now();
    let p = open(&bytes)?;
    let load_ms = start.elapsed().as_secs_f64() * 1000.;
    let start = Instant::now();
    let found = search(
        &p,
        &Filter {
            text: Some("b49".into()),
            ..Default::default()
        },
    )
    .len();
    let search_ms = start.elapsed().as_secs_f64() * 1000.;
    println!(
        "orders=50 rolls=200 bundles=10000 bytes={} save_ms={save_ms:.2} load_ms={load_ms:.2} search_ms={search_ms:.2} hits={found}",
        bytes.len()
    );
    Ok(())
}
