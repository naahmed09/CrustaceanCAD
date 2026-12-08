//! Browser test for P0.8: the web shell creates a WebGPU/WebGL2 surface on a real canvas
//! and clears it. Runs in headless Chrome via `wasm-pack test --headless --chrome`.
#![cfg(target_arch = "wasm32")]

use mcad_render::{Color, Renderer};
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
async fn clears_a_canvas_in_the_browser() {
    let document = web_sys::window()
        .and_then(|w| w.document())
        .expect("document");
    let canvas: web_sys::HtmlCanvasElement = document
        .create_element("canvas")
        .expect("create canvas")
        .dyn_into()
        .expect("is a canvas");
    canvas.set_width(64);
    canvas.set_height(64);
    let body = document.body().expect("body");
    let _ = body.append_child(&canvas);

    let mut renderer = Renderer::create_on_canvas(canvas, 64, 64)
        .await
        .expect("renderer on canvas");
    renderer
        .clear(Color {
            r: 0.2,
            g: 0.4,
            b: 0.6,
            a: 1.0,
        })
        .expect("clear frame");
}

#[wasm_bindgen_test]
fn webgl2_context_is_available() {
    let document = web_sys::window()
        .and_then(|w| w.document())
        .expect("document");
    let canvas: web_sys::HtmlCanvasElement = document
        .create_element("canvas")
        .expect("create canvas")
        .dyn_into()
        .expect("is a canvas");
    let ctx = canvas.get_context("webgl2").expect("get_context call");
    assert!(
        ctx.is_some(),
        "WebGL2 context unavailable in the test browser"
    );
}

#[wasm_bindgen_test]
async fn draws_the_shell_in_the_browser() {
    let document = web_sys::window()
        .and_then(|w| w.document())
        .expect("document");
    let canvas: web_sys::HtmlCanvasElement = document
        .create_element("canvas")
        .expect("create canvas")
        .dyn_into()
        .expect("is a canvas");
    canvas.set_width(640);
    canvas.set_height(400);
    let body = document.body().expect("body");
    let _ = body.append_child(&canvas);

    // Builds the full shell (ribbon, palettes, command line, viewport with sample geometry) on
    // the canvas and draws one frame. An error here means the shell did not start.
    mcad_web::mount_and_draw_once(canvas)
        .await
        .expect("shell draws one frame");
}
