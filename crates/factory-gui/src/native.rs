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
#[test]
fn clipboard_file_list_decodes_local_paths_only() {
    #[cfg(windows)]
    let (uri, path) = ("file:///C:/Temp/zwei%20Worte.txt", r"C:\Temp\zwei Worte.txt");
    #[cfg(not(windows))]
    let (uri, path) = ("file:///tmp/zwei%20Worte.txt", "/tmp/zwei Worte.txt");

    let clipboard = format!("copy\r\n# comment\r\n{uri}\r\nhttps://example.org/file\r\n");
    assert_eq!(clipboard_file_paths(&clipboard), [PathBuf::from(path)]);
}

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
pub(crate) fn clipboard_text_events(target: factory_core::RequestId, text: String) -> Vec<egui::Event> {
    let mut input = NativeInput::default();
    assert!(input.paste(Some(target), || Ok(None), || Some(text)).is_none());
    input.raw.take().events
}

#[cfg(test)]
pub(crate) fn enter_key_events(
    keycode: Keycode,
    keymod: Mod,
    repeat: bool,
) -> Vec<egui::Event> {
    let mut input = NativeInput::default();
    let down = Event::KeyDown {
        timestamp: 0, window_id: 1, keycode: Some(keycode), scancode: None,
        keymod, repeat, which: 0, raw: 0,
    };
    input.event(&down, 1, 1.0);
    if !repeat {
        let up = Event::KeyUp {
            timestamp: 0, window_id: 1, keycode: Some(keycode), scancode: None,
            keymod, repeat: false, which: 0, raw: 0,
        };
        input.event(&up, 1, 1.0);
    }
    input.raw.take().events
}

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
mod tests {
    #[test]
    fn event_wait_preserves_future_deadlines_without_zero_timeout_polling() {
        for nanos in [1, 999_999, 1_000_000, 1_000_001, 8_333_333, 500_000_000] {
            let delay = Duration::from_nanos(nanos);
            let wait = event_wait_duration(delay);
            assert!(wait >= delay);
            assert!(wait - delay < Duration::from_millis(1));
            assert_eq!(wait.subsec_nanos() % 1_000_000, 0);
        }
        assert_eq!(event_wait_duration(Duration::ZERO), Duration::ZERO);
        assert_eq!(event_wait_duration(Duration::MAX), Duration::from_millis(i32::MAX as u64));
    }

