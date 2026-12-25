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

/// Repaint deadlines belong to a window, not to the desktop event loop.
/// A queued callback can outlive the frame that already satisfied it.
struct RepaintSchedule {
    at: Instant,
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

impl RepaintSchedule {
    fn new(now: Instant) -> Self { Self { at: now } }

    fn request(&mut self, at: Instant) { self.at = self.at.min(at); }

    fn wake(&mut self, at: Instant, requested_pass: u64, completed_pass: u64) {
        if completed_pass <= requested_pass.saturating_add(1) { self.request(at); }
    }

    fn due(&self, now: Instant) -> bool { self.at <= now }

    fn painted(&mut self, now: Instant, delay: Duration) {
        // App housekeeping and exit timers must still progress without input.
        self.at = now + delay.min(Duration::from_millis(500));
    }

    fn delay(&self, now: Instant) -> Duration { self.at.saturating_duration_since(now) }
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
        let window_id = window.id();
        ctx.set_request_repaint_callback(move |info| {
            if let Some(at) = Instant::now().checked_add(info.delay) {
                let _ = sender.push_custom_event(Wake {
                    window: window_id, at, pass: info.current_cumulative_pass_nr,
                });
            }
        });
        let mut app = app(&ctx);
        app.native_project_windows = true;
        let _ = window.set_title(&app.window_title());
        let mut input = NativeInput::default();
        input.raw.predicted_dt = display_frame_seconds(&window);
        Ok(Self { app, ctx, input, gl, painter, gl_context, window,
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
    let first = ProjectWindow::new(&video, &events,
        |ctx| App::new(ctx, server, screenshot, exit_after_ms))?;
    let mut data = DesktopData::new(&first.app, first.window.id());
    let mut windows = std::collections::BTreeMap::from([(first.window.id(), first)]);
    let mut profiler = crate::render_profile::Profiler::requested();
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
            let factor = state.factor();
            let ProjectWindow { app, ctx, window, input, gl, painter, gl_context, repaint } = state;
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
            input.raw.time = Some(started.elapsed().as_secs_f64());
            input.raw.viewports.entry(egui::ViewportId::ROOT).or_default()
                .native_pixels_per_point = Some(scale);
            let frame_started = Instant::now();
            let output = {
                let _span = crate::render_profile::Span::new("egui.total");
                ctx.run(input.raw.take(), |ctx| app.update(ctx))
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
            repaint.painted(frame_started, repaint_delay);
            if let Some(project) = app.project_window_request.take() {
                selections.push((id, project));
            }
            {
                let _span = crate::render_profile::Span::new("native.shared.leave");
                data.leave(app, id);
            }
            if let Some(profile) = profile {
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
        for id in closing {
            if let Some(mut state) = windows.remove(&id) {
                data.enter(&mut state.app);
                state.app.on_exit();
                data.leave(&state.app, id);
                // Requests keep running on the shared runtime. If the receiver
                // closes, another window can reconcile their durable journal.
                data.close(id);
            }
        }
        let now = Instant::now();
        if let Some(profiler) = &mut profiler { profiler.flush(now); }
        let delay = windows.values().map(|state| state.repaint.delay(now))
            .min().unwrap_or_default();
        if !windows.is_empty() && !delay.is_zero() {
            let wait_profile = profiler.as_ref().and_then(|profiler| profiler.begin());
            pending = pump.wait_event_timeout(event_wait_duration(delay));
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

/// Serve Wayland text on its own data-control connection/thread, not from the
/// rendering event loop. This also keeps ownership when focus moves to a peer.
/// Compositors without data-control and other platforms retain the SDL path.
fn copy_text(text: &str, video: &sdl3::VideoSubsystem) -> Result<(), String> {
    // An empty selection must not clear a previously useful clipboard.
    if text.is_empty() {
        return Ok(());
    }
    if text.contains('\0') {
        return Err(crate::tr!("Der markierte Text enthält ein nicht unterstütztes Nullzeichen.").into());
    }
    #[cfg(target_os = "linux")]
    if video.current_video_driver() == "wayland" {
        use wl_clipboard_rs::copy::{MimeType, Options, Source};
        if Options::new()
            .copy(Source::Bytes(text.as_bytes().into()), MimeType::Text)
            .is_ok()
        {
            return Ok(());
        }
    }
    video
        .clipboard()
        .set_clipboard_text(text)
        .map_err(|e| e.to_string())
}

struct ClipboardImage {
    name: &'static str,
    bytes: Vec<u8>,
}

fn clipboard_file_paths(text: &str) -> Vec<PathBuf> {
    text.lines().filter_map(|line| {
        let line = line.trim();
        if line.starts_with('#') { return None; }
        url::Url::parse(line).ok()?.to_file_path().ok()
    }).take(20).collect()
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/native/support/clipboard_file_list_decodes_local_paths_only.rs"));

fn clipboard_files() -> Option<Vec<PathBuf>> {
    use sdl3::sys::{clipboard::*, stdinc::SDL_free};
    // Access clipboard data on the SDL video thread and free the returned buffer.
    for mime in [c"text/uri-list", c"x-special/gnome-copied-files"] {
        let mut len = 0;
        unsafe {
            if !SDL_HasClipboardData(mime.as_ptr()) { continue; }
            let data = SDL_GetClipboardData(mime.as_ptr(), &mut len);
            if data.is_null() { continue; }
            let paths = if len <= 64 * 1024 {
                std::str::from_utf8(std::slice::from_raw_parts(data.cast::<u8>(), len))
                    .ok().map(|text| clipboard_file_paths(text.trim_end_matches('\0')))
                    .filter(|paths| !paths.is_empty())
            } else { None };
            SDL_free(data);
            if paths.is_some() { return paths; }
        }
    }
    None
}

fn clipboard_image() -> Result<Option<ClipboardImage>, String> {
    use sdl3::sys::{clipboard::*, stdinc::SDL_free};
    let mut error = None;
    for (mime, name) in [
        (c"image/png", crate::tr!("Zwischenablage.png")),
        (c"image/jpeg", crate::tr!("Zwischenablage.jpg")),
        (c"image/webp", crate::tr!("Zwischenablage.webp")),
        (c"image/gif", crate::tr!("Zwischenablage.gif")),
    ] {
        let mut len = 0;
        // SAFETY: called only on SDL's video thread. SDL owns the clipboard,
        // MIME strings are NUL-terminated, and the result is freed with SDL_free.
        unsafe {
            if !SDL_HasClipboardData(mime.as_ptr()) {
                continue;
            }
            let data = SDL_GetClipboardData(mime.as_ptr(), &mut len);
            if data.is_null() {
                error = Some(crate::tr!("Das Bild konnte nicht aus der Zwischenablage gelesen werden."));
                continue;
            }
            let bytes = match len {
                0 => {
                    error = Some(crate::tr!("Das Bild in der Zwischenablage ist leer."));
                    None
                }
                1..=factory_core::IMAGE_BYTES => {
                    Some(std::slice::from_raw_parts(data.cast::<u8>(), len).to_vec())
                }
                _ => {
                    error = Some(crate::tr!("Das Bild in der Zwischenablage ist größer als 4 MiB."));
                    None
                }
            };
            SDL_free(data);
            if let Some(bytes) = bytes {
                return Ok(Some(ClipboardImage { name, bytes }));
            }
        }
    }
    error.map_or(Ok(None), |message| Err(message.into()))
}

fn deliver_clipboard_image(
    app: &mut App,
    target: crate::backend::AttachmentTarget,
    image: Result<ClipboardImage, String>,
) {
    match image {
        Ok(image) => app.backend.attach_clipboard_image(app.server.clone(), target, image.name, image.bytes),
        Err(error) => app.notice_error(error),
    }
}

/// Some(true) denotes the plain-text variant (Ctrl/Cmd+Shift+V).
fn paste_shortcut(event: &Event, window: u32) -> Option<bool> {
    match event {
        Event::KeyDown {
            window_id, keycode: Some(Keycode::V), keymod, repeat: false, ..
        } if *window_id == window => {
            let mods = modifiers(*keymod);
            (mods.command && !mods.alt).then_some(mods.shift)
        }
        _ => None,
    }
}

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

impl NativeInput {
    fn paste<T>(
        &mut self,
        target: Option<T>,
        image: impl FnOnce() -> Result<Option<ClipboardImage>, String>,
        text: impl FnOnce() -> Option<String>,
    ) -> Option<(T, Result<ClipboardImage, String>)> {
        if let Some(target) = target {
            match image() {
                Ok(Some(image)) => return Some((target, Ok(image))),
                Err(e) => return Some((target, Err(e))),
                Ok(None) => {}
            }
        }
        if let Some(text) = text().filter(|text| !text.is_empty()) {
            self.raw.events.push(egui::Event::Paste(text.replace("\r\n", "\n")));
        }
        None
    }

    fn event(&mut self, event: &Event, window: u32, factor: f32) {
        if event.get_window_id().is_some_and(|id| id != window) {
            return;
        }
        match event {
            Event::DropBegin { .. } => {
                self.dragging = true;
                self.raw.hovered_files = vec![egui::HoveredFile::default()];
            }
            Event::DropFile { filename, .. } => {
                self.raw.hovered_files.clear();
                self.raw.dropped_files.push(egui::DroppedFile {
                    path: Some(PathBuf::from(filename)),
                    ..Default::default()
                });
            }
            Event::DropComplete { .. } => {
                self.dragging = false;
                self.raw.hovered_files.clear();
            }
            Event::MouseMotion { x, y, .. } => self.raw.events.push(egui::Event::PointerMoved(
                egui::pos2(x * factor, y * factor),
            )),
            Event::MouseButtonDown {
                mouse_btn, x, y, ..
            }
            | Event::MouseButtonUp {
                mouse_btn, x, y, ..
            } => {
                let button = match mouse_btn {
                    MouseButton::Left => egui::PointerButton::Primary,
                    MouseButton::Right => egui::PointerButton::Secondary,
                    MouseButton::Middle => egui::PointerButton::Middle,
                    MouseButton::X1 => egui::PointerButton::Extra1,
                    MouseButton::X2 => egui::PointerButton::Extra2,
                    _ => return,
                };
                self.raw.events.push(egui::Event::PointerButton {
                    pos: egui::pos2(x * factor, y * factor),
                    button,
                    pressed: matches!(event, Event::MouseButtonDown { .. }),
                    modifiers: self.raw.modifiers,
                });
            }
            Event::MouseWheel {
                x, y, direction, ..
            } => {
                let sign = if *direction == sdl3::mouse::MouseWheelDirection::Flipped {
                    -1.0
                } else {
                    1.0
                };
                self.raw.events.push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    // SDL x is positive when scrolling right; egui deltas describe
                    // content motion, so scrolling right must move content left.
                    // The vertical conventions already agree.
                    delta: egui::vec2(-x * sign, y * sign),
                    modifiers: self.raw.modifiers,
                });
            }
            Event::KeyDown {
                keycode,
                keymod,
                repeat,
                ..
            }
            | Event::KeyUp {
                keycode,
                keymod,
                repeat,
                ..
            } => {
                self.raw.modifiers = modifiers(*keymod);
                let pressed = matches!(event, Event::KeyDown { .. });
                if let Some(key) = keycode.and_then(key) {
                    // Enter confirms an IME composition, not the form. Drop
                    // native unshifted repeats before egui recomputes `repeat`
                    // (e.g. when the first keydown occurred outside our window).
                    if key == egui::Key::Enter && pressed
                        && (self.composing || (*repeat && !self.raw.modifiers.shift))
                    {
                        return;
                    }
                    // egui recomputes `repeat` from its own key state. A native
                    // repeat after focus changes must never become a second ESC.
                    if key == egui::Key::Escape && pressed && *repeat {
                        return;
                    }
                    self.raw.events.push(egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: *repeat,
                        modifiers: self.raw.modifiers,
                    });
                    if pressed && self.raw.modifiers.command {
                        match key {
                            egui::Key::C => self.raw.events.push(egui::Event::Copy),
                            egui::Key::X => self.raw.events.push(egui::Event::Cut),
                            _ => {}
                        }
                    }
                }
            }
            Event::TextEditing { text, .. } => {
                if text.is_empty() {
                    if self.composing {
                        self.raw.events.push(egui::Event::Ime(egui::ImeEvent::Preedit(String::new())));
                        self.raw.events.push(egui::Event::Ime(egui::ImeEvent::Disabled));
                        self.composing = false;
                    }
                    return;
                }
                if !self.composing {
                    self.raw
                        .events
                        .push(egui::Event::Ime(egui::ImeEvent::Enabled));
                    self.composing = true;
                }
                self.raw
                    .events
                    .push(egui::Event::Ime(egui::ImeEvent::Preedit(text.clone())));
            }
            Event::TextInput { text, .. } => {
                if self.composing {
                    self.raw
                        .events
                        .push(egui::Event::Ime(egui::ImeEvent::Commit(text.clone())));
                    self.raw
                        .events
                        .push(egui::Event::Ime(egui::ImeEvent::Disabled));
                    self.composing = false;
                } else if (!self.raw.modifiers.ctrl || self.raw.modifiers.alt)
                    && !self.raw.modifiers.mac_cmd
                {
                    self.raw.events.push(egui::Event::Text(text.clone()));
                }
            }
            Event::Window {
                win_event: WindowEvent::MouseLeave,
                ..
            } => self.raw.events.push(egui::Event::PointerGone),
            Event::Window {
                win_event: WindowEvent::FocusGained,
                ..
            } => {
                self.raw.focused = true;
                self.raw.events.push(egui::Event::WindowFocused(true));
            }
            Event::Window {
                win_event: WindowEvent::FocusLost,
                ..
            } => {
                self.raw.focused = false;
                self.raw.modifiers = egui::Modifiers::NONE;
                if self.composing {
                    self.raw.events.push(egui::Event::Ime(egui::ImeEvent::Disabled));
                    self.composing = false;
                }
                self.raw.events.push(egui::Event::WindowFocused(false));
            }
            _ => {}
        }
    }
}

fn modifiers(value: Mod) -> egui::Modifiers {
    let ctrl = value.intersects(Mod::LCTRLMOD | Mod::RCTRLMOD);
    let mac_cmd = cfg!(target_os = "macos") && value.intersects(Mod::LGUIMOD | Mod::RGUIMOD);
    egui::Modifiers {
        alt: value.intersects(Mod::LALTMOD | Mod::RALTMOD),
        shift: value.intersects(Mod::LSHIFTMOD | Mod::RSHIFTMOD),
        ctrl,
        mac_cmd,
        command: if cfg!(target_os = "macos") {
            mac_cmd
        } else {
            ctrl
        },
    }
}

fn key(code: Keycode) -> Option<egui::Key> {
    use egui::Key;
    Some(match code {
        Keycode::Left => Key::ArrowLeft,
        Keycode::Right => Key::ArrowRight,
        Keycode::Up => Key::ArrowUp,
        Keycode::Down => Key::ArrowDown,
        Keycode::Return | Keycode::KpEnter => Key::Enter,
        Keycode::Kp0 => Key::Num0,
        Keycode::Kp1 => Key::Num1,
        Keycode::Kp2 => Key::Num2,
        Keycode::Kp3 => Key::Num3,
        Keycode::Kp4 => Key::Num4,
        Keycode::Kp5 => Key::Num5,
        Keycode::Kp6 => Key::Num6,
        Keycode::Kp7 => Key::Num7,
        Keycode::Kp8 => Key::Num8,
        Keycode::Kp9 => Key::Num9,
        _ => Key::from_name(&code.name())?,
    })
}

fn system_cursor(icon: egui::CursorIcon) -> SystemCursor {
    use egui::CursorIcon as C;
    match icon {
        C::PointingHand | C::Grab => SystemCursor::Hand,
        C::Text | C::VerticalText => SystemCursor::IBeam,
        C::Crosshair => SystemCursor::Crosshair,
        C::Grabbing | C::Move | C::AllScroll => SystemCursor::SizeAll,
        C::ResizeHorizontal | C::ResizeEast | C::ResizeWest => SystemCursor::SizeWE,
        C::ResizeVertical | C::ResizeNorth | C::ResizeSouth => SystemCursor::SizeNS,
        C::ResizeNeSw | C::ResizeNorthEast | C::ResizeSouthWest => SystemCursor::SizeNESW,
        C::ResizeNwSe | C::ResizeNorthWest | C::ResizeSouthEast => SystemCursor::SizeNWSE,
        C::NoDrop | C::NotAllowed => SystemCursor::No,
        C::Wait => SystemCursor::Wait,
        C::Progress => SystemCursor::WaitArrow,
        _ => SystemCursor::Arrow,
    }
}

#[cfg(test)]
#[path = "../tests/unit/native/tests.rs"]
mod tests;
