//! Reference spans and highlight access modes (Phase 56 rev 15).

use std::path::Path;

use analysis::{AnalysisOptions, Frontend, HighlightKind, Overlay, Project};
use test_support::scratch::Scratch;

fn write(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

fn frontend(tag: &str, text: &str) -> (Scratch, std::path::PathBuf, Frontend) {
    let scratch = Scratch::new(tag);
    let path = scratch.path().join("main.tn");
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    (scratch, path, frontend)
}

fn offset(text: &str, needle: &str) -> u32 {
    text.find(needle).expect("needle") as u32
}

#[test]
fn a_local_read_is_read_and_an_assignment_is_write() {
    let text = "function main(): void {\n\
                \x20   let n = 1;\n\
                \x20   let a = n;\n\
                \x20   n = 3;\n\
                }\n";
    let (scratch, path, frontend) = frontend("highlight-local", text);
    let src = frontend.source_id(&path).expect("source id");
    let highlights = frontend.document_highlights(src, offset(text, "n = 3"));
    let kinds: Vec<HighlightKind> = highlights.iter().map(|highlight| highlight.kind).collect();
    assert_eq!(
        kinds,
        vec![
            HighlightKind::Text,
            HighlightKind::Read,
            HighlightKind::Write
        ],
        "{highlights:?}"
    );
    let starts: Vec<u32> = highlights
        .iter()
        .map(|highlight| highlight.span.lo.0)
        .collect();
    assert_eq!(
        starts,
        vec![
            offset(text, "n = 1"),
            offset(text, "a = n") + 4,
            offset(text, "n = 3"),
        ],
        "{highlights:?}"
    );
    drop(scratch);
}

#[test]
fn a_field_read_and_its_assignment_are_classified() {
    let text = "struct Point { x: i32 }\n\
                function main(): void {\n\
                \x20   let p = Point { x: 1 };\n\
                \x20   let a = p.x;\n\
                \x20   p.x = 2;\n\
                }\n";
    let (scratch, path, frontend) = frontend("highlight-field", text);
    let src = frontend.source_id(&path).expect("source id");
    let highlights = frontend.document_highlights(src, offset(text, "p.x = 2") + 2);
    let kinds: Vec<HighlightKind> = highlights.iter().map(|highlight| highlight.kind).collect();
    assert_eq!(
        kinds,
        vec![
            HighlightKind::Text,
            HighlightKind::Read,
            HighlightKind::Read,
            HighlightKind::Write
        ],
        "{highlights:?}"
    );
    drop(scratch);
}

#[test]
fn an_exact_record_wins_over_a_coarse_record_for_the_same_node() {
    let text = "enum Shape { Circle, Empty }\n\
                function main(): void {\n\
                \x20   let s = Shape.Circle;\n\
                \x20   match (s) { .Circle => { }, .Empty => { } }\n\
                }\n";
    let (scratch, _path, frontend) = frontend("highlight-exact-wins", text);
    let data = frontend.data.as_ref().expect("front-end data");
    let circle = data
        .defs
        .iter()
        .find(|definition| definition.name.as_ref() == "Circle")
        .expect("Circle definition")
        .id;
    let spans = frontend.reference_spans(circle, false);
    // The declaration is not included; the constructor and the pattern are.
    assert_eq!(spans.len(), 2, "{spans:?}");
    for span in spans {
        let text_span = &text[span.lo.to_usize()..span.hi.to_usize()];
        assert!(
            text_span == "Circle" || text_span == ".Circle",
            "an exact span names the variant, not the enclosing node: {text_span:?}"
        );
    }
    drop(scratch);
}
