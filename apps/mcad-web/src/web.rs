//! Browser host. It owns the canvas, a WebGPU or WebGL2 surface, and an egui context. Each
//! animation frame it turns DOM mouse, wheel and keyboard events into egui input, runs
//! `mcad_app::App` for one frame, and paints the result on the canvas.
//!
//! Not done here: touch and pen input (only mouse events are wired), clipboard, IME, and
//! cursor shapes. Those are listed in docs/STATUS.md.

use std::cell::RefCell;
use std::rc::Rc;

use egui::{Event, Key, Modifiers, Pos2, RawInput, Rect, Vec2, ViewportId};
use mcad_app::App;
use mcad_app::file::FileRequest;
use mcad_render::Renderer;
use mcad_ui::shell::{ShellApp, install_fonts};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{
    HtmlAnchorElement, HtmlCanvasElement, HtmlInputElement, KeyboardEvent, MouseEvent, WheelEvent,
    Window,
};

/// The clear colour under the egui frame. Matches the shell background.
const CLEAR: wgpu::Color = wgpu::Color {
    r: 0.09,
    g: 0.10,
    b: 0.12,
    a: 1.0,
};

/// DOM input waiting for the next frame.
#[derive(Default)]
struct Input {
    events: Vec<Event>,
    modifiers: Modifiers,
}

/// Everything one page needs to draw the shell.
struct Host {
    window: Window,
    canvas: HtmlCanvasElement,
    renderer: Renderer<'static>,
    egui_ctx: egui::Context,
    egui_renderer: egui_wgpu::Renderer,
    app: App,
    input: Rc<RefCell<Input>>,
    /// Largest surface side the device accepts. A large window at high pixel density is drawn at
    /// a lower resolution rather than failing the surface.
    max_side: u32,
}

impl Host {
    /// Draws one frame: input in, shell out, presented on the canvas.
    fn frame(&mut self) {
        let dpr = self.window.device_pixel_ratio().max(1.0);
        let css_w = self.canvas.client_width().max(1) as f32;
        let css_h = self.canvas.client_height().max(1) as f32;
        let (px_w, px_h) = physical_size(css_w, css_h, dpr, self.max_side);
        if self.canvas.width() != px_w || self.canvas.height() != px_h {
            self.canvas.set_width(px_w);
            self.canvas.set_height(px_h);
            self.renderer.resize(px_w, px_h);
        }

        let (events, modifiers) = {
            let mut input = self.input.borrow_mut();
            (std::mem::take(&mut input.events), input.modifiers)
        };
        let ppp = dpr as f32;
        let mut raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(css_w, css_h))),
            time: self.window.performance().map(|p| p.now() / 1000.0),
            modifiers,
            events,
            ..RawInput::default()
        };
        raw.viewports
            .entry(ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(ppp);

        let out = self.egui_ctx.run(raw, |ctx| self.app.ui(ctx));
        // The drawing area hides the system cursor and draws its own cross-hair.
        let cursor = match out.platform_output.cursor_icon {
            egui::CursorIcon::None => "none",
            egui::CursorIcon::PointingHand => "pointer",
            egui::CursorIcon::Text => "text",
            egui::CursorIcon::Grab => "grab",
            _ => "default",
        };
        let _ = self.canvas.style().set_property("cursor", cursor);
        let prims = self.egui_ctx.tessellate(out.shapes, ppp);
        let device = self.renderer.device();
        let queue = self.renderer.queue();
        for (id, delta) in &out.textures_delta.set {
            self.egui_renderer.update_texture(device, queue, *id, delta);
        }
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [px_w, px_h],
            pixels_per_point: ppp,
        };

        let frame = match self.renderer.acquire_frame() {
            Ok(frame) => frame,
            Err(e) => {
                // Reconfigure the surface, so the next frame can succeed.
                web_sys::console::warn_1(&JsValue::from_str(&e.to_string()));
                self.renderer.resize(px_w, px_h);
                return;
            }
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("shell"),
        });
        let extra = self
            .egui_renderer
            .update_buffers(device, queue, &mut encoder, &prims, &screen);
        {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("shell"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(CLEAR),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                })
                .forget_lifetime();
            self.egui_renderer.render(&mut pass, &prims, &screen);
        }
        queue.submit(extra.into_iter().chain(std::iter::once(encoder.finish())));
        frame.present();
        for id in &out.textures_delta.free {
            self.egui_renderer.free_texture(id);
        }
    }
}

