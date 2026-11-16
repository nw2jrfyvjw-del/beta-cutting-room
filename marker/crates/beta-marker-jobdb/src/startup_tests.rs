use crate::*;
use serde_json::json;

#[test]
fn startup_session_keeps_real_queries_writes_and_production_guards() -> anyhow::Result<()> {
    let p = sample::factory()?;
    let now = p.records.values().map(|r| r.updated_at).max().unwrap() + 1;
    let (mut s, _) = session::Session::open(p, "Test", now)?;
    let Entity::Order { quantities, .. } = &s.project().records["order0"].entity else {
        panic!("order")
    };
    let cell = quantities[0].clone();
    let revision = s.project().revision;
    let (_, delta) = s.request(
        Command::SetOrderQuantity {
            order_id: "order0".into(),
            colour: cell.colour,
            size: cell.size,
            quantity: cell.quantity + 1,
        },
        "Test",
        now,
    )?;
    assert!(delta.is_some());
    assert_eq!(s.project().revision, revision + 1);
    let (overview, _) = s.request(
        serde_json::from_value(json!({"op":"overview"}))?,
        "Test",
        now,
    )?;
    assert!(overview["totals"]["ordered"].as_u64().unwrap() > 0);
    let before = serde_json::to_value(s.project())?;
    let mut entity = s.project().records["order0"].entity.clone();
    if let Entity::Order { fabric_groups, .. } = &mut entity {
        assert!(fabric_groups.len() > 1);
        fabric_groups.reverse();
    }
    assert!(
        s.request(
            Command::Put {
                id: "order0".into(),
                status: s.project().records["order0"].status.clone(),
                entity,
                by: String::new(),
                reason: String::new(),
            },
            "Test",
            now
        )
        .is_err()
    );
    assert_eq!(serde_json::to_value(s.project())?, before);
    assert!(engine::requires_complete_tools(&Command::OpenSample));
    assert!(!engine::requires_complete_tools(&serde_json::from_value(
        json!({"op":"overview"})
    )?));
    Ok(())
}

#[cfg(feature = "startup")]
#[test]
fn startup_deferred_operation_fails_before_any_state_change() -> anyhow::Result<()> {
    let (mut s, _) = session::Session::open(Project::default(), "Test", 1)?;
    let before = serde_json::to_value(s.project())?;
    assert!(
        s.request(Command::OpenSample, "Test", 2)
            .unwrap_err()
            .to_string()
            .contains("Additional tools")
    );
    assert_eq!(serde_json::to_value(s.project())?, before);
    Ok(())
}
