//! Cooperative cancellation of the analysis pipeline (Phase 56 rev 52).

use analysis::{AnalysisOptions, Overlay, Project};
use test_support::scratch::Scratch;

#[test]
fn a_cancelled_generation_stops_before_analysis_and_recovers() {
    let scratch = Scratch::new("analysis-cancel");
    let root = scratch.path().join("main.tn");
    std::fs::write(&root, "function main(): void { let value: i32 = 1; }\n").unwrap();

    diag::cancel::cancel();
    let cancelled =
        Project::new(&root, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
    diag::cancel::reset();
    assert!(
        cancelled.diagnostics.is_empty(),
        "a cancelled generation publishes nothing: {:?}",
        cancelled.diagnostics
    );
    assert!(
        cancelled.data.is_none(),
        "a cancelled generation has no front-end data"
    );

    // The parser polls the same flag at its top-level item loop.
    let mut sources = span::SourceMap::new();
    let source = sources.add(
        "cancelled.tn",
        "function a(): void {}\nfunction b(): void {}\n",
    );
    diag::cancel::cancel();
    let parsed = parser::parse(&sources, source);
    diag::cancel::reset();
    assert!(
        parsed.ast.items.is_empty(),
        "a cancelled parse stops at the next item: {:?}",
        parsed.ast.items.len()
    );

    // The next generation is not cancelled.
    let resumed =
        Project::new(&root, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
    assert!(resumed.diagnostics.is_empty(), "{:?}", resumed.diagnostics);
    assert!(resumed.data.is_some(), "the reset generation analyzes");
    drop(scratch);
}
