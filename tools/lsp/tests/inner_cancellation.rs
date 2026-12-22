//! The worker's semantic catch/cancel sequence leaves the session reusable.
use analysis::{AnalysisOptions, Overlay};
use test_support::scratch::Scratch;
use typednative_lsp::{position::Position, session::Session};

#[test]
fn session_recovers_caches_and_queries_after_inner_pass_cancellation() {
    let scratch = Scratch::new("session-inner-cancellation");
    let root = scratch.path().join("main.tn");
    let text = format!("function main(): void {{ {} }}", "print(1);".repeat(4096));
    std::fs::write(&root, text).unwrap();
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&root);
    let overlay = Overlay::default();
    let position = Position {
        line: 0,
        character: 10,
    };
    let first = session.analyze_frontend(1, &overlay).unwrap();
    assert!(first.values().all(Vec::is_empty), "{first:?}");
    assert_eq!(session.prepare_call_hierarchy(&root, position).len(), 1);
    assert!(!session.semantic_tokens(&root).is_empty());
    let builds = session.call_hierarchy_builds();
    let parse_before = session.parse_cache_stats();
    let type_before = session.type_cache_stats();
    diag::cancel::with_test_cancel_after(512, || {
        let cancelled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            session.analyze_semantics(1)
        }));
        assert!(cancelled
            .expect_err("semantic cancellation must reach the worker catch")
            .is::<diag::cancel::Cancelled>());
        assert!(diag::cancel::is_cancelled());
        // This is the worker's finish_cancelled path, before any publication.
        session.cancel(1);
    });
    assert!(!diag::cancel::is_cancelled());
    assert!(session.analyze_semantics(1).is_none());
    assert!(session.hover(&root, position).is_none());
    assert!(session.prepare_call_hierarchy(&root, position).is_empty());
    assert!(session.semantic_tokens(&root).is_empty());
    // These accessors lock the same persistent mutexes the next generation uses.
    assert_eq!(session.parse_cache_stats().misses, parse_before.misses);
    assert_eq!(session.type_cache_stats().entries, type_before.entries);
    diag::cancel::Token::default().with(|| {
        let frontend = session.analyze_frontend(2, &overlay).unwrap();
        assert!(frontend.values().all(Vec::is_empty), "{frontend:?}");
        let diagnostics = session.analyze_semantics(2).unwrap();
        assert!(diagnostics.values().all(Vec::is_empty), "{diagnostics:?}");
    });
    assert!(session.hover(&root, position).is_some());
    assert_eq!(session.prepare_call_hierarchy(&root, position).len(), 1);
    assert_eq!(session.prepare_call_hierarchy(&root, position).len(), 1);
    assert_eq!(session.call_hierarchy_builds(), builds + 1);
    assert!(!session.semantic_tokens(&root).is_empty());
    assert_eq!(session.parse_cache_stats().misses, parse_before.misses);
    assert!(session.type_cache_stats().hits > type_before.hits);
}
