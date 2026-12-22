use analysis::{AnalysisOptions, Overlay};
use test_support::scratch::Scratch;
use typednative_lsp::{position::Position, session::Session};

#[test]
fn generated_navigation_returns_a_readable_virtual_location() {
    let scratch = Scratch::new("lsp-generated-navigation");
    std::fs::create_dir_all(scratch.path().join("src")).unwrap();
    std::fs::write(
        scratch.path().join("package.tn.json"),
        "{\"name\":\"app\",\"version\":\"0.1.0\"}",
    )
    .unwrap();
    std::fs::write(scratch.path().join("mathx.h"), "int add(int a, int b);\n").unwrap();
    let root = scratch.path().join("src/main.tn");
    std::fs::write(
        &root,
        "import c \"mathx.h\" as mathx;\nfunction main(): void { let x = mathx.add(1, 2); }\n",
    )
    .unwrap();
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&root);
    session.analyze_frontend(1, &Overlay::default()).unwrap();
    let location = session
        .definition(
            &root,
            Position {
                line: 1,
                character: 39,
            },
        )
        .expect("generated declaration");
    let uri = location.uri.unwrap();
    assert!(uri.starts_with("typednative-generated:/"));
    let text = session
        .virtual_source(&uri)
        .expect("real generated content");
    let line = text
        .lines()
        .nth(location.range.start.line as usize)
        .unwrap();
    assert_eq!(
        &line[location.range.start.character as usize..location.range.end.character as usize],
        "add"
    );
    let query_path = std::path::Path::new(&uri);
    let again = session
        .definition(query_path, location.range.start)
        .unwrap();
    assert_eq!(again.uri.as_deref(), Some(uri.as_str()));
    let references = session.references(query_path, location.range.start, true);
    assert!(references
        .iter()
        .any(|location| location.path == analysis::normalize_path(&root)));
    let hierarchy = session.prepare_call_hierarchy(query_path, location.range.start);
    assert_eq!(hierarchy.len(), 1);
    assert_eq!(hierarchy[0].uri.as_deref(), Some(uri.as_str()));
    assert_eq!(
        session.incoming_calls(&hierarchy[0].data)[0].from.name,
        "main"
    );
    assert!(session
        .rename(query_path, location.range.start, "sum")
        .is_err());
    assert!(session
        .prepare_rename(query_path, location.range.start)
        .is_err());
    assert!(session.formatting(query_path).is_empty());
    assert!(session.code_actions(query_path, location.range).is_empty());
    let mut other = Session::new(AnalysisOptions::default());
    other.set_input(&root);
    other.analyze_frontend(1, &Overlay::default()).unwrap();
    assert!(other.virtual_source(&uri).is_none());
    assert!(other.incoming_calls(&hierarchy[0].data).is_empty());
    session.analyze_frontend(2, &Overlay::default()).unwrap();
    assert!(session.virtual_source(&uri).is_none());
    assert!(session
        .definition(query_path, location.range.start)
        .is_none());
    assert!(session.incoming_calls(&hierarchy[0].data).is_empty());
}

use futures_util::StreamExt;
use serde_json::{json, Value};
use tower::Service;
use tower_lsp_server::{jsonrpc::Request, LspService, UriExt};
use typednative_lsp::server::Backend;

async fn rpc(service: &mut LspService<Backend>, method: &'static str, params: Value) -> Value {
    service
        .call(Request::build(method).params(params).id(1).finish())
        .await
        .unwrap()
        .unwrap()
        .into_parts()
        .1
        .unwrap()
}

async fn notify(service: &mut LspService<Backend>, method: &'static str, params: Value) {
    service
        .call(Request::build(method).params(params).finish())
        .await
        .unwrap();
}

