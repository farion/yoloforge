//! SDL owns the native window and Wayland data device; egui owns the UI.
//! No XWayland fallback is selected when a Wayland session is available.
use anyhow::{Context, Result};
use egui_glow::glow::{self, HasContext};
use sdl3::{
    event::{Event, WindowEvent},
    keyboard::{Keycode, Mod},
    mouse::{Cursor, MouseButton, SystemCursor},
};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use crate::app::App;

struct Wake {
    window: u32,
    at: Instant,
    pass: u64,
}
struct Mailbox(u32);

/// Repaint deadlines belong to a window, not to the desktop event loop.
/// A queued callback can outlive the frame that already satisfied it.
struct RepaintSchedule {
    at: Option<Instant>,
}

fn predicted_frame_seconds(refresh_rate: Option<f32>) -> f32 {
    refresh_rate.filter(|hz| hz.is_finite() && *hz > 0.0)
        .map_or(1.0 / 60.0, |hz| hz.recip())
}

fn display_frame_seconds(window: &sdl3::video::Window) -> f32 {
    predicted_frame_seconds(window.get_display().and_then(|display| display.get_mode())
        .ok().map(|mode| mode.refresh_rate))
}

/// SDL truncates durations to whole milliseconds. Round up so a future
/// deadline never turns into a non-blocking poll (or a sub-ms busy loop).
fn event_wait_duration(delay: Duration) -> Duration {
    Duration::from_millis(delay.as_millis()
        .saturating_add(u128::from(delay.subsec_nanos() % 1_000_000 != 0))
        .min(i32::MAX as u128) as u64)
}

struct ProfileReady;

fn drawable(flags: sdl3::video::WindowFlags, pixels: (u32, u32)) -> bool {
    !flags.intersects(sdl3::video::WindowFlags::HIDDEN
        | sdl3::video::WindowFlags::MINIMIZED | sdl3::video::WindowFlags::OCCLUDED)
        && pixels.0 > 0 && pixels.1 > 0
}

impl RepaintSchedule {
    fn new(now: Instant) -> Self { Self { at: Some(now) } }

    fn request(&mut self, at: Instant) { self.at = Some(self.at.map_or(at, |old| old.min(at))); }

    fn wake(&mut self, at: Instant, requested_pass: u64, completed_pass: u64) {
        // Requests made in a completed pass are already represented by its
        // FullOutput. Only requests made since that output need a new wake.
        if completed_pass <= requested_pass { self.request(at); }
    }

    fn due(&self, now: Instant) -> bool { self.at.is_some_and(|at| at <= now) }

    fn painted(&mut self, presented: Instant, delay: Duration) {
        // egui already subtracts predicted_dt from delayed repaint requests.
        // Starting this delay before the blocking swap subtracts that budget
        // twice and turns 33/50-ms animations into refresh-rate redraw loops.
        self.at = presented.checked_add(delay);
    }

    fn presented(&mut self, start: Instant, end: Instant, predicted: f32, delay: Duration) {
        // VSync can return immediately (compositors, buffered swaps). Don't
        // subtract a display interval that the frame didn't actually spend.
        let base = if delay.is_zero() { end }
            else { end.max(start + Duration::from_secs_f32(predicted)) };
        self.painted(base, delay);
    }

    fn delay(&self, now: Instant) -> Duration {
        self.at.map_or(Duration::MAX, |at| at.saturating_duration_since(now))
    }
}

/// SDL IDs, rather than iteration order or the currently focused window, own
/// input, GL resources and egui memory.
struct ProjectWindow {
    app: App,
    ctx: egui::Context,
    input: NativeInput,
    gl: Arc<glow::Context>,
    painter: egui_glow::Painter,
    gl_context: sdl3::video::GLContext,
    window: sdl3::video::Window,
    repaint: RepaintSchedule,
    in_pass: Arc<std::sync::atomic::AtomicBool>,
}

