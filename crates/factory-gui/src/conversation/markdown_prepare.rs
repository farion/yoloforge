//! Source-only Markdown preparation. Width, styling, selection and interactions
//! remain live; immutable parse results are reused across animation frames.
use std::{collections::BTreeSet, ops::Range, sync::Arc};

use super::{has_markdown_formatting, markdown_code_blocks, markdown_table, markdown_without_images};

pub(super) struct Prose {
    pub range: Range<usize>,
    pub links: BTreeSet<String>,
    pub formatted: bool,
    max_word: usize,
    max_padded_line: usize,
}

impl Prose {
    pub(super) fn new(text: &str, range: Range<usize>) -> Self {
        let links = pulldown_cmark::Parser::new(text).filter_map(|event| match event {
            pulldown_cmark::Event::Start(pulldown_cmark::Tag::Link { dest_url, .. })
                if factory_protocol::file_preview::is_local(&dest_url) || dest_url.starts_with("yoloforge:") =>
                Some(dest_url.into_string()),
            _ => None,
        }).collect();
        let max_word = text.split_whitespace().map(|word| word.chars().count()).max().unwrap_or(0);
        let max_padded_line = text.lines().filter(|line| line.as_bytes().windows(8)
            .any(|run| run == b"        ")).map(|line| line.chars().count()).max().unwrap_or(0);
        Self { range, links, formatted: has_markdown_formatting(text, false), max_word, max_padded_line }
    }

    pub fn needs_plain_wrap(&self, ui: &egui::Ui) -> bool {
        let cell = ui.fonts_mut(|fonts| fonts.glyph_width(
            &egui::FontId::monospace(super::CLI_FONT_SIZE), 'M'));
        let columns = ((ui.available_width() - 24.0) / cell.max(1.0)).max(1.0) as usize;
        self.max_word > columns || self.max_padded_line > columns
    }
}

pub(super) enum Content {
    Code(Option<String>, String),
    Table(markdown_table::Table<'static>),
}

pub(super) struct Block {
    pub range: Range<usize>,
    pub content: Content,
}

pub(super) struct Prepared {
    pub safe: String,
    pub blocks: Vec<Block>,
    pub prose: Vec<Prose>,
}

#[derive(Default)]
struct Computer;

impl egui::cache::ComputerMut<&str, Arc<Prepared>> for Computer {
    fn compute(&mut self, text: &str) -> Arc<Prepared> {
        let safe = markdown_without_images(text).into_owned();
        let tables = markdown_table::parse(&safe).into_iter()
            .map(|(range, table)| Block { range, content: Content::Table(table.into_owned()) });
        let code = markdown_code_blocks(&safe).into_iter()
            .map(|(range, (language, text))| Block { range, content: Content::Code(language, text) });
        let mut blocks: Vec<_> = tables.chain(code).collect();
        blocks.sort_by_key(|block| block.range.start);
        let mut start = 0;
        let mut prose = Vec::with_capacity(blocks.len() + 1);
        for block in &blocks {
            prose.push(Prose::new(&safe[start..block.range.start], start..block.range.start));
            start = block.range.end;
        }
        prose.push(Prose::new(&safe[start..], start..safe.len()));
        Arc::new(Prepared { safe, blocks, prose })
    }
}

type Cache = egui::cache::FrameCache<Arc<Prepared>, Computer>;

pub(super) fn get(ctx: &egui::Context, text: &str) -> Arc<Prepared> {
    ctx.memory_mut(|memory| memory.caches.cache::<Cache>().get(text))
}

#[derive(Default)]
struct PromptComputer;

impl egui::cache::ComputerMut<&str, bool> for PromptComputer {
    fn compute(&mut self, text: &str) -> bool { has_markdown_formatting(text, true) }
}

pub(super) fn is_prompt(ctx: &egui::Context, text: &str) -> bool {
    type PromptCache = egui::cache::FrameCache<bool, PromptComputer>;
    text.len() <= super::MAX_MARKDOWN_BYTES
        && ctx.memory_mut(|memory| memory.caches.cache::<PromptCache>().get(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preparation_reuses_source_but_keeps_streamed_revisions_and_eviction_correct() {
        let ctx = egui::Context::default();
        let source = "# Result\n\n[local](file:///work/a.rs) ![image](https://example.test/a.png)\n\n\
            | A | B |\n| --- | --- |\n| one | two |\n\n```rust\nfn main() {}\n```\n";
        let mut first = None;
        for _ in 0..8 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                let prepared = get(ctx, source);
                assert!(is_prompt(ctx, source));
                assert!(prepared.safe.contains("\\![image]"));
                assert_eq!(prepared.blocks.len(), 2);
                assert!(prepared.prose.iter().any(|prose| prose.links.contains("file:///work/a.rs")));
                if let Some(first) = &first { assert!(Arc::ptr_eq(first, &prepared)); }
                first = Some(prepared);
            });
        }
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            let updated = get(ctx, &format!("{source}streamed text"));
            assert!(!Arc::ptr_eq(first.as_ref().unwrap(), &updated));
            assert!(updated.safe.ends_with("streamed text"));
        });
        let retired = Arc::downgrade(first.as_ref().unwrap());
        drop(first);
        for _ in 0..3 { let _ = ctx.run(egui::RawInput::default(), |_| {}); }
        assert!(retired.upgrade().is_none());
    }
}
