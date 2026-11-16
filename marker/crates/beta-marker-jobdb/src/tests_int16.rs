//! Round 1.6 integration (fix16c): cross-agent leftovers of the sixth review.
use crate::*;

fn alerts(p: &Project) -> Vec<String> {
    crate::engine::alerts(p, "2026-11-12")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["text"].as_str().unwrap().to_string())
        .collect()
}

/// C16-08: the cut plan's lays are checked against the shade groups before the floor: a planned lay that the free
/// cloth could fill only by mixing two shade groups is an alert that names the rule and the way out.
#[test]
fn c16_08_a_planned_lay_no_single_shade_can_fill_is_an_alert() {
    let mut p = sample::factory().unwrap();
    // Sample PO-24117: L-004 (Grey, 120 passes) has four Grey jersey rolls of one shade: no alert.
    assert!(
        !alerts(&p).iter().any(|a| a.contains("one shade group")),
        "{:?}",
        alerts(&p)
    );
    // Two of those rolls are a second shade: together the four still hold the lay, one shade does not.
    let grey: Vec<String> = p
        .records
        .values()
        .filter(|r| matches!(&r.entity, Entity::Roll { colour, roll, .. } if colour == "Grey" && roll.shade_group == "Grey-A" && r.status == "available"))
        .map(|r| r.id.clone())
        .filter(|id| ["RF-26-013", "RF-26-014"].contains(&id.as_str()))
        .collect();
    assert_eq!(grey.len(), 2, "sample rolls changed: {grey:?}");
    for id in &grey {
        if let Some(Entity::Roll { roll, .. }) = p.records.get_mut(id).map(|r| &mut r.entity) {
            roll.shade_group = "Grey-B".into();
        }
    }
    let text = alerts(&p);
    let hit = text
        .iter()
        .find(|a| a.contains("one lay takes one shade group"))
        .unwrap_or_else(|| panic!("{text:?}"));
    assert!(
        hit.starts_with("PO-24117: lay L-004 (Grey) needs 120 passes"),
        "{hit}"
    );
    assert!(
        hit.contains("Grey-A") && hit.contains("Grey-B") && hit.contains("Shorten L-004 to"),
        "{hit}"
    );
}
