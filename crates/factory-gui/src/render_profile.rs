//! One-shot, opt-in render diagnostics. Records timings and call sites only.
//! A `render-profile.request` file in the desktop data directory enables a
//! 20-second capture, including in an already running GUI. Native file
//! notifications, process sampling and file writes stay off the UI thread.
mod requests;
pub(crate) use requests::Requests;

use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::{BufWriter, Write},
    sync::mpsc::{self, SyncSender},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

thread_local! {
    static ACTIVE: RefCell<Option<Vec<(&'static str, Timing)>>> = const { RefCell::new(None) };
}

#[derive(Clone, Copy)]
struct Point {
    wall: Instant,
    cpu: Option<Duration>,
}

impl Point {
    fn now() -> Self {
        Self {
            wall: Instant::now(),
            cpu: thread_cpu_time(),
        }
    }
    fn elapsed(self) -> Timing {
        Timing {
            wall: self.wall.elapsed(),
            cpu: thread_cpu_time()
                .zip(self.cpu)
                .map(|(now, then)| now.saturating_sub(then)),
        }
    }
}

use factory_platform::resources::thread_cpu_time;

#[derive(Clone, Copy)]
struct Timing {
    wall: Duration,
    cpu: Option<Duration>,
}

/// Disabled spans do not read clocks or allocate.
pub(crate) struct Span {
    name: &'static str,
    start: Option<Point>,
}

impl Span {
    pub fn new(name: &'static str) -> Self {
        let enabled = ACTIVE.with(|active| active.borrow().is_some());
        Self {
            name,
            start: enabled.then(Point::now),
        }
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        if let Some(start) = self.start.take() {
            let timing = start.elapsed();
            ACTIVE.with(|active| {
                if let Some(rows) = active.borrow_mut().as_mut() {
                    rows.push((self.name, timing));
                }
            });
        }
    }
}

pub(crate) struct Frame {
    start: Point,
}

impl Frame {
    pub fn finish(self) -> Sample {
        self.finish_as("frame.total")
    }

    pub fn finish_as(self, name: &'static str) -> Sample {
        let total = self.start.elapsed();
        let mut rows = ACTIVE
            .with(|active| active.borrow_mut().take())
            .unwrap_or_default();
        rows.push((name, total));
        Sample(rows)
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        ACTIVE.with(|active| *active.borrow_mut() = None);
    }
}

pub(crate) struct Sample(Vec<(&'static str, Timing)>);

/// A completed worker operation, attributed when its result reaches this frame.
pub(crate) fn worker_timing(name: &'static str, wall: Duration) {
    ACTIVE.with(|active| {
        if let Some(rows) = active.borrow_mut().as_mut() {
            rows.push((name, Timing { wall, cpu: None }));
        }
    });
}

#[derive(Default)]
struct Total {
    calls: u64,
    wall: Duration,
    cpu: Option<Duration>,
    max_wall: Duration,
}

impl Total {
    fn add(&mut self, timing: Timing) {
        self.calls += 1;
        self.wall += timing.wall;
        self.max_wall = self.max_wall.max(timing.wall);
        self.cpu = match (self.cpu, timing.cpu) {
            (Some(total), Some(cpu)) => Some(total + cpu),
            (None, Some(cpu)) if self.calls == 1 => Some(cpu),
            _ => None,
        };
    }

    fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "calls": self.calls,
            "wall_ms": self.wall.as_secs_f64() * 1000.0,
            "max_wall_ms": self.max_wall.as_secs_f64() * 1000.0,
            "cpu_ms": self.cpu.map(|cpu| cpu.as_secs_f64() * 1000.0),
        })
    }
}

#[derive(Default)]
struct Window {
    frames: u64,
    immediate_frames: u64,
    input_events: u64,
    wake_events: u64,
    event_kinds: BTreeMap<&'static str, u64>,
    shapes: u64,
    views: BTreeMap<String, u64>,
    stages: BTreeMap<&'static str, Total>,
    causes: BTreeMap<String, u64>,
    resources: Resources,
}

#[derive(Default, serde::Serialize)]
pub(crate) struct Resources {
    pub textures: usize,
    pub texture_bytes: usize,
    pub thumbnail_entries: usize,
    pub thumbnail_pending: usize,
    pub dimension_entries: usize,
}

impl Resources {
    pub fn collect(ctx: &egui::Context, app: &crate::app::App) -> Self {
        let manager = ctx.tex_manager();
        let manager = manager.read();
        Self {
            textures: manager.num_allocated(),
            texture_bytes: manager.allocated().map(|(_, meta)| meta.bytes_used()).sum(),
            thumbnail_entries: app.previews.len(),
            thumbnail_pending: app
                .previews
                .iter()
                .filter(|(_, value)| value.is_none())
                .count(),
            dimension_entries: app.preview_dimensions.len(),
        }
    }
}

pub(crate) struct Profiler {
    deadline: Instant,
    since: Instant,
    sender: Option<SyncSender<String>>,
    windows: BTreeMap<u32, Window>,
    devices: BTreeMap<u32, serde_json::Value>,
}

impl Profiler {
    pub fn next_flush(&self) -> Option<Instant> {
        self.sender
            .as_ref()
            .map(|_| self.deadline.min(self.since + Duration::from_secs(2)))
    }

