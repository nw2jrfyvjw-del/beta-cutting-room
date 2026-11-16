//! Round 1.4 integration (fix14a + fix14b): on a shared server the signed-in user is the person
//! who cancels, shortens or withdraws (fix14a's corrections), as for flaw decisions and overcut
//! (fix14b, C14-19). A different name typed by the caller is kept as "On behalf of …".
use crate::corrections::{CancelLay, CancelOrder, ShortenLay, WithdrawApproval};
use crate::server::{LocalUser, Role, bind_identity};
use crate::*;
use serde_json::json;

const NOW: u64 = 1_794_441_600_000; // 2026-11-12 (UTC)

fn kiran() -> LocalUser {
    LocalUser {
        name: "Kiran".into(),
        role: Role::Cutting,
    }
}

#[test]
fn int14_signed_in_user_replaces_by_on_fix14a_corrections() {
    let user = kiran();
    let mut commands = vec![
        Command::CancelLay(CancelLay {
            lay_id: "L-004".into(),
            reason: "Order reduced".into(),
            by: "Owner Ramesh".into(),
        }),
        Command::ShortenLay(ShortenLay {
            reverse_cut: false,
            lay_id: "L-004".into(),
            plies: 20,
            reason: "Order reduced".into(),
            by: "Owner Ramesh".into(),
        }),
        Command::CancelOrder(CancelOrder {
            order_id: "order0".into(),
            reason: "Buyer cancelled".into(),
            by: "Owner Ramesh".into(),
        }),
        Command::WithdrawApproval(WithdrawApproval {
            marker_id: "m1".into(),
            reason: "Wrong width".into(),
            by: "Owner Ramesh".into(),
        }),
    ];
    for c in &mut commands {
        bind_identity(c, &user, NOW).unwrap();
    }
    let pairs: Vec<(String, String)> = commands
        .iter()
        .map(|c| match c {
            Command::CancelLay(x) => (x.by.clone(), x.reason.clone()),
            Command::ShortenLay(x) => (x.by.clone(), x.reason.clone()),
            Command::CancelOrder(x) => (x.by.clone(), x.reason.clone()),
            Command::WithdrawApproval(x) => (x.by.clone(), x.reason.clone()),
            _ => unreachable!(),
        })
        .collect();
    for (by, reason) in &pairs {
        assert_eq!(by, "Kiran");
        assert!(
            reason.starts_with("On behalf of Owner Ramesh. "),
            "{reason}"
        );
    }
    // The caller's own name, or none, is simply the signed-in user.
    let mut own = Command::CancelLay(CancelLay {
        lay_id: "L-004".into(),
        reason: "Order reduced".into(),
        by: "Kiran".into(),
    });
    bind_identity(&mut own, &user, NOW).unwrap();
    let Command::CancelLay(own) = own else {
        unreachable!()
    };
    assert_eq!(
        (own.by.as_str(), own.reason.as_str()),
        ("Kiran", "Order reduced")
    );
}

#[test]
fn int14_floor_over_order_acceptance_names_the_signed_in_user() {
    let mut c = Command::Floor {
        floor_op: "prepare".into(),
        data: json!({"lay": "L-004", "over_order": {"by": "Supervisor Anil", "reason": "Buyer asked for spares"}}),
    };
    bind_identity(&mut c, &kiran(), NOW).unwrap();
    let Command::Floor { data, .. } = c else {
        unreachable!()
    };
    assert_eq!(data["over_order"]["by"], "Kiran");
    assert_eq!(
        data["over_order"]["reason"],
        "On behalf of Supervisor Anil. Buyer asked for spares"
    );
    // The lay and other fields of the floor request are not touched.
    assert_eq!(data["lay"], "L-004");
}

#[test]
fn int14_cancel_order_history_names_the_signed_in_user() {
    let p = sample::factory().unwrap();
    let asha = LocalUser {
        name: "Asha".into(),
        role: Role::Admin,
    };
    let mut c = Command::CancelOrder(CancelOrder {
        order_id: "order0".into(),
        reason: "Buyer cancelled the season".into(),
        by: "Owner Ramesh".into(),
    });
    bind_identity(&mut c, &asha, NOW).unwrap();
    let now = NOW.max(p.records["order0"].updated_at + 1);
    let r = execute(Request {
        project: p,
        command: c,
        user: asha.name.clone(),
        now,
    })
    .unwrap();
    let order = &r.project.records["order0"];
    assert_eq!(order.status, "cancelled");
    let last = order.history.last().unwrap();
    assert_eq!(last.user, "Asha");
    assert!(last.action.contains("Asha"), "{}", last.action);
    assert!(
        last.action.contains("On behalf of Owner Ramesh."),
        "{}",
        last.action
    );
}
