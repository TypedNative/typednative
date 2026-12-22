//! F0b/Phase 29 prerequisite: `Project` and the shared compiler caches are
//! `Send + Sync`, so two independent compilations can run on separate threads.
//!
//! `Symbol` is `Arc<str>` (CR-symbol-01) and the parse/type caches use
//! `Arc<Mutex<...>>` instead of `Rc<RefCell<...>>`.

use std::path::Path;
use std::sync::Arc;

use analysis::{shared_type_cache, AnalysisOptions, Overlay, Project};
use test_support::scratch::Scratch;

fn write(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

fn assert_send<T: Send>() {}
fn assert_sync<T: Sync>() {}

#[test]
fn project_caches_and_symbols_are_thread_safe() {
    assert_send::<Project>();
    assert_sync::<analysis::SharedParseCache>();
    assert_sync::<analysis::SharedTypeCache>();
    assert_send::<symbol::Symbol>();
    assert_sync::<symbol::Symbol>();
    assert_send::<Arc<symbol::Symbol>>();
}

#[test]
fn two_independent_projects_analyze_on_separate_threads() {
    let scratch = Scratch::new("analysis-parallel-projects");
    let first = scratch.path().join("first.tn");
    let second = scratch.path().join("second.tn");
    write(
        &first,
        "struct Alpha { value: i32 }\nfunction main(): void { let a = Alpha { value: 1 }; }\n",
    );
    write(
        &second,
        "struct Beta { value: i32 }\nfunction main(): void { let b = Beta { value: 2 }; }\n",
    );
    let first_project = Project::new(&first, AnalysisOptions::default());
    let second_project = Project::new(&second, AnalysisOptions::default());
    let one = std::thread::spawn(move || {
        let frontend = first_project.analyze_frontend(&Overlay::default());
        let coherent = frontend.data.is_some();
        let semantic = frontend.analyze_semantics();
        (
            coherent,
            semantic.data().is_some(),
            semantic.all_diagnostics().len(),
        )
    });
    let two = std::thread::spawn(move || {
        let frontend = second_project.analyze_frontend(&Overlay::default());
        let coherent = frontend.data.is_some();
        let semantic = frontend.analyze_semantics();
        (
            coherent,
            semantic.data().is_some(),
            semantic.all_diagnostics().len(),
        )
    });
    assert_eq!(one.join().expect("first project"), (true, true, 0));
    assert_eq!(two.join().expect("second project"), (true, true, 0));
}

#[test]
fn a_shared_parse_and_type_cache_work_across_threads() {
    let scratch = Scratch::new("analysis-parallel-shared-cache");
    let first = scratch.path().join("first.tn");
    let second = scratch.path().join("second.tn");
    write(&first, "function main(): void { println(1); }\n");
    write(&second, "function main(): void { println(2); }\n");
    let parse_cache = analysis::shared_parse_cache();
    let type_cache = shared_type_cache();
    let first_project = Project::with_caches(
        &first,
        AnalysisOptions::default(),
        parse_cache.clone(),
        type_cache.clone(),
    );
    let second_project =
        Project::with_caches(&second, AnalysisOptions::default(), parse_cache, type_cache);
    let one = std::thread::spawn(move || {
        let frontend = first_project.analyze_frontend(&Overlay::default());
        frontend.data.is_some()
    });
    let two = std::thread::spawn(move || {
        let frontend = second_project.analyze_frontend(&Overlay::default());
        frontend.data.is_some()
    });
    assert!(one.join().expect("first project"));
    assert!(two.join().expect("second project"));
}
