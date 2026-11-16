//! fixui11 (round 1.1): rules the order screen relies on.
use crate::*;

fn sample() -> Project {
    sample::factory().unwrap()
}

/// C11-49: a new order starts with 0 in every cell; the user types the real numbers later.
#[test]
fn an_order_may_start_with_zero_garments_and_be_filled_cell_by_cell() {
    let p = sample();
    let now = p.records.values().map(|r| r.updated_at).max().unwrap() + 1;
    let mut entity = p.records["order0"].entity.clone();
    if let Entity::Order {
        po_number,
        quantities,
        ..
    } = &mut entity
    {
        *po_number = "PO-EMPTY".into();
        for q in quantities.iter_mut() {
            q.quantity = 0;
        }
    }
    let p = execute(Request {
        project: p,
        command: Command::Put {
            by: String::new(),
            reason: String::new(),
            id: "order-empty".into(),
            status: "draft".into(),
            entity,
        },
        user: "fixui11".into(),
        now,
    })
    .expect("an order with 0 in every cell is accepted")
    .project;
    let Entity::Order { quantities, .. } = &p.records["order-empty"].entity else {
        unreachable!()
    };
    let first = quantities[0].clone();
    let p = execute(Request {
        project: p,
        command: Command::SetOrderQuantity {
            order_id: "order-empty".into(),
            colour: first.colour.clone(),
            size: first.size.clone(),
            quantity: 120,
        },
        user: "fixui11".into(),
        now,
    })
    .unwrap()
    .project;
    let Entity::Order { quantities, .. } = &p.records["order-empty"].entity else {
        unreachable!()
    };
    assert_eq!(quantities[0].quantity, 120);
    assert!(quantities[1..].iter().all(|q| q.quantity == 0));
}

/// C11-50: a repeated colour and size is refused with a plain message.
#[test]
fn a_repeated_colour_and_size_is_refused_in_plain_words() {
    let p = sample();
    let now = p.records.values().map(|r| r.updated_at).max().unwrap() + 1;
    let mut entity = p.records["order0"].entity.clone();
    if let Entity::Order { quantities, .. } = &mut entity {
        let again = quantities[0].clone();
        quantities.push(again);
    }
    let error = execute(Request {
        project: p,
        command: Command::Put {
            by: String::new(),
            reason: String::new(),
            id: "order0".into(),
            status: "draft".into(),
            entity,
        },
        user: "fixui11".into(),
        now,
    })
    .expect_err("a repeated cell is refused")
    .to_string();
    assert!(error.contains("is listed twice"), "{error}");
}
