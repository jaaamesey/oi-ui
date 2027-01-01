//! The graphics device, and the one canvas that's drawn on with it.
use super::*;
use crate::{
    gpu::{Backend, Gpu},
    image::{Data, Pixels},
    stage::Drawn,
};
use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

pub(super) struct Screen {
    gpu: Gpu,
    canvas: dom::HtmlCanvasElement,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    /** Whether the device has been taken away, which can be before it's ever used. */
    pub lost: Arc<AtomicBool>,
}
impl Screen {
    /// `gone` hears if the browser takes the device away.
    pub async fn open(canvas: dom::HtmlCanvasElement, gone: fn()) -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))
            .map_err(|e| e.to_string())?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(|_| "no graphics adapter".to_string())?;
        let (device, queue) = adapter
            .request_device(&Default::default())
            .await
            .map_err(|e| e.to_string())?;
        // Phones take the device back from tabs in the background.
        let lost = Arc::new(AtomicBool::new(false));
        let flag = lost.clone();
        device.set_device_lost_callback(move |_, _| {
            flag.store(true, Relaxed);
            gone()
        });
        let mut config = surface
            .get_default_config(&adapter, 1, 1)
            .ok_or("no compatible canvas format")?;
        config.format = config.format.remove_srgb_suffix();
        config.usage = wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT;
        let gpu = Gpu::new(device, queue, config.format, None);
        if let Ok(b) = dot().await {
            gpu.copy(&b);
        }
        let it = Screen {
            gpu,
            canvas,
            surface,
            config,
            lost,
        };
        it.ready().await;
        Ok(it)
    }
    /// Waits until the device has compiled every shader, which a frame shouldn't have to wait for.
    async fn ready(&self) {
        let done = Promise::new(&mut |done, _| {
            self.gpu.queue().on_submitted_work_done(move || {
                let _ = done.call0(&JsValue::NULL);
            })
        });
        let _ = JsFuture::from(done).await;
    }
    /// Runs this when the device has done all that has been asked of it by now.
    pub fn once_done(&self, f: impl FnOnce() + Send + 'static) {
        self.gpu.queue().on_submitted_work_done(f)
    }
    /// Browsers can hold on to the graphics of a page that's gone.
    pub fn leave(&self) {
        self.gpu.device().destroy()
    }
    /// Draws what changed, and shows it. False if all of it has to be tried again.
    pub fn draw(&mut self, d: &Drawn) -> bool {
        self.gpu.draw(d);
        let Some(from) = &self.gpu.target else { return true };
        let (w, h) = (from.width(), from.height());
        if (self.config.width, self.config.height) != (w, h) || self.canvas.width() != w {
            (self.config.width, self.config.height) = (w, h);
            self.canvas.set_width(w);
            self.canvas.set_height(h);
            self.surface.configure(self.gpu.device(), &self.config)
        }
        use wgpu::CurrentSurfaceTexture::*;
        let (Success(to) | Suboptimal(to)) = self.surface.get_current_texture() else {
            self.surface.configure(self.gpu.device(), &self.config);
            return false;
        };
        let mut e = self.gpu.device().create_command_encoder(&Default::default());
        e.copy_texture_to_texture(from.as_image_copy(), to.texture.as_image_copy(), to.texture.size());
        self.gpu.queue().submit([e.finish()]);
        self.gpu.queue().present(to);
        true
    }
}

/// The smallest picture there is.
async fn dot() -> Result<Pixels, JsValue> {
    let made = bitmap_of(&dom::ImageData::new_with_sw(1, 1)?)?;
    let data = Data::Bitmap(JsFuture::from(made).await?.unchecked_into());
    Ok(Pixels { w: 1, h: 1, data })
}
