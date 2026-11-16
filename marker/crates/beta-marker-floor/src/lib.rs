//! Offline floor workflows. All quantities, validation and state changes run in Rust.
//! The caller persists a successful response atomically; errors never change its input.

pub mod api;
pub mod floor;
pub mod intake;
pub mod sheets;

// Reuse the exact lightweight cutroom sources without pulling the native nesting
// engine into WASM. Move these to a shared contracts crate during integration.
#[path = "../../beta-marker-cutroom/src/bundles.rs"]
pub mod bundles;
#[path = "../../beta-marker-cutroom/src/integration.rs"]
pub mod integration;
#[path = "../../beta-marker-cutroom/src/recuts.rs"]
pub mod recuts;
/// Existing QR/ticket writer with the documented wasm32 integer-width shim.
#[path = "../../beta-marker-cutroom/src/tickets.rs"]
pub mod tickets;

use wasm_bindgen::prelude::*;

/// JSON command boundary shared by the standalone CLI and browser.
pub fn dispatch(input: &str) -> anyhow::Result<String> {
    anyhow::ensure!(input.len() <= 50_000_000, "Floor request exceeds 50 MB.");
    Ok(serde_json::to_string(&api::execute(
        serde_json::from_str(input)?,
    )?)?)
}

#[path = "../../beta-marker-wasm/src/panic_hook.rs"]
mod panic_hook;

/// Run a typed command locally in the browser or desktop WebView.
#[cfg_attr(feature = "wasm-bindings", wasm_bindgen)]
pub fn floor_request(input: &str) -> Result<String, JsValue> {
    panic_hook::install();
    dispatch(input).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// One exported file with its bytes as they are (C14-35). `floor_request` returns a download as a JSON number
/// array and sends the whole floor state back; for a 240-page sticker PDF that was most of a 30-second freeze.
#[cfg_attr(feature = "wasm-bindings", wasm_bindgen)]
pub struct FloorFile {
    name: String,
    mime: String,
    needed: String,
    bytes: Vec<u8>,
}
#[cfg_attr(feature = "wasm-bindings", wasm_bindgen)]
impl FloorFile {
    /// Suggested file name.
    #[cfg_attr(feature = "wasm-bindings", wasm_bindgen(getter))]
    pub fn name(&self) -> String {
        self.name.clone()
    }
    /// Media type.
    #[cfg_attr(feature = "wasm-bindings", wasm_bindgen(getter))]
    pub fn mime(&self) -> String {
        self.mime.clone()
    }
    /// Names in other scripts that had no picture (JSON list, C14-29).
    #[cfg_attr(feature = "wasm-bindings", wasm_bindgen(getter))]
    pub fn needed(&self) -> String {
        self.needed.clone()
    }
    /// The file.
    #[cfg_attr(feature = "wasm-bindings", wasm_bindgen(getter))]
    pub fn bytes(&self) -> Vec<u8> {
        self.bytes.clone()
    }
}

/// Run an `export` request and return only its file (same checks as `floor_request`).
pub fn export_file(input: &str) -> anyhow::Result<(api::Download, Vec<String>)> {
    anyhow::ensure!(input.len() <= 50_000_000, "Floor request exceeds 50 MB.");
    let request: api::Request = serde_json::from_str(input)?;
    anyhow::ensure!(request.op == "export", "Only export returns a file.");
    let reply = api::execute(request)?;
    let needed = serde_json::from_value(reply.data["text_needed"].clone()).unwrap_or_default();
    Ok((
        reply
            .download
            .ok_or_else(|| anyhow::anyhow!("Export returned no file."))?,
        needed,
    ))
}

/// `export_file` for the browser.
#[cfg_attr(feature = "wasm-bindings", wasm_bindgen)]
pub fn floor_export(input: &str) -> Result<FloorFile, JsValue> {
    panic_hook::install();
    let (file, needed) = export_file(input).map_err(|e| JsValue::from_str(&e.to_string()))?;
    Ok(FloorFile {
        name: file.name,
        mime: file.mime,
        needed: serde_json::to_string(&needed).unwrap_or_else(|_| "[]".into()),
        bytes: file.bytes,
    })
}

/// Preview a bounded CSV or XLSX file without changing saved factory records.
#[cfg_attr(feature = "wasm-bindings", wasm_bindgen)]
pub fn floor_preview(
    bytes: &[u8],
    format: &str,
    kind: &str,
    mapping: &str,
) -> Result<String, JsValue> {
    panic_hook::install();
    (|| -> anyhow::Result<String> {
        let mapping = serde_json::from_str(mapping)?;
        Ok(serde_json::to_string(&intake::preview(
            bytes,
            format,
            kind.parse()?,
            &mapping,
        )?)?)
    })()
    .map_err(|e| JsValue::from_str(&e.to_string()))
}

#[cfg(test)]
mod tests;