/// Canvas size in device pixels for a CSS size and a device pixel ratio, with each side capped at
/// `max_side`. The browser stretches the canvas to fit the page, so a cap only lowers sharpness.
fn physical_size(css_w: f32, css_h: f32, dpr: f64, max_side: u32) -> (u32, u32) {
    let cap = f64::from(max_side.max(1));
    let w = (f64::from(css_w) * dpr).round().max(1.0);
    let h = (f64::from(css_h) * dpr).round().max(1.0);
    // One factor for both sides, so circles stay round when the cap applies.
    let scale = (cap / w.max(h)).min(1.0);
    let w = (w * scale).round().max(1.0);
    let h = (h * scale).round().max(1.0);
    (w as u32, h as u32)
}

/// The size to create the surface with, before the device's limit is known. 2048 is the smallest
/// maximum texture size among the browsers this runs in.
const INITIAL_MAX_SIDE: u32 = 2048;

/// Finds the page canvas and makes a host for it. Does not start the frame loop.
async fn build_host(window: Window, canvas: HtmlCanvasElement) -> Result<Host, JsValue> {
    let dpr = window.device_pixel_ratio().max(1.0);
    let css_w = canvas.client_width().max(1) as f32;
    let css_h = canvas.client_height().max(1) as f32;
    let (px_w, px_h) = physical_size(css_w, css_h, dpr, INITIAL_MAX_SIDE);
    canvas.set_width(px_w);
    canvas.set_height(px_h);

    let renderer = Renderer::create_on_canvas(canvas.clone(), px_w, px_h)
        .await
        .map_err(|e| JsValue::from_str(&e.to_string()))?;
    let max_side = renderer.device().limits().max_texture_dimension_2d;
    let egui_ctx = egui::Context::default();
    install_fonts(&egui_ctx);
    let egui_renderer = egui_wgpu::Renderer::new(
        renderer.device(),
        renderer.surface_format(),
        egui_wgpu::RendererOptions::default(),
    );
    let mut app = App::new();
    app.load_sample_drawing();
    Ok(Host {
        window,
        canvas,
        renderer,
        egui_ctx,
        egui_renderer,
        app,
        input: Rc::new(RefCell::new(Input::default())),
        max_side,
    })
}

/// Turns a DOM event into egui's input, and hooks it to the canvas and the window.
fn attach_listeners(
    host_input: &Rc<RefCell<Input>>,
    window: &Window,
    canvas: &HtmlCanvasElement,
) -> Result<(), JsValue> {
    let win_target: &web_sys::EventTarget = window.as_ref();
    let canvas_target: &web_sys::EventTarget = canvas.as_ref();

    let input = host_input.clone();
    let c = canvas.clone();
    listen::<MouseEvent>(canvas_target, "mousedown", move |e| {
        let pos = local_pos(&c, &e);
        let mut inp = input.borrow_mut();
        let modifiers = modifiers_of_mouse(&e);
        inp.modifiers = modifiers;
        inp.events.push(Event::PointerMoved(pos));
        if let Some(button) = button_of(&e) {
            inp.events.push(Event::PointerButton {
                pos,
                button,
                pressed: true,
                modifiers,
            });
        }
    })?;

    let input = host_input.clone();
    let c = canvas.clone();
    listen::<MouseEvent>(win_target, "mousemove", move |e| {
        let pos = local_pos(&c, &e);
        input.borrow_mut().events.push(Event::PointerMoved(pos));
    })?;

    let input = host_input.clone();
    let c = canvas.clone();
    listen::<MouseEvent>(win_target, "mouseup", move |e| {
        let pos = local_pos(&c, &e);
        let mut inp = input.borrow_mut();
        let modifiers = modifiers_of_mouse(&e);
        if let Some(button) = button_of(&e) {
            inp.events.push(Event::PointerButton {
                pos,
                button,
                pressed: false,
                modifiers,
            });
        }
    })?;

    let input = host_input.clone();
    listen::<WheelEvent>(canvas_target, "wheel", move |e| {
        // The page must not scroll while the canvas is zooming.
        e.prevent_default();
        // DOM deltas are in pixels (mode 0) or lines (mode 1). egui's scroll is in the opposite
        // direction, so the sign flips.
        let scale = if e.delta_mode() == 1 { 16.0 } else { 1.0 };
        let mut inp = input.borrow_mut();
        let modifiers = inp.modifiers;
        inp.events.push(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new((-e.delta_x() * scale) as f32, (-e.delta_y() * scale) as f32),
            modifiers,
        });
    })?;

    listen::<MouseEvent>(canvas_target, "contextmenu", |e| e.prevent_default())?;

    let input = host_input.clone();
    listen::<KeyboardEvent>(win_target, "keydown", move |e| {
        let key = e.key();
        let modifiers = modifiers_of_keys(&e);
        let mut inp = input.borrow_mut();
        inp.modifiers = modifiers;
        let mut handled = false;
        let command_chord = modifiers.command || modifiers.alt;
        if !command_chord && key.chars().count() == 1 {
            // A printable key goes in as text, the way a text field receives it.
            inp.events.push(Event::Text(key.clone()));
            handled = true;
        } else if let Some(k) = map_key(&key) {
            inp.events.push(Event::Key {
                key: k,
                physical_key: None,
                pressed: true,
                repeat: e.repeat(),
                modifiers,
            });
            handled = true;
        }
        if handled {
            e.prevent_default();
        }
    })?;

    let input = host_input.clone();
    listen::<KeyboardEvent>(win_target, "keyup", move |e| {
        if let Some(k) = map_key(&e.key()) {
            let modifiers = modifiers_of_keys(&e);
            let mut inp = input.borrow_mut();
            inp.modifiers = modifiers;
            inp.events.push(Event::Key {
                key: k,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers,
            });
        }
    })?;

    Ok(())
}

