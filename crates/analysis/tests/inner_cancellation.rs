//! Inner-pass unwinding must not poison the persistent project caches.
use analysis::{shared_parse_cache, shared_type_cache, AnalysisOptions, Overlay, Project};
use test_support::scratch::Scratch;

#[test]
fn project_catches_inner_pass_cancellation_and_reuses_unpoisoned_caches() {
    let scratch = Scratch::new("project-inner-cancellation");
    let root = scratch.path().join("main.tn");
    let text = format!("function main(): void {{ {} }}", "print(1);".repeat(4096));
    std::fs::write(&root, &text).unwrap();
    let parse = shared_parse_cache();
    let types = shared_type_cache();
    let project = Project::with_caches(
        &root,
        AnalysisOptions::default(),
        parse.clone(),
        types.clone(),
    );
    // Frontend/type cache entries are coherent before the cancellable HIR pass.
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(!frontend.has_errors(), "{:?}", frontend.diagnostics);
    assert!(frontend.data.is_some());
    let parse_before = project.parse_cache_stats();
    let types_before = project.type_cache_stats();
    drop(frontend);
    diag::cancel::with_test_cancel_after(512, || {
        assert!(
            !diag::cancel::is_cancelled(),
            "injection starts uncancelled"
        );
        let result = project.analyze(&Overlay::default());
        assert!(result.is_err(), "Project must catch inner-pass unwinding");
        assert!(
            diag::cancel::is_cancelled(),
            "the pass requested cancellation"
        );
    });
    assert!(
        !diag::cancel::is_cancelled(),
        "injection restores the caller token"
    );
    assert!(!parse.is_poisoned());
    assert!(!types.is_poisoned());
    assert_eq!(parse.lock().unwrap().stats().misses, parse_before.misses);
    assert_eq!(types.lock().unwrap().stats().entries, types_before.entries);
    let recovered = diag::cancel::Token::default()
        .with(|| project.analyze(&Overlay::default()))
        .unwrap();
    assert!(!recovered.has_errors(), "{:?}", recovered.all_diagnostics());
    assert!(recovered.hir.is_some());
    assert!(recovered.mir.is_some());
    let src = recovered.frontend.source_id(&root).unwrap();
    assert!(recovered
        .frontend
        .hover(src, text.find("main").unwrap() as u32)
        .is_some());
    assert!(project.type_cache_stats().hits > types_before.hits);
    assert_eq!(project.parse_cache_stats().misses, parse_before.misses);
}
