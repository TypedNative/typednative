use analysis::{AnalysisOptions, Overlay, Project};
use test_support::scratch::Scratch;

#[test]
fn virtual_project_resolves_overlay_only_siblings_and_invalidates_removed_sources() {
    let scratch = Scratch::new("overlay-only-module-imports");
    let root = scratch.path().join("remote/src/main.tn");
    let peer = scratch.path().join("remote/src/math/value.tn");
    let mut overlay = Overlay::new();
    overlay.set(
        &root,
        "import math.value;\nfunction main(): i32 { return value.answer(); }\n",
    );
    overlay.set(&peer, "export function answer(): i32 { return 42; }\n");
    let project = Project::new_virtual(&root, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&overlay);
    assert!(!frontend.has_errors(), "{:?}", frontend.diagnostics);
    assert!(frontend.source_id(&peer).is_some());
    assert!(!root.exists());
    assert!(!peer.exists());
    overlay.remove(&peer);
    let missing = project.analyze_frontend(&overlay);
    assert!(
        missing.has_errors(),
        "removed imports must not survive in the cache"
    );
    overlay.set(&peer, "export function answer(): i32 { return 43; }\n");
    let restored = project.analyze_frontend(&overlay);
    assert!(!restored.has_errors(), "{:?}", restored.diagnostics);
}

#[test]
fn overlay_imports_keep_module_case_sensitive() {
    let scratch = Scratch::new("overlay-import-case");
    let root = scratch.path().join("remote/main.tn");
    let peer = scratch.path().join("remote/peer.tn");
    let mut overlay = Overlay::new();
    overlay.set(&root, "import Peer;\nfunction main(): void { }\n");
    overlay.set(&peer, "export function answer(): i32 { return 42; }\n");
    let frontend =
        Project::new_virtual(&root, AnalysisOptions::default()).analyze_frontend(&overlay);
    assert!(
        frontend.has_errors(),
        "wrong case must not bind to a virtual sibling"
    );
}