/// Adds a listener and keeps it alive for the life of the page.
fn listen<E: JsCast + wasm_bindgen::convert::FromWasmAbi + 'static>(
    target: &web_sys::EventTarget,
    name: &str,
    f: impl FnMut(E) + 'static,
) -> Result<(), JsValue> {
    let cb = Closure::<dyn FnMut(E)>::new(f);
    target.add_event_listener_with_callback(name, cb.as_ref().unchecked_ref())?;
    cb.forget();
    Ok(())
}

/// The pointer position in CSS pixels, relative to the canvas.
fn local_pos(canvas: &HtmlCanvasElement, e: &MouseEvent) -> Pos2 {
    let r = canvas.get_bounding_client_rect();
    Pos2::new(
        (f64::from(e.client_x()) - r.left()) as f32,
        (f64::from(e.client_y()) - r.top()) as f32,
    )
}

/// The egui button for a DOM mouse button (0 primary, 1 middle, 2 secondary).
fn button_of(e: &MouseEvent) -> Option<egui::PointerButton> {
    match e.button() {
        0 => Some(egui::PointerButton::Primary),
        1 => Some(egui::PointerButton::Middle),
        2 => Some(egui::PointerButton::Secondary),
        _ => None,
    }
}

fn modifiers_of_mouse(e: &MouseEvent) -> Modifiers {
    modifiers(e.alt_key(), e.ctrl_key(), e.shift_key(), e.meta_key())
}

fn modifiers_of_keys(e: &KeyboardEvent) -> Modifiers {
    modifiers(e.alt_key(), e.ctrl_key(), e.shift_key(), e.meta_key())
}

fn modifiers(alt: bool, ctrl: bool, shift: bool, meta: bool) -> Modifiers {
    Modifiers {
        alt,
        ctrl,
        shift,
        mac_cmd: meta,
        command: ctrl || meta,
    }
}

/// Maps a DOM key name to an egui key. Printable keys are sent as text, so they are not mapped here
/// unless a command chord (Ctrl or Alt) needs them as keys.
fn map_key(name: &str) -> Option<Key> {
    Some(match name {
        "Enter" => Key::Enter,
        "Escape" => Key::Escape,
        "Backspace" => Key::Backspace,
        "Delete" => Key::Delete,
        "Tab" => Key::Tab,
        "ArrowUp" => Key::ArrowUp,
        "ArrowDown" => Key::ArrowDown,
        "ArrowLeft" => Key::ArrowLeft,
        "ArrowRight" => Key::ArrowRight,
        "Home" => Key::Home,
        "End" => Key::End,
        "PageUp" => Key::PageUp,
        "PageDown" => Key::PageDown,
        "F1" => Key::F1,
        "F2" => Key::F2,
        "F3" => Key::F3,
        "F4" => Key::F4,
        "F5" => Key::F5,
        "F6" => Key::F6,
        "F7" => Key::F7,
        "F8" => Key::F8,
        "F9" => Key::F9,
        "F10" => Key::F10,
        "F11" => Key::F11,
        "F12" => Key::F12,
        other if other.chars().count() == 1 => Key::from_name(&other.to_uppercase())?,
        _ => return None,
    })
}

