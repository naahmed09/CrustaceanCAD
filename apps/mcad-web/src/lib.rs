//! Browser entry point for Meridian CAD.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[cfg(target_arch = "wasm32")]
mod web {
    use mcad_render::{Color, Renderer};
    use wasm_bindgen::JsCast;
    use wasm_bindgen::prelude::*;

    const BACKGROUND: Color = Color {
        r: 0.09,
        g: 0.10,
        b: 0.12,
        a: 1.0,
    };

    /// Entry point called from JavaScript after the module loads.
    #[wasm_bindgen(start)]
    pub async fn start() -> Result<(), JsValue> {
        console_error_panic_hook::set_once();
        let document = web_sys::window()
            .and_then(|w| w.document())
            .ok_or_else(|| JsValue::from_str("no document"))?;
        let canvas: web_sys::HtmlCanvasElement = document
            .get_element_by_id("mcad-canvas")
            .ok_or_else(|| JsValue::from_str("missing #mcad-canvas"))?
            .dyn_into()?;
        let (w, h) = (canvas.width().max(1), canvas.height().max(1));
        let mut renderer = Renderer::create(wgpu::SurfaceTarget::Canvas(canvas), w, h)
            .await
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        renderer
            .clear(BACKGROUND)
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        Ok(())
    }
}
