use super::*;
use serde_json::json;
#[test]
fn unified_hunks_preserve_real_numbers_and_change_markers() {
    let parsed=lines("--- a/test.rs\n+++ b/test.rs\n@@ -10,3 +10,3 @@\n fn test() {\n-    old();\n+    new();\n }\n@@ -30,1 +30,2 @@\n x\n+y\n");
    let code = parsed
        .iter()
        .filter(|r| matches!(r.kind, Kind::Context | Kind::Add | Kind::Remove))
        .collect::<Vec<_>>();
    assert_eq!((code[0].old, code[0].new), (Some(10), Some(10)));
    assert_eq!(
        (code[1].old, code[1].new, code[1].kind),
        (Some(11), None, Kind::Remove)
    );
    assert_eq!(
        (code[2].old, code[2].new, code[2].kind),
        (None, Some(11), Kind::Add)
    );
    assert_eq!((code[3].old, code[3].new), (Some(12), Some(12)));
    assert_eq!(code[5].new, Some(31));
    assert_eq!(code[2].text, "    new();");
}
#[test]
fn code_starting_with_plus_or_minus_is_not_mistaken_for_a_file_header() {
    let parsed = lines("--- a/test.cpp\n+++ b/test.cpp\n@@ -1 +1 @@\n--- old;\n+++ value;\n");
    assert_eq!(parsed[3].kind, Kind::Remove);
    assert_eq!(parsed[3].text, "-- old;");
    assert_eq!(parsed[4].kind, Kind::Add);
    assert_eq!(parsed[4].text, "++ value;");
}
#[test]
fn patch_path_summary_reads_metadata_and_headers_without_requiring_diff_bodies() {
    let part = json!({"state":{"metadata":{"files":[
        {"file":"src/main.rs"}, {"path":"notes.txt"}, {"filePath":"other.rs"}, {"file":"src/main.rs"}
    ]},"input":{"patchText":"*** Update File: src/main.rs\n*** Add File: new.txt\n"}}});
    assert_eq!(
        path_summary(&part).as_deref(),
        Some("src/main.rs, notes.txt, other.rs, new.txt")
    );
    assert_eq!(
        path_summary(&json!({"state":{"input":{"patchText":"*** Begin Patch\n"}}})),
        None
    );
    assert_eq!(
        path_summary(&json!({"state":{"metadata":{"files":[{"file":"  "}]},"input":null}})),
        None
    );
}

#[test]
fn opencode_file_metadata_is_used_and_custom_patch_fallback_keeps_each_file() {
    let part = json!({"name":"patch","state":{"metadata":{"files":[{"file":"main.rs","patch":"@@ -1 +1 @@\n-old\n+new"}]},"input":{"patchText":"other input"}}});
    let projected = patches(&part);
    assert_eq!(projected.len(), 1);
    assert_eq!(projected[0].path, "main.rs");
    let part = json!({"name":"patch","state":{"input":{"patchText":"*** Begin Patch\n*** Update File: a.rs\n@@ fn main\n-old\n+new\n*** Add File: AGENTS.md\n+Grüße 界\n*** End Patch\n"}}});
    let projected = patches(&part);
    assert_eq!(projected.len(), 2);
    assert_eq!(projected[1].path, "AGENTS.md");
    let parsed = lines(projected[0].text);
    assert!(
        parsed.iter().all(|r| r.old.is_none() && r.new.is_none()),
        "Do not invent line numbers without a numbered hunk"
    );
    assert_eq!(lines(projected[1].text)[0].text, "Grüße 界");
}
#[test]
fn rust_uses_syntax_colors_while_text_keeps_plain_content() {
    let ctx = egui::Context::default();
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            crate::conversation::transcript_style(ui);
            let height = line_height(ui);
            let row = Line {
                old: None,
                new: Some(327),
                text: "let height = line_height(ui);",
                kind: Kind::Add,
            };
            let rust = row_job(ui, &row, "src/main.rs", 3, height);
            let colors = rust
                .sections
                .iter()
                .map(|s| s.format.color.to_array())
                .collect::<std::collections::BTreeSet<_>>();
            assert!(
                colors.len() > 3,
                "Rust should be syntax highlighted, got {colors:?}"
            );
            let text = row_job(ui, &row, "AGENTS.md", 3, height);
            assert_eq!(text.sections.last().unwrap().format.color, TEXT);
            assert!(text.text.contains("327 +  let height"));
        });
    });
}
#[test]
fn diff_paints_distinct_full_width_change_rows_without_vertical_padding() {
    let ctx = egui::Context::default();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            crate::conversation::transcript_style(ui);
            show(
                ui,
                &Patch {
                    path: "main.rs",
                    text: "@@ -1 +1 @@\n-let old = 1;\n+let new = 2;",
                },
                false,
            );
        });
    });
    fn collect(shape: &egui::epaint::Shape, rects: &mut Vec<(egui::Rect, Color32)>) {
        match shape {
            egui::epaint::Shape::Rect(r) => rects.push((r.rect, r.fill)),
            egui::epaint::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, rects);
                }
            }
            _ => {}
        }
    }
    let mut rects = Vec::new();
    for shape in &output.shapes {
        collect(&shape.shape, &mut rects);
    }
    let add = rects.iter().find(|(_, c)| *c == ADD_BG).unwrap().0;
    let remove = rects.iter().find(|(_, c)| *c == REMOVE_BG).unwrap().0;
    assert_eq!(add.width(), remove.width());
    assert_eq!(add.left(), remove.left());
    assert!((add.top() - remove.bottom()).abs() < 1.0);
}
