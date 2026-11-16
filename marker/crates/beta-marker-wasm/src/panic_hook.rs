//! Readable engine panics in the browser console (C11-62). Without a hook a Rust panic in
//! WebAssembly shows only "RuntimeError: unreachable". Shared by every BETA WASM module
//! (other crates include this file with `#[path]`); it adds no dependency.
#![allow(dead_code)]

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = error)]
    fn console_error(message: &str);
}

/// Install once per module. Later calls do nothing.
pub fn install() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        #[cfg(target_arch = "wasm32")]
        std::panic::set_hook(Box::new(|info| {
            console_error(&format!(
                "BETA engine stopped (Rust panic): {info}. Reload the page before you continue."
            ));
        }));
    });
}