/// Starts the frame loop: each animation frame runs the host once and asks for the next.
fn start_loop(host: Rc<RefCell<Host>>, window: Window) -> Result<(), JsValue> {
    type FrameClosure = Closure<dyn FnMut()>;
    let slot: Rc<RefCell<Option<FrameClosure>>> = Rc::new(RefCell::new(None));
    let next = slot.clone();
    let frame_window = window.clone();
    let closure = Closure::<dyn FnMut()>::new(move || {
        host.borrow_mut().frame();
        let request = host.borrow_mut().app.take_file_request();
        if let Some(request) = request {
            if let Err(e) = handle_file_request(&host, request) {
                web_sys::console::warn_1(&e);
            }
        }
        if let Some(cb) = next.borrow().as_ref() {
            let _ = frame_window.request_animation_frame(cb.as_ref().unchecked_ref());
        }
    });
    window.request_animation_frame(closure.as_ref().unchecked_ref())?;
    *slot.borrow_mut() = Some(closure);
    Ok(())
}

/// Carries out what the application asked of the browser: a file picker, or a download.
fn handle_file_request(host: &Rc<RefCell<Host>>, request: FileRequest) -> Result<(), JsValue> {
    let document = web_sys::window()
        .and_then(|w| w.document())
        .ok_or_else(|| JsValue::from_str("no document"))?;
    match request {
        FileRequest::Open => {
            let input: HtmlInputElement = document.create_element("input")?.dyn_into()?;
            input.set_type("file");
            input.set_accept(".dwg,.dxf,text/plain");
            let host = host.clone();
            let picked = input.clone();
            let on_change = Closure::once_into_js(move || {
                let Some(file) = picked.files().and_then(|f| f.get(0)) else {
                    return;
                };
                wasm_bindgen_futures::spawn_local(async move {
                    let name = file.name();
                    match wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await {
                        Ok(buf) => {
                            let bytes = js_sys::Uint8Array::new(&buf).to_vec();
                            host.borrow_mut().app.open_bytes(&name, &bytes);
                        }
                        Err(e) => web_sys::console::warn_1(&e),
                    }
                });
            });
            input.set_onchange(Some(on_change.unchecked_ref()));
            input.click();
        }
        FileRequest::Download { name, bytes } => {
            let array = js_sys::Uint8Array::from(bytes.as_slice());
            let parts = js_sys::Array::of1(&array);
            let options = web_sys::BlobPropertyBag::new();
            options.set_type(if name.to_ascii_lowercase().ends_with(".dwg") {
                "application/acad"
            } else {
                "application/dxf"
            });
            let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options)?;
            let url = web_sys::Url::create_object_url_with_blob(&blob)?;
            let link: HtmlAnchorElement = document.create_element("a")?.dyn_into()?;
            link.set_href(&url);
            link.set_download(&name);
            link.click();
            web_sys::Url::revoke_object_url(&url)?;
        }
    }
    Ok(())
}

fn page_canvas() -> Result<(Window, HtmlCanvasElement), JsValue> {
    let window = web_sys::window().ok_or_else(|| JsValue::from_str("no window"))?;
    let document = window
        .document()
        .ok_or_else(|| JsValue::from_str("no document"))?;
    let canvas: HtmlCanvasElement = document
        .get_element_by_id("mcad-canvas")
        .ok_or_else(|| JsValue::from_str("missing #mcad-canvas"))?
        .dyn_into()?;
    Ok((window, canvas))
}

/// Entry point called from JavaScript after the module loads: draws the shell and keeps drawing.
#[wasm_bindgen(start)]
pub async fn start() -> Result<(), JsValue> {
    console_error_panic_hook::set_once();
    let (window, canvas) = page_canvas()?;
    let host = build_host(window.clone(), canvas.clone()).await?;
    attach_listeners(&host.input.clone(), &window, &canvas)?;
    let host = Rc::new(RefCell::new(host));
    start_loop(host, window)
}

/// Builds the shell on `canvas` and draws one frame. Used by the browser test, which then checks
/// that no error was raised.
///
/// # Errors
/// Returns the reason when the surface or the shell cannot be set up.
#[wasm_bindgen]
pub async fn mount_and_draw_once(canvas: HtmlCanvasElement) -> Result<(), JsValue> {
    let window = web_sys::window().ok_or_else(|| JsValue::from_str("no window"))?;
    let mut host = build_host(window, canvas).await?;
    host.frame();
    Ok(())
}
