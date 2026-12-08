//! Browser test for the CrustaceanCAD shell (P11.5 and P11.6 item 6): the shell model, the drawing and
//! the collaboration layer run in the browser and paint a frame. Runs in headless Chrome via
//! `wasm-pack test --headless --chrome`.
//!
//! The egui window host is native only for now, so this test paints with the software rasteriser
//! in `mcad_ui::soft`, not on a GPU canvas.
#![cfg(target_arch = "wasm32")]

use mcad_app::App;
use mcad_ui::shell::ShellApp;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn shell_draws_a_drawing_and_a_conflict_in_the_browser() {
    let mut app = App::new();
    app.submit("LINE");
    app.click_world([0.0, 0.0]);
    app.click_world([10.0, 5.0]);
    app.submit("");
    app.submit("SYNCDEMO");
    assert_eq!(app.collab.conflicts().len(), 1);

    let background = [23u8, 25, 30];
    let img = mcad_ui::soft::screenshot(|ctx| app.ui(ctx), 640.0, 400.0, 1.0, 3, background);
    assert_eq!((img.width, img.height), (640, 400));
    assert!(img.count_not([background[0], background[1], background[2], 255]) > 1000);
}
