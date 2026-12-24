//! Source-only Markdown preparation. Width, styling, selection and interactions
//! remain live; immutable parse results are reused across animation frames.
use std::{collections::BTreeSet, ops::Range, sync::Arc};

use super::{has_markdown_formatting, markdown_code_blocks, markdown_table, markdown_without_images};

/// Harness envelopes are literal source, not Markdown or executable HTML.
pub(super) fn literal_ranges(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut offset = 0;
    let mut covered = 0;
    let mut fence: Option<(u8, usize)> = None;
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        if start < covered { continue; }
        let trimmed = line.trim_start();
        let marker = trimmed.as_bytes().first().copied().unwrap_or_default();
        let count = trimmed.bytes().take_while(|b| *b == marker).count();
        if matches!(marker, b'`' | b'~') && count >= 3 {
            match fence {
                None => fence = Some((marker, count)),
                Some((opening, length)) if opening == marker && count >= length
                    && trimmed[count..].trim().is_empty() => fence = None,
                _ => {}
            }
            continue;
        }
        if fence.is_some() { continue; }
        let Some(element) = trimmed.strip_prefix('<') else { continue };
        let length = element.bytes().take_while(|b| b.is_ascii_alphanumeric()
            || matches!(b, b'_' | b'-' | b':')).count();
        if length == 0 || !element.as_bytes()[0].is_ascii_alphabetic()
            || !element[length..].starts_with(|c: char| c.is_whitespace() || c == '>') { continue; }
        let name = &element[..length];
        let closing = format!("</{name}>");
        let end = text[start..].find(&closing).map(|end| start + end + closing.len());
        // Streamed harness envelopes must not flicker into Markdown.
        let harness = matches!(name, "mcp_instructions" | "background-result" | "system-update");
        if let Some(end) = end.or_else(|| harness.then_some(text.len())) {
            ranges.push(start..end);
            covered = end;
        }
    }
    ranges
}

#[derive(Default)]
struct LiteralComputer;

impl egui::cache::ComputerMut<&str, Arc<Vec<Range<usize>>>> for LiteralComputer {
    fn compute(&mut self, text: &str) -> Arc<Vec<Range<usize>>> {
        Arc::new(literal_ranges(text))
    }
}

pub(super) fn literals(ctx: &egui::Context, text: &str) -> Arc<Vec<Range<usize>>> {
    type LiteralCache = egui::cache::FrameCache<Arc<Vec<Range<usize>>>, LiteralComputer>;
    ctx.memory_mut(|memory| memory.caches.cache::<LiteralCache>().get(text))
}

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
    fn xml_envelopes_stay_whole_and_fenced_examples_are_not_reparsed() {
        let xml = "<mcp_instructions><server name=\"mcp\">\n    Credit **budget**\n\n    [file](a.png)\n</server>\n</mcp_instructions>";
        let shell = "<background-result kind=\"shell\" command=\"echo \">\"\">\n_a_ *b*\nExit code: 1\n</background-result>";
        let source = format!("Before\n{xml}\n**After**\n{shell}\nDone");
        let ranges = literal_ranges(&source);
        assert_eq!(ranges.iter().map(|r| &source[r.clone()]).collect::<Vec<_>>(), vec![xml, shell]);
        assert!(literal_ranges(&format!("```xml\n{xml}\n```")).is_empty());
        let partial = "<background-result kind=\"shell\">\npartial";
        assert_eq!(literal_ranges(partial), vec![0..partial.len()]);
        assert!(literal_ranges("Use <server> inline").is_empty());
    }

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
