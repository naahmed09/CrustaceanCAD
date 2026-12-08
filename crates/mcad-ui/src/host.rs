//! Native window host for the egui shell (P11.5, item 5 native host). Native targets only.
//!
//! The host owns the window, the wgpu surface and the egui renderer. Each frame it gives the
//! application an egui context to draw into, then paints the result. The application implements
//! [`ShellApp`]; it does the drawing work and decides what each click means.
//!
//! Not verified on a real display in this environment. CI runs the smoke mode, which draws one
//! frame on each platform, the same way the empty-window smoke test does.

use std::sync::Arc;

use egui_winit::winit;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

use crate::BACKGROUND;
use crate::shell::ShellApp;

/// Options for [`run`].
#[derive(Debug, Clone)]
pub struct HostOptions {
    /// Window title.
    pub title: String,
    /// When true, draw one frame and exit (used by CI smoke tests).
    pub smoke: bool,
}

struct Gpu {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    renderer: egui_wgpu::Renderer,
}

struct Host {
    app: Box<dyn ShellApp>,
    options: HostOptions,
    egui_ctx: egui::Context,
    window: Option<Arc<Window>>,
    input: Option<egui_winit::State>,
    gpu: Option<Gpu>,
    frames: u64,
    result: Result<(), String>,
}

impl Host {
    fn setup(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        let attrs = Window::default_attributes()
            .with_title(self.options.title.clone())
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 800.0));
        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .map_err(|e| format!("create window: {e}"))?,
        );
        let instance = wgpu::Instance::default();
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| format!("surface: {e}"))?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .map_err(|e| format!("adapter: {e}"))?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .map_err(|e| format!("device: {e}"))?;
        let size = window.inner_size();
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .ok_or_else(|| "surface has no formats".to_string())?;
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: caps
                .alpha_modes
                .first()
                .copied()
                .unwrap_or(wgpu::CompositeAlphaMode::Auto),
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);
        let renderer = egui_wgpu::Renderer::new(&device, format, Default::default());
        let input = egui_winit::State::new(
            self.egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );
        self.input = Some(input);
        self.gpu = Some(Gpu {
            surface,
            device,
            queue,
            config,
            renderer,
        });
        window.request_redraw();
        self.window = Some(window);
        Ok(())
    }

    fn draw(&mut self, event_loop: &ActiveEventLoop) {
        let (Some(window), Some(input), Some(gpu)) =
            (self.window.clone(), self.input.as_mut(), self.gpu.as_mut())
        else {
            return;
        };
        let raw = input.take_egui_input(&window);
        let out = self.egui_ctx.run(raw, |ctx| self.app.ui(ctx));
        input.handle_platform_output(&window, out.platform_output);
        let ppp = out.pixels_per_point;
        let prims = self.egui_ctx.tessellate(out.shapes, ppp);

        for (id, delta) in &out.textures_delta.set {
            gpu.renderer
                .update_texture(&gpu.device, &gpu.queue, *id, delta);
        }

        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [gpu.config.width, gpu.config.height],
            pixels_per_point: ppp,
        };

        let frame = match gpu.surface.get_current_texture() {
            Ok(t) => t,
            Err(wgpu::SurfaceError::Outdated | wgpu::SurfaceError::Lost) => {
                gpu.surface.configure(&gpu.device, &gpu.config);
                window.request_redraw();
                return;
            }
            Err(_) => {
                window.request_redraw();
                return;
            }
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("shell"),
            });
        let extra =
            gpu.renderer
                .update_buffers(&gpu.device, &gpu.queue, &mut encoder, &prims, &screen);
        {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("shell"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: BACKGROUND.r,
                                g: BACKGROUND.g,
                                b: BACKGROUND.b,
                                a: BACKGROUND.a,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                })
                .forget_lifetime();
            gpu.renderer.render(&mut pass, &prims, &screen);
        }
        gpu.queue
            .submit(extra.into_iter().chain(std::iter::once(encoder.finish())));
        frame.present();
        for id in &out.textures_delta.free {
            gpu.renderer.free_texture(id);
        }

        self.frames += 1;
        if self.options.smoke {
            event_loop.exit();
        } else {
            window.request_redraw();
        }
    }
}

impl ApplicationHandler for Host {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        if let Err(e) = self.setup(event_loop) {
            self.result = Err(e);
            event_loop.exit();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let (Some(window), Some(input)) = (self.window.clone(), self.input.as_mut()) {
            let response = input.on_window_event(&window, &event);
            if response.repaint {
                window.request_redraw();
            }
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(gpu) = self.gpu.as_mut() {
                    gpu.config.width = size.width.max(1);
                    gpu.config.height = size.height.max(1);
                    gpu.surface.configure(&gpu.device, &gpu.config);
                }
            }
            WindowEvent::RedrawRequested => self.draw(event_loop),
            _ => {}
        }
    }
}

/// Opens a window and runs `app` in it until the window closes, or for one frame in smoke mode.
///
/// # Errors
///
/// Returns a message when the window, the GPU surface or the device cannot be created, or when
/// the event loop fails.
pub fn run(app: Box<dyn ShellApp>, options: HostOptions) -> Result<(), String> {
    let event_loop = EventLoop::new().map_err(|e| format!("event loop: {e}"))?;
    let egui_ctx = egui::Context::default();
    crate::shell::install_fonts(&egui_ctx);
    let mut host = Host {
        app,
        options,
        egui_ctx,
        window: None,
        input: None,
        gpu: None,
        frames: 0,
        result: Ok(()),
    };
    event_loop
        .run_app(&mut host)
        .map_err(|e| format!("event loop run: {e}"))?;
    host.result
}
