//! mcad-ui: the shared UI layer. Phase 0 provides an empty window loop used by the app shells.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use mcad_render::{Color, Renderer};
use std::sync::Arc;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

pub mod conflicts;
pub mod dcl;
pub mod layout;
pub mod palette;
pub mod panels;
pub mod ribbon;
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

struct App {
    options: WindowOptions,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer<'static>>,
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
        match Renderer::new(window.clone(), size.width, size.height) {
            Ok(r) => self.renderer = Some(r),
            Err(e) => {
                self.result = Err(e.to_string());
                event_loop.exit();
                return;
            }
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
                if let Some(r) = self.renderer.as_mut() {
                    r.resize(size.width, size.height);
                }
            }
            WindowEvent::RedrawRequested => {
                if let Some(r) = self.renderer.as_mut() {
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
        renderer: None,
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
