use super::*;

/// SDL IDs, rather than iteration order or the currently focused window, own
/// input, GL resources and egui memory.
pub(super) struct ProjectWindow {
    pub(super) app: App,
    pub(super) ctx: egui::Context,
    pub(super) input: NativeInput,
    pub(super) gl: Arc<glow::Context>,
    pub(super) painter: egui_glow::Painter,
    pub(super) gl_context: sdl3::video::GLContext,
    pub(super) window: sdl3::video::Window,
    pub(super) repaint: RepaintSchedule,
    pub(super) in_pass: Arc<std::sync::atomic::AtomicBool>,
}

impl ProjectWindow {
    pub(super) fn new(
        video: &sdl3::VideoSubsystem,
        events: &sdl3::EventSubsystem,
        app: impl FnOnce(&egui::Context) -> App,
    ) -> Result<Self> {
        let mut window = video
            .window(crate::app::WINDOW_TITLE, 1360, 900)
            .opengl()
            .resizable()
            .high_pixel_density()
            .build()
            .context(crate::tr!("SDL3-Fenster konnte nicht erstellt werden"))?;
        let mut icon = application_icon()?;
        let surface = sdl3::surface::Surface::from_data(
            icon.as_mut(),
            256,
            256,
            256 * 4,
            sdl3::pixels::PixelFormat::RGBA32,
        )
        .map_err(|error| anyhow::anyhow!(error.to_string()))?;
        window.set_icon(&surface);
        window
            .set_minimum_size(820, 560)
            .map_err(|e| anyhow::anyhow!(e.to_string()))?;
        let gl_context = window
            .gl_create_context()
            .map_err(|e| anyhow::anyhow!(e.to_string()))?;
        // SAFETY: this window's context is current and outlives its painter.
        let gl = Arc::new(unsafe {
            glow::Context::from_loader_function(|name| {
                video
                    .gl_get_proc_address(name)
                    .map_or(std::ptr::null(), |f| f as *const _)
            })
        });
        let painter = egui_glow::Painter::new(gl.clone(), "", None, false)
            .map_err(|e| anyhow::anyhow!(e.to_string()))?;
        let _ = video.gl_set_swap_interval(sdl3::video::SwapInterval::VSync);
        let sender = events.event_sender();
        let ctx = egui::Context::default();
        // three-d and egui use distinct glow versions over the same native SDL context.
        let model_gl = Arc::new(unsafe {
            three_d::context::Context::from_loader_function(|name| {
                video
                    .gl_get_proc_address(name)
                    .map_or(std::ptr::null(), |f| f as *const _)
            })
        });
        ctx.data_mut(|data| data.insert_temp(crate::glb_preview::context_id(), model_gl));
        let window_id = window.id();
        let in_pass = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let drawing = in_pass.clone();
        let owner = std::thread::current().id();
        ctx.set_request_repaint_callback(move |info| {
            // FullOutput already includes requests from this pass. Never
            // suppress a worker notification racing the end of the pass.
            if std::thread::current().id() == owner
                && drawing.load(std::sync::atomic::Ordering::Relaxed)
            {
                return;
            }
            if let Some(at) = Instant::now().checked_add(info.delay) {
                let _ = sender.push_custom_event(Wake {
                    window: window_id,
                    at,
                    pass: info.current_cumulative_pass_nr,
                });
            }
        });
        let mut app = app(&ctx);
        let sender = events.event_sender();
        app.backend.set_window_wake(move || {
            let _ = sender.push_custom_event(Mailbox(window_id));
        });
        app.native_project_windows = true;
        let _ = window.set_title(&app.window_title());
        let mut input = NativeInput::default();
        input.raw.predicted_dt = display_frame_seconds(&window);
        input.raw.focused = window.has_input_focus();
        Ok(Self {
            app,
            ctx,
            input,
            gl,
            painter,
            gl_context,
            window,
            in_pass,
            repaint: RepaintSchedule::new(Instant::now()),
        })
    }

    pub(super) fn factor(&self) -> f32 {
        self.window.pixel_density().max(0.1)
            / (self.window.display_scale().max(0.1) * self.ctx.zoom_factor())
    }
}

impl Drop for ProjectWindow {
    fn drop(&mut self) {
        // A different window may have rendered last. Never destroy its GL objects.
        if self.window.gl_make_current(&self.gl_context).is_ok() {
            self.ctx.data_mut(|data| {
                data.remove::<crate::glb_preview::Handle>(crate::glb_preview::id());
                data.remove::<Arc<three_d::context::Context>>(crate::glb_preview::context_id());
            });
            self.painter.destroy();
        }
    }
}
