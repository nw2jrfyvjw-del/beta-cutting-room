//! One portable factory project. Rust owns data rules on all transports.
pub mod model;
pub use model::*;
pub mod records;
#[cfg(test)]
mod startup_tests;
pub use records::Records;
/// fix16b (C16-09): the hash the server and the app use to check a page's copy.
pub mod check;
pub mod delta;
pub mod session;

pub mod approved;
pub mod audit;
pub mod corrections;
pub mod engine;
// Keep the full write guard unchanged; startup omits only some callers.
#[cfg_attr(feature = "startup", allow(dead_code))]
mod guard;
pub mod migration;
pub mod names;
#[cfg_attr(feature = "startup", allow(dead_code))]
mod production;
pub mod revisions;
pub mod rolls;
pub mod sample;
pub mod stock;
use anyhow::Context as _;
pub use engine::{execute, open, progress, save, search, totals, validate};
use wasm_bindgen::prelude::*;
#[cfg_attr(not(feature = "startup"), wasm_bindgen)]
pub fn jobdb_request(input: &str) -> Result<String, JsValue> {
    panic_hook::install();
    dispatch(input).map_err(|e| JsValue::from_str(&e.to_string()))
}
pub fn dispatch(input: &str) -> anyhow::Result<String> {
    anyhow::ensure!(input.len() <= 50_000_000, "Request exceeds 50 MB");
    Ok(serde_json::to_string(&execute(serde_json::from_str(
        input,
    )?)?)?)
}
/// fix14b (C14-16): roll widths an 0.8 file kept ten times too large, and the file with them
/// corrected: `{"repairs": [{roll, width_mm, suggested_mm}], "fixed": <file> | null}`.
#[cfg_attr(not(feature = "startup"), wasm_bindgen)]
pub fn jobdb_legacy_widths(json: &str) -> Result<String, JsValue> {
    panic_hook::install();
    let mut v: serde_json::Value =
        serde_json::from_str(json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let repairs = migration::legacy_widths(&mut v, true);
    let fixed = (!repairs.is_empty()).then_some(v);
    serde_json::to_string(&serde_json::json!({"repairs": repairs, "fixed": fixed}))
        .map_err(|e| JsValue::from_str(&e.to_string()))
}
/// Capability check, shared with the startup dispatch barrier. No project state changes.
#[wasm_bindgen]
pub fn jobdb_needs_tools(input: &str) -> Result<bool, JsValue> {
    let command: Command =
        serde_json::from_str(input).map_err(|e| JsValue::from_str(&e.to_string()))?;
    Ok(cfg!(feature = "startup") && engine::requires_complete_tools(&command))
}

/// Transport capabilities only; queries and ordinary writes keep the complete Rust rules.
#[wasm_bindgen]
pub fn jobdb_deferred_operations() -> String {
    serde_json::to_string(if cfg!(feature = "startup") {
        &[
            "open_sample",
            "floor",
            "approve_pattern_revision",
            "compare_revisions",
            "migration_preview",
            "migration_commit",
            "stock_ticket",
            "save_style",
        ][..]
    } else {
        &[]
    })
    .expect("static operation names")
}

// ----- fix15a (C15-04, C15-05): one open job database in the browser worker -----
thread_local! {
    static SESSION: std::cell::RefCell<Option<session::Session>> = const { std::cell::RefCell::new(None) };
}
fn js(e: anyhow::Error) -> JsValue {
    JsValue::from_str(&e.to_string())
}
/// Open the project (`{"project", "user", "now"}`) in this worker. Returns
/// `{"revision", "delta"}`: `delta` holds the upgrades the check made (store them), or null.
#[wasm_bindgen]
pub fn jobdb_session_load(input: &str) -> Result<String, JsValue> {
    panic_hook::install();
    session_load(input).map_err(js)
}
pub fn session_load(input: &str) -> anyhow::Result<String> {
    anyhow::ensure!(input.len() <= 60_000_000, "Project exceeds 50 MB");
    #[derive(serde::Deserialize)]
    struct Load {
        project: Project,
        user: String,
        now: u64,
    }
    let Load { project, user, now } = serde_json::from_str(input)?;
    let (s, delta) = session::Session::open(project, &user, now)?;
    let revision = s.project().revision;
    SESSION.with(|cell| *cell.borrow_mut() = Some(s));
    Ok(serde_json::to_string(
        &serde_json::json!({"revision": revision, "delta": delta}),
    )?)
}
/// Run one command (`{"command", "user", "now"}`) on the open project. Returns
/// `{"data", "delta"}`; `delta` is null when nothing changed.
#[wasm_bindgen]
pub fn jobdb_session_request(input: &str) -> Result<String, JsValue> {
    panic_hook::install();
    session_request(input).map_err(js)
}
pub fn session_request(input: &str) -> anyhow::Result<String> {
    anyhow::ensure!(input.len() <= 60_000_000, "Request exceeds 50 MB");
    #[derive(serde::Deserialize)]
    struct Ask {
        command: Command,
        user: String,
        now: u64,
    }
    let Ask { command, user, now } = serde_json::from_str(input)?;
    SESSION.with(|cell| {
        let mut cell = cell.borrow_mut();
        let s = cell
            .as_mut()
            .context("The job database is not open in this worker.")?;
        let (data, delta) = s.request(command, &user, now)?;
        Ok(serde_json::to_string(
            &serde_json::json!({"data": data, "delta": delta}),
        )?)
    })
}
/// Apply changes made elsewhere (a delta from the shared server). Returns `{"revision"}`.
#[wasm_bindgen]
pub fn jobdb_session_apply(input: &str) -> Result<String, JsValue> {
    panic_hook::install();
    session_apply(input).map_err(js)
}
pub fn session_apply(input: &str) -> anyhow::Result<String> {
    let d: delta::Delta = serde_json::from_str(input)?;
    SESSION.with(|cell| {
        let mut cell = cell.borrow_mut();
        let s = cell
            .as_mut()
            .context("The job database is not open in this worker.")?;
        s.apply(&d)?;
        Ok(serde_json::to_string(
            &serde_json::json!({"revision": s.project().revision}),
        )?)
    })
}
/// The open project as JSON (File › Save project file, checks).
#[wasm_bindgen]
pub fn jobdb_session_project() -> Result<String, JsValue> {
    panic_hook::install();
    SESSION
        .with(|cell| -> anyhow::Result<String> {
            let cell = cell.borrow();
            let s = cell
                .as_ref()
                .context("The job database is not open in this worker.")?;
            Ok(serde_json::to_string(s.project())?)
        })
        .map_err(js)
}
#[cfg_attr(not(feature = "startup"), wasm_bindgen)]
pub fn jobdb_open(bytes: &[u8]) -> Result<String, JsValue> {
    panic_hook::install();
    open(bytes)
        .and_then(|p| Ok(serde_json::to_string(&p)?))
        .map_err(|e| JsValue::from_str(&e.to_string()))
}

pub mod import;
#[path = "../../beta-marker-wasm/src/panic_hook.rs"]
pub(crate) mod panic_hook;
#[cfg(test)]
mod stock_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_fix12;
#[cfg(test)]
mod tests_fix13a;
#[cfg(test)]
mod tests_fix13b;
#[cfg(test)]
mod tests_fix14a;
#[cfg(test)]
mod tests_fix14b;
#[cfg(test)]
mod tests_fix15a;
#[cfg(test)]
mod tests_fix15b;
#[cfg(test)]
mod tests_fix16a;
#[cfg(test)]
mod tests_fix16b;
#[cfg(test)]
mod tests_fixrust11;
#[cfg(test)]
mod tests_fixui11;
#[cfg(test)]
mod tests_int10;
#[cfg(test)]
mod tests_int11;
#[cfg(test)]
mod tests_int13;
#[cfg(test)]
mod tests_int14;
#[cfg(test)]
mod tests_int15;
#[cfg(test)]
mod tests_int16;
#[cfg(test)]
mod tests_revise;
#[cfg(test)]
mod tests_upgrade;

#[cfg(not(target_arch = "wasm32"))]
pub mod server;

#[cfg(test)]
mod tests_fix18a;
