//! Scroll-edge loading and bounded viewport anchoring for desktop lists.
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Edge {
    Newer,
    Older,
    FillOlder,
    Visible(String),
}

#[derive(Clone, Default)]
struct Memory {
    scope: u64,
    keys: Vec<String>,
    heights: BTreeMap<String, f32>,
    offset: f32,
    anchor: Option<(String, f32)>,
}

pub(crate) struct Scroll {
    memory: Memory,
    pub offset: Option<f32>,
    pub inserted: usize,
    pub autofill: bool,
    delta: f32,
    changed: bool,
    positions: BTreeMap<String, (f32, f32)>,
    anchor_shift: Option<isize>,
}

impl Scroll {
    pub fn prepare(ui: &egui::Ui, scope: u64, keys: Vec<String>) -> Self {
        let mut memory = ui
            .ctx()
            .data(|d| d.get_temp::<Memory>(egui::Id::new("desktop-list-scroll")))
            .unwrap_or_default();
        let mut offset = None;
        let mut inserted = 0;
        if memory.scope != scope {
            memory = Memory {
                scope,
                ..Default::default()
            };
            offset = Some(0.0);
        } else if let Some(first) = keys.first() {
            if let Some(removed) = memory.keys.iter().position(|key| key == first) {
                if removed > 0 {
                    let height = memory.keys[..removed]
                        .iter()
                        .filter_map(|key| memory.heights.get(key))
                        .sum::<f32>();
                    offset = Some((memory.offset - height).max(0.0));
                }
            } else if let Some(old) = memory.keys.first() {
                inserted = keys.iter().position(|key| key == old).unwrap_or(0);
            }
        }
        let changed = memory.keys != keys;
        let anchor_shift = memory.anchor.as_ref().and_then(|(key, _)| {
            let old = memory.keys.iter().position(|k| k == key)?;
            let new = keys.iter().position(|k| k == key)?;
            Some(new as isize - old as isize)
        });
        memory.heights.retain(|key, _| keys.contains(key));
        memory.keys = keys;
        Self {
            memory,
            offset,
            inserted,
            changed,
            autofill: true,
            positions: Default::default(),
            anchor_shift,
            delta: ui.ctx().input(|i| i.smooth_scroll_delta.y),
        }
    }

    pub fn record(&mut self, key: &str, top: f32, height: f32) {
        self.memory.heights.insert(key.into(), height);
        self.positions.insert(key.into(), (top, height));
    }

    pub fn uniform_rows(&mut self, height: f32) {
        for key in &self.memory.keys {
            self.memory.heights.insert(key.clone(), height);
        }
        if self.changed {
            if let Some(shift) = self.anchor_shift {
                self.offset = Some((self.memory.offset + shift as f32 * height).max(0.0));
            } else if self.inserted > 0 {
                self.offset = Some(self.memory.offset + self.inserted as f32 * height);
            }
        }
    }

    pub fn finish<R>(
        mut self,
        ui: &egui::Ui,
        output: &egui::scroll_area::ScrollAreaOutput<R>,
    ) -> Option<Edge> {
        self.memory.offset = output.state.offset.y;
        if self.changed {
            if let Some((key, old_top)) = &self.memory.anchor {
                if let Some((top, _)) = self.positions.get(key) {
                    let delta = top - old_top;
                    if delta.abs() > 0.5 {
                        let mut state = output.state;
                        state.offset.y = (state.offset.y + delta).max(0.0);
                        state.store(ui.ctx(), output.id);
                        self.memory.offset = state.offset.y;
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(egui::Id::new("desktop-list-scroll"), self.memory)
                        });
                        ui.ctx()
                            .request_discard("Keep the visible row anchored while trimming a page");
                        return None;
                    }
                }
            }
        }
        self.memory.anchor = self
            .positions
            .iter()
            .filter(|(_, (top, height))| {
                *top + *height > output.inner_rect.top() && *top < output.inner_rect.bottom()
            })
            .min_by(|a, b| a.1 .0.total_cmp(&b.1 .0))
            .map(|(key, (top, _))| (key.clone(), *top));
        let near_top = output.state.offset.y <= 240.0;
        let near_end =
            output.state.offset.y + output.inner_rect.height() + 240.0 >= output.content_size.y;
        let underfilled = self.autofill
            && output.content_size.y < output.inner_rect.height()
            && self.memory.keys.len()
                < crate::scroll_window::MAX_PAGES * factory_protocol::desktop_reads::PAGE_SIZE;
        let visible = self.memory.anchor.as_ref().map(|(key, _)| key.clone());
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new("desktop-list-scroll"), self.memory));
        if self.delta > 0.0 && near_top {
            Some(Edge::Newer)
        } else if self.delta < 0.0 && near_end {
            Some(Edge::Older)
        } else if underfilled {
            Some(Edge::FillOlder)
        } else {
            visible.map(Edge::Visible)
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/list_scroll/tests.rs"]
mod tests;