impl ProjectWindow {
    fn new(
        video: &sdl3::VideoSubsystem,
        events: &sdl3::EventSubsystem,
        app: impl FnOnce(&egui::Context) -> App,
    ) -> Result<Self> {
        let mut window = video.window(crate::app::WINDOW_TITLE, 1360, 900)
            .opengl().resizable().high_pixel_density().build()
            .context(crate::tr!("SDL3-Fenster konnte nicht erstellt werden"))?;
        let mut icon = application_icon()?;
        let surface = sdl3::surface::Surface::from_data(
            icon.as_mut(), 256, 256, 256 * 4, sdl3::pixels::PixelFormat::RGBA32,
        ).map_err(|error| anyhow::anyhow!(error.to_string()))?;
        window.set_icon(&surface);
        window.set_minimum_size(820, 560).map_err(|e| anyhow::anyhow!(e.to_string()))?;
        let gl_context = window.gl_create_context().map_err(|e| anyhow::anyhow!(e.to_string()))?;
        // SAFETY: this window's context is current and outlives its painter.
        let gl = Arc::new(unsafe {
            glow::Context::from_loader_function(|name| video.gl_get_proc_address(name)
                .map_or(std::ptr::null(), |f| f as *const _))
        });
        let painter = egui_glow::Painter::new(gl.clone(), "", None, false)
            .map_err(|e| anyhow::anyhow!(e.to_string()))?;
        let _ = video.gl_set_swap_interval(sdl3::video::SwapInterval::VSync);
        let sender = events.event_sender();
        let ctx = egui::Context::default();
        // three-d and egui use distinct glow versions over the same native SDL context.
        let model_gl = Arc::new(unsafe {
            three_d::context::Context::from_loader_function(|name| video.gl_get_proc_address(name)
                .map_or(std::ptr::null(), |f| f as *const _))
        });
        ctx.data_mut(|data| data.insert_temp(crate::glb_preview::context_id(), model_gl));
        let window_id = window.id();
        let in_pass = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let drawing = in_pass.clone();
        let owner = std::thread::current().id();
        ctx.set_request_repaint_callback(move |info| {
            // FullOutput already includes requests from this pass. Never
            // suppress a worker notification racing the end of the pass.
            if std::thread::current().id() == owner && drawing.load(std::sync::atomic::Ordering::Relaxed) {
                return;
            }
            if let Some(at) = Instant::now().checked_add(info.delay) {
                let _ = sender.push_custom_event(Wake {
                    window: window_id, at, pass: info.current_cumulative_pass_nr,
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
        Ok(Self { app, ctx, input, gl, painter, gl_context, window, in_pass,
            repaint: RepaintSchedule::new(Instant::now()) })
    }

    fn factor(&self) -> f32 {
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

#[derive(Debug, PartialEq, Eq)]
enum ProjectSelection {
    Unchanged,
    Activate(u32),
    Open(factory_core::ProjectId),
}

#[derive(Debug, PartialEq, Eq)]
enum WindowEventTarget {
    Quit,
    Close(u32),
    Input(u32),
    Wake,
}

fn window_event_target(event: &Event) -> WindowEventTarget {
    match event {
        Event::Quit { .. } => WindowEventTarget::Quit,
        Event::Window { window_id, win_event: WindowEvent::CloseRequested, .. } =>
            WindowEventTarget::Close(*window_id),
        _ => event.get_window_id().map_or(WindowEventTarget::Wake, WindowEventTarget::Input),
    }
}

fn profile_event_kind(event: &Event) -> &'static str {
    match event {
        Event::Window { win_event: WindowEvent::Exposed, .. } => "window.exposed",
        Event::Window { win_event: WindowEvent::Resized(..) | WindowEvent::PixelSizeChanged(..), .. } => "window.resized",
        Event::Window { win_event: WindowEvent::FocusGained | WindowEvent::FocusLost, .. } => "window.focus",
        Event::Window { .. } => "window.other",
        Event::MouseMotion { .. } => "mouse.motion",
        Event::MouseButtonDown { .. } | Event::MouseButtonUp { .. } => "mouse.button",
        Event::MouseWheel { .. } => "mouse.wheel",
        Event::KeyDown { .. } | Event::KeyUp { .. } => "key",
        Event::TextInput { .. } | Event::TextEditing { .. } => "text",
        _ => "other",
    }
}

fn project_selection(
    current: Option<factory_core::ProjectId>,
    selected: factory_core::ProjectId,
    windows: impl Iterator<Item = (u32, Option<factory_core::ProjectId>)>,
) -> ProjectSelection {
    if current == Some(selected) { return ProjectSelection::Unchanged; }
    windows.filter(|(_, project)| *project == Some(selected)).map(|(id, _)| id).next()
        .map_or(ProjectSelection::Open(selected), ProjectSelection::Activate)
}

/// Persistent data and request IDs belong to the desktop, not to an arbitrary
/// window. Navigation remains local when entering/leaving this serialized loop.
struct DesktopData {
    settings: crate::persistence::Settings,
    next_request: u64,
    in_flight: std::collections::BTreeSet<u64>,
    request_owners: std::collections::BTreeMap<u64, u32>,
    server: String,
}

impl DesktopData {
    fn new(app: &App, window: u32) -> Self {
        Self { settings: app.settings.clone(), next_request: app.next_request,
            in_flight: app.in_flight.clone(), server: app.server.clone(),
            request_owners: app.in_flight.iter().map(|&id| (id, window)).collect() }
    }
    fn enter(&self, app: &mut App) {
        let project = app.settings.project;
        let page = app.settings.page;
        app.settings = self.settings.clone();
        app.settings.project = project;
        app.settings.page = page;
        app.next_request = self.next_request;
        app.in_flight = self.in_flight.clone();
        app.server = self.server.clone();
        if app.backend.sync_connection() {
            app.snapshot = None;
            app.reset_global_reads();
            app.restore_workspace();
            app.online = false;
            app.connecting = app.backend.is_connected();
        }
    }
    fn leave(&mut self, app: &App, window: u32) {
        self.settings = app.settings.clone();
        self.next_request = app.next_request;
        self.request_owners.retain(|request, _| app.in_flight.contains(request));
        for &request in app.in_flight.difference(&self.in_flight) {
            self.request_owners.insert(request, window);
        }
        self.in_flight = app.in_flight.clone();
        self.server = app.server.clone();
    }
    fn close(&mut self, window: u32) {
        self.request_owners.retain(|request, owner| {
            if *owner != window { return true; }
            self.in_flight.remove(request);
            false
        });
    }
}

pub fn run(server: String, screenshot: Option<PathBuf>, exit_after_ms: Option<u64>) -> Result<()> {
    // Match the Linux desktop entry so Wayland docks group the window correctly.
    sdl3::hint::set("SDL_APP_ID", "yoloforge");
    // SDL otherwise prefers X11 on some installations. Do not mutate the process
    // environment (worker threads may already exist); use SDL's own hint API.
    #[cfg(target_os = "linux")]
    if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()) {
        sdl3::hint::set("SDL_VIDEO_DRIVER", "wayland");
    }
    let sdl = sdl3::init().map_err(|e| anyhow::anyhow!(e.to_string()))?;
    let video = sdl.video().map_err(|e| anyhow::anyhow!(e.to_string()))?;
    eprintln!("{}", crate::tr!("YoloForge: SDL3-Fensterbackend {}", video.current_video_driver()));
    let attr = video.gl_attr();
    attr.set_context_profile(sdl3::video::GLProfile::Core);
    #[cfg(not(target_os = "macos"))]
    attr.set_context_version(3, 3);
    attr.set_depth_size(24);
    #[cfg(target_os = "macos")]
    {
        // Cocoa exposes 3.2/4.1 core profiles, not an arbitrary 3.3 profile.
        attr.set_context_version(4, 1);
        attr.set_context_flags().forward_compatible().set();
    }
    attr.set_double_buffer(true);
    let events = sdl.event().map_err(|e| anyhow::anyhow!(e.to_string()))?;
    events
        .register_custom_event::<Wake>()
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    events.register_custom_event::<ProfileReady>()
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    events.register_custom_event::<Mailbox>()
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    let first = ProjectWindow::new(&video, &events,
        |ctx| App::new(ctx, server, screenshot, exit_after_ms))?;
    let mut data = DesktopData::new(&first.app, first.window.id());
    let mut windows = std::collections::BTreeMap::from([(first.window.id(), first)]);
    let first_id = *windows.keys().next().expect("initial window");
    for project in windows[&first_id].app.workspace_projects_to_reopen() {
        let window = ProjectWindow::new(&video, &events,
            |ctx| App::project_window(ctx, &windows[&first_id].app, project))?;
        windows.insert(window.window.id(), window);
    }
    let profile_sender = events.event_sender();
    let profile_requests = crate::render_profile::Requests::start(move || {
        let _ = profile_sender.push_custom_event(ProfileReady);
    });
    let mut profiler: Option<crate::render_profile::Profiler> = None;
    let mut pump = sdl
        .event_pump()
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    let started = Instant::now();
    let mut pending = None;
    let mut cursor = None;
    let mut cursor_icon = egui::CursorIcon::None;
    let text_input = video.text_input();
    while !windows.is_empty() {
        let mut closing = std::collections::BTreeSet::new();
        let mut polled_events = pump.poll_iter();
        loop {
            let event = if pending.is_some() {
                pending.take()
            } else {
                let poll_profile = profiler.as_ref().and_then(|profiler| profiler.begin());
                let event = polled_events.next();
                if let Some(poll_profile) = poll_profile {
                    profiler.as_mut().unwrap().record_input(0, poll_profile.finish_as("event.poll"));
                }
                event
            };
            let Some(event) = event else { break; };
            if let Some(Mailbox(id)) = event.as_user_event_type::<Mailbox>() {
                if let Some(state) = windows.get_mut(&id) {
                    if let Some(profiler) = &mut profiler { profiler.event(id, "mailbox"); }
                    state.repaint.request(Instant::now());
                }
                continue;
            }
            if event.as_user_event_type::<ProfileReady>().is_some() {
                while let Ok(mut requested) = profile_requests.ready.try_recv() {
                    let now = Instant::now();
                    if let Some(previous) = &mut profiler { previous.finish(now); }
                    requested.activate(now);
                    profiler = Some(requested);
                }
                continue;
            }
            if let Some(wake) = event.as_user_event_type::<Wake>() {
                if let Some(state) = windows.get_mut(&wake.window) {
                    if let Some(profiler) = &mut profiler { profiler.event(wake.window, "wake"); }
                    state.repaint.wake(wake.at, wake.pass, state.ctx.cumulative_pass_nr());
                }
                continue;
            }
            let id = match window_event_target(&event) {
                WindowEventTarget::Quit => { closing.extend(windows.keys().copied()); continue; }
                WindowEventTarget::Close(id) => { closing.insert(id); continue; }
                WindowEventTarget::Input(id) => id,
                WindowEventTarget::Wake => continue,
            };
            let Some(state) = windows.get_mut(&id) else { continue; };
            if closing.contains(&id) { continue; }
            if let Some(profiler) = &mut profiler { profiler.event(id, profile_event_kind(&event)); }
            let input_profile = profiler.as_ref().and_then(|profiler| profiler.begin());
            state.repaint.request(Instant::now());
            {
                let _span = crate::render_profile::Span::new("input.shared.enter");
                data.enter(&mut state.app);
            }
            let factor = state.factor();
            let ProjectWindow { app, window, input, .. } = state;
            if matches!(event, Event::Window { win_event: WindowEvent::DisplayChanged(_), .. }) {
                input.raw.predicted_dt = display_frame_seconds(window);
            }
            if let Some(text_only) = paste_shortcut(&event, window.id()) {
                let target = (!text_only).then(|| app.native_attachment_target()).flatten();
                if let Some((target, paths)) = target.and_then(|target| clipboard_files().map(|paths| (target, paths))) {
                    app.backend.load_native_attachments(app.server.clone(), target, paths);
                } else if let Some((target, image)) = input.paste(
                    target,
                    clipboard_image,
                    || video.clipboard().clipboard_text().ok(),
                ) {
                    deliver_clipboard_image(app, target, image);
                }
            }
            {
                let _span = crate::render_profile::Span::new("input.translate");
                input.event(&event, window.id(), factor);
            }
            {
                let _span = crate::render_profile::Span::new("input.shared.leave");
                data.leave(app, id);
            }
            if let Some(input_profile) = input_profile {
                profiler.as_mut().unwrap().record_input(id, input_profile.finish_as("input.total"));
            }
        }
        let mut selections = Vec::new();
        for (&id, state) in &mut windows {
            if closing.contains(&id) || !state.repaint.due(Instant::now()) { continue; }
            let profile = profiler.as_ref().and_then(|profiler| profiler.begin());
            {
                let _span = crate::render_profile::Span::new("native.shared.enter");
                data.enter(&mut state.app);
            }
            if !drawable(state.window.window_flags().into(), state.window.size_in_pixels()) {
                state.app.update_hidden();
                state.repaint.painted(Instant::now(), Duration::MAX);
                if let Some(at) = state.app.next_update(false) { state.repaint.request(at); }
                data.leave(&state.app, id);
                if state.app.exit_after_ms.is_some_and(|ms|
                    state.app.started.elapsed() >= Duration::from_millis(ms)) {
                    closing.insert(id);
                }
                if let Some(profile) = profile {
                    profiler.as_mut().unwrap().resources(id,
                        crate::render_profile::Resources::collect(&state.ctx, &state.app));
                    profiler.as_mut().unwrap().record_input(id, profile.finish_as("background.total"));
                }
                continue;
            }
            let factor = state.factor();
            let ProjectWindow { app, ctx, window, input, gl, painter, gl_context, repaint, in_pass } = state;
            {
                let _span = crate::render_profile::Span::new("gl.make_current");
                window.gl_make_current(gl_context).map_err(|e| anyhow::anyhow!(e.to_string()))?;
            }
            let scale = window.display_scale().max(0.1);
            let (w, h) = window.size_in_pixels();
            if profile.is_some() && !profiler.as_ref().unwrap().has_device(id) {
                // SAFETY: this window's OpenGL context was made current above.
                let device = unsafe { serde_json::json!({
                    "renderer": gl.get_parameter_string(glow::RENDERER),
                    "vendor": gl.get_parameter_string(glow::VENDOR),
                    "version": gl.get_parameter_string(glow::VERSION),
                    "sdl_driver": video.current_video_driver(),
                    "swap_interval": format!("{:?}", video.gl_get_swap_interval()),
                    "pixel_size": [w, h],
                }) };
                profiler.as_mut().unwrap().device(id, device);
            }
            let ppp = scale * ctx.zoom_factor();
            input.raw.screen_rect = Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO, egui::vec2(w as f32, h as f32) / ppp,
            ));
            let frame_start = Instant::now();
            input.raw.time = Some(frame_start.duration_since(started).as_secs_f64());
            // Focus events may predate the first pump, especially when restoring
            // several windows. Do not leave every egui context focused by default.
            input.raw.focused = window.has_input_focus();
            let viewport = input.raw.viewports.entry(egui::ViewportId::ROOT).or_default();
            viewport.native_pixels_per_point = Some(scale);
            viewport.focused = Some(input.raw.focused);
            viewport.minimized = Some(false);
            let output = {
                let _span = crate::render_profile::Span::new("egui.total");
                in_pass.store(true, std::sync::atomic::Ordering::Relaxed);
                let output = ctx.run(input.raw.take(), |ctx| app.update(ctx));
                in_pass.store(false, std::sync::atomic::Ordering::Relaxed);
                output
            };
            let platform_profile = crate::render_profile::Span::new("native.platform");
            let mut repaint_delay = Duration::MAX;
            let title = app.window_title();
            if window.title() != title.as_ref() {
                let _ = window.set_title(&title);
            }
            input.raw.hovered_files = if input.dragging {
                vec![egui::HoveredFile::default()]
            } else {
                vec![]
            };
            for command in &output.platform_output.commands {
                match command {
                    egui::OutputCommand::CopyText(text) => {
                        if let Err(error) = copy_text(text, &video) {
                            app.notice_error(crate::tr!("Text konnte nicht kopiert werden: {error}", error = error));
                        }
                    }
                    egui::OutputCommand::OpenUrl(url) => {
                        if webbrowser::open(&url.url).is_err() {
                            app.notice_error(crate::tr!("Der Browser konnte nicht geöffnet werden."));
                        }
                    }
                    egui::OutputCommand::CopyImage(_) => {}
                }
            }
            if window.has_input_focus() && cursor_icon != output.platform_output.cursor_icon {
                cursor_icon = output.platform_output.cursor_icon;
                sdl.mouse().show_cursor(cursor_icon != egui::CursorIcon::None);
                cursor = Cursor::from_system(system_cursor(cursor_icon)).ok();
                if let Some(cursor) = &cursor { cursor.set(); }
            }
            if let Some(ime) = output.platform_output.ime.filter(|_| window.has_input_focus()) {
                if !text_input.is_active(&window) { text_input.start(&window); }
                let rect = ime.cursor_rect;
                text_input.set_rect(
                    &window,
                    sdl3::rect::Rect::new(
                        (rect.left() / factor) as i32,
                        (rect.top() / factor) as i32,
                        (rect.width() / factor).ceil().max(1.0) as u32,
                        (rect.height() / factor).ceil().max(1.0) as u32,
                    ),
                    0,
                );
            } else if text_input.is_active(&window) {
                text_input.stop(&window);
            }
            drop(platform_profile);
            let shape_count = output.shapes.len();
            let primitives = {
                let _span = crate::render_profile::Span::new("egui.tessellate");
                ctx.tessellate(output.shapes, output.pixels_per_point)
            };
            {
                let _span = crate::render_profile::Span::new("gl.paint");
                // SAFETY: this window's context is current until its swap completes.
                unsafe {
                    gl.clear_color(0.06, 0.07, 0.09, 1.0);
                    gl.clear(glow::COLOR_BUFFER_BIT);
                }
                painter.paint_and_update_textures(
                    [w, h], output.pixels_per_point, &primitives, &output.textures_delta,
                );
            }
            if let Some(viewport) = output.viewport_output.get(&egui::ViewportId::ROOT) {
                repaint_delay = viewport.repaint_delay;
                for command in &viewport.commands {
                    match command {
                        egui::ViewportCommand::Close => { closing.insert(id); }
                        egui::ViewportCommand::Screenshot(user_data) => {
                            input.raw.events.push(egui::Event::Screenshot {
                                viewport_id: egui::ViewportId::ROOT,
                                user_data: user_data.clone(),
                                image: Arc::new(painter.read_screen_rgba([w, h])),
                            });
                            repaint_delay = Duration::ZERO;
                        }
                        _ => {}
                    }
                }
            }
            {
                let _span = crate::render_profile::Span::new("gl.swap");
                window.gl_swap_window();
            }
            repaint.presented(frame_start, Instant::now(), input.raw.predicted_dt, repaint_delay);
            if let Some(at) = app.next_update(true) { repaint.request(at); }
            if let Some(project) = app.project_window_request.take() {
                selections.push((id, project));
            }
            {
                let _span = crate::render_profile::Span::new("native.shared.leave");
                data.leave(app, id);
            }
            if let Some(profile) = profile {
                profiler.as_mut().unwrap().resources(id, crate::render_profile::Resources::collect(ctx, app));
                let view = if app.active_tab != 0 { "session".into() } else { format!("{:?}", app.page()) };
                profiler.as_mut().unwrap().record(id, &view, profile.finish(),
                    shape_count, repaint_delay.is_zero(), ctx.repaint_causes());
            }
        }
        // Resolve requests against the live registry after rendering. A second
        // request in the same frame sees any window just created by the first.
        for (source, project) in selections {
            if closing.contains(&source) { continue; }
            match project_selection(windows[&source].app.settings.project, project,
                windows.iter().filter(|(id, _)| !closing.contains(id))
                    .map(|(&id, w)| (id, w.app.settings.project))) {
                ProjectSelection::Unchanged => {}
                ProjectSelection::Activate(id) => {
                    // SDL_RaiseWindow uses xdg_activation_v1 on Wayland, carrying
                    // SDL's input serial. It requests, never forces, keyboard focus.
                    windows.get_mut(&id).unwrap().window.raise();
                }
                ProjectSelection::Open(project) => {
                    let state = windows.get_mut(&source).unwrap();
                    data.enter(&mut state.app);
                    match ProjectWindow::new(&video, &events,
                        |ctx| App::project_window(ctx, &state.app, project)) {
                        Ok(window) => { windows.insert(window.window.id(), window); }
                        Err(error) => state.app.notice_error(error.to_string()),
                    }
                }
            }
        }
        let reopen = closing.len() == windows.len();
        for id in closing {
            if let Some(mut state) = windows.remove(&id) {
                data.enter(&mut state.app);
                state.app.on_exit(reopen);
                data.leave(&state.app, id);
                // Requests keep running on the shared runtime. If the receiver
                // closes, another window can reconcile their durable journal.
                data.close(id);
            }
        }
        let now = Instant::now();
        if let Some(profiler) = &mut profiler { profiler.flush(now); }
        for state in windows.values_mut() {
            let settings = &state.app.settings;
            if state.app.backend.connection_changed() || settings.language != data.settings.language
                || settings.sidebar_collapsed != data.settings.sidebar_collapsed
                || settings.hide_overview_session_activity != data.settings.hide_overview_session_activity {
                state.repaint.request(now);
            }
        }
        let delay = windows.values().map(|state| state.repaint.delay(now))
            .chain(profiler.as_ref().and_then(|p| p.next_flush()).map(|at| at.saturating_duration_since(now)))
            .min().unwrap_or_default();
        if !windows.is_empty() && !delay.is_zero() {
            let wait_profile = profiler.as_ref().and_then(|profiler| profiler.begin());
            pending = if delay == Duration::MAX { Some(pump.wait_event()) }
                else { pump.wait_event_timeout(event_wait_duration(delay)) };
            if let Some(wait_profile) = wait_profile {
                profiler.as_mut().unwrap().record_input(0, wait_profile.finish_as("event.wait"));
            }
        }
    }
    drop(cursor);
    Ok(())
}

fn application_icon() -> Result<image::RgbaImage> {
    Ok(image::load_from_memory(include_bytes!("../../../deploy/yoloforge.png"))?.into_rgba8())
}

struct ClipboardImage {
    name: &'static str,
    bytes: Vec<u8>,
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/native/support/clipboard_file_list_decodes_local_paths_only.rs"));

#[derive(Default)]
struct NativeInput {
    raw: egui::RawInput,
    dragging: bool,
    composing: bool,
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/native/support/clipboard_text_events.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/native/support/enter_key_events.rs"));

#[cfg(test)]
#[path = "../tests/unit/native/tests.rs"]
mod tests;
#[cfg(test)]
#[path = "../tests/unit/native/workspace.rs"]
mod workspace_tests;
#[cfg(test)]
#[path = "../tests/unit/native/repaint_timing.rs"]
mod repaint_timing_tests;

#[path = "native/clipboard.rs"]
mod clipboard;
#[path = "native/input.rs"]
mod input;
use clipboard::copy_text;
#[cfg(test)]
use clipboard::clipboard_file_paths;
use clipboard::clipboard_files;
use clipboard::clipboard_image;
use clipboard::deliver_clipboard_image;
use clipboard::paste_shortcut;
use input::modifiers;
use input::system_cursor;
