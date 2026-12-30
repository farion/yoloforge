//! libvips' native Deep Zoom writer owns resampling/tiling. No full-size GPU texture
//! or full decoded Rust bitmap exists. All file and decoder work stays off the UI thread.
use super::geometry::{ImageInfo, Tile};
use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc},
    time::Duration,
};

#[derive(Clone)]
pub(crate) enum Source {
    Attachment(factory_core::PromptImage),
    Workspace {
        client: Option<factory_protocol::client::FactoryClient>,
        runtime: tokio::runtime::Handle,
        command: factory_core::CommandId,
        target: String,
    },
}

pub(super) enum Reply {
    Ready(ImageInfo),
    Pixels(Vec<(Tile, egui::ColorImage)>),
    Failed(String),
}

pub(super) struct Worker {
    pub requests: mpsc::SyncSender<Vec<Tile>>,
    pub replies: mpsc::Receiver<Reply>,
    cancelled: Arc<AtomicBool>,
}

impl Drop for Worker {
    fn drop(&mut self) { self.cancelled.store(true, Ordering::Relaxed); }
}

impl Worker {
    pub fn start(source: Source, side: u32, ctx: egui::Context) -> Self {
        let (requests, receive) = mpsc::sync_channel::<Vec<Tile>>(1);
        let (send, replies) = mpsc::sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        std::thread::spawn(move || {
            let result = (|| -> anyhow::Result<()> {
                let pyramid = Pyramid::prepare(&source, side, &stop)?;
                if send.send(Reply::Ready(pyramid.info)).is_err() { return Ok(()); }
                ctx.request_repaint();
                while let Ok(tiles) = receive.recv() {
                    if stop.load(Ordering::Relaxed) { break; }
                    let mut pixels = Vec::with_capacity(tiles.len());
                    for tile in tiles {
                        if stop.load(Ordering::Relaxed) { return Ok(()); }
                        pixels.push((tile, pyramid.read(tile)?));
                    }
                    if send.send(Reply::Pixels(pixels)).is_err() { break; }
                    ctx.request_repaint();
                }
                Ok(())
            })();
            if let Err(error) = result {
                let _ = send.send(Reply::Failed(error.to_string()));
                ctx.request_repaint();
            }
        });
        Self { requests, replies, cancelled }
    }
}

pub(super) struct Pyramid {
    directory: tempfile::TempDir,
    pub info: ImageInfo,
}

impl Pyramid {
    pub fn prepare(source: &Source, side: u32, stop: &AtomicBool) -> anyhow::Result<Self> {
        let directory = tempfile::Builder::new().prefix("yoloforge-image-").tempdir()?;
        let input = directory.path().join("original");
        match source {
            Source::Attachment(image) => std::fs::write(&input, crate::persistence::image_bytes(image))?,
            Source::Workspace { client, runtime, command, target } => {
                let client = client.as_ref().ok_or_else(|| anyhow::anyhow!("{}", crate::tr!("Nicht verbunden")))?;
                let mut output = CancellableFile { file: std::fs::File::create(&input)?, stop };
                runtime.block_on(crate::backend::workspace_file::download(
                    client, *command, target, &mut output, 256 * 1024 * 1024))?;
            }
        }
        let width = dimension(&input, "width", directory.path(), stop)?;
        let height = dimension(&input, "height", directory.path(), stop)?;
        anyhow::ensure!(width > 0 && height > 0, "Invalid image dimensions");
        // Bound both pixel storage and file-count overhead for small device
        // texture limits. Do not equate original dimensions with a GPU limit.
        let info = ImageInfo::new(width, height, side);
        anyhow::ensure!(info.disk_bytes(std::fs::metadata(&input)?.len()) <= 4 * 1024 * 1024 * 1024,
            "{}", crate::tr!("Das Bild überschreitet das temporäre Speicherbudget des Betrachters (4 GiB)."));
        let oriented = directory.path().join("oriented.v");
        run(tool("vips")?.args(["autorot"]).arg(&input).arg(&oriented), directory.path(), stop)?;
        let width = dimension(&oriented, "width", directory.path(), stop)?;
        let height = dimension(&oriented, "height", directory.path(), stop)?;
        let tiles = directory.path().join("tiles");
        // Google layout otherwise omits tiles close to the background, losing
        // low-contrast detail and leaving holes in the original-resolution grid.
        run(tool("vips")?.args(["dzsave"]).arg(&oriented).arg(tiles)
            .args(["--layout", "google", "--tile-size", &side.to_string(), "--overlap", "0",
                "--suffix", ".png", "--depth", "onetile", "--background", "0",
                "--skip-blanks", "-1"]), directory.path(), stop)?;
        // Keep only the bounded tile pyramid. Source bytes remain in the attachment.
        std::fs::remove_file(input)?;
        std::fs::remove_file(oriented)?;
        Ok(Self { directory, info: ImageInfo::new(width, height, side) })
    }

