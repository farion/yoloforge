//! Read-only suggestions for the existing manifest-driven release editor.
use super::*;

fn pending(line: &str) -> bool {
    let line = line.to_lowercase();
    [
        "noch nicht ausgerollt",
        "noch ausgerollt werden",
        "not yet deployed",
        "not yet rolled out",
        "rollout pending",
    ]
    .iter()
    .any(|marker| line.contains(marker))
}

fn targets(text: &str) -> BTreeSet<&'static str> {
    let text = text.to_lowercase();
    let words: BTreeSet<_> = text.split(|c: char| !c.is_alphanumeric()).collect();
    ["factory", "runner", "android", "desktop"]
        .into_iter()
        .filter(|target| words.contains(target))
        .collect()
}

fn prose(text: &str) -> String {
    use pulldown_cmark::{Event, Parser, Tag, TagEnd};
    let mut excluded = 0usize;
    let mut out = String::new();
    for event in Parser::new(text) {
        match event {
            Event::Start(Tag::CodeBlock(_) | Tag::BlockQuote(_)) => excluded += 1,
            Event::End(TagEnd::CodeBlock | TagEnd::BlockQuote(_)) => {
                excluded = excluded.saturating_sub(1)
            }
            Event::Text(text) | Event::Code(text) if excluded == 0 => out.push_str(&text),
            Event::SoftBreak | Event::HardBreak | Event::End(TagEnd::Paragraph)
                if excluded == 0 =>
            {
                out.push('\n')
            }
            _ => {}
        }
    }
    out
}

pub fn pending_rollout(text: &str) -> bool {
    prose(text).lines().any(pending)
}

/// Only known manifest fields and an unambiguous, available tag are proposed.
/// Script defaults (including ordering and safety options) otherwise stay intact.
pub fn context_values(text: &str, manifest: &Manifest, available_tags: &[String]) -> Values {
    let text = prose(text);
    let requested: BTreeSet<_> = text
        .lines()
        .filter(|line| pending(line))
        .flat_map(targets)
        .collect();
    let mut values = Values::new();
    if !requested.is_empty() {
        for field in &manifest.attributes {
            let description = format!("{} {}", field.key.replace('_', " "), field.label);
            let lower = description.to_lowercase();
            let affected = targets(&description);
            if field.kind == AttributeKind::Checkbox
                && !affected.is_empty()
                && ["deploy", "rollout", "ausrollen"]
                    .iter()
                    .any(|word| lower.contains(word))
            {
                values.insert(
                    field.key.clone(),
                    Value::Bool(!affected.is_disjoint(&requested)),
                );
            }
        }
    }
    let words: BTreeSet<_> = text
        .split(|c: char| !c.is_alphanumeric() && c != '.' && c != '-')
        .map(|s| s.trim_end_matches('.'))
        .collect();
    let version_fields = manifest.attributes.iter().filter(|field| {
        matches!(
            field.key.as_str(),
            "RESUME_TAG" | "RELEASE_TAG" | "TAG" | "VERSION"
        )
    });
    let candidates = available_tags
        .iter()
        .chain(version_fields.flat_map(|field| &field.options));
    let mentioned: BTreeSet<_> = candidates
        .filter(|tag| words.contains(tag.as_str()))
        .collect();
    if mentioned.len() == 1 {
        let tag = (*mentioned.first().expect("one tag")).clone();
        for field in &manifest.attributes {
            if matches!(
                field.key.as_str(),
                "RESUME_TAG" | "RELEASE_TAG" | "TAG" | "VERSION"
            ) && field.accepts(&Value::String(tag.clone()))
            {
                values.insert(field.key.clone(), Value::String(tag.clone()));
            }
        }
    }
    values
}

#[cfg(test)]
#[path = "../../tests/unit/releases/context.rs"]
mod tests;
