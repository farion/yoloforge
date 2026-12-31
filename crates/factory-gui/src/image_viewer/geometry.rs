use egui::{Rect, Vec2};

#[derive(Clone, Copy, Debug)]
pub(super) struct View {
    /// Points per original pixel. 100% is 1 / pixels_per_point, not 1 point.
    pub scale: f32,
    pub pan: Vec2,
    pub fitting: bool,
}

impl Default for View {
    fn default() -> Self {
        Self {
            scale: 1.0,
            pan: Vec2::ZERO,
            fitting: true,
        }
    }
}

impl View {
    pub fn fit(&mut self, image: Vec2, viewport: Vec2, ppp: f32) {
        self.scale = (viewport.x / image.x)
            .min(viewport.y / image.y)
            .min(1.0 / ppp);
        self.pan = Vec2::ZERO;
        self.fitting = true;
    }

    pub fn actual(&mut self, ppp: f32) {
        self.scale = 1.0 / ppp;
        self.pan = Vec2::ZERO;
        self.fitting = false;
    }

    pub fn zoom(&mut self, factor: f32, anchor: Vec2, image: Vec2, viewport: Vec2, ppp: f32) {
        let minimum = (viewport.x / image.x)
            .min(viewport.y / image.y)
            .min(1.0 / ppp)
            * 0.1;
        let next = (self.scale * factor).clamp(minimum.max(f32::MIN_POSITIVE), 32.0 / ppp);
        self.pan = anchor - (anchor - self.pan) * (next / self.scale);
        self.scale = next;
        self.fitting = false;
        self.constrain(image, viewport);
    }

    pub fn constrain(&mut self, image: Vec2, viewport: Vec2) {
        let limit = ((image * self.scale - viewport) * 0.5).max(Vec2::ZERO);
        self.pan = self.pan.clamp(-limit, limit);
    }

    pub fn bounds(self, image: Vec2, viewport: Rect, ppp: f32) -> Rect {
        let size = image * self.scale;
        // One common physical origin, even for odd image sizes and fractional DPI.
        let origin = viewport.center() + self.pan - size * 0.5;
        Rect::from_min_size((origin * ppp).round() / ppp, size)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Tile {
    pub level: u32,
    pub x: u32,
    pub y: u32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct ImageInfo {
    pub width: u32,
    pub height: u32,
    pub side: u32,
    pub levels: u32,
}

impl ImageInfo {
    pub fn new(width: u32, height: u32, side: u32) -> Self {
        let mut edge = width.max(height);
        let mut levels = 0;
        while edge > side {
            edge = edge.div_ceil(2);
            levels += 1;
        }
        Self {
            width,
            height,
            side,
            levels,
        }
    }

    pub fn size(self) -> Vec2 {
        egui::vec2(self.width as f32, self.height as f32)
    }

    pub fn disk_bytes(self, source_bytes: u64) -> u64 {
        // Raw RGBA8 tiles are padded at the edges. Reserve space for the
        // source, manifest, and per-file metadata even for tiny device tiles.
        let mut bytes = source_bytes.saturating_add(8192);
        let (mut width, mut height) = (self.width, self.height);
        loop {
            let count =
                u64::from(width.div_ceil(self.side)) * u64::from(height.div_ceil(self.side));
            let per_tile = u64::from(self.side).pow(2) * 4 + 8192;
            bytes = bytes.saturating_add(count.saturating_mul(per_tile));
            if width.max(height) <= self.side {
                return bytes;
            }
            width = width.div_ceil(2);
            height = height.div_ceil(2);
        }
    }

    pub fn tile_rect(self, tile: Tile) -> Rect {
        let side = (self.side * (1 << (self.levels - tile.level))) as f32;
        Rect::from_min_size(
            egui::pos2(tile.x as f32 * side, tile.y as f32 * side),
            Vec2::splat(side),
        )
    }

    pub fn visible(self, view: View, viewport: Rect, ppp: f32) -> Option<Vec<Tile>> {
        let reduction = (1.0 / (view.scale * ppp)).max(1.0).log2().floor() as u32;
        let level = self.levels.saturating_sub(reduction);
        let bounds = view.bounds(self.size(), viewport, ppp);
        let original = Rect::from_min_max(
            ((viewport.min - bounds.min) / view.scale).to_pos2(),
            ((viewport.max - bounds.min) / view.scale).to_pos2(),
        )
        .intersect(Rect::from_min_size(egui::Pos2::ZERO, self.size()));
        let side = (self.side * (1 << (self.levels - level))) as f32;
        let left = (original.min.x.max(0.0) / side).floor() as u32;
        let top = (original.min.y.max(0.0) / side).floor() as u32;
        let right = (original.max.x.max(0.0) / side).ceil() as u32;
        let bottom = (original.max.y.max(0.0) / side).ceil() as u32;
        // Never substitute a coarser level at 100%. A huge viewport gets an
        // explicit resource error instead of silently reducing original details.
        let bytes =
            u64::from(right - left) * u64::from(bottom - top) * u64::from(self.side).pow(2) * 4;
        if bytes > 128 * 1024 * 1024 {
            return None;
        }
        Some(
            (top..bottom)
                .flat_map(|y| (left..right).map(move |x| Tile { level, x, y }))
                .collect(),
        )
    }
}