async fn ready(service: &mut LspService<Backend>, method: &'static str, params: Value) -> Value {
    for _ in 0..300 {
        let value = rpc(service, method, params.clone()).await;
        if !value.is_null() && value.as_array().is_none_or(|items| !items.is_empty()) {
            return value;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("no answer for {method}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn protocol_opens_generated_content_and_queries_it_without_creating_an_input() {
    let scratch = Scratch::new("lsp-generated-protocol");
    std::fs::create_dir_all(scratch.path().join("src")).unwrap();
    std::fs::write(
        scratch.path().join("package.tn.json"),
        "{\"name\":\"app\",\"version\":\"0.1.0\"}",
    )
    .unwrap();
    std::fs::write(scratch.path().join("mathx.h"), "int add(int a, int b);\n").unwrap();
    let root = scratch.path().join("src/main.tn");
    let text =
        "import c \"mathx.h\" as mathx;\nfunction main(): void { let x = mathx.add(1, 2); }\n";
    std::fs::write(&root, text).unwrap();
    let uri = tower_lsp_server::lsp_types::Uri::from_file_path(&root)
        .unwrap()
        .to_string();
    let (mut service, mut socket) = LspService::build(Backend::new)
        .custom_method("typednative/sourceContent", Backend::source_content)
        .custom_method("typednative/stdlibContent", Backend::stdlib_content)
        .finish();
    let drain = tokio::spawn(async move { while socket.next().await.is_some() {} });
    rpc(
        &mut service,
        "initialize",
        json!({"processId":null,"rootUri":tower_lsp_server::lsp_types::Uri::from_file_path(scratch.path()).unwrap(),"capabilities":{}}),
    )
    .await;
    notify(&mut service, "initialized", json!({})).await;
    notify(
        &mut service,
        "textDocument/didOpen",
        json!({"textDocument":{"uri":uri,"languageId":"typednative","version":1,"text":text}}),
    )
    .await;
    let query = json!({"textDocument":{"uri":uri},"position":{"line":1,"character":39}});
    let definition = ready(&mut service, "textDocument/definition", query.clone()).await;
    let generated = definition["uri"].as_str().unwrap();
    let content = rpc(
        &mut service,
        "typednative/sourceContent",
        json!({"uri":generated}),
    )
    .await;
    let content = content.as_str().expect("accessible generated text");
    let range = &definition["range"];
    let line = content
        .lines()
        .nth(range["start"]["line"].as_u64().unwrap() as usize)
        .unwrap();
    assert_eq!(
        &line[range["start"]["character"].as_u64().unwrap() as usize
            ..range["end"]["character"].as_u64().unwrap() as usize],
        "add"
    );
    let encoded = generated
        .replace("origin=", "origin%3D")
        .replace("&generation=", "%26generation%3D");
    assert_eq!(
        rpc(
            &mut service,
            "typednative/sourceContent",
            json!({"uri":encoded})
        )
        .await
        .as_str(),
        Some(content)
    );
    assert_eq!(
        rpc(
            &mut service,
            "textDocument/definition",
            json!({"textDocument":{"uri":encoded},"position":range["start"]})
        )
        .await,
        definition
    );
    // Compiler output notifications must not retire the checked generation.
    let generated_directory = scratch.path().join(".tn-generated/notification-probe");
    std::fs::create_dir_all(&generated_directory).unwrap();
    let generated_output = generated_directory.join("mathx.tn");
    std::fs::write(&generated_output, content).unwrap();
    let generated_file_uri =
        tower_lsp_server::lsp_types::Uri::from_file_path(&generated_output).unwrap();
    notify(
        &mut service,
        "workspace/didChangeWatchedFiles",
        json!({"changes":[{"uri":generated_file_uri,"type":1},{"uri":generated_file_uri,"type":2}]}),
    )
    .await;
    assert_eq!(
        rpc(
            &mut service,
            "typednative/sourceContent",
            json!({"uri":generated})
        )
        .await,
        content,
        "writing generated output must preserve the original virtual document"
    );
    let from_virtual = json!({"textDocument":{"uri":generated},"position":range["start"]});
    // A malicious didOpen/didChange must not register a reference as an input.
    notify(&mut service, "textDocument/didOpen", json!({"textDocument":{"uri":generated,"languageId":"typednative","version":1,"text":"bad"}})).await;
    notify(
        &mut service,
        "textDocument/didChange",
        json!({"textDocument":{"uri":generated,"version":2},"contentChanges":[{"text":"bad"}]}),
    )
    .await;
    assert_eq!(
        rpc(
            &mut service,
            "textDocument/definition",
            from_virtual.clone()
        )
        .await,
        definition
    );
    let mut references = from_virtual.clone();
    references["context"] = json!({"includeDeclaration":true});
    let refs = rpc(&mut service, "textDocument/references", references).await;
    assert!(refs
        .as_array()
        .unwrap()
        .iter()
        .any(|location| location["uri"] == uri));
    assert!(refs
        .as_array()
        .unwrap()
        .iter()
        .any(|location| location["uri"] == generated));
    let items = rpc(
        &mut service,
        "textDocument/prepareCallHierarchy",
        from_virtual.clone(),
    )
    .await;
    assert_eq!(items[0]["uri"], generated);
    let incoming = rpc(
        &mut service,
        "callHierarchy/incomingCalls",
        json!({"item":items[0]}),
    )
    .await;
    assert_eq!(incoming[0]["from"]["name"], "main");
    assert_eq!(
        rpc(
            &mut service,
            "textDocument/formatting",
            json!({"textDocument":{"uri":generated},"options":{"tabSize":4,"insertSpaces":true}})
        )
        .await,
        json!([])
    );
    let response = service.call(Request::build("textDocument/rename").params(json!({"textDocument":{"uri":generated},"position":range["start"],"newName":"sum"})).id(2).finish()).await.unwrap().unwrap();
    assert!(response.into_parts().1.is_err());
    notify(
        &mut service,
        "textDocument/didChange",
        json!({"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":text}]}),
    )
    .await;
    assert!(rpc(
        &mut service,
        "typednative/sourceContent",
        json!({"uri":generated})
    )
    .await
    .is_null());
    assert!(rpc(&mut service, "textDocument/definition", from_virtual)
        .await
        .is_null());
    assert_eq!(
        rpc(
            &mut service,
            "callHierarchy/incomingCalls",
            json!({"item":items[0]})
        )
        .await,
        json!([])
    );
    let fresh = ready(&mut service, "textDocument/definition", query).await;
    assert_ne!(fresh["uri"], generated);
    assert!(rpc(
        &mut service,
        "typednative/sourceContent",
        json!({"uri":fresh["uri"]})
    )
    .await
    .as_str()
    .unwrap()
    .contains("add"));
    drain.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shared_stdlib_names_route_to_the_exact_owner_and_removed_owners_expire() {
    let scratch = Scratch::new("lsp-stdlib-owner-protocol");
    let text = "import alloc.array.Array;\nfunction main(): void { let a = Array<i32>.new(); }\n";
    let mut roots = Vec::new();
    for name in ["first", "second"] {
        let path = scratch.path().join(name);
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("main.tn"), text).unwrap();
        roots.push(
            tower_lsp_server::lsp_types::Uri::from_file_path(path)
                .unwrap()
                .to_string(),
        );
    }
    let (mut service, mut socket) = LspService::build(Backend::new)
        .custom_method("typednative/sourceContent", Backend::source_content)
        .finish();
    let drain = tokio::spawn(async move { while socket.next().await.is_some() {} });
    rpc(
        &mut service,
        "initialize",
        json!({"processId":null,"capabilities":{},"workspaceFolders":[
        {"uri":roots[0],"name":"first"},{"uri":roots[1],"name":"second"}]}),
    )
    .await;
    notify(&mut service, "initialized", json!({})).await;
    let mut definitions = Vec::new();
    for root in &roots {
        let uri = format!("{root}/main.tn");
        notify(
            &mut service,
            "textDocument/didOpen",
            json!({"textDocument":{"uri":uri,"languageId":"typednative","version":1,"text":text}}),
        )
        .await;
        definitions.push(
            ready(
                &mut service,
                "textDocument/definition",
                json!({"textDocument":{"uri":uri},"position":{"line":1,"character":32}}),
            )
            .await,
        );
    }
    assert_ne!(definitions[0]["uri"], definitions[1]["uri"]);
    for (index, definition) in definitions.iter().enumerate() {
        let uri = definition["uri"].as_str().unwrap();
        assert!(uri.starts_with("typednative-stdlib:/alloc.array?origin="));
        assert!(
            rpc(&mut service, "typednative/sourceContent", json!({"uri":uri}))
                .await
                .as_str()
                .unwrap()
                .contains("struct Array")
        );
        let refs = rpc(&mut service, "textDocument/references", json!({"textDocument":{"uri":uri},"position":definition["range"]["start"],"context":{"includeDeclaration":false}})).await;
        assert!(refs
            .as_array()
            .unwrap()
            .iter()
            .any(|location| location["uri"] == format!("{}/main.tn", roots[index])));
        assert!(!refs
            .as_array()
            .unwrap()
            .iter()
            .any(|location| location["uri"] == format!("{}/main.tn", roots[1 - index])));
    }
    notify(
        &mut service,
        "workspace/didChangeWorkspaceFolders",
        json!({"event":{"added":[],"removed":[{"uri":roots[0],"name":"first"}]}}),
    )
    .await;
    assert!(rpc(
        &mut service,
        "typednative/sourceContent",
        json!({"uri":definitions[0]["uri"]})
    )
    .await
    .is_null());
    assert!(rpc(
        &mut service,
        "typednative/sourceContent",
        json!({"uri":definitions[1]["uri"]})
    )
    .await
    .is_string());
    drain.abort();
}

#[test]
fn snapshot_input_and_workspace_scan_use_explicit_snapshot_roots() {
    let scratch = Scratch::new("lsp-explicit-snapshot-mode");
    let root = scratch.path().join("src/main.tn");
    let sibling = scratch.path().join("src/sibling.tn");
    let bad = scratch.path().join("src/unopened.tn");
    let mut overlay = Overlay::default();
    overlay.set(
        scratch.path().join("package.tn.json"),
        "{\"name\":\"app\",\"version\":\"0.1.0\"}",
    );
    overlay.set(
        &root,
        "import sibling;\nfunction main(): i32 { return sibling.answer(); }\n",
    );
    overlay.set(&sibling, "export function answer(): i32 { return 42; }\n");
    overlay.set(&bad, "function broken(): i32 { return true; }\n");
    let mut session = Session::new(AnalysisOptions::default());
    session.set_snapshot_input(&root);
    let files = session.analyze_frontend(1, &overlay).unwrap();
    assert!(files.values().all(Vec::is_empty), "{files:?}");
    let definition = session
        .definition(
            &root,
            Position {
                line: 1,
                character: 40,
            },
        )
        .unwrap();
    assert_eq!(definition.path, analysis::normalize_path(&sibling));
    let reports = session.workspace_diagnostics_with_snapshots(
        1,
        &[scratch.path().to_path_buf()],
        &[root],
        &overlay,
        &[scratch.path().to_path_buf()],
    );
    assert!(
        reports[&analysis::normalize_path(&bad)]
            .iter()
            .any(|item| item.code == "E0301"),
        "{reports:?}"
    );
}
