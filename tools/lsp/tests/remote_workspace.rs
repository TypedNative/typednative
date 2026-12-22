use std::time::Duration;

use futures_util::StreamExt;
use serde_json::{json, Value};
use tower::Service;
use tower_lsp_server::jsonrpc::Request;
use tower_lsp_server::LspService;
use typednative_lsp::server::Backend;

async fn call(
    service: &mut LspService<Backend>,
    method: &'static str,
    params: Value,
    id: i64,
) -> Value {
    service
        .call(Request::build(method).params(params).id(id).finish())
        .await
        .unwrap()
        .unwrap()
        .into_parts()
        .1
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn remote_workspace_discovers_sibling_imports_and_unopened_diagnostics() {
    let (mut service, mut socket) = LspService::build(Backend::new)
        .custom_method("typednative/remoteWorkspace", Backend::remote_workspace)
        .finish();
    // Drain publications as a real client does; otherwise a full socket can
    // block the next diagnostic publication during repeated snapshots.
    let drain = tokio::spawn(async move { while socket.next().await.is_some() {} });
    let root = "vscode-remote://example/project";
    call(
        &mut service,
        "initialize",
        json!({
            "processId":null,"capabilities":{},
            "workspaceFolders":[{"uri":root,"name":"project"}]
        }),
        1,
    )
    .await;
    service
        .call(Request::build("initialized").params(json!({})).finish())
        .await
        .unwrap();
    let snapshot = json!({"rootUri":root,"generation":1,"files":[
        {"uri":format!("{root}/main.tn"),"relativePath":"main.tn","text":"import peer;\nfunction main(): i32 { return peer.answer(); }\n"},
        {"uri":format!("{root}/peer.tn"),"relativePath":"peer.tn","text":"export function answer(): i32 { return 42; }\n"},
        {"uri":format!("{root}/unopened.tn"),"relativePath":"unopened.tn","text":"function broken(): i32 { return true; }\n"}
    ]});
    let accepted = call(
        &mut service,
        "typednative/remoteWorkspace",
        snapshot.clone(),
        2,
    )
    .await;
    assert_eq!(accepted["accepted"], true);
    let query = json!({"textDocument":{"uri":format!("{root}/main.tn")},"position":{"line":1,"character":38}});
    let mut location = Value::Null;
    for _ in 0..200 {
        location = call(&mut service, "textDocument/definition", query.clone(), 3).await;
        if !location.is_null() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(location["uri"], format!("{root}/peer.tn"), "{location:?}");
    let diagnostics = call(
        &mut service,
        "workspace/diagnostic",
        json!({"previousResultIds":[]}),
        4,
    )
    .await;
    assert!(
        diagnostics["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["uri"] == format!("{root}/unopened.tn")
                && !item["items"].as_array().unwrap().is_empty()),
        "{diagnostics:?}"
    );
    let stale = call(&mut service, "typednative/remoteWorkspace", snapshot, 5).await;
    assert_eq!(
        stale["accepted"], false,
        "an equal/older snapshot cannot overwrite current files"
    );
    drain.abort();
}

async fn notify(service: &mut LspService<Backend>, method: &'static str, params: Value) {
    service
        .call(Request::build(method).params(params).finish())
        .await
        .unwrap();
}

async fn wait_symbol(service: &mut LspService<Backend>, uri: &str, expected: &str) {
    for _ in 0..200 {
        let symbols = call(
            service,
            "textDocument/documentSymbol",
            json!({"textDocument":{"uri":uri}}),
            90,
        )
        .await;
        if symbols[0]["name"] == expected {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("expected remote symbol {expected}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn remote_snapshots_preserve_open_buffers_validate_atomically_and_remove_roots() {
    let (mut service, mut socket) = LspService::build(Backend::new)
        .custom_method("typednative/remoteWorkspace", Backend::remote_workspace)
        .finish();
    let drain = tokio::spawn(async move { while socket.next().await.is_some() {} });
    let root = "memfs://example/lifecycle";
    let uri = format!("{root}/main.tn");
    let folder = json!({"uri":root,"name":"lifecycle"});
    call(
        &mut service,
        "initialize",
        json!({"processId":null,"capabilities":{},"workspaceFolders":[folder]}),
        10,
    )
    .await;
    notify(&mut service, "initialized", json!({})).await;
    let snapshot = |generation, name| {
        json!({"rootUri":root,"generation":generation,"files":[{
            "uri":uri,"relativePath":"main.tn","text":format!("function {name}(): i32 {{ return 42; }}\n")
        }]})
    };
    call(
        &mut service,
        "typednative/remoteWorkspace",
        snapshot(1, "disk"),
        11,
    )
    .await;
    notify(&mut service, "textDocument/didOpen", json!({"textDocument":{
        "uri":uri,"languageId":"typednative","version":1,"text":"function buffered(): i32 { return 7; }\n"
    }})).await;
    call(
        &mut service,
        "typednative/remoteWorkspace",
        snapshot(2, "updated_disk"),
        12,
    )
    .await;
    wait_symbol(&mut service, &uri, "buffered").await;
    notify(
        &mut service,
        "textDocument/didClose",
        json!({"textDocument":{"uri":uri}}),
    )
    .await;
    wait_symbol(&mut service, &uri, "updated_disk").await;
    let mut invalid = snapshot(3, "must_not_apply");
    invalid["files"].as_array_mut().unwrap().push(json!({"uri":"memfs://example/outside.tn","relativePath":"../outside.tn","text":"function escape(): void { }"}));
    let response = service
        .call(
            Request::build("typednative/remoteWorkspace")
                .params(invalid)
                .id(13)
                .finish(),
        )
        .await
        .unwrap()
        .unwrap();
    assert!(response.into_parts().1.is_err());
    wait_symbol(&mut service, &uri, "updated_disk").await;
    assert_eq!(
        call(
            &mut service,
            "typednative/remoteWorkspace",
            snapshot(3, "valid"),
            14
        )
        .await["accepted"],
        true
    );
    wait_symbol(&mut service, &uri, "valid").await;
    notify(
        &mut service,
        "workspace/didChangeWorkspaceFolders",
        json!({"event":{"removed":[folder],"added":[]}}),
    )
    .await;
    let symbols = call(
        &mut service,
        "textDocument/documentSymbol",
        json!({"textDocument":{"uri":uri}}),
        15,
    )
    .await;
    assert!(
        symbols.is_null() || symbols.as_array().is_some_and(Vec::is_empty),
        "{symbols:?}"
    );
    let response = service
        .call(
            Request::build("typednative/remoteWorkspace")
                .params(snapshot(4, "late"))
                .id(16)
                .finish(),
        )
        .await
        .unwrap()
        .unwrap();
    assert!(
        response.into_parts().1.is_err(),
        "a removed provider cannot send late snapshots"
    );
    notify(
        &mut service,
        "workspace/didChangeWorkspaceFolders",
        json!({"event":{"removed":[],"added":[folder]}}),
    )
    .await;
    assert_eq!(
        call(
            &mut service,
            "typednative/remoteWorkspace",
            snapshot(1, "readded"),
            17
        )
        .await["accepted"],
        true
    );
    wait_symbol(&mut service, &uri, "readded").await;
    drain.abort();
}