    #[test]
    fn display_refresh_prediction_keeps_delayed_animation_repaints_delayed() {
        for hz in [60.0, 120.0, 144.0] {
            assert_eq!(predicted_frame_seconds(Some(hz)), 1.0 / hz);
        }
        for hz in [None, Some(0.0), Some(-1.0), Some(f32::NAN), Some(f32::INFINITY)] {
            assert_eq!(predicted_frame_seconds(hz), 1.0 / 60.0);
        }
        let ctx = egui::Context::default();
        for frame in 0..4 {
            let input = egui::RawInput {
                time: Some(frame as f64 / 120.0),
                predicted_dt: predicted_frame_seconds(Some(120.0)),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                ctx.request_repaint_after(Duration::from_millis(16));
            });
            if frame >= 2 {
                let delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
                assert!(delay > Duration::ZERO && delay <= Duration::from_millis(16), "{delay:?}");
            }
        }
    }

    use super::*;

    #[test]
    fn repaint_deadlines_do_not_redraw_unrelated_project_windows() {
        let now = Instant::now();
        let mut a = RepaintSchedule::new(now);
        let mut b = RepaintSchedule::new(now);
        a.painted(now, Duration::MAX);
        b.painted(now, Duration::MAX);
        for millis in 1..100 {
            let frame = now + Duration::from_millis(millis);
            a.request(frame);
            assert!(a.due(frame));
            assert!(!b.due(frame), "events for A must not redraw B");
            a.painted(frame, Duration::MAX);
        }
        assert!(b.due(now + Duration::from_millis(500)),
            "background housekeeping must continue without events");
    }

    #[test]
    fn repaint_wakes_coalesce_and_ignore_already_rendered_passes() {
        let now = Instant::now();
        let mut schedule = RepaintSchedule::new(now);
        schedule.painted(now, Duration::MAX);
        for _ in 0..100 {
            schedule.wake(now, 7, 9);
        }
        assert!(!schedule.due(now), "old queued wakes must not create redraw loops");
        schedule.wake(now + Duration::from_millis(80), 9, 9);
        schedule.wake(now + Duration::from_millis(40), 9, 10);
        schedule.wake(now + Duration::from_millis(100), 9, 10);
        assert_eq!(schedule.delay(now), Duration::from_millis(40));
        assert!(!schedule.due(now + Duration::from_millis(39)));
        assert!(schedule.due(now + Duration::from_millis(40)));
        schedule.painted(now + Duration::from_millis(40), Duration::MAX);
        assert!(!schedule.due(now + Duration::from_millis(40)));
    }

    #[test]
    fn repaint_schedule_keeps_animation_input_and_background_wakes_responsive() {
        let now = Instant::now();
        let mut schedule = RepaintSchedule::new(now);
        assert!(schedule.due(now), "new windows need their first frame");
        schedule.painted(now, Duration::from_millis(33));
        assert_eq!(schedule.delay(now), Duration::from_millis(33));
        // A backend message can arrive while there is no native input.
        schedule.wake(now + Duration::from_millis(10), 12, 12);
        assert_eq!(schedule.delay(now), Duration::from_millis(10));
        // User input must never wait for the pending animation deadline.
        schedule.request(now);
        assert!(schedule.due(now));
        schedule.painted(now, Duration::ZERO);
        assert!(schedule.due(now), "an explicit immediate repaint stays immediate");
    }

    #[test]
    fn project_windows_open_once_activate_existing_and_ignore_current_selection() {
        let a = factory_core::ProjectId::new();
        let b = factory_core::ProjectId::new();
        let mut registry = std::collections::BTreeMap::from([(41, Some(a))]);
        assert_eq!(project_selection(Some(a), a, registry.iter().map(|(&id, &p)| (id, p))),
            ProjectSelection::Unchanged);
        assert_eq!(project_selection(Some(a), b, registry.iter().map(|(&id, &p)| (id, p))),
            ProjectSelection::Open(b));
        registry.insert(72, Some(b));
        for _ in 0..3 {
            assert_eq!(project_selection(Some(a), b, registry.iter().map(|(&id, &p)| (id, p))),
                ProjectSelection::Activate(72));
            assert_eq!(registry.len(), 2);
        }
        registry.remove(&72);
        assert_eq!(project_selection(Some(a), b, registry.iter().map(|(&id, &p)| (id, p))),
            ProjectSelection::Open(b));
    }

    #[test]
    fn project_window_selection_preserves_navigation_tabs_and_unsent_input() {
        let mut a = crate::tests::fixture();
        a.native_project_windows = true;
        let project_a = a.settings.project.unwrap();
        let project_b = factory_core::ProjectId::new();
        let root = a.snapshot.as_ref().unwrap().commands[0].session_root();
        a.open_session(project_a, root);
        a.query = "window A".into();
        a.new_task();
        let Some(crate::dialogs::Dialog::Task(task)) = &mut a.dialog else { panic!() };
        task.draft.prompt = "unsent in A".into();
        let draft_id = task.id;
        let active_tab = a.active_tab;
        let page = a.settings.page;
        a.select_project(Some(project_a));
        assert_eq!(a.project_window_request, None);
        a.select_project(Some(project_b));
        assert_eq!(a.project_window_request.take(), Some(project_b));
        let mut b = App::project_window(&egui::Context::default(), &a, project_b);
        assert_eq!(a.settings.project, Some(project_a));
        assert_eq!(a.query, "window A");
        assert_eq!(a.settings.page, page);
        assert_eq!(a.active_tab, active_tab);
        assert_eq!(a.tabs.len(), 1);
        assert!(b.tabs.is_empty());
        assert!(b.dialog.is_none());
        assert!(b.query.is_empty());
        assert_eq!(b.settings.page, crate::model::Page::Overview);
        b.query = "window B".into();
        b.new_task();
        let Some(crate::dialogs::Dialog::Task(task)) = &mut b.dialog else { panic!() };
        task.draft.prompt = "unsent in B".into();
        assert_ne!(task.id, draft_id);
        let data = DesktopData::new(&a, 41);
        data.enter(&mut b);
        assert_eq!(b.query, "window B");
        assert_eq!(b.settings.project, Some(project_b));
        let Some(crate::dialogs::Dialog::Task(task)) = &a.dialog else { panic!() };
        assert_eq!(task.draft.prompt, "unsent in A");
        let Some(crate::dialogs::Dialog::Task(task)) = &b.dialog else { panic!() };
        assert_eq!(task.draft.prompt, "unsent in B");
        // The initial snapshot is immutable shared data; view-local updates use COW.
        assert!(Arc::ptr_eq(a.snapshot.as_ref().unwrap(), b.snapshot.as_ref().unwrap()));
        Arc::make_mut(b.snapshot.as_mut().unwrap()).tickets.clear();
        assert!(!a.snapshot.as_ref().unwrap().tickets.is_empty());
    }

    #[test]
    fn project_windows_share_settings_and_request_ids_without_retrying_peer_writes() {
        let mut a = crate::tests::fixture();
        let mut b = App::project_window(&egui::Context::default(), &a, factory_core::ProjectId::new());
        let mut data = DesktopData::new(&a, 41);
        a.settings.task_keep_open = true;
        a.in_flight.insert(a.next_request);
        a.next_request += 1;
        data.leave(&a, 41);
        data.enter(&mut b);
        assert!(b.settings.task_keep_open);
        assert_eq!(b.next_request, a.next_request);
        assert_eq!(b.in_flight, a.in_flight);
        let b_request = b.next_request;
        b.in_flight.insert(b_request);
        b.next_request += 1;
        data.leave(&b, 72);
        data.close(41);
        data.enter(&mut b);
        assert_eq!(b.in_flight, std::collections::BTreeSet::from([b_request]));
        assert_eq!(data.next_request, b_request + 1);
    }

    #[test]
    fn project_window_close_persists_input_without_chat_or_intent_lifecycle_requests() {
        let mut app = crate::tests::fixture();
        let snapshot = app.snapshot.clone().unwrap();
        app.new_task();
        let Some(crate::dialogs::Dialog::Task(task)) = &mut app.dialog else { panic!() };
        task.draft.prompt = "keep this when closing".into();
        let project = task.draft.project;
        app.persist_window_drafts();
        assert!(app.dialog.is_none());
        assert!(app.settings.task_drafts.iter().any(|draft|
            draft.project == project && draft.prompt == "keep this when closing"));
        assert!(app.settings.pending.is_empty(), "closing must not cancel, delete or finish server work");
        assert!(Arc::ptr_eq(app.snapshot.as_ref().unwrap(), &snapshot));
    }

    #[test]
    fn project_window_events_target_only_their_sdl_id_including_close_and_focus() {
        let mut inputs = std::collections::BTreeMap::from([
            (41, NativeInput::default()), (72, NativeInput::default()),
        ]);
        let events = [
            Event::TextInput { timestamp: 0, window_id: 72, text: "B".into() },
            Event::DropBegin { timestamp: 0, window_id: 41 },
            Event::Window { timestamp: 0, window_id: 72, win_event: WindowEvent::FocusGained },
            Event::Window { timestamp: 0, window_id: 72, win_event: WindowEvent::CloseRequested },
            Event::TextInput { timestamp: 0, window_id: 999, text: "stale".into() },
        ];
        let mut closed = Vec::new();
        for event in events {
            let id = match window_event_target(&event) {
                WindowEventTarget::Close(id) => { closed.push(id); continue; }
                WindowEventTarget::Input(id) => id,
                _ => continue,
            };
            let Some(input) = inputs.get_mut(&id) else { continue; };
            input.event(&event, id, 1.0);
        }
        assert_eq!(window_event_target(&Event::Quit { timestamp: 0 }), WindowEventTarget::Quit);
        assert_eq!(closed, [72]);
        assert!(inputs[&41].dragging);
        assert!(!inputs[&72].dragging);
        assert!(!inputs[&41].raw.events.iter().any(|e| matches!(e, egui::Event::Text(_))));
        assert!(inputs[&72].raw.events.contains(&egui::Event::Text("B".into())));
        assert!(inputs[&72].raw.events.contains(&egui::Event::WindowFocused(true)));
    }

    fn wheel(x: f32, y: f32, direction: sdl3::mouse::MouseWheelDirection) -> Event {
        Event::MouseWheel {
            timestamp: 0, window_id: 1, which: 0, x, y, direction,
            mouse_x: 0.0, mouse_y: 0.0, integer_x: 0, integer_y: 0,
        }
    }

    #[test]
    fn native_wheel_translates_both_axes_and_preserves_fractional_motion() {
        use sdl3::mouse::MouseWheelDirection::{Flipped, Normal};
        for (x, y) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0),
            (0.25, -0.5), (-0.25, 0.5), (0.0, 0.0)]
        {
            for (direction, sign) in [(Normal, 1.0), (Flipped, -1.0)] {
                let mut input = NativeInput::default();
                input.raw.modifiers = egui::Modifiers::SHIFT;
                input.event(&wheel(x, y, direction), 1, 2.0);
                assert_eq!(input.raw.events, [egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: egui::vec2(-x * sign, y * sign),
                    modifiers: egui::Modifiers::SHIFT,
                }], "SDL {direction:?}, ({x}, {y})");
            }
        }
        let mut input = NativeInput::default();
        input.event(&wheel(1.0, -1.0, Normal), 2, 1.0);
        assert!(input.raw.events.is_empty(), "ignore events for other windows");
    }

    #[test]
    fn native_wheel_scrolls_overview_consistently_on_both_axes() {
        use sdl3::mouse::MouseWheelDirection::{Flipped, Normal};
        for (direction, sign) in [(Normal, 1.0), (Flipped, -1.0)] {
            let mut app = crate::tests::fixture();
            app.settings.page = crate::model::Page::Overview;
            app.factory_flow.motion = false;
            let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
            let mut ticket = snapshot.tickets[0].clone();
            ticket.status = factory_core::TicketState::WaitingAcceptance;
            snapshot.tickets = (0..8).map(|_| {
                let mut ticket = ticket.clone();
                ticket.id = factory_core::TicketId::new();
                ticket
            }).collect();
            let ctx = app.backend.context().clone();
            let draw = |app: &mut App, events| {
                let _ = ctx.run(egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO, egui::vec2(800.0, 400.0))),
                    events,
                    ..Default::default()
                }, |ctx| app.draw_shell(ctx));
            };
            draw(&mut app, vec![]);
            let header = || ctx.data(|d| d.get_temp::<egui::Rect>(
                egui::Id::new(("test-flow-lane", "routing")))).unwrap();
            let viewport = ctx.data(|d| d.get_temp::<egui::Rect>(
                egui::Id::new("test-flow-scroll-rect"))).unwrap();
            let origin = header();
            for forward in [true, false] {
                let before = header();
                let amount = if forward { 2.0 } else { -2.0 };
                let mut input = NativeInput::default();
                input.raw.events.push(egui::Event::PointerMoved(viewport.center()));
                input.event(&wheel(amount * sign, -amount * sign, direction), 1, 1.0);
                draw(&mut app, input.raw.events);
                for _ in 0..30 { draw(&mut app, vec![]); }
                let after = header();
                if forward {
                    assert!(after.left() < before.left(), "SDL right must scroll right ({direction:?})");
                    assert!(after.top() < before.top(), "SDL down must scroll down ({direction:?})");
                } else {
                    assert!(after.left() > before.left(), "SDL left must scroll left ({direction:?})");
                    assert!(after.top() > before.top(), "SDL up must scroll up ({direction:?})");
                    assert!((after.min - origin.min).length() < 1.0);
                }
            }
        }
    }

    #[test]
    fn application_icon_has_native_rgba_pixels_and_transparency() {
        let icon = application_icon().unwrap();
        assert_eq!(icon.dimensions(), (256, 256));
        assert_eq!(icon.as_raw().len(), 256 * 256 * 4);
        assert!(icon.pixels().any(|pixel| pixel[3] == 0));
        assert!(icon.pixels().any(|pixel| pixel[3] == 255));
    }

    #[test]
    fn native_paste_prefers_images_only_for_an_editable_task() {
        let mut app = crate::tests::fixture();
        let mut input = NativeInput::default();
        let text = || Some("Zeile 1\r\nZeile 2".into());
        assert!(input.paste(app.clipboard_image_target(), || panic!("No task target"), text).is_none());
        assert_eq!(input.raw.take().events, [egui::Event::Paste("Zeile 1\nZeile 2".into())]);

        app.new_task();
        let target = app.clipboard_image_target().unwrap();
        let payload = ClipboardImage { name: "Zwischenablage.png", bytes: vec![1, 2, 3] };
        let result = input.paste(Some(target), || Ok(Some(payload)), || panic!("Do not also paste text"));
        let (recipient, image) = result.unwrap();
        assert_eq!(recipient, target);
        assert_eq!(image.unwrap().bytes, [1, 2, 3]);
        assert!(input.raw.take().events.is_empty());
        assert!(input.paste(Some(target), || Ok(None), text).is_none());
        assert_eq!(input.raw.take().events, [egui::Event::Paste("Zeile 1\nZeile 2".into())]);

        if let Some(crate::dialogs::Dialog::Task(task)) = &mut app.dialog {
            task.read_only = true;
        }
        assert!(app.clipboard_image_target().is_none());
        if let Some(crate::dialogs::Dialog::Task(task)) = &mut app.dialog {
            task.read_only = false;
            task.request = Some(1);
        }
        assert!(app.clipboard_image_target().is_none());
    }

    #[test]
    fn native_paste_routes_question_images_without_inserting_text() {
        let mut input = NativeInput::default();
        let target = crate::backend::AttachmentTarget::Question(factory_core::QuestionId::new());
        let payload = ClipboardImage { name: "answer.png", bytes: vec![1, 2, 3] };
        let (recipient, image) = input.paste(Some(target), || Ok(Some(payload)),
            || panic!("An image answer must not also insert clipboard text")).unwrap();
        assert_eq!(recipient, target);
        assert_eq!(image.unwrap().bytes, [1, 2, 3]);
        assert!(input.raw.events.is_empty());
    }

    #[test]
    fn paste_shortcut_ignores_other_windows_and_key_repeats() {
        let command = if cfg!(target_os = "macos") { Mod::LGUIMOD } else { Mod::LCTRLMOD };
        let event = |window_id, keymod, repeat| Event::KeyDown {
            timestamp: 0,
            window_id,
            keycode: Some(Keycode::V),
            scancode: None,
            keymod,
            repeat,
            which: 0,
            raw: 0,
        };
        assert_eq!(paste_shortcut(&event(1, command, false), 1), Some(false));
        assert_eq!(paste_shortcut(&event(1, command | Mod::LSHIFTMOD, false), 1), Some(true));
        assert_eq!(paste_shortcut(&event(2, command, false), 1), None);
        assert_eq!(paste_shortcut(&event(1, command, true), 1), None);
    }

    #[test]
    fn escape_forwards_physical_presses_but_not_native_repeats() {
        let mut input = NativeInput::default();
        let down = |window_id, repeat| Event::KeyDown {
            timestamp: 0, window_id, keycode: Some(Keycode::Escape), scancode: None,
            keymod: Mod::NOMOD, repeat, which: 0, raw: 0,
        };
        // A held key can first reach this window as a repeat after a focus change.
        input.event(&down(1, true), 1, 1.0);
        input.event(&down(2, false), 1, 1.0);
        assert!(input.raw.events.is_empty());
        let up = Event::KeyUp {
            timestamp: 0, window_id: 1, keycode: Some(Keycode::Escape), scancode: None,
            keymod: Mod::NOMOD, repeat: false, which: 0, raw: 0,
        };
        for _ in 0..2 {
            input.event(&down(1, false), 1, 1.0);
            input.event(&down(1, true), 1, 1.0);
            input.event(&up, 1, 1.0);
        }
        assert_eq!(input.raw.events.len(), 4);
        for (index, event) in input.raw.events.iter().enumerate() {
            assert!(matches!(event, egui::Event::Key {
                key: egui::Key::Escape, pressed, repeat: false, modifiers, ..
            } if *pressed == (index % 2 == 0) && *modifiers == egui::Modifiers::NONE));
        }
    }

    #[test]
    fn enter_during_ime_composition_is_not_forwarded_as_a_submit_key() {
        let mut input = NativeInput::default();
        let preedit = |text: &str| Event::TextEditing {
            timestamp: 0, window_id: 1, text: text.into(), start: 0, length: 0,
        };
        let enter = Event::KeyDown {
            timestamp: 0, window_id: 1, keycode: Some(Keycode::Return), scancode: None,
            keymod: Mod::NOMOD, repeat: false, which: 0, raw: 0,
        };
        input.event(&preedit("ka"), 1, 1.0);
        input.raw.take();
        input.event(&enter, 1, 1.0);
        input.event(&Event::TextInput { timestamp: 0, window_id: 1, text: "か".into() }, 1, 1.0);
        assert_eq!(input.raw.take().events, [
            egui::Event::Ime(egui::ImeEvent::Commit("か".into())),
            egui::Event::Ime(egui::ImeEvent::Disabled),
        ]);

        input.event(&preedit("a"), 1, 1.0);
        input.event(&preedit(""), 1, 1.0);
        input.raw.take();
        input.event(&enter, 1, 1.0);
        assert!(matches!(input.raw.take().events.as_slice(), [egui::Event::Key {
            key: egui::Key::Enter, pressed: true, ..
        }]));
    }

    #[test]
    fn wayland_drag_enter_leave_and_multi_file_drop_reach_egui() {
        let mut input = NativeInput::default();
        input.event(
            &Event::DropBegin {
                timestamp: 0,
                window_id: 1,
            },
            1,
            1.0,
        );
        assert!(input.dragging && input.raw.hovered_files.len() == 1);
        assert!(input.raw.dropped_files.is_empty());
        input.raw.take();
        for filename in ["/tmp/Bild Grüße.png", "/tmp/Notizen.txt"] {
            input.event(
                &Event::DropFile {
                    timestamp: 0,
                    window_id: 1,
                    filename: filename.into(),
                },
                1,
                1.0,
            );
        }
        input.event(
            &Event::DropComplete {
                timestamp: 0,
                window_id: 1,
            },
            1,
            1.0,
        );
        assert!(!input.dragging && input.raw.hovered_files.is_empty());
        assert_eq!(input.raw.dropped_files.len(), 2);
        assert_eq!(
            input.raw.dropped_files[0].path,
            Some(PathBuf::from("/tmp/Bild Grüße.png"))
        );
        assert!(input.raw.take().dropped_files.len() == 2);
        assert!(input.raw.dropped_files.is_empty());
        input.event(
            &Event::DropBegin {
                timestamp: 0,
                window_id: 1,
            },
            1,
            1.0,
        );
        input.event(
            &Event::DropComplete {
                timestamp: 0,
                window_id: 1,
            },
            1,
            1.0,
        );
        assert!(input.raw.hovered_files.is_empty() && input.raw.dropped_files.is_empty());
        input.event(
            &Event::DropBegin {
                timestamp: 0,
                window_id: 2,
            },
            1,
            1.0,
        );
        assert!(!input.dragging);
    }
}