    fn open_request(directory: &std::path::Path) -> std::io::Result<Option<Self>> {
        let request = directory.join("render-profile.request");
        if !request.is_file() {
            return Ok(None);
        }
        let mut stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        // A second capture can start in the same clock tick. Reserve a
        // distinct file without overwriting the first or stopping the watcher.
        let (file, path) = loop {
            let path = directory.join(format!(
                "render-profile-{}-{stamp}.jsonl",
                std::process::id()
            ));
            match options.open(&path) {
                Ok(file) => break (file, path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => stamp += 1,
                Err(error) => return Err(error),
            }
        };
        let (sender, receiver) = mpsc::sync_channel::<String>(8);
        std::thread::Builder::new()
            .name("render-profile-writer".into())
            .spawn(move || {
                let mut writer = BufWriter::new(file);
                for record in receiver {
                    let mut record: serde_json::Value = match serde_json::from_str(&record) {
                        Ok(record) => record,
                        Err(error) => {
                            eprintln!("YoloForge render profile record: {error}");
                            break;
                        }
                    };
                    if let Some((resident, virtual_bytes)) =
                        factory_platform::resources::current_process_memory()
                    {
                        record["process_memory"] = serde_json::json!({
                            "resident_bytes": resident, "virtual_bytes": virtual_bytes,
                        });
                    }
                    if writeln!(writer, "{record}")
                        .and_then(|_| writer.flush())
                        .is_err()
                    {
                        break;
                    }
                }
            })?;
        fs::remove_file(request)?;
        eprintln!("YoloForge render profile (20 seconds): {}", path.display());
        let now = Instant::now();
        Ok(Some(Self {
            deadline: now + Duration::from_secs(20),
            since: now,
            sender: Some(sender),
            windows: BTreeMap::new(),
            devices: BTreeMap::new(),
        }))
    }

    pub fn begin(&self) -> Option<Frame> {
        if self.sender.is_none() || Instant::now() >= self.deadline {
            return None;
        }
        ACTIVE.with(|active| *active.borrow_mut() = Some(Vec::new()));
        Some(Frame {
            start: Point::now(),
        })
    }

    pub fn event(&mut self, id: u32, kind: &'static str) {
        if self.sender.is_none() || Instant::now() >= self.deadline {
            return;
        }
        let window = self.windows.entry(id).or_default();
        if kind == "wake" {
            window.wake_events += 1;
        } else {
            window.input_events += 1;
        }
        *window.event_kinds.entry(kind).or_default() += 1;
    }

    pub fn has_device(&self, id: u32) -> bool {
        self.devices.contains_key(&id)
    }

    pub fn device(&mut self, id: u32, device: serde_json::Value) {
        self.devices.insert(id, device);
    }

    pub fn activate(&mut self, now: Instant) {
        self.since = now;
        self.deadline = now + Duration::from_secs(20);
    }

    pub fn finish(&mut self, now: Instant) {
        self.deadline = now;
        self.flush(now);
    }

    pub fn resources(&mut self, id: u32, resources: Resources) {
        self.windows.entry(id).or_default().resources = resources;
    }

    pub fn record(
        &mut self,
        id: u32,
        view: &str,
        sample: Sample,
        shapes: usize,
        immediate: bool,
        causes: Vec<egui::RepaintCause>,
    ) {
        let window = self.windows.entry(id).or_default();
        window.frames += 1;
        window.immediate_frames += u64::from(immediate);
        window.shapes += shapes as u64;
        *window.views.entry(view.into()).or_default() += 1;
        for (stage, timing) in sample.0 {
            window.stages.entry(stage).or_default().add(timing);
        }
        for cause in causes {
            *window.causes.entry(format!("{cause:?}")).or_default() += 1;
        }
    }

    pub fn record_input(&mut self, id: u32, sample: Sample) {
        let window = self.windows.entry(id).or_default();
        for (stage, timing) in sample.0 {
            window.stages.entry(stage).or_default().add(timing);
        }
    }

    pub fn flush(&mut self, now: Instant) {
        if self.sender.is_none()
            || now.duration_since(self.since) < Duration::from_secs(2) && now < self.deadline
        {
            return;
        }
        let elapsed = now.duration_since(self.since).as_secs_f64();
        for (id, window) in std::mem::take(&mut self.windows) {
            let stages: BTreeMap<_, _> = window
                .stages
                .iter()
                .map(|(name, total)| (*name, total.json()))
                .collect();
            let cpu_percent = [
                "frame.total",
                "background.total",
                "input.total",
                "event.poll",
                "event.wait",
            ]
            .iter()
            .filter_map(|stage| window.stages.get(stage).and_then(|total| total.cpu))
            .reduce(|total, cpu| total + cpu)
            .map(|cpu| cpu.as_secs_f64() / elapsed * 100.0);
            let record = serde_json::json!({
                "window": id, "interval_s": elapsed, "frames": window.frames,
                "fps": window.frames as f64 / elapsed, "cpu_percent": cpu_percent,
                "immediate_frames": window.immediate_frames,
                "input_events": window.input_events, "wake_events": window.wake_events,
                "event_kinds": window.event_kinds,
                "shapes": window.shapes, "views": window.views,
                "device": self.devices.get(&id),
                "resources": window.resources,
                "stages": stages, "repaint_causes": window.causes,
            });
            // A slow disk or full diagnostics queue must never stall rendering.
            let _ = self.sender.as_ref().unwrap().try_send(record.to_string());
        }
        self.since = now;
        if now >= self.deadline {
            self.sender = None;
            self.devices.clear();
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/render_profile/tests.rs"]
mod tests;
