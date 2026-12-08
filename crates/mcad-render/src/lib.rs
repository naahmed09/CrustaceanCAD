//! mcad-render: GPU rendering. Phase 0 provides a surface that clears to a colour.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

pub mod annotative;
pub mod budget;
pub mod camera;
pub mod golden;
pub mod linetype;
pub mod mesh_view;
pub mod raster;
pub mod style;
pub mod view3;
pub mod viewport;

/// Crate identifier, used by smoke tests and diagnostics.
pub const CRATE_NAME: &str = "mcad-render";

/// Errors from setting up or drawing to a GPU surface.
#[derive(Debug)]
pub enum RenderError {
    /// No suitable GPU adapter was found. The string carries the backend's reason.
    NoAdapter(String),
    /// The device could not be created.
    Device(String),
    /// The surface could not be created or configured.
    Surface(String),
    /// The current frame could not be acquired.
    Frame(String),
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RenderError::NoAdapter(m) => write!(f, "no suitable GPU adapter: {m}"),
            RenderError::Device(m) => write!(f, "device error: {m}"),
            RenderError::Surface(m) => write!(f, "surface error: {m}"),
            RenderError::Frame(m) => write!(f, "frame error: {m}"),
        }
    }
}

impl std::error::Error for RenderError {}

/// A linear RGBA colour with components in 0.0..=1.0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    /// Red.
    pub r: f64,
    /// Green.
    pub g: f64,
    /// Blue.
    pub b: f64,
    /// Alpha.
    pub a: f64,
}

/// Owns a wgpu device and a configured surface for one window.
pub struct Renderer<'w> {
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: wgpu::Surface<'w>,
    config: wgpu::SurfaceConfiguration,
}

impl<'w> Renderer<'w> {
    /// Creates a renderer for a window. `target` is any window handle, and `width` and
    /// `height` are the surface size in physical pixels.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new(
        target: impl Into<wgpu::SurfaceTarget<'w>>,
        width: u32,
        height: u32,
    ) -> Result<Self, RenderError> {
        pollster::block_on(Self::create(target, width, height))
    }

    /// Async constructor, required on the web where blocking is not allowed.
    pub async fn create(
        target: impl Into<wgpu::SurfaceTarget<'w>>,
        width: u32,
        height: u32,
    ) -> Result<Self, RenderError> {
        Self::build(wgpu::Instance::default(), target.into(), width, height).await
    }

    /// Creates a renderer on a browser canvas. Uses WebGPU when the browser offers an
    /// adapter, otherwise WebGL2. The choice is made before the canvas gets a context,
    /// because a canvas keeps the context type of its first `get_context` call.
    #[cfg(target_arch = "wasm32")]
    pub async fn create_on_canvas(
        canvas: web_sys::HtmlCanvasElement,
        width: u32,
        height: u32,
    ) -> Result<Self, RenderError> {
        let webgpu = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::BROWSER_WEBGPU,
            ..Default::default()
        });
        let webgpu_ok = webgpu
            .request_adapter(&wgpu::RequestAdapterOptions::default())
            .await
            .is_ok();
        let instance = if webgpu_ok {
            webgpu
        } else {
            wgpu::Instance::new(&wgpu::InstanceDescriptor {
                backends: wgpu::Backends::GL,
                ..Default::default()
            })
        };
        Self::build(instance, wgpu::SurfaceTarget::Canvas(canvas), width, height).await
    }

    async fn build(
        instance: wgpu::Instance,
        target: wgpu::SurfaceTarget<'w>,
        width: u32,
        height: u32,
    ) -> Result<Self, RenderError> {
        let surface = instance
            .create_surface(target)
            .map_err(|e| RenderError::Surface(e.to_string()))?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(|e| RenderError::NoAdapter(e.to_string()))?;
        // WebGL2 has no compute limits, so asking for default limits fails on it.
        let required_limits = if adapter.get_info().backend == wgpu::Backend::Gl {
            wgpu::Limits::downlevel_webgl2_defaults()
        } else {
            wgpu::Limits::default()
        };
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_limits,
                ..Default::default()
            })
            .await
            .map_err(|e| RenderError::Device(e.to_string()))?;
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .ok_or_else(|| RenderError::Surface("no surface formats".into()))?;
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: width.max(1),
            height: height.max(1),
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
        Ok(Self {
            device,
            queue,
            surface,
            config,
        })
    }

    /// The device, for a layer drawn on top of the frame (the shell UI on the web).
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// The queue that goes with [`Renderer::device`].
    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// The colour format of the surface, so a layer drawn on top can match it.
    pub fn surface_format(&self) -> wgpu::TextureFormat {
        self.config.format
    }

    /// Acquires the next surface frame. The caller draws into it, then calls `present` on it.
    ///
    /// # Errors
    /// [`RenderError::Frame`] when the surface is outdated or lost. Resizing reconfigures it.
    pub fn acquire_frame(&self) -> Result<wgpu::SurfaceTexture, RenderError> {
        self.surface
            .get_current_texture()
            .map_err(|e| RenderError::Frame(e.to_string()))
    }

    /// Resizes the surface. Zero sizes (minimised windows) are ignored.
    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
    }

    /// Clears the next frame to `color` and presents it.
    pub fn clear(&mut self, color: Color) -> Result<(), RenderError> {
        let frame = self
            .surface
            .get_current_texture()
            .map_err(|e| RenderError::Frame(e.to_string()))?;
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("clear"),
            });
        {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: color.r,
                            g: color.g,
                            b: color.b,
                            a: color.a,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
        }
        self.queue.submit(Some(encoder.finish()));
        frame.present();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crate_name_is_set() {
        assert!(!CRATE_NAME.is_empty());
    }

    #[test]
    fn render_error_messages_are_readable() {
        assert_eq!(
            RenderError::NoAdapter("none".into()).to_string(),
            "no suitable GPU adapter: none"
        );
    }
}
