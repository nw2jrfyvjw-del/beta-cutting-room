//! fix15a (C15-25): the example inputs for `plan`, `pipeline` and `cutroom` in `marker/examples/` are valid and
//! fit each other, so the commands can be tried without private data.
use beta_marker_plan::{CUT_ORDER_FORMAT, CutOrder};
use beta_marker_roll::RollRegister;

#[test]
fn example_cut_order_and_roll_register_are_valid_and_fit() {
    let order: CutOrder =
        serde_json::from_str(include_str!("../../../examples/cutorder.json")).expect("cut order");
    assert_eq!(order.format, CUT_ORDER_FORMAT);
    assert!(order.quantities.values().sum::<u32>() > 0);
    assert!(!order.job.pieces.is_empty());
    let rolls: RollRegister =
        serde_json::from_str(include_str!("../../../examples/rolls.json")).expect("rolls");
    rolls.validate().expect("valid roll register");
    assert!(
        rolls
            .rolls
            .iter()
            .all(|r| r.usable_width_mm >= order.job.fabric.width),
        "every roll is wide enough for the marker"
    );
}

#[test]
fn the_command_line_names_the_product() {
    let help = std::process::Command::new(env!("CARGO_BIN_EXE_beta-marker"))
        .arg("--help")
        .output()
        .expect("run beta-marker --help");
    let text = String::from_utf8_lossy(&help.stdout);
    assert!(text.contains("BETA Cutting Room command line"), "{text}");
    assert!(!text.contains("BETA Marker:"), "{text}");
}
