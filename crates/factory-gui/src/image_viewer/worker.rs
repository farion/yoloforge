//! Decode and tile in-process on the viewer worker. Only visible tiles reach the GPU.
use super::geometry::{ImageInfo, Tile};
use image::ImageDecoder;
use libviprs::{
    CancelToken, EngineBuilder, EngineKind, FsSink, IntoEngineSource, Layout, PixelFormat,
    PyramidPlan, PyramidPlanner, Raster, StripSource, TileCoord, TileFormat,
};
use std::{io::Write, path::Path, sync::mpsc};

mod png_strips;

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
    cancelled: CancelToken,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancelled.cancel();
    }
}

impl Worker {
    pub fn start(source: Source, side: u32, ctx: egui::Context) -> Self {
        let (requests, receive) = mpsc::sync_channel::<Vec<Tile>>(1);
        let (send, replies) = mpsc::sync_channel(1);
        let cancelled = CancelToken::new();
        let stop = cancelled.clone();
        std::thread::spawn(move || {
            let result = (|| -> anyhow::Result<()> {
                let pyramid = Pyramid::prepare(&source, side, &stop)?;
                if send.send(Reply::Ready(pyramid.info)).is_err() {
                    return Ok(());
                }
                ctx.request_repaint();
                while let Ok(tiles) = receive.recv() {
                    if stop.is_cancelled() {
                        break;
                    }
                    let mut pixels = Vec::with_capacity(tiles.len());
                    for tile in tiles {
                        if stop.is_cancelled() {
                            return Ok(());
                        }
                        pixels.push((tile, pyramid.read(tile)?));
                    }
                    if send.send(Reply::Pixels(pixels)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
                Ok(())
            })();
            if let Err(error) = result {
                let _ = send.send(Reply::Failed(error.to_string()));
                ctx.request_repaint();
            }
        });
        Self {
            requests,
            replies,
            cancelled,
        }
    }
}

pub(super) struct Pyramid {
    directory: tempfile::TempDir,
    plan: PyramidPlan,
    pub info: ImageInfo,
}

impl Pyramid {
    pub fn prepare(source: &Source, side: u32, stop: &CancelToken) -> anyhow::Result<Self> {
        let directory = tempfile::Builder::new()
            .prefix("yoloforge-image-")
            .tempdir()?;
        let input = directory.path().join("original");
        match source {
            Source::Attachment(image) => {
                std::fs::write(&input, crate::persistence::image_bytes(image))?
            }
            Source::Workspace {
                client,
                runtime,
                command,
                target,
            } => {
                let client = client
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("{}", crate::tr!("Nicht verbunden")))?;
                let mut output = CancellableFile {
                    file: std::fs::File::create(&input)?,
                    stop,
                };
                runtime.block_on(crate::backend::workspace_file::download(
                    client,
                    *command,
                    target,
                    &mut output,
                    256 * 1024 * 1024,
                ))?;
            }
        }
        anyhow::ensure!(
            !stop.is_cancelled(),
            "{}",
            crate::tr!("Bildverarbeitung abgebrochen.")
        );
        let source_size = std::fs::metadata(&input)?.len();
        let checked_info = |width, height| -> anyhow::Result<ImageInfo> {
            let info = ImageInfo::new(width, height, side);
            anyhow::ensure!(
                info.disk_bytes(source_size) <= 4 * 1024 * 1024 * 1024,
                "{}",
                crate::tr!(
                    "Das Bild überschreitet das temporäre Speicherbudget des Betrachters (4 GiB)."
                )
            );
            Ok(info)
        };
        let reader = image::ImageReader::open(&input)?.with_guessed_format()?;
        let strips = if reader.format() == Some(image::ImageFormat::Png) {
            png_strips::PngStrips::open(&input, stop)?
        } else {
            None
        };
        let (plan, info) = if let Some(strips) = strips {
            drop(reader);
            let info = checked_info(strips.width(), strips.height())?;
            generate(strips, info, directory.path(), stop)?
        } else {
            let mut decoder = reader.into_decoder()?;
            let (width, height) = decoder.dimensions();
            let orientation = decoder.orientation()?;
            checked_info(width, height)?;
            // Some codecs and rotated inputs require random access to the first frame.
            let limit = 512 * 1024 * 1024;
            anyhow::ensure!(
                decoder
                    .total_bytes()
                    .max(u64::from(width) * u64::from(height) * 4)
                    <= limit,
                "{}",
                crate::tr!("Das Bild überschreitet das Dekodierlimit (512 MiB).")
            );
            let mut image = image::DynamicImage::from_decoder(decoder)?;
            image.apply_orientation(orientation);
            let info = ImageInfo::new(image.width(), image.height(), side);
            let raster = Raster::new(
                info.width,
                info.height,
                PixelFormat::Rgba8,
                image.into_rgba8().into_raw(),
            )?;
            generate(&raster, info, directory.path(), stop)?
        };
        std::fs::remove_file(input)?;
        Ok(Self {
            directory,
            plan,
            info,
        })
    }

    pub fn read(&self, tile: Tile) -> anyhow::Result<egui::ColorImage> {
        let coord = TileCoord::new(tile.level, tile.x, tile.y);
        let path = self
            .plan
            .tile_path(coord, TileFormat::Raw.extension())
            .ok_or_else(|| anyhow::anyhow!("Invalid tile coordinates"))?;
        let pixels = std::fs::read(self.directory.path().join("tiles").join(path))?;
        let side = self.info.side as usize;
        anyhow::ensure!(
            pixels.len() == side * side * 4,
            "Invalid RGBA tile size: {}",
            pixels.len()
        );
        Ok(egui::ColorImage::from_rgba_unmultiplied(
            [side, side],
            &pixels,
        ))
    }
}

fn generate<'a>(
    source: impl IntoEngineSource<'a>,
    info: ImageInfo,
    directory: &Path,
    stop: &CancelToken,
) -> anyhow::Result<(PyramidPlan, ImageInfo)> {
    // Zoomify keeps the actual rectangular grid, even for very wide screenshots.
    let plan = PyramidPlanner::new(info.width, info.height, info.side, 0, Layout::Zoomify)?.plan();
    let sink = FsSink::new(directory.join("tiles"), plan.clone()).with_format(TileFormat::Raw);
    EngineBuilder::new(source, plan.clone(), sink)
        .with_engine(EngineKind::Streaming)
        .with_memory_budget(128 * 1024 * 1024)
        .with_concurrency(2)
        .with_cancel(stop.clone())
        .run()?;
    Ok((plan, info))
}

struct CancellableFile<'a> {
    file: std::fs::File,
    stop: &'a CancelToken,
}

impl Write for CancellableFile<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.stop.is_cancelled() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::ConnectionAborted,
                "Image viewer closed",
            ));
        }
        self.file.write(bytes)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

#[cfg(test)]
include!("../../tests/unit/image_viewer_worker_fixture.rs");
