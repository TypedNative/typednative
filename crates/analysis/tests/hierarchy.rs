//! Call-hierarchy conformance (Phase 56 section 5.20, T56.8.51).

use analysis::{AnalysisOptions, Frontend, Overlay, Project, SymbolKind};
use test_support::scratch::Scratch;

fn write(path: &std::path::Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

fn at(frontend: &Frontend, path: &std::path::Path, needle: &str, nth: usize) -> u32 {
    let src = frontend.source_id(path).expect("source id");
    let text = frontend.sources.file(src).text();
    let mut offset = 0;
    let mut found = 0;
    while let Some(index) = text[offset..].find(needle) {
        if found == nth {
            return (offset + index) as u32;
        }
        found += 1;
        offset += index + 1;
    }
    panic!("`{needle}` occurrence {nth} not found");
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

#[test]
fn free_function_calls_have_incoming_and_outgoing_entries() {
    let text = "function leaf(): i32 { return 1; }\n\
                function middle(): i32 { return leaf() + leaf(); }\n\
                function top(): i32 { return middle(); }\n\
                function main(): void { let x = top(); }\n";
    let (scratch, path, frontend) = frontend("hierarchy-free", text);
    let src = frontend.source_id(&path).expect("source id");

    let leaf = frontend.prepare_call_hierarchy(src, at(&frontend, &path, "leaf", 0));
    assert_eq!(leaf.len(), 1, "{leaf:?}");
    assert_eq!(leaf[0].name, "leaf");
    assert_eq!(leaf[0].kind, SymbolKind::Function);
    let incoming = frontend.incoming_calls(&leaf[0].data);
    assert_eq!(incoming.len(), 1, "{incoming:?}");
    assert_eq!(incoming[0].entry.name, "middle");
    assert_eq!(incoming[0].call_sites.len(), 2, "{incoming:?}");
    assert!(incoming[0]
        .call_sites
        .iter()
        .all(|span| &text[span.lo.to_usize()..span.hi.to_usize()] == "leaf()"));

    let middle = frontend.prepare_call_hierarchy(src, at(&frontend, &path, "middle", 0));
    let outgoing = frontend.outgoing_calls(&middle[0].data);
    assert_eq!(outgoing.len(), 1, "{outgoing:?}");
    assert_eq!(outgoing[0].entry.name, "leaf");
    assert_eq!(outgoing[0].call_sites.len(), 2, "{outgoing:?}");
    let incoming_middle = frontend.incoming_calls(&middle[0].data);
    assert!(
        incoming_middle.iter().any(|call| call.entry.name == "top"),
        "{incoming_middle:?}"
    );

    let top = frontend.prepare_call_hierarchy(src, at(&frontend, &path, "top", 0));
    let incoming_top = frontend.incoming_calls(&top[0].data);
    assert!(
        incoming_top.iter().any(|call| call.entry.name == "main"),
        "{incoming_top:?}"
    );
    assert!(frontend.outgoing_calls("not-a-definition").is_empty());
    assert!(frontend
        .prepare_call_hierarchy(src, at(&frontend, &path, "let x", 0))
        .is_empty());
    drop(scratch);
}

#[test]
fn the_index_answers_exactly_like_the_direct_queries() {
    let text = "function leaf(): i32 { return 1; }\n\
                function middle(): i32 { return leaf() + leaf(); }\n\
                function top(): i32 { return middle(); }\n\
                function main(): void { let x = top(); }\n";
    let (scratch, path, frontend) = frontend("hierarchy-index", text);
    let src = frontend.source_id(&path).expect("source id");
    let data = frontend.data.as_ref().expect("front end data");
    let index = analysis::CallHierarchyIndex::build(data);

    for (needle, nth) in [("leaf", 0), ("middle", 0), ("top", 0), ("main", 0)] {
        let byte = at(&frontend, &path, needle, nth);
        let direct = frontend.prepare_call_hierarchy(src, byte);
        let cached = frontend.prepare_call_hierarchy_with(&index, src, byte);
        assert_eq!(cached, direct, "{needle}");
        let Some(entry) = direct.first() else {
            continue;
        };
        assert_eq!(
            index.incoming(&entry.data),
            frontend.incoming_calls(&entry.data),
            "incoming {needle}"
        );
        assert_eq!(
            index.outgoing(&entry.data),
            frontend.outgoing_calls(&entry.data),
            "outgoing {needle}"
        );
    }
    assert!(index.incoming("not-a-definition").is_empty());
    assert!(index.outgoing("not-a-definition").is_empty());
    assert!(frontend
        .prepare_call_hierarchy_with(&index, src, at(&frontend, &path, "let x", 0))
        .is_empty());
    drop(scratch);
}

#[test]
fn a_method_contract_and_its_dynamic_call_are_in_the_hierarchy() {
    let text = "interface Shape { function area(read self): i32; }\n\
                struct Square { n: i32 }\n\
                Square implements Shape {\n\
                \x20   function area(read self): i32 { return self.n; }\n\
                }\n\
                function use(read s: Shape): i32 { return s.area(); }\n\
                function main(): void { let q = Square { n: 3 }; print(use(q)); }\n";
    let (scratch, path, frontend) = frontend("hierarchy-method", text);
    let src = frontend.source_id(&path).expect("source id");

    let contract = frontend.prepare_call_hierarchy(src, at(&frontend, &path, "area", 0));
    assert_eq!(contract.len(), 1, "{contract:?}");
    assert_eq!(contract[0].kind, SymbolKind::Method);
    let incoming = frontend.incoming_calls(&contract[0].data);
    assert!(
        incoming
            .iter()
            .any(|call| call.entry.name == "use" && !call.call_sites.is_empty()),
        "the dynamic call is an incoming edge: {incoming:?}"
    );
    assert!(frontend.outgoing_calls(&contract[0].data).is_empty());

    let implementation = frontend.prepare_call_hierarchy(src, at(&frontend, &path, "area", 1));
    assert_eq!(implementation.len(), 1, "{implementation:?}");
    assert_eq!(implementation[0].kind, SymbolKind::Method);
    assert!(frontend.incoming_calls(&implementation[0].data).is_empty());
    let use_function = frontend.prepare_call_hierarchy(src, at(&frontend, &path, "use", 0));
    let outgoing = frontend.outgoing_calls(&use_function[0].data);
    assert!(
        outgoing
            .iter()
            .any(|call| call.entry.name == "area" && call.call_sites.len() == 1),
        "{outgoing:?}"
    );
    drop(scratch);
}
