//! In-memory LSP protocol conformance (Phase 56 section 8).

use std::path::Path;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::str::FromStr;
use tower::Service;
use tower_lsp_server::jsonrpc::{Request, Response};
use tower_lsp_server::lsp_types::{PublishDiagnosticsParams, Uri as Url};
use tower_lsp_server::UriExt;
use tower_lsp_server::{ClientSocket, LspService};
use typednative_lsp::server::Backend;

use test_support::scratch::Scratch;

fn write(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

fn request(method: &'static str, params: Value, id: i64) -> Request {
    Request::build(method).params(params).id(id).finish()
}

fn notification(method: &'static str, params: Value) -> Request {
    Request::build(method).params(params).finish()
}

async fn call(service: &mut LspService<Backend>, request: Request) -> Option<Response> {
    service.call(request).await.expect("service did not exit")
}

async fn next_diagnostics(socket: &mut ClientSocket) -> PublishDiagnosticsParams {
    loop {
        let request = tokio::time::timeout(Duration::from_secs(20), socket.next())
            .await
            .expect("the server published diagnostics")
            .expect("the socket stays open");
        if request.method() != "textDocument/publishDiagnostics" {
            continue;
        }
        return serde_json::from_value(request.params().expect("params").clone())
            .expect("publishDiagnostics params");
    }
}

/// A file with no diagnostics publishes nothing, so a query that needs the
/// completed analysis polls until the worker answers (the generation gate
/// makes a query before the analysis complete return `null`).
async fn wait_result(
    service: &mut LspService<Backend>,
    method: &'static str,
    params: Value,
    id: i64,
) -> Value {
    for _ in 0..200 {
        if let Some(response) = call(service, request(method, params.clone(), id)).await {
            let (_, result) = response.into_parts();
            if let Ok(value) = result {
                if !value.is_null() && value.as_array().is_none_or(|items| !items.is_empty()) {
                    return value;
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("no answer for `{method}`");
}

/// Waits until the project publishes a result id different from `previous`;
/// used after a watched-file event (the generation changes before the analysis
/// completes).
async fn wait_new_diagnostic_id(
    service: &mut LspService<Backend>,
    uri: &Url,
    previous: &str,
    id: i64,
) -> String {
    for _ in 0..200 {
        let response = call(
            service,
            request(
                "textDocument/diagnostic",
                json!({ "textDocument": { "uri": uri } }),
                id,
            ),
        )
        .await
        .expect("diagnostic response");
        let (_, result) = response.into_parts();
        let report = result.expect("diagnostic report");
        let current = report["resultId"].as_str().expect("result id").to_string();
        if current != previous {
            return current;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the diagnostic result id never changed");
}

/// The document's result id once no newer publication is pending (Phase 56
/// rev 57: the watched-file tests compare project result ids).
async fn stable_diagnostic_id(service: &mut LspService<Backend>, uri: &Url, id: i64) -> String {
    let mut result_id = {
        let response = call(
            service,
            request(
                "textDocument/diagnostic",
                json!({ "textDocument": { "uri": uri } }),
                id,
            ),
        )
        .await
        .expect("diagnostic response");
        let (_, result) = response.into_parts();
        result.expect("diagnostic report")["resultId"]
            .as_str()
            .expect("result id")
            .to_string()
    };
    for _ in 0..200 {
        let response = call(
            service,
            request(
                "textDocument/diagnostic",
                json!({
                    "textDocument": { "uri": uri },
                    "previousResultId": result_id
                }),
                id,
            ),
        )
        .await
        .expect("diagnostic response");
        let (_, result) = response.into_parts();
        let report = result.expect("diagnostic report");
        if report["kind"] == "unchanged" && result_id != "0" {
            return result_id;
        }
        result_id = report["resultId"].as_str().expect("result id").to_string();
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the diagnostic result id never stabilizes");
}

async fn initialize(service: &mut LspService<Backend>, root: &Path) -> Value {
    initialize_with(service, root, json!({})).await
}

async fn initialize_with(
    service: &mut LspService<Backend>,
    root: &Path,
    initialization_options: Value,
) -> Value {
    initialize_with_capabilities(service, root, initialization_options, json!({})).await
}

async fn initialize_with_capabilities(
    service: &mut LspService<Backend>,
    root: &Path,
    initialization_options: Value,
    capabilities: Value,
) -> Value {
    let root_uri = Url::from_file_path(root).expect("root uri");
    let response = call(
        service,
        request(
            "initialize",
            json!({
                "processId": null,
                "rootUri": root_uri,
                "capabilities": capabilities,
                "initializationOptions": initialization_options
            }),
            1,
        ),
    )
    .await
    .expect("initialize response");
    let (_, result) = response.into_parts();
    let result = result.expect("initialize result");
    call(service, notification("initialized", json!({}))).await;
    result
}

async fn initialize_with_folders(
    service: &mut LspService<Backend>,
    folders: &[&Path],
    initialization_options: Value,
) -> Value {
    let workspace_folders: Vec<Value> = folders
        .iter()
        .map(|path| {
            json!({
                "uri": Url::from_file_path(path).expect("folder uri"),
                "name": path.file_name().expect("folder name").to_string_lossy()
            })
        })
        .collect();
    let response = call(
        service,
        request(
            "initialize",
            json!({
                "processId": null,
                "rootUri": null,
                "workspaceFolders": workspace_folders,
                "capabilities": { "workspace": { "workspaceFolders": true } },
                "initializationOptions": initialization_options
            }),
            1,
        ),
    )
    .await
    .expect("initialize response");
    let (_, result) = response.into_parts();
    let result = result.expect("initialize result");
    call(service, notification("initialized", json!({}))).await;
    result
}

async fn did_open(service: &mut LspService<Backend>, path: &Path, text: &str) {
    let uri = Url::from_file_path(path).expect("file uri");
    call(
        service,
        notification(
            "textDocument/didOpen",
            json!({
                "textDocument": {
                    "uri": uri,
                    "languageId": "typednative",
                    "version": 1,
                    "text": text
                }
            }),
        ),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn initial_analysis_waits_for_the_initialized_notification() {
    let scratch = Scratch::new("lsp-initialized-analysis");
    let root = scratch.path().join("main.tn");
    write(&root, "function main(): void { let x: i32 = true; }\n");
    let (mut service, mut socket) = LspService::new(Backend::new);
    let response = call(&mut service, request("initialize", json!({
        "processId":null, "rootUri":Url::from_file_path(scratch.path()).unwrap(), "capabilities":{}
    }), 1)).await.unwrap();
    assert!(response.into_parts().1.is_ok());
    // An early result can be suppressed by the protocol client. The server must
    // wait for the handshake instead of racing initialization with publication.
    assert!(
        tokio::time::timeout(Duration::from_millis(100), socket.next())
            .await
            .is_err(),
        "no analysis notification may precede initialized"
    );
    call(&mut service, notification("initialized", json!({}))).await;
    let published = next_diagnostics(&mut socket).await;
    assert_eq!(published.uri, Url::from_file_path(&root).unwrap());
    assert!(published
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.code
            == Some(tower_lsp_server::lsp_types::NumberOrString::String(
                "E0301".to_string()
            ))));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn configuration_before_initialized_keeps_the_selected_input() {
    let scratch = Scratch::new("lsp-early-configuration");
    let root = scratch.path().join("main.tn");
    write(&root, "class Sample { value: i32 }\nfunction main(): void { let c = Sample { value: 1 }; print(c.value); }\n");
    let (mut service, mut socket) = LspService::new(Backend::new);
    call(
        &mut service,
        request(
            "initialize",
            json!({
                "processId":null, "rootUri":Url::from_file_path(&root).unwrap(), "capabilities":{}
            }),
            1,
        ),
    )
    .await
    .unwrap()
    .into_parts()
    .1
    .unwrap();
    call(
        &mut service,
        notification(
            "workspace/didChangeConfiguration",
            json!({
                "settings":{"analysis":{"noGc":true}}
            }),
        ),
    )
    .await;
    call(&mut service, notification("initialized", json!({}))).await;
    let published = next_diagnostics(&mut socket).await;
    assert!(published
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.code
            == Some(tower_lsp_server::lsp_types::NumberOrString::String(
                "E2004".to_string()
            ))));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn initialize_advertises_the_v1_capabilities() {
    let scratch = Scratch::new("lsp-protocol-init");
    let root = scratch.path().join("main.tn");
    write(&root, "function main(): void { }\n");
    let (mut service, _socket) = LspService::new(Backend::new);
    let result = initialize(&mut service, &root).await;
    let capabilities = &result["capabilities"];
    assert_eq!(capabilities["hoverProvider"], true);
    assert_eq!(capabilities["definitionProvider"], true);
    assert_eq!(capabilities["declarationProvider"], true);
    assert_eq!(capabilities["implementationProvider"], true);
    assert_eq!(capabilities["selectionRangeProvider"], true);
    assert_eq!(
        capabilities["documentLinkProvider"]["resolveProvider"],
        false
    );
    assert_eq!(
        capabilities["experimental"]["typednative"]["typeHierarchyProvider"],
        true
    );
    assert_eq!(
        capabilities["experimental"]["typednative"]["diagnosticsInRange"],
        true
    );
    assert_eq!(capabilities["referencesProvider"], true);
    assert_eq!(capabilities["documentHighlightProvider"], true);
    assert_eq!(
        capabilities["signatureHelpProvider"]["triggerCharacters"][0],
        "("
    );
    assert_eq!(
        capabilities["signatureHelpProvider"]["triggerCharacters"][1],
        ","
    );
    assert_eq!(
        capabilities["signatureHelpProvider"]["retriggerCharacters"][0],
        ","
    );
    assert_eq!(capabilities["documentFormattingProvider"], true);
    assert_eq!(capabilities["documentRangeFormattingProvider"], true);
    assert_eq!(
        capabilities["workspaceSymbolProvider"]["resolveProvider"],
        true
    );
    assert_eq!(
        capabilities["diagnosticProvider"]["interFileDependencies"],
        true
    );
    assert_eq!(
        capabilities["diagnosticProvider"]["workspaceDiagnostics"],
        true
    );
    assert_eq!(
        capabilities["diagnosticProvider"]["identifier"],
        "typednative"
    );
    assert_eq!(capabilities["documentSymbolProvider"], true);
    assert_eq!(capabilities["callHierarchyProvider"], true);
    assert_eq!(
        capabilities["executeCommandProvider"]["commands"][0],
        "typednative.reanalyze"
    );
    assert_eq!(
        capabilities["workspace"]["fileOperations"]["willRename"]["filters"][0]["pattern"]["glob"],
        "**/*.tn"
    );
    let legend = &capabilities["semanticTokensProvider"]["legend"]["tokenTypes"];
    assert_eq!(legend[0], "namespace");
    assert_eq!(legend[5], "struct");
    assert_eq!(legend[13], "keyword");
    assert_eq!(legend[18], "decorator");
    let modifiers = &capabilities["semanticTokensProvider"]["legend"]["tokenModifiers"];
    assert_eq!(modifiers[0], "declaration");
    assert_eq!(modifiers[1], "readonly");
    assert_eq!(modifiers[2], "static");
    assert_eq!(modifiers[3], "defaultLibrary");
    assert_eq!(modifiers[4], "async");
    assert_eq!(
        capabilities["semanticTokensProvider"]["full"]["delta"],
        true
    );
    assert_eq!(capabilities["semanticTokensProvider"]["range"], true);
    assert_eq!(capabilities["inlayHintProvider"]["resolveProvider"], false);
    assert_eq!(capabilities["completionProvider"]["resolveProvider"], true);
    assert_eq!(
        capabilities["completionProvider"]["triggerCharacters"][0],
        "."
    );
    assert_eq!(
        capabilities["completionProvider"]["triggerCharacters"][1],
        "@"
    );
    assert_eq!(
        capabilities["completionProvider"]["triggerCharacters"][2],
        ":"
    );
    assert_eq!(capabilities["renameProvider"]["prepareProvider"], true);
    assert_eq!(
        capabilities["codeActionProvider"]["codeActionKinds"][0],
        "quickfix"
    );
    assert_eq!(capabilities["codeActionProvider"]["resolveProvider"], true);
    assert_eq!(capabilities["textDocumentSync"]["change"], 2);
    assert_eq!(capabilities["textDocumentSync"]["openClose"], true);
    assert_eq!(
        capabilities["textDocumentSync"]["save"]["includeText"],
        true
    );
    assert_eq!(capabilities["positionEncoding"], "utf-16");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn type_hierarchy_is_dynamically_registered_with_a_document_selector() {
    let scratch = Scratch::new("lsp-protocol-type-hierarchy-registration");
    let root = scratch.path().join("main.tn");
    write(&root, "function main(): void { }\n");
    let (mut service, mut socket) = LspService::new(Backend::new);
    let root_uri = Url::from_file_path(&root).expect("root uri");
    let response = call(
        &mut service,
        request(
            "initialize",
            json!({
                "processId": null,
                "rootUri": root_uri,
                "capabilities": {
                    "textDocument": { "typeHierarchy": { "dynamicRegistration": true } }
                }
            }),
            1,
        ),
    )
    .await
    .expect("initialize response");
    let (_, result) = response.into_parts();
    assert!(result.expect("initialize result")["capabilities"].is_object());

    let mut initialized = Box::pin(call(&mut service, notification("initialized", json!({}))));
    let registration = tokio::select! {
        request = socket.next() => request.expect("a registration request"),
        _ = &mut initialized => panic!("initialized finished without registering"),
    };
    assert_eq!(registration.method(), "client/registerCapability");
    let params = registration.params().expect("registration params");
    assert_eq!(
        params["registrations"][0]["method"],
        "textDocument/prepareTypeHierarchy"
    );
    assert_eq!(
        params["registrations"][0]["registerOptions"]["documentSelector"][0]["language"],
        "typednative"
    );
    socket
        .send(Response::from_ok(
            registration.id().expect("registration id").clone(),
            json!(null),
        ))
        .await
        .expect("the registration response is sent");
    initialized.await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn navigation_requests_answer_declaration_implementation_hierarchy_and_selection() {
    let scratch = Scratch::new("lsp-protocol-navigation");
    let root = scratch.path().join("main.tn");
    let text = "interface Shape {\n\
                \x20   function area(read self): i32;\n\
                }\n\
                struct Circle { r: i32 }\n\
                Circle implements Shape {\n\
                \x20   function area(read self): i32 { return self.r; }\n\
                }\n\
                function main(): void { }\n";
    write(&root, text);
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&root).expect("file uri");

    let prepared = wait_result(
        &mut service,
        "textDocument/prepareTypeHierarchy",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 3, "character": 9 }
        }),
        2,
    )
    .await;
    let item = prepared[0].clone();
    assert_eq!(item["name"], "Circle");

    let declaration = wait_result(
        &mut service,
        "textDocument/declaration",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 0, "character": 11 }
        }),
        3,
    )
    .await;
    assert_eq!(
        declaration["range"]["start"],
        json!({ "line": 0, "character": 10 })
    );

    let implementation = wait_result(
        &mut service,
        "textDocument/implementation",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 0, "character": 11 }
        }),
        4,
    )
    .await;
    assert_eq!(
        implementation[0]["range"]["start"],
        json!({ "line": 3, "character": 7 })
    );

    let supertypes = call(
        &mut service,
        request("typeHierarchy/supertypes", json!({ "item": item }), 5),
    )
    .await
    .expect("supertypes response");
    let (_, result) = supertypes.into_parts();
    let result = result.expect("supertypes result");
    assert_eq!(result[0]["name"], "Shape");

    let selection = wait_result(
        &mut service,
        "textDocument/selectionRange",
        json!({
            "textDocument": { "uri": uri },
            "positions": [{ "line": 5, "character": 13 }]
        }),
        6,
    )
    .await;
    assert_eq!(selection[0]["range"]["start"]["line"], 5);
    assert!(selection[0]["parent"].is_object());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stdlib_definition_and_content_use_the_virtual_document() {
    let scratch = Scratch::new("lsp-protocol-stdlib");
    let root = scratch.path().join("main.tn");
    let text = "import alloc.array;\n\
                function main(): void {\n\
                \x20   let a: alloc.array.Array<i32> = alloc.array.Array<i32>.new();\n\
                }\n";
    write(&root, text);
    let (mut service, _socket) = LspService::build(Backend::new)
        .custom_method("typednative/stdlibContent", Backend::stdlib_content)
        .finish();
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&root).expect("file uri");

    let definition = wait_result(
        &mut service,
        "textDocument/definition",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 2, "character": 25 }
        }),
        2,
    )
    .await;
    assert_eq!(
        definition["uri"].as_str().unwrap().split('?').next(),
        Some("typednative-stdlib:/alloc.array")
    );
    assert!(
        typednative_lsp::protocol::navigation_origin(definition["uri"].as_str().unwrap()).is_some()
    );

    let content = call(
        &mut service,
        request(
            "typednative/stdlibContent",
            json!({ "uri": "typednative-stdlib:/alloc.array" }),
            3,
        ),
    )
    .await
    .expect("content response");
    let (_, result) = content.into_parts();
    let result = result.expect("content result");
    assert!(result.as_str().expect("string").contains("struct Array"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn document_links_expose_a_module_target() {
    let scratch = Scratch::new("lsp-protocol-links");
    let root = scratch.path().join("main.tn");
    let text = "import alloc.array;\nfunction main(): void { }\n";
    write(&root, text);
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&root).expect("file uri");

    let links = wait_result(
        &mut service,
        "textDocument/documentLink",
        json!({ "textDocument": { "uri": uri } }),
        2,
    )
    .await;
    assert_eq!(
        links[0]["target"].as_str().unwrap().split('?').next(),
        Some("typednative-stdlib:/alloc.array")
    );
    assert!(
        typednative_lsp::protocol::navigation_origin(links[0]["target"].as_str().unwrap()).is_some()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn execute_command_accepts_reanalyze_and_configuration_switches_rename_options() {
    let scratch = Scratch::new("lsp-protocol-commands");
    let root = scratch.path().join("main.tn");
    write(&root, "function main(): void { }\n");
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;

    let command = call(
        &mut service,
        request(
            "workspace/executeCommand",
            json!({ "command": "typednative.reanalyze", "arguments": [] }),
            2,
        ),
    )
    .await
    .expect("executeCommand response");
    let (_, result) = command.into_parts();
    assert_eq!(result.expect("executeCommand result"), Value::Null);

    call(
        &mut service,
        notification(
            "workspace/didChangeConfiguration",
            json!({ "settings": { "rename": { "outsideRootPackage": true } } }),
        ),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn initialization_and_configuration_select_the_analysis_semantics() {
    let scratch = Scratch::new("lsp-protocol-analysis-options");
    let root = scratch.path().join("main.tn");
    let text = "class Counter { value: i32 }\n\
                function main(): void {\n\
                \x20   let c = Counter { value: 1 };\n\
                \x20   print(c.value);\n\
                }\n";
    write(&root, text);
    let (mut service, mut socket) = LspService::new(Backend::new);
    initialize_with(&mut service, &root, json!({ "analysis": { "noGc": true } })).await;
    did_open(&mut service, &root, text).await;
    let published = next_diagnostics(&mut socket).await;
    assert!(
        published
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code
                == Some(tower_lsp_server::lsp_types::NumberOrString::String(
                    "E2004".into()
                ))),
        "{:?}",
        published.diagnostics
    );

    call(
        &mut service,
        notification(
            "workspace/didChangeConfiguration",
            json!({ "settings": { "typednative": { "analysis": { "noGc": false } } } }),
        ),
    )
    .await;
    let published = next_diagnostics(&mut socket).await;
    assert!(
        published
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code
                != Some(tower_lsp_server::lsp_types::NumberOrString::String(
                    "E2004".into()
                ))),
        "{:?}",
        published.diagnostics
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_written_code_has_a_code_description_and_an_explain_request() {
    let scratch = Scratch::new("lsp-protocol-explain");
    let root = scratch.path().join("main.tn");
    let text = "function main(): void { let value: i32 = true; }\n";
    write(&root, text);
    let (mut service, mut socket) = LspService::build(Backend::new)
        .custom_method("typednative/explain", Backend::explain_code)
        .finish();
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let published = next_diagnostics(&mut socket).await;
    let diagnostic = published
        .diagnostics
        .iter()
        .find(|diagnostic| {
            diagnostic.code
                == Some(tower_lsp_server::lsp_types::NumberOrString::String(
                    "E0301".into(),
                ))
        })
        .expect("E0301");
    let description = diagnostic
        .code_description
        .as_ref()
        .expect("the written code carries a codeDescription");
    assert_eq!(
        description.href.as_str(),
        "typednative-doc:/diagnostics/E0301"
    );

    let response = call(
        &mut service,
        request("typednative/explain", json!({ "code": "E0301" }), 90),
    )
    .await
    .expect("explain response");
    let (_, result) = response.into_parts();
    let markdown = result
        .expect("explain result")
        .as_str()
        .expect("explain markdown")
        .to_string();
    assert!(
        markdown.starts_with("# E0301 - type mismatch\n\n"),
        "{markdown}"
    );
    assert!(markdown.contains("Lossless numeric widening"), "{markdown}");

    let response = call(
        &mut service,
        request("typednative/explain", json!({ "code": "E9999" }), 91),
    )
    .await
    .expect("unknown-code response");
    let (_, result) = response.into_parts();
    assert!(result.expect("unknown-code result").is_null());

    let response = call(&mut service, request("typednative/explain", json!({}), 92))
        .await
        .expect("missing-code response");
    let (_, result) = response.into_parts();
    assert!(result.is_err(), "{result:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn incremental_changes_edit_the_current_buffer() {
    let scratch = Scratch::new("lsp-protocol-incremental");
    let root = scratch.path().join("main.tn");
    let text = "function main(): void { let value: i32 = 1; }\n";
    write(&root, text);
    let (mut service, mut socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&root).unwrap();
    call(
        &mut service,
        notification(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": uri, "version": 2 },
                "contentChanges": [{
                    "range": {
                        "start": { "line": 0, "character": 41 },
                        "end": { "line": 0, "character": 42 }
                    },
                    "text": "true"
                }]
            }),
        ),
    )
    .await;
    let published = next_diagnostics(&mut socket).await;
    assert!(
        published
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code
                == Some(tower_lsp_server::lsp_types::NumberOrString::String(
                    "E0301".into()
                ))),
        "{:?}",
        published.diagnostics
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_discarded_result_is_tagged_unnecessary() {
    let scratch = Scratch::new("lsp-protocol-diagnostic-tags");
    let root = scratch.path().join("main.tn");
    let text = "function f(): Result<i32, u8> { return Ok(1); }\n\
                function main(): void { f(); print(2); }\n";
    write(&root, text);
    let (mut service, mut socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&root).unwrap();
    call(
        &mut service,
        notification(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": uri, "version": 2 },
                "contentChanges": [{ "text": text }]
            }),
        ),
    )
    .await;
    let published = next_diagnostics(&mut socket).await;
    let warning = published
        .diagnostics
        .iter()
        .find(|diagnostic| {
            diagnostic.code
                == Some(tower_lsp_server::lsp_types::NumberOrString::String(
                    "W0302".into(),
                ))
        })
        .unwrap_or_else(|| panic!("no W0302 in {:?}", published.diagnostics));
    assert_eq!(
        warning.tags.as_deref(),
        Some([tower_lsp_server::lsp_types::DiagnosticTag::UNNECESSARY].as_slice())
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_deprecated_use_is_tagged_deprecated() {
    let scratch = Scratch::new("lsp-protocol-diagnostic-deprecated");
    let root = scratch.path().join("main.tn");
    let text = "@deprecated(\"use fresh\")\n\
                function old(): i32 { return 1; }\n\
                function main(): void { print(old()); }\n";
    write(&root, text);
    let (mut service, mut socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&root).unwrap();
    call(
        &mut service,
        notification(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": uri, "version": 2 },
                "contentChanges": [{ "text": text }]
            }),
        ),
    )
    .await;
    let published = next_diagnostics(&mut socket).await;
    let warning = published
        .diagnostics
        .iter()
        .find(|diagnostic| {
            diagnostic.code
                == Some(tower_lsp_server::lsp_types::NumberOrString::String(
                    "W3202".into(),
                ))
        })
        .unwrap_or_else(|| panic!("no W3202 in {:?}", published.diagnostics));
    assert_eq!(
        warning.tags.as_deref(),
        Some([tower_lsp_server::lsp_types::DiagnosticTag::DEPRECATED].as_slice())
    );
    assert_eq!(
        warning
            .code_description
            .as_ref()
            .map(|description| description.href.as_str()),
        Some("typednative-doc:/diagnostics/W3202")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn watched_files_only_reanalyze_for_sources_and_manifests() {
    let scratch = Scratch::new("lsp-protocol-watched-files");
    let root = scratch.path().join("main.tn");
    let text = "function main(): void { print(missing); }\n";
    write(&root, text);
    let (mut service, mut socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let _ = next_diagnostics(&mut socket).await;
    let uri = Url::from_file_path(&root).unwrap();

    let response = call(
        &mut service,
        request(
            "textDocument/diagnostic",
            json!({ "textDocument": { "uri": uri } }),
            20,
        ),
    )
    .await
    .expect("diagnostic response");
    let (_, result) = response.into_parts();
    let report = result.expect("diagnostic report");
    let result_id = report["resultId"].as_str().expect("result id").to_string();

    let module = scratch.path().join("other.tn");
    write(&module, "struct Other { value: i32 }\n");
    let module = Url::from_file_path(&module).unwrap();
    call(
        &mut service,
        notification(
            "workspace/didChangeWatchedFiles",
            json!({ "changes": [{ "uri": module, "type": 1 }] }),
        ),
    )
    .await;
    let _ = next_diagnostics(&mut socket).await;
    let response = call(
        &mut service,
        request(
            "textDocument/diagnostic",
            json!({
                "textDocument": { "uri": uri },
                "previousResultId": result_id
            }),
            22,
        ),
    )
    .await
    .expect("diagnostic response");
    let (_, result) = response.into_parts();
    let report = result.expect("diagnostic report");
    assert_eq!(report["kind"], "full", "{report:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn did_open_and_did_change_publish_diagnostics() {
    let scratch = Scratch::new("lsp-protocol-diagnostics");
    let root = scratch.path().join("main.tn");
    let valid = "function main(): void { let value = 40; println(value); }\n";
    write(&root, valid);
    let (mut service, mut socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, valid).await;

    let uri = Url::from_file_path(&root).unwrap();
    call(
        &mut service,
        notification(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": uri, "version": 2 },
                "contentChanges": [
                    { "text": "function main(): void { let value: i32 = true; }\n" }
                ]
            }),
        ),
    )
    .await;
    let published = next_diagnostics(&mut socket).await;
    assert!(
        published
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code
                == Some(tower_lsp_server::lsp_types::NumberOrString::String(
                    "E0301".into()
                ))),
        "{:?}",
        published.diagnostics
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pull_diagnostics_answer_documents_and_the_workspace() {
    let scratch = Scratch::new("lsp-protocol-pull-diagnostics");
    let root = scratch.path().join("main.tn");
    let text = "function main(): void { print(missing); }\n";
    write(&root, text);
    let (mut service, mut socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    // Wait for the push so the pull reads a completed analysis.
    let published = next_diagnostics(&mut socket).await;
    assert!(!published.diagnostics.is_empty(), "{published:?}");
    let uri = Url::from_file_path(&root).unwrap();

    let response = call(
        &mut service,
        request(
            "textDocument/diagnostic",
            json!({ "textDocument": { "uri": uri } }),
            12,
        ),
    )
    .await
    .expect("diagnostic response");
    let (_, result) = response.into_parts();
    let report = result.expect("diagnostic report");
    assert_eq!(report["kind"], "full", "{report:?}");
    let items = report["items"].as_array().expect("items");
    assert!(
        items.iter().any(|item| item["code"] == "E0201"),
        "{items:?}"
    );
    let result_id = report["resultId"]
        .as_str()
        .expect("the report carries a result id")
        .to_string();

    // The same result id reports the previous answer as unchanged.
    let response = call(
        &mut service,
        request(
            "textDocument/diagnostic",
            json!({
                "textDocument": { "uri": uri },
                "previousResultId": result_id
            }),
            13,
        ),
    )
    .await
    .expect("diagnostic response");
    let (_, result) = response.into_parts();
    let report = result.expect("diagnostic report");
    assert_eq!(report["kind"], "unchanged", "{report:?}");

    // A workspace pull lists every file of the analysis.
    let response = call(
        &mut service,
        request(
            "workspace/diagnostic",
            json!({ "previousResultIds": [] }),
            14,
        ),
    )
    .await
    .expect("workspace diagnostic response");
    let (_, result) = response.into_parts();
    let report = result.expect("workspace diagnostic report");
    let items = report["items"].as_array().expect("items");
    assert!(
        items.iter().any(|item| item["uri"] == uri.as_str()),
        "{items:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_workspace_pull_scans_every_tn_file() {
    let scratch = Scratch::new("lsp-protocol-workspace-scan");
    let root = scratch.path().join("workspace");
    std::fs::create_dir_all(&root).unwrap();
    let main = root.join("main.tn");
    let extra = root.join("extra.tn");
    let clean = root.join("clean.tn");
    let main_text = "function f(): Result<i32, u8> { return Ok(1); }\n\
                     function main(): void { f(); print(2); }\n";
    write(&main, main_text);
    write(
        &extra,
        "function extra(): void { let value: i32 = true; }\n",
    );
    write(&clean, "function clean(): i32 { return 1; }\n");
    let (mut service, mut socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &main, main_text).await;
    let published = next_diagnostics(&mut socket).await;
    assert!(
        published
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code
                == Some(tower_lsp_server::lsp_types::NumberOrString::String(
                    "W0302".into()
                ))),
        "{published:?}"
    );

    let response = call(
        &mut service,
        request(
            "workspace/diagnostic",
            json!({ "previousResultIds": [] }),
            50,
        ),
    )
    .await
    .expect("workspace diagnostic response");
    let (_, result) = response.into_parts();
    let report = result.expect("workspace diagnostic report");
    let items = report["items"].as_array().expect("items");
    assert_eq!(items.len(), 3, "{items:?}");
    let main_uri = Url::from_file_path(&main).unwrap().to_string();
    let extra_uri = Url::from_file_path(&extra).unwrap().to_string();
    let clean_uri = Url::from_file_path(&clean).unwrap().to_string();
    let extra_item = items
        .iter()
        .find(|item| item["uri"] == extra_uri)
        .expect("the unimported file is scanned");
    assert_eq!(extra_item["kind"], "full", "{extra_item:?}");
    assert!(
        extra_item["items"]
            .as_array()
            .expect("extra diagnostics")
            .iter()
            .any(|diagnostic| diagnostic["code"] == "E0301"),
        "{extra_item:?}"
    );
    let clean_item = items
        .iter()
        .find(|item| item["uri"] == clean_uri)
        .expect("the clean file is reported");
    assert_eq!(
        clean_item["items"].as_array().expect("clean items").len(),
        0
    );
    let main_item = items
        .iter()
        .find(|item| item["uri"] == main_uri)
        .expect("the active file is reported");
    assert!(
        main_item["items"]
            .as_array()
            .expect("main diagnostics")
            .iter()
            .any(|diagnostic| diagnostic["code"] == "W0302"),
        "{main_item:?}"
    );

    let result_id = extra_item["resultId"].as_str().expect("result id");
    let previous: Vec<serde_json::Value> = items
        .iter()
        .map(|item| json!({ "uri": item["uri"], "value": result_id }))
        .collect();
    let response = call(
        &mut service,
        request(
            "workspace/diagnostic",
            json!({ "previousResultIds": previous }),
            51,
        ),
    )
    .await
    .expect("workspace diagnostic response");
    let (_, result) = response.into_parts();
    let report = result.expect("workspace diagnostic report");
    let items = report["items"].as_array().expect("items");
    assert_eq!(items.len(), 3, "{items:?}");
    assert!(
        items.iter().all(|item| item["kind"] == "unchanged"),
        "{items:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn call_hierarchy_over_the_protocol() {
    let scratch = Scratch::new("lsp-protocol-call-hierarchy");
    let root = scratch.path().join("main.tn");
    let text = "function leaf(): i32 { return 1; }\n\
                function middle(): i32 { return leaf(); }\n\
                function main(): void { let x = middle(); }\n";
    write(&root, text);
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&root).unwrap();

    let response = call(
        &mut service,
        request(
            "textDocument/prepareCallHierarchy",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": 0, "character": 10 }
            }),
            15,
        ),
    )
    .await
    .expect("prepareCallHierarchy response");
    let (_, result) = response.into_parts();
    let leaf = result.expect("prepareCallHierarchy result");
    let leaf = leaf.as_array().expect("items");
    assert_eq!(leaf.len(), 1, "{leaf:?}");
    assert_eq!(leaf[0]["name"], "leaf");
    assert_eq!(leaf[0]["kind"], 12, "LSP Function");
    let leaf_item = leaf[0].clone();

    let response = call(
        &mut service,
        request(
            "callHierarchy/incomingCalls",
            json!({ "item": leaf_item }),
            16,
        ),
    )
    .await
    .expect("incomingCalls response");
    let (_, result) = response.into_parts();
    let incoming = result.expect("incomingCalls result");
    let incoming = incoming.as_array().expect("incoming calls");
    assert_eq!(incoming.len(), 1, "{incoming:?}");
    assert_eq!(incoming[0]["from"]["name"], "middle");
    assert_eq!(
        incoming[0]["fromRanges"]
            .as_array()
            .expect("fromRanges")
            .len(),
        1
    );

    let response = call(
        &mut service,
        request(
            "textDocument/prepareCallHierarchy",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": 1, "character": 10 }
            }),
            17,
        ),
    )
    .await
    .expect("prepareCallHierarchy response");
    let (_, result) = response.into_parts();
    let middle = result.expect("prepareCallHierarchy result");
    let middle = middle.as_array().expect("items");
    let middle_item = middle[0].clone();

    let response = call(
        &mut service,
        request(
            "callHierarchy/outgoingCalls",
            json!({ "item": middle_item }),
            18,
        ),
    )
    .await
    .expect("outgoingCalls response");
    let (_, result) = response.into_parts();
    let outgoing = result.expect("outgoingCalls result");
    let outgoing = outgoing.as_array().expect("outgoing calls");
    assert_eq!(outgoing.len(), 1, "{outgoing:?}");
    assert_eq!(outgoing[0]["to"]["name"], "leaf");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn repeated_call_hierarchy_queries_reuse_the_generation_index() {
    let scratch = Scratch::new("lsp-protocol-call-hierarchy-index");
    let root = scratch.path().join("main.tn");
    let text = "function leaf(): i32 { return 1; }\n\
                function middle(): i32 { return leaf(); }\n\
                function main(): void { let x = middle(); }\n";
    write(&root, text);
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&root).unwrap();

    let prepare_params = |line: u32| {
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": line, "character": 10 }
        })
    };
    let prepare = |line: u32, id: i64| {
        request(
            "textDocument/prepareCallHierarchy",
            prepare_params(line),
            id,
        )
    };

    let before = service.inner().call_hierarchy_builds().await;
    // A clean file publishes nothing: poll until the analysis answers.
    let leaf = wait_result(
        &mut service,
        "textDocument/prepareCallHierarchy",
        prepare_params(0),
        59,
    )
    .await;
    let leaf = leaf.as_array().expect("items");
    assert_eq!(leaf[0]["name"], "leaf");
    let leaf_item = leaf[0].clone();
    let after_first = service.inner().call_hierarchy_builds().await;
    assert_eq!(
        after_first,
        before + 1,
        "the first query builds one index for the generation"
    );

    // Repeated prepare/incoming/outgoing requests at the same generation must
    // answer from that index instead of building another one.
    let response = call(&mut service, prepare(0, 61))
        .await
        .expect("prepareCallHierarchy response");
    let (_, result) = response.into_parts();
    let leaf_again = result.expect("prepareCallHierarchy result");
    assert_eq!(leaf_again.as_array().expect("items")[0], leaf_item);
    for id in [62, 63] {
        let response = call(
            &mut service,
            request(
                "callHierarchy/incomingCalls",
                json!({ "item": leaf_item }),
                id,
            ),
        )
        .await
        .expect("incomingCalls response");
        let (_, result) = response.into_parts();
        let incoming = result.expect("incomingCalls result");
        assert_eq!(
            incoming.as_array().expect("incoming calls")[0]["from"]["name"],
            "middle"
        );
    }
    let response = call(&mut service, prepare(1, 64))
        .await
        .expect("prepareCallHierarchy response");
    let (_, result) = response.into_parts();
    let middle = result.expect("prepareCallHierarchy result");
    let middle_item = middle.as_array().expect("items")[0].clone();
    for id in [65, 66] {
        let response = call(
            &mut service,
            request(
                "callHierarchy/outgoingCalls",
                json!({ "item": middle_item }),
                id,
            ),
        )
        .await
        .expect("outgoingCalls response");
        let (_, result) = response.into_parts();
        let outgoing = result.expect("outgoingCalls result");
        assert_eq!(
            outgoing.as_array().expect("outgoing calls")[0]["to"]["name"],
            "leaf"
        );
    }
    let after_repeats = service.inner().call_hierarchy_builds().await;
    assert_eq!(
        after_repeats, after_first,
        "repeated queries reuse the index instead of rebuilding the graph"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn workspace_symbol_resolve_fills_the_missing_range() {
    let scratch = Scratch::new("lsp-protocol-symbol-resolve");
    let root = scratch.path().join("main.tn");
    let text = "struct Widget { n: i32 }\nfunction main(): void { let w = Widget { n: 1 }; }\n";
    write(&root, text);
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize_with_capabilities(
        &mut service,
        &root,
        json!({}),
        json!({
            "workspace": {
                "symbol": {
                    "resolveSupport": { "properties": ["location.range"] }
                }
            }
        }),
    )
    .await;
    did_open(&mut service, &root, text).await;

    let response = call(
        &mut service,
        request("workspace/symbol", json!({ "query": "Widget" }), 70),
    )
    .await
    .expect("workspace/symbol response");
    let (_, result) = response.into_parts();
    let symbols = result.expect("workspace symbols");
    let symbols = symbols.as_array().expect("symbols");
    let widget = symbols
        .iter()
        .find(|symbol| symbol["name"] == "Widget")
        .expect("Widget symbol")
        .clone();
    assert!(
        widget["location"]["uri"].is_string(),
        "a resolving client gets a URI-only location: {widget}"
    );
    assert!(
        widget["location"]["range"].is_null(),
        "the range awaits resolve: {widget}"
    );
    let encoded = widget["data"]["range"].clone();
    assert!(
        encoded.is_object(),
        "the resolve data carries the range: {widget}"
    );

    let response = call(
        &mut service,
        request("workspaceSymbol/resolve", widget.clone(), 71),
    )
    .await
    .expect("workspaceSymbol/resolve response");
    let (_, result) = response.into_parts();
    let resolved = result.expect("resolved symbol");
    assert_eq!(resolved["name"], "Widget");
    assert_eq!(resolved["location"]["range"], encoded);
    assert_eq!(
        resolved["location"]["uri"], widget["location"]["uri"],
        "the resolved URI is the one the symbol was returned with"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_multi_root_workspace_analyzes_every_folder() {
    let scratch = Scratch::new("lsp-protocol-multi-root");
    let a = scratch.path().join("a");
    let b = scratch.path().join("b");
    for (directory, name, symbol, value) in [(&a, "a", "Alpha", "true"), (&b, "b", "Beta", "false")]
    {
        std::fs::create_dir_all(directory.join("src")).unwrap();
        write(
            &directory.join("package.tn.json"),
            &format!("{{ \"name\": \"{name}\", \"version\": \"0.1.0\" }}\n"),
        );
        write(
            &directory.join("src/main.tn"),
            &format!(
                "struct {symbol} {{ n: i32 }}\nfunction main(): void {{ let x: i32 = {value}; }}\n"
            ),
        );
    }
    let a_main = a.join("src/main.tn");
    let b_main = b.join("src/main.tn");
    let a_uri = Url::from_file_path(&a_main).unwrap();
    let b_uri = Url::from_file_path(&b_main).unwrap();
    let b_folder_uri = Url::from_file_path(&b).unwrap();
    let (mut service, mut socket) = LspService::new(Backend::new);
    initialize_with_folders(&mut service, &[&a, &b], json!({})).await;

    // Every folder is analyzed and pushed without opening either one.
    let mut published = Vec::new();
    while published.len() < 2 {
        let diagnostics = next_diagnostics(&mut socket).await;
        if !diagnostics.diagnostics.is_empty() && !published.contains(&diagnostics.uri) {
            published.push(diagnostics.uri.clone());
        }
    }
    assert!(published.contains(&a_uri));
    assert!(published.contains(&b_uri));

    let names = |value: &Value| -> Vec<String> {
        value
            .as_array()
            .expect("symbols")
            .iter()
            .map(|symbol| symbol["name"].as_str().expect("name").to_string())
            .collect()
    };
    let alpha = wait_result(
        &mut service,
        "workspace/symbol",
        json!({ "query": "Alpha" }),
        20,
    )
    .await;
    assert!(names(&alpha).contains(&"Alpha".to_string()), "{alpha}");
    let beta = wait_result(
        &mut service,
        "workspace/symbol",
        json!({ "query": "Beta" }),
        21,
    )
    .await;
    assert!(
        names(&beta).contains(&"Beta".to_string()),
        "the inactive folder is in the merged symbols: {beta}"
    );

    // A query for the inactive folder answers from its own session.
    let hover = wait_result(
        &mut service,
        "textDocument/hover",
        json!({
            "textDocument": { "uri": b_uri },
            "position": { "line": 0, "character": 8 }
        }),
        22,
    )
    .await;
    assert!(hover.to_string().contains("Beta"), "{hover}");

    // Removing a folder drops its project and merged symbols; the other
    // folder keeps working.
    call(
        &mut service,
        notification(
            "workspace/didChangeWorkspaceFolders",
            json!({
                "event": {
                    "added": [],
                    "removed": [{ "uri": b_folder_uri, "name": "b" }]
                }
            }),
        ),
    )
    .await;
    let response = call(
        &mut service,
        request("workspace/symbol", json!({ "query": "Beta" }), 23),
    )
    .await
    .expect("workspace/symbol response");
    let (_, result) = response.into_parts();
    assert!(
        names(&result.expect("symbols")).is_empty(),
        "the removed folder has no symbols"
    );
    let alpha = wait_result(
        &mut service,
        "workspace/symbol",
        json!({ "query": "Alpha" }),
        24,
    )
    .await;
    assert!(names(&alpha).contains(&"Alpha".to_string()));

    // Adding the folder back starts its project again.
    call(
        &mut service,
        notification(
            "workspace/didChangeWorkspaceFolders",
            json!({
                "event": {
                    "added": [{ "uri": b_folder_uri, "name": "b" }],
                    "removed": []
                }
            }),
        ),
    )
    .await;
    let beta = wait_result(
        &mut service,
        "workspace/symbol",
        json!({ "query": "Beta" }),
        25,
    )
    .await;
    assert!(names(&beta).contains(&"Beta".to_string()));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hierarchy_follow_ups_stay_in_the_originating_project_and_generation() {
    let scratch = Scratch::new("lsp-hierarchy-projects");
    let a = scratch.path().join("a");
    let b = scratch.path().join("b");
    for (directory, prefix) in [(&a, "A"), (&b, "B")] {
        std::fs::create_dir_all(directory).unwrap();
        write(&directory.join("main.tn"), &format!(
            "class {prefix}Base {{}}\nclass {prefix}Child extends {prefix}Base {{}}\nfunction {prefix}target(): void {{}}\nfunction {prefix}caller(): void {{ {prefix}target(); }}\n"
        ));
    }
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize_with_folders(&mut service, &[&a, &b], json!({})).await;
    let a_uri = Url::from_file_path(a.join("main.tn")).unwrap();
    let b_uri = Url::from_file_path(b.join("main.tn")).unwrap();
    // Complete both analyses before issuing a follow-up with colliding local definition ids.
    wait_result(
        &mut service,
        "textDocument/documentSymbol",
        json!({"textDocument":{"uri":a_uri}}),
        10,
    )
    .await;
    let prepared = wait_result(
        &mut service,
        "textDocument/prepareCallHierarchy",
        json!({"textDocument":{"uri":b_uri},"position":{"line":2,"character":12}}),
        11,
    )
    .await;
    let target = prepared[0].clone();
    let incoming = call(
        &mut service,
        request("callHierarchy/incomingCalls", json!({"item":target}), 12),
    )
    .await
    .unwrap()
    .into_parts()
    .1
    .unwrap();
    assert_eq!(incoming[0]["from"]["name"], "Bcaller", "{incoming}");
    assert_eq!(incoming[0]["from"]["uri"], b_uri.as_str());
    let outgoing = call(
        &mut service,
        request(
            "callHierarchy/outgoingCalls",
            json!({"item":incoming[0]["from"]}),
            13,
        ),
    )
    .await
    .unwrap()
    .into_parts()
    .1
    .unwrap();
    assert_eq!(outgoing[0]["to"]["name"], "Btarget");
    assert_eq!(outgoing[0]["to"]["uri"], b_uri.as_str());

    let prepared = wait_result(
        &mut service,
        "textDocument/prepareTypeHierarchy",
        json!({"textDocument":{"uri":b_uri},"position":{"line":1,"character":8}}),
        14,
    )
    .await;
    let child = prepared[0].clone();
    let supers = call(
        &mut service,
        request("typeHierarchy/supertypes", json!({"item":child}), 15),
    )
    .await
    .unwrap()
    .into_parts()
    .1
    .unwrap();
    assert_eq!(supers[0]["name"], "BBase", "{supers}");
    assert_eq!(supers[0]["uri"], b_uri.as_str());
    let subs = call(
        &mut service,
        request("typeHierarchy/subtypes", json!({"item":supers[0]}), 16),
    )
    .await
    .unwrap()
    .into_parts()
    .1
    .unwrap();
    assert_eq!(subs[0]["name"], "BChild");

    did_open(
        &mut service,
        &b.join("main.tn"),
        &std::fs::read_to_string(b.join("main.tn")).unwrap(),
    )
    .await;
    wait_result(
        &mut service,
        "textDocument/documentSymbol",
        json!({"textDocument":{"uri":b_uri}}),
        17,
    )
    .await;
    for (method, item) in [
        ("callHierarchy/incomingCalls", &target),
        ("typeHierarchy/supertypes", &child),
    ] {
        let stale = call(&mut service, request(method, json!({"item":item}), 18))
            .await
            .unwrap()
            .into_parts()
            .1
            .unwrap();
        assert_eq!(
            stale,
            json!([]),
            "stale hierarchy data must not name a new generation"
        );
    }
    let mut malformed = target.clone();
    malformed["data"] = json!({"definition":"not-a-key"});
    let answer = call(
        &mut service,
        request("callHierarchy/incomingCalls", json!({"item":malformed}), 19),
    )
    .await
    .unwrap()
    .into_parts()
    .1
    .unwrap();
    assert_eq!(answer, json!([]));

    let folder = json!({"uri": Url::from_file_path(&b).unwrap(), "name": "b"});
    call(
        &mut service,
        notification(
            "workspace/didChangeWorkspaceFolders",
            json!({
                "event": {"removed": [folder], "added": []}
            }),
        ),
    )
    .await;
    let removed = call(
        &mut service,
        request("callHierarchy/incomingCalls", json!({"item":target}), 20),
    )
    .await
    .unwrap()
    .into_parts()
    .1
    .unwrap();
    assert_eq!(removed, json!([]));
    let replacement = std::fs::read_to_string(b.join("main.tn"))
        .unwrap()
        .replace('B', "C");
    write(&b.join("main.tn"), &replacement);
    call(
        &mut service,
        notification(
            "workspace/didChangeWorkspaceFolders",
            json!({
                "event": {"removed": [], "added": [folder]}
            }),
        ),
    )
    .await;
    let fresh = wait_result(
        &mut service,
        "textDocument/prepareCallHierarchy",
        json!({
            "textDocument":{"uri":b_uri}, "position":{"line":2,"character":12}
        }),
        21,
    )
    .await;
    assert_eq!(fresh[0]["name"], "Ctarget");
    for (method, item) in [
        ("callHierarchy/incomingCalls", &target),
        ("typeHierarchy/supertypes", &child),
    ] {
        let stale = call(&mut service, request(method, json!({"item":item}), 22))
            .await
            .unwrap()
            .into_parts()
            .1
            .unwrap();
        assert_eq!(
            stale,
            json!([]),
            "a recreated folder must not revive old hierarchy keys"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_multi_root_workspace_pull_uses_every_folder_overlay() {
    let scratch = Scratch::new("lsp-protocol-multi-root-pull");
    let a = scratch.path().join("a");
    let b = scratch.path().join("b");
    for (directory, name, symbol) in [(&a, "a", "Alpha"), (&b, "b", "Beta")] {
        std::fs::create_dir_all(directory.join("src")).unwrap();
        write(
            &directory.join("package.tn.json"),
            &format!("{{ \"name\": \"{name}\", \"version\": \"0.1.0\" }}\n"),
        );
        write(
            &directory.join("src/main.tn"),
            &format!("struct {symbol} {{ n: i32 }}\nfunction main(): void {{ }}\n"),
        );
    }
    let a_main = a.join("src/main.tn");
    let b_main = b.join("src/main.tn");
    let a_uri = Url::from_file_path(&a_main).unwrap().to_string();
    let b_uri = Url::from_file_path(&b_main).unwrap().to_string();
    let bad_a = "function main(): void { let value: i32 = true; }\n";
    let (mut service, mut socket) = LspService::new(Backend::new);
    initialize_with_folders(&mut service, &[&a, &b], json!({})).await;
    did_open(&mut service, &a_main, bad_a).await;
    loop {
        let published = next_diagnostics(&mut socket).await;
        if published.uri.as_str() == a_uri
            && published.diagnostics.iter().any(|diagnostic| {
                diagnostic.code
                    == Some(tower_lsp_server::lsp_types::NumberOrString::String(
                        "E0301".into(),
                    ))
            })
        {
            break;
        }
    }

    let response = call(
        &mut service,
        request(
            "workspace/diagnostic",
            json!({ "previousResultIds": [] }),
            50,
        ),
    )
    .await
    .expect("workspace diagnostic response");
    let (_, result) = response.into_parts();
    let report = result.expect("workspace diagnostic report");
    let items = report["items"].as_array().expect("items");
    let a_item = items
        .iter()
        .find(|item| item["uri"] == a_uri)
        .expect("the edited folder is reported");
    assert!(
        a_item["items"]
            .as_array()
            .expect("a diagnostics")
            .iter()
            .any(|diagnostic| diagnostic["code"] == "E0301"),
        "the unsaved overlay is scanned: {a_item:?}"
    );
    let b_item = items
        .iter()
        .find(|item| item["uri"] == b_uri)
        .expect("the other folder is reported");
    assert_eq!(
        b_item["items"].as_array().expect("b diagnostics").len(),
        0,
        "the second folder is clean: {b_item:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn document_symbols_over_the_protocol() {
    let scratch = Scratch::new("lsp-protocol-symbols");
    let root = scratch.path().join("main.tn");
    let text = "struct Point { x: i32 }\nfunction main(): void { }\n";
    write(&root, text);
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&root).unwrap();
    let response = call(
        &mut service,
        request(
            "textDocument/documentSymbol",
            json!({ "textDocument": { "uri": uri } }),
            7,
        ),
    )
    .await
    .expect("documentSymbol response");
    let (_, result) = response.into_parts();
    let symbols = result.expect("documentSymbol result");
    let symbols = symbols.as_array().expect("nested symbols");
    assert_eq!(symbols.len(), 2, "{symbols:?}");
    assert_eq!(symbols[0]["name"], "Point");
    assert_eq!(symbols[0]["kind"], 23, "LSP Struct");
    assert_eq!(symbols[0]["selectionRange"]["start"]["character"], 7);
    assert_eq!(symbols[0]["children"][0]["name"], "x");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hover_definition_and_rename_over_the_protocol() {
    let scratch = Scratch::new("lsp-protocol-queries");
    let root = scratch.path().join("main.tn");
    let text = "function main(): void {\n    let value = 40;\n    println(value);\n}\n";
    write(&root, text);
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&root).unwrap();

    let hover = call(
        &mut service,
        request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": uri }, "position": { "line": 2, "character": 14 } }),
            2,
        ),
    )
    .await
    .expect("hover response");
    let (_, result) = hover.into_parts();
    let hover = result.expect("hover result");
    let contents = hover["contents"]["value"].as_str().expect("markdown hover");
    assert!(contents.contains("i32"), "{contents}");

    let definition = call(
        &mut service,
        request(
            "textDocument/definition",
            json!({ "textDocument": { "uri": uri }, "position": { "line": 2, "character": 14 } }),
            3,
        ),
    )
    .await
    .expect("definition response");
    let (_, result) = definition.into_parts();
    let definition = result.expect("definition result");
    assert_eq!(definition["range"]["start"]["line"], 1);
    assert_eq!(definition["range"]["start"]["character"], 8);

    let rename = call(
        &mut service,
        request(
            "textDocument/rename",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": 2, "character": 14 },
                "newName": "answer"
            }),
            4,
        ),
    )
    .await
    .expect("rename response");
    let (_, result) = rename.into_parts();
    let rename = result.expect("rename result");
    let changes = rename["changes"].as_object().expect("changes");
    assert_eq!(changes.len(), 1);
    let edits = changes.values().next().unwrap().as_array().expect("edits");
    assert_eq!(edits.len(), 2, "{edits:?}");
    assert!(edits.iter().all(|edit| edit["newText"] == "answer"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn references_and_document_highlights_over_the_protocol() {
    let scratch = Scratch::new("lsp-protocol-references");
    let root = scratch.path().join("main.tn");
    let text = "function main(): void {\n    let value = 40;\n    println(value);\n}\n";
    write(&root, text);
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&root).unwrap();

    let response = call(
        &mut service,
        request(
            "textDocument/references",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": 2, "character": 14 },
                "context": { "includeDeclaration": true }
            }),
            5,
        ),
    )
    .await
    .expect("references response");
    let (_, result) = response.into_parts();
    let locations = result.expect("references result");
    let locations = locations.as_array().expect("locations");
    assert_eq!(locations.len(), 2, "{locations:?}");
    assert_eq!(
        locations[0]["range"]["start"],
        json!({ "line": 1, "character": 8 })
    );
    assert_eq!(
        locations[1]["range"]["start"],
        json!({ "line": 2, "character": 12 })
    );

    let response = call(
        &mut service,
        request(
            "textDocument/references",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": 2, "character": 14 },
                "context": { "includeDeclaration": false }
            }),
            6,
        ),
    )
    .await
    .expect("references response");
    let (_, result) = response.into_parts();
    let locations = result.expect("references result");
    assert_eq!(locations.as_array().map(Vec::len), Some(1), "{locations:?}");

    let response = call(
        &mut service,
        request(
            "textDocument/documentHighlight",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": 2, "character": 14 }
            }),
            7,
        ),
    )
    .await
    .expect("documentHighlight response");
    let (_, result) = response.into_parts();
    let highlights = result.expect("documentHighlight result");
    let highlights = highlights.as_array().expect("highlights");
    assert_eq!(highlights.len(), 2, "{highlights:?}");
    assert_eq!(highlights[0]["kind"], 1, "DocumentHighlightKind.Text");
    assert_eq!(highlights[1]["kind"], 2, "DocumentHighlightKind.Read");
    assert_eq!(
        highlights[0]["range"]["start"],
        json!({ "line": 1, "character": 8 })
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn document_highlights_classify_a_read_and_a_write() {
    let scratch = Scratch::new("lsp-protocol-highlight-write");
    let root = scratch.path().join("main.tn");
    let text = "function main(): void {\n\
                \x20   let value = 1;\n\
                \x20   let copy = value;\n\
                \x20   value = 2;\n\
                }\n";
    write(&root, text);
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&root).unwrap();

    let response = call(
        &mut service,
        request(
            "textDocument/documentHighlight",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": 2, "character": 17 }
            }),
            10,
        ),
    )
    .await
    .expect("documentHighlight response");
    let (_, result) = response.into_parts();
    let highlights = result.expect("documentHighlight result");
    let highlights = highlights.as_array().expect("highlights");
    let kinds: Vec<i64> = highlights
        .iter()
        .map(|highlight| highlight["kind"].as_i64().expect("kind"))
        .collect();
    assert_eq!(kinds, vec![1, 2, 3], "{highlights:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn signature_help_over_the_protocol() {
    let scratch = Scratch::new("lsp-protocol-signature");
    let root = scratch.path().join("main.tn");
    let text = "function greet(read name: string, move times: i32): bool { return times > 0; }\n\
                function main(): void {\n\
                \x20   let ok = greet(\"x\", 2);\n\
                }\n";
    write(&root, text);
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&root).unwrap();

    let response = call(
        &mut service,
        request(
            "textDocument/signatureHelp",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": 2, "character": 24 }
            }),
            8,
        ),
    )
    .await
    .expect("signatureHelp response");
    let (_, result) = response.into_parts();
    let help = result.expect("signatureHelp result");
    assert_eq!(
        help["signatures"][0]["label"],
        "function greet(name: string, move times: i32): bool"
    );
    assert_eq!(
        help["signatures"][0]["parameters"][0]["label"],
        "name: string"
    );
    assert_eq!(
        help["signatures"][0]["parameters"][1]["label"],
        "move times: i32"
    );
    assert_eq!(help["signatures"][0]["activeParameter"], 1);
    assert_eq!(help["activeSignature"], 0);
    assert_eq!(help["activeParameter"], 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn overload_signature_help_lists_the_candidates() {
    let scratch = Scratch::new("lsp-protocol-signature-overload");
    let root = scratch.path().join("main.tn");
    let text = "function show_i32(read x: i32): i32 { return x; }\n\
                function show_bool(read x: bool): i32 { return 1; }\n\
                function show = overload { show_i32, show_bool };\n\
                function main(): void {\n\
                \x20   let b = show(true);\n\
                }\n";
    write(&root, text);
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&root).unwrap();

    let response = call(
        &mut service,
        request(
            "textDocument/signatureHelp",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": 4, "character": 20 }
            }),
            9,
        ),
    )
    .await
    .expect("signatureHelp response");
    let (_, result) = response.into_parts();
    let help = result.expect("signatureHelp result");
    assert_eq!(
        help["signatures"][0]["label"],
        "function show_i32(x: i32): i32"
    );
    assert_eq!(
        help["signatures"][1]["label"],
        "function show_bool(x: bool): i32"
    );
    assert_eq!(help["activeSignature"], 1);
    assert_eq!(help["signatures"][1]["activeParameter"], 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn formatting_over_the_protocol() {
    let scratch = Scratch::new("lsp-protocol-formatting");
    let root = scratch.path().join("main.tn");
    let text = "function main(){print(1);}\n";
    write(&root, text);
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&root).unwrap();

    let response = call(
        &mut service,
        request(
            "textDocument/formatting",
            json!({
                "textDocument": { "uri": uri },
                "options": { "tabSize": 4, "insertSpaces": true }
            }),
            9,
        ),
    )
    .await
    .expect("formatting response");
    let (_, result) = response.into_parts();
    let edits = result.expect("formatting result");
    let edits = edits.as_array().expect("edits");
    assert_eq!(edits.len(), 1, "{edits:?}");
    assert_eq!(edits[0]["newText"], "function main() {\n    print(1);\n}\n");
    assert_eq!(
        edits[0]["range"],
        json!({
            "start": { "line": 0, "character": 0 },
            "end": { "line": 1, "character": 0 }
        })
    );

    // A range containing the changed line returns the same hunk.
    let response = call(
        &mut service,
        request(
            "textDocument/rangeFormatting",
            json!({
                "textDocument": { "uri": uri },
                "range": {
                    "start": { "line": 0, "character": 0 },
                    "end": { "line": 0, "character": 27 }
                },
                "options": { "tabSize": 4, "insertSpaces": true }
            }),
            10,
        ),
    )
    .await
    .expect("rangeFormatting response");
    let (_, result) = response.into_parts();
    let edits = result.expect("rangeFormatting result");
    let edits = edits.as_array().expect("edits");
    assert_eq!(edits.len(), 1, "{edits:?}");
    assert_eq!(edits[0]["newText"], "function main() {\n    print(1);\n}\n");

    // `insertSpaces: false` is the editor's indentation request.
    let response = call(
        &mut service,
        request(
            "textDocument/formatting",
            json!({
                "textDocument": { "uri": uri },
                "options": { "tabSize": 4, "insertSpaces": false }
            }),
            11,
        ),
    )
    .await
    .expect("formatting response");
    let (_, result) = response.into_parts();
    let edits = result.expect("formatting result");
    let edits = edits.as_array().expect("edits");
    assert_eq!(edits.len(), 1, "{edits:?}");
    assert!(
        edits[0]["newText"]
            .as_str()
            .expect("newText")
            .contains("\tprint(1);"),
        "{edits:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn workspace_symbols_over_the_protocol() {
    let scratch = Scratch::new("lsp-protocol-workspace-symbols");
    let package = scratch.path().join("demo");
    std::fs::create_dir_all(package.join("src")).unwrap();
    write(
        &package.join("package.tn.json"),
        "{ \"name\": \"demo\", \"version\": \"0.1.0\" }\n",
    );
    let util = package.join("src/util.tn");
    write(
        &util,
        "export struct Widget { size: i32 }\n\
         export function make_widget(): Widget { return Widget { size: 1 }; }\n\
         export function makeWidget(): Widget { return Widget { size: 2 }; }\n",
    );
    let root = package.join("src/main.tn");
    let text = "import util.Widget;\n\
                import util.make_widget;\n\
                struct Local { value: i32 }\n\
                function main(): void {\n\
                \x20   let w = make_widget();\n\
                \x20   let x = w.size;\n\
                }\n";
    write(&root, text);
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;

    let response = call(
        &mut service,
        request("workspace/symbol", json!({ "query": "wid" }), 10),
    )
    .await
    .expect("workspace/symbol response");
    let (_, result) = response.into_parts();
    let symbols = result.expect("workspace symbols");
    let symbols = symbols.as_array().expect("symbols");
    assert_eq!(symbols.len(), 3, "{symbols:?}");
    assert_eq!(symbols[0]["name"], "Widget");
    assert_eq!(symbols[0]["kind"], 23, "LSP Struct");
    assert_eq!(symbols[1]["name"], "makeWidget");
    assert_eq!(symbols[1]["kind"], 12, "LSP Function");
    assert_eq!(symbols[2]["name"], "make_widget");
    assert_eq!(symbols[2]["kind"], 12, "LSP Function");
    for symbol in symbols {
        let uri = symbol["location"]["uri"].as_str().expect("uri");
        assert!(uri.ends_with("util.tn"), "{uri}");
    }

    // `mw` matches the camel-case and snake-case word starts; the camel name
    // skips fewer characters, so it ranks first.
    let response = call(
        &mut service,
        request("workspace/symbol", json!({ "query": "mw" }), 11),
    )
    .await
    .expect("workspace/symbol response");
    let (_, result) = response.into_parts();
    let symbols = result.expect("workspace symbols");
    let symbols = symbols.as_array().expect("symbols");
    assert_eq!(symbols.len(), 2, "{symbols:?}");
    assert_eq!(symbols[0]["name"], "makeWidget");
    assert_eq!(symbols[1]["name"], "make_widget");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn prepare_rename_reports_the_range_and_returns_null_without_a_name() {
    let scratch = Scratch::new("lsp-protocol-prepare");
    let root = scratch.path().join("main.tn");
    let text = "function main(): void {\n    let value = 40;\n    println(value);\n}\n";
    write(&root, text);
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&root).unwrap();

    let prepared = call(
        &mut service,
        request(
            "textDocument/prepareRename",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": 2, "character": 14 }
            }),
            4,
        ),
    )
    .await
    .expect("prepareRename response");
    let (_, result) = prepared.into_parts();
    let target = result.expect("prepareRename result");
    assert_eq!(
        target["range"]["start"],
        json!({ "line": 2, "character": 12 })
    );
    assert_eq!(
        target["range"]["end"],
        json!({ "line": 2, "character": 17 })
    );
    assert_eq!(target["placeholder"], "value");

    let none = call(
        &mut service,
        request(
            "textDocument/prepareRename",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": 3, "character": 0 }
            }),
            5,
        ),
    )
    .await
    .expect("prepareRename response");
    let (_, result) = none.into_parts();
    assert!(result.expect("prepareRename result").is_null());

    let entry = call(
        &mut service,
        request(
            "textDocument/prepareRename",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": 0, "character": 9 }
            }),
            6,
        ),
    )
    .await
    .expect("prepareRename response");
    let (_, result) = entry.into_parts();
    let error = result.expect_err("the entry point is refused");
    assert_eq!(
        error.code,
        tower_lsp_server::jsonrpc::ErrorCode::InvalidRequest
    );
    assert!(error.message.contains("entry"), "{}", error.message);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_field_rename_succeeds_and_the_entry_point_is_refused() {
    let scratch = Scratch::new("lsp-protocol-refusal");
    let root = scratch.path().join("main.tn");
    let text = "struct Point { value: i32 }\n\
                function read_value(read p: Point): i32 { return p.value; }\n\
                function main(): void { }\n";
    write(&root, text);
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&root).unwrap();

    let rename = call(
        &mut service,
        request(
            "textDocument/rename",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": 1, "character": 51 },
                "newName": "total"
            }),
            5,
        ),
    )
    .await
    .expect("rename response");
    let (_, result) = rename.into_parts();
    let rename = result.expect("a field rename succeeds in F3");
    let edits = rename["changes"].as_object().expect("changes");
    assert_eq!(edits.len(), 1, "{edits:?}");
    let edits = edits.values().next().unwrap().as_array().expect("edits");
    assert_eq!(edits.len(), 2, "{edits:?}");

    let entry = call(
        &mut service,
        request(
            "textDocument/rename",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": 2, "character": 9 },
                "newName": "start"
            }),
            6,
        ),
    )
    .await
    .expect("rename response");
    let (_, result) = entry.into_parts();
    let error = result.expect_err("the entry point is refused");
    assert_eq!(
        error.code,
        tower_lsp_server::jsonrpc::ErrorCode::InvalidRequest
    );
    assert!(error.message.contains("entry"), "{}", error.message);

    let missing = Url::from_str("file:///does/not/exist.tn").unwrap();
    let hover = call(
        &mut service,
        request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": missing }, "position": { "line": 0, "character": 0 } }),
            7,
        ),
    )
    .await
    .expect("hover response");
    let (_, result) = hover.into_parts();
    assert!(result.expect("hover result").is_null());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rename_opt_ins_come_from_the_initialization_options() {
    let scratch = Scratch::new("lsp-protocol-rename-opt-in");
    let app = scratch.path().join("app");
    std::fs::create_dir_all(app.join("dep")).unwrap();
    write(
        &app.join("package.tn.json"),
        r#"{ "name": "app", "version": "0.1.0", "dependencies": { "dep": { "path": "./dep" } } }"#,
    );
    write(
        &app.join("dep").join("package.tn.json"),
        r#"{ "name": "dep", "version": "0.1.0" }"#,
    );
    let dependency = app.join("dep").join("thing.tn");
    write(&dependency, "export struct Thing { n: i32 }\n");
    let root = app.join("main.tn");
    let text =
        "import dep.thing.Thing;\nfunction main(): void { let x: Thing = Thing { n: 1 }; }\n";
    write(&root, text);
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize_with(
        &mut service,
        &root,
        json!({
            "renameOutsideRootPackage": true,
            "renameSplitSharedImplementers": true
        }),
    )
    .await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&dependency).unwrap();

    let response = call(
        &mut service,
        request(
            "textDocument/rename",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": 0, "character": 16 },
                "newName": "Other"
            }),
            8,
        ),
    )
    .await
    .expect("rename response");
    let (_, result) = response.into_parts();
    let rename = result.expect("the opt-in accepts a dependency declaration");
    let changes = rename["changes"].as_object().expect("changes");
    assert_eq!(changes.len(), 2, "{changes:?}");
    assert!(changes.keys().any(|key| key.ends_with("thing.tn")));
    assert!(changes.keys().any(|key| key.ends_with("main.tn")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn configuration_updates_the_rename_opt_ins_live() {
    let scratch = Scratch::new("lsp-protocol-rename-live");
    let app = scratch.path().join("app");
    std::fs::create_dir_all(app.join("dep")).unwrap();
    write(
        &app.join("package.tn.json"),
        r#"{ "name": "app", "version": "0.1.0", "dependencies": { "dep": { "path": "./dep" } } }"#,
    );
    write(
        &app.join("dep").join("package.tn.json"),
        r#"{ "name": "dep", "version": "0.1.0" }"#,
    );
    let dependency = app.join("dep").join("thing.tn");
    write(&dependency, "export struct Thing { n: i32 }\n");
    let root = app.join("main.tn");
    let text =
        "import dep.thing.Thing;\nfunction main(): void { let x: Thing = Thing { n: 1 }; }\n";
    write(&root, text);
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&dependency).unwrap();

    let rename = |id: i64| {
        request(
            "textDocument/rename",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": 0, "character": 16 },
                "newName": "Other"
            }),
            id,
        )
    };
    let response = call(&mut service, rename(40))
        .await
        .expect("rename response");
    let (_, result) = response.into_parts();
    let error = result.expect_err("the default refuses the dependency");
    assert_eq!(
        error.code,
        tower_lsp_server::jsonrpc::ErrorCode::InvalidRequest
    );

    call(
        &mut service,
        notification(
            "workspace/didChangeConfiguration",
            json!({
                "settings": {
                    "typednative": {
                        "rename": { "outsideRootPackage": true }
                    }
                }
            }),
        ),
    )
    .await;

    // The configuration change schedules a refresh; a rename is answered
    // from the old front end until that analysis completes.
    let mut renamed = None;
    for id in 41..80 {
        let response = call(&mut service, rename(id)).await;
        if let Some(response) = response {
            let (_, result) = response.into_parts();
            if let Ok(value) = result {
                renamed = Some(value);
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let rename = renamed.expect("the live configuration enables the outside-root rename");
    let changes = rename["changes"].as_object().expect("changes");
    assert_eq!(changes.len(), 2, "{changes:?}");
    assert!(changes.keys().any(|key| key.ends_with("thing.tn")));
    assert!(changes.keys().any(|key| key.ends_with("main.tn")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn semantic_tokens_over_the_protocol() {
    let scratch = Scratch::new("lsp-protocol-tokens");
    let root = scratch.path().join("main.tn");
    let text = "struct Point { x: i32 }\n";
    write(&root, text);
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&root).unwrap();
    let response = call(
        &mut service,
        request(
            "textDocument/semanticTokens/full",
            json!({ "textDocument": { "uri": uri } }),
            8,
        ),
    )
    .await
    .expect("semanticTokens response");
    let (_, result) = response.into_parts();
    let tokens = result.expect("semanticTokens result");
    let data = tokens["data"].as_array().expect("token data");
    assert_eq!(data.len() % 5, 0, "{data:?}");
    assert!(data.len() >= 10, "{data:?}");
    assert_eq!(data[0], 0, "deltaLine of `struct`");
    assert_eq!(data[1], 0, "deltaStart of `struct`");
    assert_eq!(data[2], 6, "length of `struct`");
    assert_eq!(data[3], 13, "keyword token type");
    assert_eq!(data[5], 0, "same line for `Point`");
    assert_eq!(data[6], 7, "`Point` starts at column 7");
    assert_eq!(data[8], 5, "struct token type");
    assert_eq!(data[9], 1, "`Point` is a declaration");

    let result_id = tokens["resultId"]
        .as_str()
        .expect("the full answer carries a result id")
        .to_string();

    // A range request returns only the tokens that intersect it.
    let range = call(
        &mut service,
        request(
            "textDocument/semanticTokens/range",
            json!({
                "textDocument": { "uri": uri },
                "range": {
                    "start": { "line": 0, "character": 0 },
                    "end": { "line": 0, "character": 10 }
                }
            }),
            9,
        ),
    )
    .await
    .expect("semanticTokens/range response");
    let (_, result) = range.into_parts();
    let ranged = result.expect("range result");
    let ranged = ranged["data"].as_array().expect("range data");
    assert!(!ranged.is_empty(), "{ranged:?}");
    assert_eq!(ranged[0], 0);
    assert_eq!(ranged[1], 0);
    assert_eq!(ranged[2], 6);
    assert_eq!(ranged[3], 13);
    assert!(
        ranged.len() < data.len(),
        "the range omitted the later tokens"
    );

    // Editing the buffer invalidates the previous result id; the delta request
    // answers with the changed slice (or full tokens if the id is unknown).
    call(
        &mut service,
        notification(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": uri, "version": 2 },
                "contentChanges": [
                    { "text": "struct Point { x: i32, y: i32 }\n" }
                ]
            }),
        ),
    )
    .await;
    let delta = call(
        &mut service,
        request(
            "textDocument/semanticTokens/full/delta",
            json!({ "textDocument": { "uri": uri }, "previousResultId": result_id }),
            10,
        ),
    )
    .await
    .expect("semanticTokens/full/delta response");
    let (_, result) = delta.into_parts();
    let delta = result.expect("delta result");
    if let Some(edits) = delta.get("edits") {
        let edits = edits.as_array().expect("edits");
        assert!(!edits.is_empty(), "{delta:?}");
        assert!(edits[0]["start"].is_number());
        assert!(edits[0]["deleteCount"].is_number());
    } else {
        assert!(delta["data"].is_array(), "{delta:?}");
    }

    let full = call(
        &mut service,
        request(
            "textDocument/semanticTokens/full",
            json!({ "textDocument": { "uri": uri } }),
            11,
        ),
    )
    .await
    .expect("full tokens response")
    .into_parts()
    .1
    .expect("full tokens");
    let mut reconstructed = data.clone();
    if let Some(edits) = delta["edits"].as_array() {
        for edit in edits.iter().rev() {
            let start = edit["start"].as_u64().unwrap() as usize;
            let deleted = edit["deleteCount"].as_u64().unwrap() as usize;
            let inserted = edit["data"].as_array().cloned().unwrap_or_default();
            reconstructed.splice(start..start + deleted, inserted);
        }
    } else {
        reconstructed = delta["data"].as_array().unwrap().clone();
    }
    assert_eq!(
        reconstructed,
        *full["data"].as_array().unwrap(),
        "applying a delta must reproduce the full wire array"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn inlay_hints_over_the_protocol() {
    let scratch = Scratch::new("lsp-protocol-inlay");
    let root = scratch.path().join("main.tn");
    let text = "function add(left: i32, right: i32): i32 { return left + right; }\n\
                function main(): void {\n\
                \x20   let value = 40;\n\
                \x20   print(add(value, 2));\n\
                }\n";
    write(&root, text);
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&root).unwrap();
    let response = call(
        &mut service,
        request(
            "textDocument/inlayHint",
            json!({
                "textDocument": { "uri": uri },
                "range": {
                    "start": { "line": 0, "character": 0 },
                    "end": { "line": 5, "character": 0 }
                }
            }),
            9,
        ),
    )
    .await
    .expect("inlayHint response");
    let (_, result) = response.into_parts();
    let hints = result.expect("inlayHint result");
    let hints = hints.as_array().expect("hints");
    assert_eq!(hints.len(), 3, "{hints:?}");
    assert_eq!(hints[0]["label"], ": i32");
    assert_eq!(hints[0]["kind"], 1, "LSP InlayHintKind.Type");
    assert_eq!(hints[0]["position"]["line"], 2);
    assert_eq!(hints[0]["position"]["character"], 13);
    assert_eq!(hints[1]["label"], "left: ");
    assert_eq!(hints[1]["kind"], 2, "LSP InlayHintKind.Parameter");
    assert_eq!(hints[1]["position"]["line"], 3);
    assert_eq!(hints[1]["position"]["character"], 14);
    assert_eq!(hints[2]["label"], "right: ");
    assert_eq!(hints[2]["kind"], 2, "LSP InlayHintKind.Parameter");
    assert_eq!(hints[2]["position"]["line"], 3);
    assert_eq!(hints[2]["position"]["character"], 21);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn completion_over_the_protocol() {
    let scratch = Scratch::new("lsp-protocol-completion");
    let root = scratch.path().join("main.tn");
    let text = "struct Point { x: i32, y: i32, function sum(read self): i32 { return self.x + self.y; } }\n\
                function main(): void {\n\
                \x20   let value = 40;\n\
                \x20   let p = Point { x: 1, y: 2 };\n\
                \x20   print(value);\n\
                \x20   let v = p.x;\n\
                }\n";
    write(&root, text);
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&root).unwrap();
    let response = call(
        &mut service,
        request(
            "textDocument/completion",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": 4, "character": 15 }
            }),
            10,
        ),
    )
    .await
    .expect("completion response");
    let (_, result) = response.into_parts();
    let items = result.expect("completion result");
    let items = items.as_array().expect("completion array");
    let value = items
        .iter()
        .find(|item| item["label"] == "value")
        .expect("the local value");
    assert_eq!(value["kind"], 6, "LSP CompletionItemKind.Variable");
    assert_eq!(value["detail"], "i32");
    assert_eq!(value["textEdit"]["newText"], "value");
    assert_eq!(value["textEdit"]["range"]["start"]["character"], 10);
    assert_eq!(value["textEdit"]["range"]["end"]["character"], 15);

    let fields = call(
        &mut service,
        request(
            "textDocument/completion",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": 5, "character": 14 }
            }),
            11,
        ),
    )
    .await
    .expect("member completion response");
    let (_, result) = fields.into_parts();
    let items = result.expect("member completion result");
    let items = items.as_array().expect("completion array");
    assert_eq!(items.len(), 3, "{items:?}");
    assert_eq!(items[0]["label"], "x");
    assert_eq!(items[0]["kind"], 5, "LSP CompletionItemKind.Field");
    assert_eq!(items[0]["textEdit"]["range"]["start"]["character"], 14);
    assert_eq!(items[0]["textEdit"]["range"]["end"]["character"], 14);
    assert_eq!(items[2]["label"], "sum");
    assert_eq!(items[2]["kind"], 2, "LSP CompletionItemKind.Method");
    assert_eq!(items[2]["detail"], "function(): i32");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn code_actions_are_answered_from_the_server_diagnostics() {
    let scratch = Scratch::new("lsp-protocol-actions");
    let root = scratch.path().join("main.tn");
    let text = "function bump(write value: i32): void { value = value + 1; }\n\
                function main(): void { let n = 0; bump(n); }\n";
    write(&root, text);
    let (mut service, mut socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let published = next_diagnostics(&mut socket).await;
    assert!(
        published
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code
                == Some(tower_lsp_server::lsp_types::NumberOrString::String(
                    "W1101".to_string()
                ))),
        "{:?}",
        published.diagnostics
    );
    let uri = Url::from_file_path(&root).unwrap();

    let response = call(
        &mut service,
        request(
            "textDocument/codeAction",
            json!({
                "textDocument": { "uri": uri },
                "range": {
                    "start": { "line": 1, "character": 0 },
                    "end": { "line": 1, "character": 40 }
                },
                "context": { "diagnostics": [] }
            }),
            9,
        ),
    )
    .await
    .expect("codeAction response");
    let (_, result) = response.into_parts();
    let actions = result.expect("codeAction result");
    let actions = actions.as_array().expect("actions array");
    assert_eq!(actions.len(), 1, "{actions:?}");
    assert_eq!(actions[0]["title"], "Add the `write` mark");
    assert_eq!(actions[0]["kind"], "quickfix");
    assert_eq!(actions[0]["isPreferred"], true);
    let edits = actions[0]["edit"]["changes"]
        .as_object()
        .expect("changes")
        .values()
        .next()
        .unwrap()
        .as_array()
        .expect("edits");
    assert_eq!(edits[0]["newText"], "write ");

    // The client's `context.diagnostics` never decides: a range with no
    // server diagnostic yields no action, even when the client claims one.
    let response = call(
        &mut service,
        request(
            "textDocument/codeAction",
            json!({
                "textDocument": { "uri": uri },
                "range": {
                    "start": { "line": 0, "character": 0 },
                    "end": { "line": 0, "character": 3 }
                },
                "context": { "diagnostics": [ {
                    "range": {
                        "start": { "line": 0, "character": 0 },
                        "end": { "line": 0, "character": 3 }
                    },
                    "message": "client-side",
                    "code": "W1101"
                } ] }
            }),
            10,
        ),
    )
    .await
    .expect("codeAction response");
    let (_, result) = response.into_parts();
    let actions = result.expect("codeAction result");
    assert_eq!(actions.as_array().expect("actions array").len(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_client_that_resolves_code_actions_gets_the_deferred_edit() {
    let scratch = Scratch::new("lsp-protocol-action-resolve");
    let root = scratch.path().join("main.tn");
    let text = "function bump(write value: i32): void { value = value + 1; }\n\
                function main(): void { let n = 0; bump(n); }\n";
    write(&root, text);
    let (mut service, mut socket) = LspService::new(Backend::new);
    let root_uri = Url::from_file_path(&root).unwrap();
    call(
        &mut service,
        request(
            "initialize",
            json!({
                "processId": null,
                "rootUri": root_uri,
                "capabilities": {
                    "textDocument": {
                        "codeAction": {
                            "dataSupport": true,
                            "resolveSupport": { "properties": ["edit"] }
                        }
                    }
                },
                "initializationOptions": {}
            }),
            1,
        ),
    )
    .await
    .expect("initialize response");
    did_open(&mut service, &root, text).await;
    let _ = next_diagnostics(&mut socket).await;
    let uri = Url::from_file_path(&root).unwrap();
    let response = call(
        &mut service,
        request(
            "textDocument/codeAction",
            json!({
                "textDocument": { "uri": uri },
                "range": {
                    "start": { "line": 1, "character": 0 },
                    "end": { "line": 1, "character": 40 }
                },
                "context": { "diagnostics": [] }
            }),
            9,
        ),
    )
    .await
    .expect("codeAction response");
    let (_, result) = response.into_parts();
    let actions = result.expect("codeAction result");
    let action = actions
        .as_array()
        .and_then(|actions| actions.first())
        .expect("one action")
        .clone();
    assert!(action.get("edit").is_none(), "{action:?}");
    assert!(action.get("data").is_some(), "{action:?}");

    let response = call(
        &mut service,
        request("codeAction/resolve", action.clone(), 10),
    )
    .await
    .expect("codeAction/resolve response");
    let (_, result) = response.into_parts();
    let resolved = result.expect("resolved action");
    let edits = resolved["edit"]["changes"]
        .as_object()
        .expect("changes")
        .values()
        .next()
        .unwrap()
        .as_array()
        .expect("edits");
    assert_eq!(edits[0]["newText"], "write ");
    assert_eq!(resolved["isPreferred"], true);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_private_declaration_gets_a_cross_file_quick_fix() {
    use tower_lsp_server::lsp_types::NumberOrString;

    let scratch = Scratch::new("lsp-protocol-private-fix");
    let package = scratch.path().join("pkg");
    std::fs::create_dir_all(package.join("src")).unwrap();
    write(
        &package.join("package.tn.json"),
        "{ \"name\": \"pkg\", \"version\": \"0.1.0\" }\n",
    );
    let root = package.join("src/main.tn");
    let lib = package.join("src/lib.tn");
    let text = "import lib.Thing;\nfunction main(): void { let x = Thing { v: 1 }; }\n";
    write(&root, text);
    write(&lib, "struct Thing { v: i32 }\n");
    let main_uri = Url::from_file_path(&root).unwrap();
    let lib_uri = Url::from_file_path(&lib).unwrap();
    let (mut service, mut socket) = LspService::new(Backend::new);
    call(
        &mut service,
        request(
            "initialize",
            json!({
                "processId": null,
                "rootUri": main_uri,
                "capabilities": {
                    "textDocument": {
                        "codeAction": {
                            "dataSupport": true,
                            "resolveSupport": { "properties": ["edit"] }
                        }
                    }
                },
                "initializationOptions": {}
            }),
            1,
        ),
    )
    .await
    .expect("initialize response");
    call(&mut service, notification("initialized", json!({}))).await;
    did_open(&mut service, &root, text).await;

    let mut diagnostic = None;
    for _ in 0..10 {
        let published = next_diagnostics(&mut socket).await;
        if published.uri != main_uri {
            continue;
        }
        if let Some(found) = published
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code == Some(NumberOrString::String("E4305".to_string())))
        {
            diagnostic = Some(found.clone());
            break;
        }
    }
    let diagnostic = diagnostic.expect("E4305 for the private import");

    let response = call(
        &mut service,
        request(
            "textDocument/codeAction",
            json!({
                "textDocument": { "uri": main_uri },
                "range": diagnostic.range,
                "context": { "diagnostics": [] }
            }),
            10,
        ),
    )
    .await
    .expect("codeAction response");
    let (_, result) = response.into_parts();
    let actions = result.expect("codeAction result");
    let action = actions
        .as_array()
        .and_then(|actions| actions.first())
        .expect("one action")
        .clone();
    assert_eq!(action["title"], "Make `Thing` `internal`");
    assert!(action.get("edit").is_none(), "{action:?}");
    assert!(action.get("data").is_some(), "{action:?}");

    let response = call(
        &mut service,
        request("codeAction/resolve", action.clone(), 11),
    )
    .await
    .expect("codeAction/resolve response");
    let (_, result) = response.into_parts();
    let resolved = result.expect("resolved action");
    let changes = resolved["edit"]["changes"]
        .as_object()
        .expect("changes grouped by file");
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert!(!changes.contains_key(main_uri.as_str()), "{changes:?}");
    let edits = changes[lib_uri.as_str()]
        .as_array()
        .expect("declaration-file edits");
    assert_eq!(edits.len(), 1, "{edits:?}");
    assert_eq!(edits[0]["newText"], "internal ");
    assert_eq!(
        edits[0]["range"],
        json!({
            "start": { "line": 0, "character": 0 },
            "end": { "line": 0, "character": 0 }
        })
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn moving_a_module_rewrites_its_imports() {
    let scratch = Scratch::new("lsp-protocol-will-rename");
    let root = scratch.path().join("main.tn");
    let module = scratch.path().join("render/camera.tn");
    let text = "import render.camera;\n\
                import render.camera.Camera;\n\
                function main(): void { camera.draw(); let c = Camera { x: 1 }; }\n";
    write(&root, text);
    std::fs::create_dir_all(module.parent().unwrap()).unwrap();
    write(
        &module,
        "export struct Camera { x: i32 }\nexport function draw(): void { }\n",
    );
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let old_uri = Url::from_file_path(&module).unwrap();
    let new_uri = Url::from_file_path(scratch.path().join("render/optics.tn")).unwrap();
    let response = call(
        &mut service,
        request(
            "workspace/willRenameFiles",
            json!({ "files": [{ "oldUri": old_uri, "newUri": new_uri }] }),
            31,
        ),
    )
    .await
    .expect("willRenameFiles response");
    let (_, result) = response.into_parts();
    let edit = result.expect("workspace edit");
    let changes = edit["changes"]
        .as_object()
        .expect("changes grouped by file");
    let main_uri = Url::from_file_path(&root).unwrap().to_string();
    let edits = changes[&main_uri].as_array().expect("main edits");
    assert_eq!(edits.len(), 2, "{edits:?}");
    assert!(edits.iter().all(|edit| edit["newText"] == "render.optics"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn folder_moves_in_multiple_projects_return_every_import_edit() {
    let scratch = Scratch::new("lsp-folder-move-batch");
    let roots = [scratch.path().join("one"), scratch.path().join("two")];
    let text = "import render.camera;\nfunction main(): void { camera.draw(); }\n";
    let (mut service, _socket) = LspService::new(Backend::new);
    for root in &roots {
        std::fs::create_dir_all(root.join("render")).unwrap();
        write(&root.join("main.tn"), text);
        write(
            &root.join("render/camera.tn"),
            "export function draw(): void { }\n",
        );
    }
    initialize_with_folders(&mut service, &[&roots[0], &roots[1]], json!({})).await;
    for root in &roots {
        did_open(&mut service, &root.join("main.tn"), text).await;
        wait_result(
            &mut service,
            "textDocument/documentSymbol",
            json!({"textDocument":{"uri":Url::from_file_path(root.join("main.tn")).unwrap()}}),
            501,
        )
        .await;
    }
    let files: Vec<_> = roots
        .iter()
        .map(|root| {
            json!({
                "oldUri":Url::from_file_path(root.join("render")).unwrap(),
                "newUri":Url::from_file_path(root.join("graphics")).unwrap()
            })
        })
        .collect();
    let edit = call(
        &mut service,
        request("workspace/willRenameFiles", json!({"files":files}), 502),
    )
    .await
    .unwrap()
    .into_parts()
    .1
    .unwrap();
    let changes = edit["changes"]
        .as_object()
        .expect("both projects contribute edits");
    assert_eq!(changes.len(), 2, "{edit:?}");
    for root in &roots {
        let path = analysis::normalize_path(&root.join("main.tn"));
        let (_, edits) = changes
            .iter()
            .find(|(uri, _)| {
                Url::from_str(uri).ok().and_then(|uri| {
                    uri.to_file_path()
                        .map(|path| analysis::normalize_path(&path))
                }) == Some(path.clone())
            })
            .unwrap_or_else(|| panic!("missing {path:?}: {edit:?}"));
        assert_eq!(edits[0]["newText"], "graphics.camera");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rename_notification_moves_open_overlays_and_reanalyzes_without_an_edit() {
    let scratch = Scratch::new("lsp-did-rename-overlay");
    let old = scratch.path().join("main.tn");
    let new = scratch.path().join("moved.tn");
    // Only the unsaved buffer contains `buffered`; disk text must not win.
    write(&old, "function disk(): void { }\n");
    let text = "function buffered(): i32 { return 7; }\n";
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &old).await;
    did_open(&mut service, &old, text).await;
    let old_uri = Url::from_file_path(&old).unwrap();
    wait_result(
        &mut service,
        "textDocument/documentSymbol",
        json!({"textDocument":{"uri":old_uri}}),
        503,
    )
    .await;
    std::fs::rename(&old, &new).unwrap();
    let new_uri = Url::from_file_path(&new).unwrap();
    call(
        &mut service,
        notification(
            "workspace/didRenameFiles",
            json!({"files":[{"oldUri":old_uri,"newUri":new_uri}]}),
        ),
    )
    .await;
    let symbols = wait_result(
        &mut service,
        "textDocument/documentSymbol",
        json!({"textDocument":{"uri":new_uri}}),
        504,
    )
    .await;
    assert_eq!(symbols[0]["name"], "buffered", "{symbols:?}");
    // Subsequent changes at the new path retain the moved input lifecycle.
    call(
        &mut service,
        notification(
            "textDocument/didChange",
            json!({
                "textDocument":{"uri":new_uri,"version":2},
                "contentChanges":[{"text":"function changed(): i32 { return 8; }\n"}]
            }),
        ),
    )
    .await;
    let symbols = wait_result(
        &mut service,
        "textDocument/documentSymbol",
        json!({"textDocument":{"uri":new_uri}}),
        505,
    )
    .await;
    assert_eq!(symbols[0]["name"], "changed", "{symbols:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn folder_rename_notification_refreshes_imports_and_definition_locations() {
    let scratch = Scratch::new("lsp-did-rename-folder");
    let root = scratch.path().join("main.tn");
    let old = scratch.path().join("render");
    let new = scratch.path().join("graphics");
    std::fs::create_dir_all(&old).unwrap();
    let before = "import render.camera;\nfunction main(): void { camera.draw(); }\n";
    let after = before.replace("render.camera", "graphics.camera");
    write(&root, before);
    write(&old.join("camera.tn"), "export function draw(): void { }\n");
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize_with_folders(&mut service, &[scratch.path()], json!({})).await;
    did_open(&mut service, &root, before).await;
    let uri = Url::from_file_path(&root).unwrap();
    let query = json!({"textDocument":{"uri":uri},"position":{"line":1,"character":33}});
    let original = wait_result(&mut service, "textDocument/definition", query.clone(), 506).await;
    assert!(original["uri"]
        .as_str()
        .unwrap()
        .ends_with("/render/camera.tn"));
    // These are the pre-move edits the client applies from willRenameFiles.
    call(
        &mut service,
        notification(
            "textDocument/didChange",
            json!({
                "textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":after}]
            }),
        ),
    )
    .await;
    std::fs::rename(&old, &new).unwrap();
    call(&mut service, notification("workspace/didRenameFiles", json!({"files":[{
        "oldUri":Url::from_file_path(&old).unwrap(),"newUri":Url::from_file_path(&new).unwrap()
    }]}))).await;
    let location = wait_result(&mut service, "textDocument/definition", query, 507).await;
    assert!(
        location["uri"]
            .as_str()
            .unwrap()
            .ends_with("/graphics/camera.tn"),
        "{location:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cross_module_rename_returns_one_workspace_edit_with_two_files() {
    let scratch = Scratch::new("lsp-protocol-cross-module");
    let root = scratch.path().join("main.tn");
    let lib = scratch.path().join("lib.tn");
    let text = "import lib.Name;\nfunction main(): void { let b = Name { x: 1 }; }\n";
    write(&root, text);
    write(&lib, "export struct Name { x: i32 }\n");
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&root).unwrap();

    let response = call(
        &mut service,
        request(
            "textDocument/rename",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": 1, "character": 34 },
                "newName": "Renamed"
            }),
            11,
        ),
    )
    .await
    .expect("rename response");
    let (_, result) = response.into_parts();
    let rename = result.expect("rename result");
    let changes = rename["changes"].as_object().expect("changes");
    assert_eq!(changes.len(), 2, "{changes:?}");
    let root_uri = Url::from_file_path(&root).unwrap();
    let edits = changes
        .get(root_uri.as_str())
        .expect("root edits")
        .as_array()
        .expect("root edit list");
    assert_eq!(edits.len(), 2, "{edits:?}");
    assert!(edits.iter().all(|edit| edit["newText"] == "Renamed"));
    let lib_uri = Url::from_file_path(&lib).unwrap();
    let lib_edits = changes
        .get(lib_uri.as_str())
        .expect("dependency-module edits")
        .as_array()
        .expect("lib edit list");
    assert_eq!(lib_edits.len(), 1, "{lib_edits:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn opening_a_module_outside_the_entry_point_analyzes_it() {
    let scratch = Scratch::new("lsp-protocol-open-module");
    let root = scratch.path().join("pkg");
    std::fs::create_dir_all(root.join("src")).unwrap();
    write(
        &root.join("package.tn.json"),
        "{ \"name\": \"pkg\", \"version\": \"0.1.0\" }\n",
    );
    let main_text = "function main(): void { print(1); }\n";
    let extra_text = "function extra(): void {\n\
                     \x20   let a = Array<i32>.with_capacity(2);\n\
                     \x20   print(a.len());\n\
                     }\n";
    let main = root.join("src/main.tn");
    let extra = root.join("src/extra.tn");
    write(&main, main_text);
    write(&extra, extra_text);
    let extra_uri = Url::from_file_path(&extra).unwrap();

    let (mut service, mut socket) = LspService::new(Backend::new);
    initialize_with_folders(&mut service, &[&root], json!({})).await;
    did_open(&mut service, &main, main_text).await;
    did_open(&mut service, &extra, extra_text).await;
    let published = loop {
        let published = next_diagnostics(&mut socket).await;
        if published.uri == extra_uri {
            break published;
        }
    };
    assert!(
        published
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code
                == Some(tower_lsp_server::lsp_types::NumberOrString::String(
                    "E0202".into()
                ))),
        "the opened module is analyzed: {:?}",
        published.diagnostics
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_deep_owned_chain_does_not_overflow_the_analysis_worker() {
    // A16-03: 33 nested struct constructors. The driver runs its compiler
    // passes on a 256 MiB stack for exactly this shape; the language-server
    // worker must not die with a stack overflow while the file is open.
    let text = include_str!("../../../tests/drop/deep_owned_chain.tn");
    let scratch = Scratch::new("lsp-protocol-deep-chain");
    let path = scratch.path().join("deep_owned_chain.tn");
    write(&path, text);
    let uri = Url::from_file_path(&path).unwrap();

    let (mut service, _socket) = LspService::new(Backend::new);
    initialize_with_folders(&mut service, &[scratch.path()], json!({})).await;
    did_open(&mut service, &path, text).await;
    // A clean file publishes nothing (Section 5.3: a file that never had
    // diagnostics is not reported), so a query is the observable that proves
    // the worker survived the deep analysis.
    let response = call(
        &mut service,
        request(
            "textDocument/documentSymbol",
            json!({ "textDocument": { "uri": uri } }),
            1,
        ),
    )
    .await
    .expect("document symbols response");
    let (_, result) = response.into_parts();
    let symbols = result.expect("document symbols result");
    assert!(
        symbols
            .as_array()
            .is_some_and(|symbols| !symbols.is_empty()),
        "the deep fixture is analyzed without an internal error: {symbols}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn import_completion_offers_an_export_after_the_dot() {
    let scratch = Scratch::new("lsp-protocol-import-export");
    let root = scratch.path().join("main.tn");
    let text = "function main(): void { }\n";
    write(&root, text);
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;

    let broken = "import alloc.array.";
    call(
        &mut service,
        notification(
            "textDocument/didChange",
            json!({
                "textDocument": {
                    "uri": Url::from_file_path(&root).unwrap(),
                    "version": 2
                },
                "contentChanges": [{ "text": broken }]
            }),
        ),
    )
    .await;
    let response = call(
        &mut service,
        request(
            "textDocument/completion",
            json!({
                "textDocument": { "uri": Url::from_file_path(&root).unwrap() },
                "position": { "line": 0, "character": broken.len() }
            }),
            20,
        ),
    )
    .await
    .expect("completion response");
    let (_, result) = response.into_parts();
    let items = result.expect("completion result");
    let items = items.as_array().expect("completion array");
    let array = items
        .iter()
        .find(|item| item["label"] == "Array")
        .unwrap_or_else(|| panic!("`Array` is not in {items:?}"));
    assert_eq!(array["kind"], 22, "LSP CompletionItemKind.Struct");
    assert_eq!(array["textEdit"]["newText"], "Array");
    assert_eq!(
        array["textEdit"]["range"]["start"]["character"],
        broken.len()
    );
    assert_eq!(array["textEdit"]["range"]["end"]["character"], broken.len());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn completion_carries_auto_import_edits_snippets_and_resolves() {
    let scratch = Scratch::new("lsp-protocol-auto-import");
    let root = scratch.path().join("main.tn");
    let text = "struct S { x: i32 }\nfunction main(): void { }\n";
    write(&root, text);
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&root).unwrap();

    let broken = "Arr";
    call(
        &mut service,
        notification(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": uri, "version": 2 },
                "contentChanges": [{ "text": broken }]
            }),
        ),
    )
    .await;
    let response = call(
        &mut service,
        request(
            "textDocument/completion",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": 0, "character": 3 }
            }),
            30,
        ),
    )
    .await
    .expect("completion response");
    let (_, result) = response.into_parts();
    let items = result.expect("completion result");
    let items = items.as_array().expect("completion array");
    let array = items
        .iter()
        .find(|item| item["label"] == "Array")
        .unwrap_or_else(|| panic!("`Array` is not in {items:?}"));
    let edits = array["additionalTextEdits"]
        .as_array()
        .unwrap_or_else(|| panic!("auto-import edits: {array:?}"));
    assert!(edits.iter().any(|edit| edit["newText"]
        .as_str()
        .is_some_and(|text| text.contains("import alloc.array.Array;"))));

    let snippet_text = "ma";
    call(
        &mut service,
        notification(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": uri, "version": 3 },
                "contentChanges": [{ "text": snippet_text }]
            }),
        ),
    )
    .await;
    let response = call(
        &mut service,
        request(
            "textDocument/completion",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": 0, "character": 2 }
            }),
            31,
        ),
    )
    .await
    .expect("snippet completion response");
    let (_, result) = response.into_parts();
    let items = result.expect("snippet completion result");
    let items = items.as_array().expect("snippet completion array");
    let main = items
        .iter()
        .find(|item| item["label"] == "main")
        .unwrap_or_else(|| panic!("`main` is not in {items:?}"));
    assert_eq!(main["kind"], 15, "LSP CompletionItemKind.Snippet");
    assert_eq!(main["insertTextFormat"], 2, "InsertTextFormat.Snippet");
    assert!(main["textEdit"]["newText"]
        .as_str()
        .is_some_and(|text| text.contains("function main")));

    let resolved = call(
        &mut service,
        request("completionItem/resolve", array.clone(), 32),
    )
    .await
    .expect("resolve response");
    let (_, result) = resolved.into_parts();
    let resolved = result.expect("resolve result");
    assert_eq!(resolved["label"], "Array");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn import_group_completion_over_the_protocol() {
    let scratch = Scratch::new("lsp-protocol-import-group");
    let root = scratch.path().join("main.tn");
    let text = "import alloc.array;\nfunction main(): void { }\n";
    write(&root, text);
    let (mut service, _socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let uri = Url::from_file_path(&root).unwrap();

    let broken = "import alloc.array.{";
    call(
        &mut service,
        notification(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": uri, "version": 2 },
                "contentChanges": [{ "text": broken }]
            }),
        ),
    )
    .await;
    let response = call(
        &mut service,
        request(
            "textDocument/completion",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": 0, "character": broken.len() }
            }),
            40,
        ),
    )
    .await
    .expect("group completion response");
    let (_, result) = response.into_parts();
    let items = result.expect("group completion result");
    let items = items.as_array().expect("group completion array");
    let array = items
        .iter()
        .find(|item| item["label"] == "Array")
        .unwrap_or_else(|| panic!("`Array` is not in {items:?}"));
    assert_eq!(array["kind"], 22, "LSP CompletionItemKind.Struct");
    assert_eq!(array["textEdit"]["newText"], "Array");
    assert_eq!(
        array["textEdit"]["range"]["start"]["character"],
        broken.len()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_untitled_buffer_analyzes_and_closes() {
    let scratch = Scratch::new("lsp-protocol-untitled");
    let root = scratch.path().join("root");
    std::fs::create_dir_all(&root).unwrap();
    let (mut service, mut socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    let uri = Url::from_str("untitled:Untitled-1").expect("untitled uri");
    let text = "function add(read a: i32, read b: i32): i32 {\n\
                \x20   return a + b;\n\
                }\n\
                function main(): void {\n\
                \x20   let value: i32 = true;\n\
                \x20   print(add(1, value));\n\
                }\n";
    call(
        &mut service,
        notification(
            "textDocument/didOpen",
            json!({
                "textDocument": {
                    "uri": uri,
                    "languageId": "typednative",
                    "version": 1,
                    "text": text
                }
            }),
        ),
    )
    .await;

    let published = next_diagnostics(&mut socket).await;
    assert_eq!(published.uri, uri);
    assert!(
        !published.diagnostics.is_empty(),
        "the untitled buffer reports its type error"
    );

    let report = call(
        &mut service,
        request(
            "textDocument/diagnostic",
            json!({ "textDocument": { "uri": uri } }),
            2,
        ),
    )
    .await
    .expect("diagnostic response");
    let (_, result) = report.into_parts();
    let report = result.expect("diagnostic result");
    assert!(
        report["items"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item["code"] == "E0301")),
        "{report}"
    );

    let hover = wait_result(
        &mut service,
        "textDocument/hover",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 0, "character": 10 }
        }),
        3,
    )
    .await;
    assert!(hover.to_string().contains("function add"), "{hover}");

    let definition = wait_result(
        &mut service,
        "textDocument/definition",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 5, "character": 10 }
        }),
        4,
    )
    .await;
    assert_eq!(definition["uri"], uri.as_str());
    assert_eq!(definition["range"]["start"]["line"], 0);

    let tokens = wait_result(
        &mut service,
        "textDocument/semanticTokens/full",
        json!({ "textDocument": { "uri": uri } }),
        5,
    )
    .await;
    assert!(
        tokens["data"]
            .as_array()
            .is_some_and(|data| !data.is_empty()),
        "{tokens}"
    );

    let renamed = wait_result(
        &mut service,
        "textDocument/rename",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 4, "character": 9 },
            "newName": "amount"
        }),
        6,
    )
    .await;
    let changes = renamed["changes"].as_object().expect("a changes map");
    let edits = changes
        .get(uri.as_str())
        .unwrap_or_else(|| panic!("the untitled edit is present in {changes:?}"));
    assert_eq!(edits.as_array().map(Vec::len), Some(2));

    // The overlay follows a change to the untitled document.
    call(
        &mut service,
        notification(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": uri, "version": 2 },
                "contentChanges": [{
                    "text": "function main(): void { let value: i32 = 1; print(value); }\n"
                }]
            }),
        ),
    )
    .await;
    loop {
        let updated = next_diagnostics(&mut socket).await;
        if updated.uri == uri && updated.diagnostics.is_empty() {
            break;
        }
    }

    call(
        &mut service,
        notification(
            "textDocument/didClose",
            json!({ "textDocument": { "uri": uri } }),
        ),
    )
    .await;
    loop {
        let cleared = next_diagnostics(&mut socket).await;
        if cleared.uri == uri && cleared.diagnostics.is_empty() {
            break;
        }
    }

    let response = call(
        &mut service,
        request(
            "textDocument/hover",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": 0, "character": 10 }
            }),
            7,
        ),
    )
    .await
    .expect("hover after close");
    let (_, result) = response.into_parts();
    assert!(result.expect("hover result").is_null());
    let response = call(
        &mut service,
        request("workspace/diagnostic", json!({"previousResultIds":[]}), 8),
    )
    .await
    .expect("workspace diagnostics after close");
    let (_, result) = response.into_parts();
    let report = result.expect("workspace report");
    assert!(
        report["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["uri"] == uri.as_str()
                && item["kind"] == "full"
                && item["items"] == json!([])),
        "workspace pull must retire cached diagnostics for the closed untitled URI: {report}"
    );
    call(
        &mut service,
        notification(
            "textDocument/didOpen",
            json!({"textDocument":{
                "uri":uri,"languageId":"typednative","version":1,"text":text
            }}),
        ),
    )
    .await;
    wait_result(
        &mut service,
        "textDocument/hover",
        json!({
            "textDocument":{"uri":uri},"position":{"line":0,"character":10}
        }),
        9,
    )
    .await;
    let response = call(
        &mut service,
        request("workspace/diagnostic", json!({"previousResultIds":[]}), 10),
    )
    .await
    .unwrap();
    let report = response.into_parts().1.unwrap();
    assert!(
        report["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["uri"] != uri.as_str()),
        "reopening must remove the retirement marker: {report}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_remote_document_analyzes_edits_saves_and_closes() {
    let (mut service, mut socket) = LspService::new(Backend::new);
    let remote_root = Url::from_str("vscode-remote://server/workspace").expect("remote root");
    let response = call(
        &mut service,
        request(
            "initialize",
            json!({
                "processId": null,
                "rootUri": remote_root,
                "capabilities": {},
                "workspaceFolders": [{
                    "uri": remote_root,
                    "name": "remote"
                }]
            }),
            1,
        ),
    )
    .await
    .expect("initialize response");
    let (_, result) = response.into_parts();
    result.expect("initialize result");

    let uri = Url::from_str("vscode-remote://server/workspace/main.tn").expect("remote document");
    let text = "function add(read a: i32, read b: i32): i32 {\n\
                \x20   return a + b;\n\
                }\n\
                function main(): void {\n\
                \x20   let value: i32 = true;\n\
                \x20   print(add(1, value));\n\
                }\n";
    call(
        &mut service,
        notification(
            "textDocument/didOpen",
            json!({
                "textDocument": {
                    "uri": uri,
                    "languageId": "typednative",
                    "version": 1,
                    "text": text
                }
            }),
        ),
    )
    .await;

    let published = next_diagnostics(&mut socket).await;
    assert_eq!(published.uri, uri);
    assert!(
        published
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code
                == Some(tower_lsp_server::lsp_types::NumberOrString::String(
                    "E0301".into()
                ))),
        "the remote document reports its type error: {:?}",
        published.diagnostics
    );

    let report = call(
        &mut service,
        request(
            "textDocument/diagnostic",
            json!({ "textDocument": { "uri": uri } }),
            2,
        ),
    )
    .await
    .expect("diagnostic response");
    let (_, result) = report.into_parts();
    let report = result.expect("diagnostic result");
    assert!(
        report["items"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item["code"] == "E0301")),
        "{report}"
    );

    let hover = wait_result(
        &mut service,
        "textDocument/hover",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 0, "character": 10 }
        }),
        3,
    )
    .await;
    assert!(hover.to_string().contains("function add"), "{hover}");

    let renamed = wait_result(
        &mut service,
        "textDocument/rename",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 4, "character": 9 },
            "newName": "amount"
        }),
        4,
    )
    .await;
    let changes = renamed["changes"].as_object().expect("a changes map");
    let edits = changes
        .get(uri.as_str())
        .unwrap_or_else(|| panic!("the remote edit is present in {changes:?}"));
    assert_eq!(edits.as_array().map(Vec::len), Some(2));

    let valid = "function main(): void { let value: i32 = 1; print(value); }\n";
    call(
        &mut service,
        notification(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": uri, "version": 2 },
                "contentChanges": [{ "text": valid }]
            }),
        ),
    )
    .await;
    loop {
        let updated = next_diagnostics(&mut socket).await;
        if updated.uri == uri && updated.diagnostics.is_empty() {
            break;
        }
    }

    // A save keeps the virtual overlay (there is no local file to re-read).
    call(
        &mut service,
        notification(
            "textDocument/didSave",
            json!({ "textDocument": { "uri": uri }, "text": valid }),
        ),
    )
    .await;
    let saved = wait_result(
        &mut service,
        "textDocument/hover",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 0, "character": 36 }
        }),
        5,
    )
    .await;
    assert!(saved.to_string().contains("i32"), "{saved}");

    call(
        &mut service,
        notification(
            "textDocument/didClose",
            json!({ "textDocument": { "uri": uri } }),
        ),
    )
    .await;
    loop {
        let cleared = next_diagnostics(&mut socket).await;
        if cleared.uri == uri && cleared.diagnostics.is_empty() {
            break;
        }
    }
    let response = call(
        &mut service,
        request(
            "textDocument/hover",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": 0, "character": 10 }
            }),
            6,
        ),
    )
    .await
    .expect("hover after close");
    let (_, result) = response.into_parts();
    assert!(result.expect("hover result").is_null());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_document_pull_coordinates_related_project_files() {
    let scratch = Scratch::new("lsp-protocol-coordinated-diagnostics");
    let root = scratch.path().join("pkg");
    std::fs::create_dir_all(root.join("src")).unwrap();
    write(
        &root.join("package.tn.json"),
        "{ \"name\": \"pkg\", \"version\": \"0.1.0\" }\n",
    );
    let main = root.join("src/main.tn");
    let lib = root.join("src/lib.tn");
    let main_text = "import lib.Thing;\nfunction main(): void { let x = Thing { n: 1 }; }\n";
    let lib_text = "export struct Thing { n: i32 }\nexport function bad(): i32 { return true; }\n";
    write(&main, main_text);
    write(&lib, lib_text);
    let lib_uri = Url::from_file_path(&lib).unwrap();
    let main_uri = Url::from_file_path(&main).unwrap();
    let (mut service, mut socket) = LspService::new(Backend::new);
    initialize(&mut service, &root).await;
    // Wait for the package analysis to publish the imported file's error.
    loop {
        let published = next_diagnostics(&mut socket).await;
        if published.uri == lib_uri
            && published.diagnostics.iter().any(|diagnostic| {
                diagnostic.code
                    == Some(tower_lsp_server::lsp_types::NumberOrString::String(
                        "E0301".into(),
                    ))
            })
        {
            break;
        }
    }

    let response = call(
        &mut service,
        request(
            "textDocument/diagnostic",
            json!({ "textDocument": { "uri": main_uri } }),
            60,
        ),
    )
    .await
    .expect("diagnostic response");
    let (_, result) = response.into_parts();
    let report = result.expect("diagnostic report");
    assert_eq!(report["kind"], "full", "{report:?}");
    assert_eq!(
        report["items"].as_array().expect("main items").len(),
        0,
        "the entry point is clean: {report:?}"
    );
    let related = report["relatedDocuments"]
        .as_object()
        .expect("related documents");
    let lib_report = related
        .get(lib_uri.as_str())
        .expect("the imported file is coordinated");
    assert!(
        lib_report["items"]
            .as_array()
            .expect("lib items")
            .iter()
            .any(|diagnostic| diagnostic["code"] == "E0301"),
        "{lib_report:?}"
    );
    let mut result_id = report["resultId"].as_str().expect("result id").to_string();

    // The analysis has a front-end and a semantic publication; accept a newer
    // result id until the report is stable (a warm analysis may publish only
    // once).
    let mut unchanged = false;
    for _ in 0..100 {
        let response = call(
            &mut service,
            request(
                "textDocument/diagnostic",
                json!({
                    "textDocument": { "uri": main_uri },
                    "previousResultId": result_id
                }),
                61,
            ),
        )
        .await
        .expect("diagnostic response");
        let (_, result) = response.into_parts();
        let report = result.expect("diagnostic report");
        if report["kind"] == "unchanged" {
            unchanged = true;
            break;
        }
        result_id = report["resultId"].as_str().expect("result id").to_string();
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(unchanged, "the stable result id reports unchanged");

    let response = call(
        &mut service,
        request(
            "textDocument/diagnostic",
            json!({
                "textDocument": { "uri": main_uri },
                "identifier": "another-provider"
            }),
            62,
        ),
    )
    .await
    .expect("diagnostic response");
    let (_, result) = response.into_parts();
    let report = result.expect("diagnostic report");
    assert_eq!(report["kind"], "full", "{report:?}");
    assert!(report["items"].as_array().is_some_and(Vec::is_empty));
    assert!(report.get("relatedDocuments").is_none(), "{report:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_range_request_filters_the_published_diagnostics() {
    let scratch = Scratch::new("lsp-protocol-range-diagnostics");
    let root = scratch.path().join("main.tn");
    let text = "function first(): void { let a: i32 = true; }\n\
                function second(): void { }\n\
                function third(): void { let b: i32 = false; }\n\
                function main(): void { }\n";
    write(&root, text);
    let (mut service, mut socket) = LspService::build(Backend::new)
        .custom_method(
            "typednative/diagnosticsInRange",
            Backend::diagnostics_in_range,
        )
        .finish();
    initialize(&mut service, &root).await;
    did_open(&mut service, &root, text).await;
    let published = next_diagnostics(&mut socket).await;
    assert!(
        published
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.code
                == Some(tower_lsp_server::lsp_types::NumberOrString::String(
                    "E0301".into()
                )))
            .count()
            >= 2,
        "{published:?}"
    );
    let uri = Url::from_file_path(&root).unwrap();
    let request_range = |start: (u32, u32), end: (u32, u32), id: i64| {
        request(
            "typednative/diagnosticsInRange",
            json!({
                "textDocument": { "uri": uri },
                "range": {
                    "start": { "line": start.0, "character": start.1 },
                    "end": { "line": end.0, "character": end.1 }
                }
            }),
            id,
        )
    };

    let response = call(&mut service, request_range((0, 0), (1, 0), 70))
        .await
        .expect("range response");
    let (_, result) = response.into_parts();
    let report = result.expect("range result");
    let items = report["items"].as_array().expect("range items");
    assert_eq!(items.len(), 1, "{report:?}");
    assert_eq!(items[0]["code"], "E0301");
    assert_eq!(items[0]["range"]["start"]["line"], 0);
    assert!(report["resultId"].is_string(), "{report:?}");

    let response = call(&mut service, request_range((0, 0), (4, 0), 71))
        .await
        .expect("range response");
    let (_, result) = response.into_parts();
    let report = result.expect("range result");
    assert_eq!(
        report["items"].as_array().expect("range items").len(),
        2,
        "{report:?}"
    );

    let response = call(&mut service, request_range((1, 0), (2, 0), 72))
        .await
        .expect("range response");
    let (_, result) = response.into_parts();
    let report = result.expect("range result");
    assert!(
        report["items"].as_array().is_some_and(Vec::is_empty),
        "{report:?}"
    );

    let response = call(&mut service, request_range((2, 0), (1, 0), 73))
        .await
        .expect("range response");
    let (_, result) = response.into_parts();
    let error = result.expect_err("a reversed range is invalid");
    assert_eq!(
        error.code,
        tower_lsp_server::jsonrpc::ErrorCode::InvalidParams
    );

    let missing = Url::from_file_path(scratch.path().join("missing.tn")).unwrap();
    let response = call(
        &mut service,
        request(
            "typednative/diagnosticsInRange",
            json!({
                "textDocument": { "uri": missing },
                "range": {
                    "start": { "line": 0, "character": 0 },
                    "end": { "line": 0, "character": 10 }
                }
            }),
            74,
        ),
    )
    .await
    .expect("range response");
    let (_, result) = response.into_parts();
    let report = result.expect("range result");
    assert!(
        report["items"].as_array().is_some_and(Vec::is_empty),
        "{report:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn watched_files_reanalyze_only_the_changed_project_file() {
    let scratch = Scratch::new("lsp-protocol-watched-per-file");
    let a = scratch.path().join("a");
    let b = scratch.path().join("b");
    for (directory, name) in [(&a, "a"), (&b, "b")] {
        std::fs::create_dir_all(directory.join("src")).unwrap();
        write(
            &directory.join("package.tn.json"),
            &format!("{{ \"name\": \"{name}\", \"version\": \"0.1.0\" }}\n"),
        );
        write(
            &directory.join("src/main.tn"),
            "import lib.Thing;\nfunction main(): void { let x = Thing { n: 1 }; }\n",
        );
    }
    let a_lib = a.join("src/lib.tn");
    let b_lib = b.join("src/lib.tn");
    write(&a_lib, "export struct Thing { n: i32 }\n");
    write(
        &b_lib,
        "export struct Thing { n: i32 }\nexport function bad(): i32 { return true; }\n",
    );
    let a_main = a.join("src/main.tn");
    let b_main = b.join("src/main.tn");
    let a_uri = Url::from_file_path(&a_main).unwrap();
    let b_uri = Url::from_file_path(&b_main).unwrap();
    let a_lib_uri = Url::from_file_path(&a_lib).unwrap();
    let b_lib_uri = Url::from_file_path(&b_lib).unwrap();
    let (mut service, mut socket) = LspService::new(Backend::new);
    // Drain the push stream: this test uses pull diagnostics and otherwise the
    // event pump could block on an unpolled client socket.
    tokio::spawn(async move { while socket.next().await.is_some() {} });
    initialize_with_folders(&mut service, &[&a, &b], json!({})).await;
    let a_id = stable_diagnostic_id(&mut service, &a_uri, 80).await;
    let b_id = stable_diagnostic_id(&mut service, &b_uri, 81).await;

    // A changed imported file reanalyzes B only.
    write(
        &b_lib,
        "export struct Thing { n: i32 }\nexport function bad(): i64 { return 1; }\n",
    );
    call(
        &mut service,
        notification(
            "workspace/didChangeWatchedFiles",
            json!({ "changes": [{ "uri": b_lib_uri, "type": 2 }] }),
        ),
    )
    .await;
    let changed_b_id = wait_new_diagnostic_id(&mut service, &b_uri, &b_id, 82).await;
    assert_ne!(changed_b_id, b_id, "the changed project reanalyzes");
    let new_b_id = stable_diagnostic_id(&mut service, &b_uri, 82).await;
    assert_ne!(new_b_id, b_id, "the changed project stays analyzed");

    let response = call(
        &mut service,
        request(
            "textDocument/diagnostic",
            json!({
                "textDocument": { "uri": a_uri },
                "previousResultId": a_id
            }),
            83,
        ),
    )
    .await
    .expect("a diagnostic response");
    let (_, result) = response.into_parts();
    let report = result.expect("a report");
    assert_eq!(
        report["kind"], "unchanged",
        "the other folder keeps its analysis: {report:?}"
    );

    // An event for unchanged bytes is a cache hit.
    call(
        &mut service,
        notification(
            "workspace/didChangeWatchedFiles",
            json!({ "changes": [{ "uri": b_lib_uri, "type": 1 }] }),
        ),
    )
    .await;
    let response = call(
        &mut service,
        request(
            "textDocument/diagnostic",
            json!({
                "textDocument": { "uri": b_uri },
                "previousResultId": new_b_id
            }),
            84,
        ),
    )
    .await
    .expect("b diagnostic response");
    let (_, result) = response.into_parts();
    let report = result.expect("b report");
    assert_eq!(
        report["kind"], "unchanged",
        "unchanged bytes do not reanalyze: {report:?}"
    );

    // The first folder is reanalyzed only for its own changed source.
    write(&a_lib, "export struct Thing { n: i64 }\n");
    call(
        &mut service,
        notification(
            "workspace/didChangeWatchedFiles",
            json!({ "changes": [{ "uri": a_lib_uri, "type": 2 }] }),
        ),
    )
    .await;
    let changed_a_id = wait_new_diagnostic_id(&mut service, &a_uri, &a_id, 85).await;
    assert_ne!(changed_a_id, a_id, "the changed project reanalyzes");
    let new_a_id = stable_diagnostic_id(&mut service, &a_uri, 85).await;
    assert_ne!(new_a_id, a_id, "the changed project stays analyzed");
    let response = call(
        &mut service,
        request(
            "textDocument/diagnostic",
            json!({
                "textDocument": { "uri": b_uri },
                "previousResultId": new_b_id
            }),
            86,
        ),
    )
    .await
    .expect("b diagnostic response");
    let (_, result) = response.into_parts();
    let report = result.expect("b report");
    assert_eq!(
        report["kind"], "unchanged",
        "the second folder is untouched: {report:?}"
    );
}
