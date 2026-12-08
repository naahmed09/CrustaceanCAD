//! mcad-ui: the shared UI layer. Phase 0 provides an empty window loop used by the app shells.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use mcad_render::{Color, Renderer};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

pub mod acad;
pub mod conflicts;
pub mod dcl;
pub mod drafting;
#[cfg(not(target_arch = "wasm32"))]
pub mod host;
pub mod icons;
pub mod layers_ui;
pub mod layout;
pub mod nav;
pub mod palette;
pub mod panels;
pub mod ribbon;
pub mod shell;
pub mod soft;
pub mod theme;
pub mod workspace;

/// Crate identifier, used by smoke tests and diagnostics.
pub const CRATE_NAME: &str = "mcad-ui";

/// Background colour of the empty window (our own theme value, not copied from any product).
pub const BACKGROUND: Color = Color {
    r: 0.09,
    g: 0.10,
    b: 0.12,
    a: 1.0,
};

/// Options for [`run_empty_window`].
#[derive(Debug, Clone)]
pub struct WindowOptions {
    /// Window title.
    pub title: String,
    /// When true, draw one frame and exit successfully (used by CI smoke tests).
    pub smoke: bool,
}

/// Where the renderer lands once it exists. On native it is set during `resumed`. On the web,
/// creating a renderer is asynchronous, so it is set later, from a future.
type RendererSlot = Rc<RefCell<Option<Renderer<'static>>>>;

struct App {
    options: WindowOptions,
    window: Option<Arc<Window>>,
    renderer: RendererSlot,
    /// An error from the asynchronous renderer setup, reported on the next redraw.
    failure: Rc<RefCell<Option<String>>>,
    result: Result<(), String>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(self.options.title.clone())
            .with_inner_size(LogicalSize::new(1024.0, 720.0));
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                self.result = Err(format!("create window: {e}"));
                event_loop.exit();
                return;
            }
        };
        let size = window.inner_size();
        #[cfg(not(target_arch = "wasm32"))]
        match Renderer::new(window.clone(), size.width, size.height) {
            Ok(r) => *self.renderer.borrow_mut() = Some(r),
            Err(e) => {
                self.result = Err(e.to_string());
                event_loop.exit();
                return;
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let slot = self.renderer.clone();
            let failure = self.failure.clone();
            let target = window.clone();
            wasm_bindgen_futures::spawn_local(async move {
                match Renderer::create(target, size.width, size.height).await {
                    Ok(r) => *slot.borrow_mut() = Some(r),
                    Err(e) => *failure.borrow_mut() = Some(e.to_string()),
                }
            });
        }
        self.window = Some(window);
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(r) = self.renderer.borrow_mut().as_mut() {
                    r.resize(size.width, size.height);
                }
            }
            WindowEvent::RedrawRequested => {
                if let Some(e) = self.failure.borrow_mut().take() {
                    self.result = Err(e);
                    event_loop.exit();
                    return;
                }
                if let Some(r) = self.renderer.borrow_mut().as_mut() {
                    if let Err(e) = r.clear(BACKGROUND) {
                        self.result = Err(e.to_string());
                        event_loop.exit();
                        return;
                    }
                }
                if self.options.smoke {
                    event_loop.exit();
                } else if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            _ => {}
        }
    }
}

/// Opens an empty window with the shared background and runs until it closes, or after one
/// frame when `options.smoke` is set. Returns an error message if setup or drawing fails.
pub fn run_empty_window(options: WindowOptions) -> Result<(), String> {
    let event_loop = EventLoop::new().map_err(|e| format!("event loop: {e}"))?;
    let mut app = App {
        options,
        window: None,
        renderer: Rc::new(RefCell::new(None)),
        failure: Rc::new(RefCell::new(None)),
        result: Ok(()),
    };
    event_loop
        .run_app(&mut app)
        .map_err(|e| format!("event loop run: {e}"))?;
    app.result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crate_name_is_set() {
        assert!(!CRATE_NAME.is_empty());
    }

    #[test]
    fn background_is_opaque() {
        assert_eq!(BACKGROUND.a, 1.0);
    }
}
