//! Pure desktop Stop result handling, also exercised without a window.
use serde_json::{Value, json};

pub(crate) fn retained(status: &Value) -> Option<Value> {
    let mut result = status.get("result")?.clone();
    if result["format"] != beta_marker_core::RESULT_FORMAT || !result["placements"].is_array() {
        return None;
    }
    if let Some(seconds) = status["elapsed_s"]
        .as_f64()
        .filter(|s| s.is_finite() && *s >= 0.)
    {
        result["runtime_s"] = json!(seconds);
    }
    if !result["warnings"].is_array() {
        result["warnings"] = json!([]);
    }
    result["warnings"]
        .as_array_mut()?
        .push(json!("Search stopped; best checked marker retained."));
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stop_preserves_checked_geometry_and_resource_metadata() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../../packages/marker-wasm/test/fixtures/cutting-room.json"
        ))
        .unwrap();
        let mut result = fixture["result"].clone();
        result["search"] = json!({"preset":"production","time_limit_s":120.,"cores":4});
        let kept = retained(&json!({"result":result,"elapsed_s":3.5})).unwrap();
        assert_eq!(kept["placements"], result["placements"]);
        assert_eq!(kept["search"], result["search"]);
        assert_eq!(kept["runtime_s"].as_f64(), Some(3.5));
        let job = serde_json::from_value(fixture["job"].clone()).unwrap();
        let typed = serde_json::from_value(kept).unwrap();
        assert!(beta_marker_core::validate(&job, &typed).ok);
    }
    #[test]
    fn no_marker_and_plan_fragments_are_not_returned_as_markers() {
        assert!(retained(&json!({"result":null})).is_none());
        assert!(retained(&json!({"result":{"lays":[]}})).is_none());
    }
}
