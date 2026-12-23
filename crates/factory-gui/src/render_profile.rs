//! One-shot, opt-in render diagnostics. Records timings and call sites only.
//! A `render-profile.request` file in the desktop data directory enables a
//! 20-second capture on the next start. File writes run off the UI thread.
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
    fn now() -> Self { Self { wall: Instant::now(), cpu: thread_cpu_time() } }
    fn elapsed(self) -> Timing {
        Timing { wall: self.wall.elapsed(), cpu: thread_cpu_time().zip(self.cpu)
            .map(|(now, then)| now.saturating_sub(then)) }
    }
}

#[cfg(target_os = "linux")]
fn thread_cpu_time() -> Option<Duration> {
    let mut time = std::mem::MaybeUninit::<libc::timespec>::uninit();
    // SAFETY: clock_gettime initializes this timespec on success.
    if unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, time.as_mut_ptr()) } != 0 { return None; }
    let time = unsafe { time.assume_init() };
    Some(Duration::new(time.tv_sec.try_into().ok()?, time.tv_nsec.try_into().ok()?))
}

#[cfg(not(target_os = "linux"))]
fn thread_cpu_time() -> Option<Duration> { None }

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
        Self { name, start: enabled.then(Point::now) }
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        if let Some(start) = self.start.take() {
            let timing = start.elapsed();
            ACTIVE.with(|active| {
                if let Some(rows) = active.borrow_mut().as_mut() { rows.push((self.name, timing)); }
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
        let mut rows = ACTIVE.with(|active| active.borrow_mut().take()).unwrap_or_default();
        rows.push((name, total));
        Sample(rows)
    }
}

impl Drop for Frame {
    fn drop(&mut self) { ACTIVE.with(|active| *active.borrow_mut() = None); }
}

pub(crate) struct Sample(Vec<(&'static str, Timing)>);

#[derive(Default)]
struct Total {
    calls: u64,
    wall: Duration,
    cpu: Option<Duration>,
}

impl Total {
    fn add(&mut self, timing: Timing) {
        self.calls += 1;
        self.wall += timing.wall;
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
}

pub(crate) struct Profiler {
    deadline: Instant,
    since: Instant,
    sender: Option<SyncSender<String>>,
    windows: BTreeMap<u32, Window>,
    devices: BTreeMap<u32, serde_json::Value>,
}

impl Profiler {
    pub fn requested() -> Option<Self> {
        match Self::open_request() {
            Ok(profiler) => profiler,
            Err(error) => {
                eprintln!("YoloForge render profiling could not start: {error}");
                None
            }
        }
    }

    fn open_request() -> std::io::Result<Option<Self>> {
        let directory = crate::persistence::data_dir().map_err(std::io::Error::other)?;
        let request = directory.join("render-profile.request");
        if !request.is_file() { return Ok(None); }
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
        let path = directory.join(format!("render-profile-{}-{stamp}.jsonl", std::process::id()));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(&path)?;
        let (sender, receiver) = mpsc::sync_channel::<String>(8);
        std::thread::Builder::new().name("render-profile-writer".into()).spawn(move || {
            let mut writer = BufWriter::new(file);
            for record in receiver {
                if writeln!(writer, "{record}").and_then(|_| writer.flush()).is_err() { break; }
            }
        })?;
        fs::remove_file(request)?;
        eprintln!("YoloForge render profile (20 seconds): {}", path.display());
        let now = Instant::now();
        Ok(Some(Self { deadline: now + Duration::from_secs(20), since: now,
            sender: Some(sender), windows: BTreeMap::new(), devices: BTreeMap::new() }))
    }

    pub fn begin(&self) -> Option<Frame> {
        if self.sender.is_none() || Instant::now() >= self.deadline { return None; }
        ACTIVE.with(|active| *active.borrow_mut() = Some(Vec::new()));
        Some(Frame { start: Point::now() })
    }

    pub fn event(&mut self, id: u32, kind: &'static str) {
        if self.sender.is_none() || Instant::now() >= self.deadline { return; }
        let window = self.windows.entry(id).or_default();
        if kind == "wake" { window.wake_events += 1; } else { window.input_events += 1; }
        *window.event_kinds.entry(kind).or_default() += 1;
    }

    pub fn has_device(&self, id: u32) -> bool { self.devices.contains_key(&id) }

    pub fn device(&mut self, id: u32, device: serde_json::Value) {
        self.devices.insert(id, device);
    }

    pub fn record(&mut self, id: u32, view: &str, sample: Sample,
        shapes: usize, immediate: bool, causes: Vec<egui::RepaintCause>) {
        let window = self.windows.entry(id).or_default();
        window.frames += 1;
        window.immediate_frames += u64::from(immediate);
        window.shapes += shapes as u64;
        *window.views.entry(view.into()).or_default() += 1;
        for (stage, timing) in sample.0 { window.stages.entry(stage).or_default().add(timing); }
        for cause in causes { *window.causes.entry(format!("{cause:?}")).or_default() += 1; }
    }

    pub fn record_input(&mut self, id: u32, sample: Sample) {
        let window = self.windows.entry(id).or_default();
        for (stage, timing) in sample.0 { window.stages.entry(stage).or_default().add(timing); }
    }

    pub fn flush(&mut self, now: Instant) {
        if self.sender.is_none() || now.duration_since(self.since) < Duration::from_secs(2) && now < self.deadline {
            return;
        }
        let elapsed = now.duration_since(self.since).as_secs_f64();
        for (id, window) in std::mem::take(&mut self.windows) {
            let stages: BTreeMap<_, _> = window.stages.iter().map(|(name, total)| (*name, total.json())).collect();
            let cpu_percent = ["frame.total", "input.total", "event.poll", "event.wait"].iter()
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
mod tests {
    use super::*;

    #[test]
    fn spans_are_opt_in_nested_and_reset_after_a_frame() {
        assert!(Span::new("disabled").start.is_none());
        let (sender, _) = mpsc::sync_channel(8);
        let now = Instant::now();
        let profiler = Profiler { deadline: now + Duration::from_secs(20), since: now,
            sender: Some(sender), windows: BTreeMap::new(), devices: BTreeMap::new() };
        let frame = profiler.begin().unwrap();
        { let _outer = Span::new("outer"); let _inner = Span::new("inner"); }
        let sample = frame.finish();
        assert_eq!(sample.0.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
            ["inner", "outer", "frame.total"]);
        assert!(Span::new("disabled-again").start.is_none());
    }

    #[test]
    fn capture_is_bounded_and_reports_phases_without_content() {
        let (sender, receiver) = mpsc::sync_channel(8);
        let now = Instant::now();
        let mut profiler = Profiler { deadline: now, since: now - Duration::from_secs(2),
            sender: Some(sender), windows: BTreeMap::new(), devices: BTreeMap::new() };
        assert!(profiler.begin().is_none());
        profiler.record(42, "overview", Sample(vec![("frame.total", Timing {
            wall: Duration::from_millis(100), cpu: Some(Duration::from_millis(20)),
        })]), 30, false, vec![]);
        profiler.flush(now);
        let record: serde_json::Value = serde_json::from_str(&receiver.try_recv().unwrap()).unwrap();
        assert_eq!(record["frames"], 1);
        assert_eq!(record["stages"]["frame.total"]["cpu_ms"], 20.0);
        assert_eq!(record["cpu_percent"], 1.0);
        assert!(record.get("messages").is_none());
        assert!(profiler.sender.is_none());
        assert!(Span::new("stopped").start.is_none());
    }
}