    pub fn read(&self, tile: Tile) -> anyhow::Result<egui::ColorImage> {
        anyhow::ensure!(tile.level <= self.info.levels, "Invalid tile level");
        let path = self.directory.path().join("tiles").join(tile.level.to_string())
            .join(tile.y.to_string()).join(format!("{}.png", tile.x));
        let mut reader = image::ImageReader::open(path)?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(self.info.side);
        limits.max_image_height = Some(self.info.side);
        limits.max_alloc = Some(8 * 1024 * 1024);
        reader.limits(limits);
        let pixels = reader.decode()?.into_rgba8();
        Ok(egui::ColorImage::from_rgba_unmultiplied(
            [pixels.width() as usize, pixels.height() as usize], pixels.as_raw()))
    }
}

struct CancellableFile<'a> {
    file: std::fs::File,
    stop: &'a AtomicBool,
}

impl Write for CancellableFile<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(std::io::Error::new(std::io::ErrorKind::ConnectionAborted, "Image viewer closed"));
        }
        self.file.write(bytes)
    }
    fn flush(&mut self) -> std::io::Result<()> { self.file.flush() }
}

fn tool(name: &str) -> anyhow::Result<Command> {
    let executable = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let configured = std::env::var_os("YOLOFORGE_VIPS_HOME").map(PathBuf::from);
    let bundled = std::env::current_exe().ok().and_then(|path| path.parent().map(|p| p.join("vips")));
    let external = [configured, bundled].into_iter().flatten().map(|root| root.join("bin"))
        .find(|bin| ["vips", "vipsheader"].iter().all(|tool|
            bin.join(format!("{tool}{}", std::env::consts::EXE_SUFFIX)).is_file()));
    let path = if let Some(bin) = external {
        bin.join(&executable)
    } else if let Some(bin) = crate::persistence::embedded_image_bin()
        .map_err(|error| anyhow::anyhow!("libvips: {error}"))? {
        bin.join(&executable)
    } else {
        executable.into()
    };
    let mut command = factory_platform::background_command(path);
    command.env("VIPS_CONCURRENCY", "2").env("VIPS_DISC_THRESHOLD", "16m")
        .args(["--vips-cache-max-memory", "16777216", "--vips-cache-max", "0"]);
    Ok(command)
}

fn dimension(input: &Path, field: &str, directory: &Path, stop: &AtomicBool) -> anyhow::Result<u32> {
    run(tool("vipsheader")?.args(["-f", field]).arg(input), directory, stop)?.trim().parse().map_err(Into::into)
}

fn run(command: &mut Command, directory: &Path, stop: &AtomicBool) -> anyhow::Result<String> {
    let output = directory.join("stdout");
    let errors = directory.join("stderr");
    command.env("TMPDIR", directory).env("TEMP", directory).env("TMP", directory)
        .stdin(Stdio::null()).stdout(std::fs::File::create(&output)?).stderr(std::fs::File::create(&errors)?);
    let program = Path::new(command.get_program()).file_name().unwrap_or_default().to_string_lossy().into_owned();
    let runtime_error = |detail: String| anyhow::anyhow!("{}", crate::tr!(
        "Die Bildvorschau benötigt libvips. {} konnte nicht gestartet werden: {}",
        program, detail));
    let mut child = command.spawn().map_err(|error| runtime_error(error.to_string()))?;
    let started = std::time::Instant::now();
    let status = loop {
        if stop.load(Ordering::Relaxed) || started.elapsed() > Duration::from_secs(120) {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("{}", crate::tr!("Bildverarbeitung abgebrochen oder Zeitlimit überschritten."));
        }
        if let Some(status) = child.try_wait()? { break status; }
        std::thread::sleep(Duration::from_millis(20));
    };
    if !status.success() {
        let detail = std::fs::read_to_string(errors)?;
        if detail.trim().is_empty() { return Err(runtime_error(status.to_string())); }
        anyhow::bail!("libvips: {}", detail.trim());
    }
    Ok(std::fs::read_to_string(output)?)
}

#[cfg(test)]
include!("../../tests/unit/image_viewer_worker_fixture.rs");
