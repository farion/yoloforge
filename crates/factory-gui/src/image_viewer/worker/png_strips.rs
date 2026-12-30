//! Connect the PNG decoder's sequential rows to libviprs' streaming engine.
use libviprs::{CancelToken, EngineError, PixelFormat, Raster, StripSource};
use std::{fs::File, io::BufReader, path::Path, sync::Mutex};

struct Rows {
    reader: png::Reader<BufReader<File>>,
    next: u32,
}

pub(super) struct PngStrips {
    rows: Mutex<Rows>,
    width: u32,
    height: u32,
    stop: CancelToken,
}

impl PngStrips {
    pub fn open(path: &Path, stop: &CancelToken) -> anyhow::Result<Option<Self>> {
        let mut decoder = png::Decoder::new(BufReader::new(File::open(path)?));
        decoder.set_transformations(png::Transformations::ALPHA | png::Transformations::EXPAND);
        let reader = decoder.read_info()?;
        let info = reader.info();
        let orientation = info
            .exif_metadata
            .as_deref()
            .and_then(image::metadata::Orientation::from_exif_chunk);
        if orientation.is_some_and(|o| o != image::metadata::Orientation::NoTransforms)
            || info.interlaced
            || info.animation_control.is_some()
            || reader.output_color_type() != (png::ColorType::Rgba, png::BitDepth::Eight)
        {
            return Ok(None);
        }
        Ok(Some(Self {
            width: info.width,
            height: info.height,
            rows: Mutex::new(Rows { reader, next: 0 }),
            stop: stop.clone(),
        }))
    }
}

impl StripSource for PngStrips {
    fn width(&self) -> u32 {
        self.width
    }
    fn height(&self) -> u32 {
        self.height
    }
    fn format(&self) -> PixelFormat {
        PixelFormat::Rgba8
    }

    fn render_strip(&self, y: u32, height: u32) -> Result<Raster, EngineError> {
        let mut rows = self.rows.lock().map_err(|_| EngineError::WorkerPanic)?;
        if rows.next != y {
            return Err(EngineError::Source("Out-of-order PNG strip".into()));
        }
        let mut pixels = Vec::with_capacity(self.width as usize * height as usize * 4);
        for _ in 0..height {
            if self.stop.is_cancelled() {
                return Err(EngineError::Cancelled);
            }
            let row = rows
                .reader
                .next_row()
                .map_err(|e| EngineError::Source(Box::new(e)))?
                .ok_or_else(|| EngineError::Source("Incomplete PNG".into()))?;
            pixels.extend_from_slice(row.data());
            rows.next += 1;
        }
        if rows.next == self.height {
            rows.reader
                .finish()
                .map_err(|e| EngineError::Source(Box::new(e)))?;
        }
        Ok(Raster::new(self.width, height, self.format(), pixels)?)
    }
}
