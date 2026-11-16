//! Apply the desktop's saved CPU cap without changing the shared HTTP contract.
use serde_json::{Value, json};

pub(crate) fn apply_core_cap(input: &mut Value, cap: usize) {
    let Some(options) = input.get_mut("options").and_then(Value::as_object_mut) else {
        return;
    };
    match options.get("cores") {
        None | Some(Value::Null) => {
            options.insert("cores".into(), json!(cap));
        }
        Some(value) => {
            if let Some(requested) = value.as_u64() {
                options.insert("cores".into(), json!(requested.min(cap as u64)));
            }
            // Invalid types and zero remain invalid; the request validator rejects them.
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_cap_limits_explicit_request_and_supplies_missing_count() {
        for (requested, expected) in [(Value::Null, 3), (json!(8), 3), (json!(2), 2)] {
            let mut input = json!({"options":{"cores":requested,"preset":"production"}});
            apply_core_cap(&mut input, 3);
            assert_eq!(input["options"]["cores"], expected);
            assert_eq!(input["options"]["preset"], "production");
        }
    }
    #[test]
    fn invalid_request_is_not_silently_replaced_by_the_cap() {
        for value in [json!(0), json!(-1), json!(1.5), json!("eight")] {
            let mut input = json!({"options":{"cores":value}});
            apply_core_cap(&mut input, 3);
            assert_eq!(input["options"]["cores"], value);
        }
    }
}
