use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::time::Duration;
use test_support::scratch::Scratch;
use tower::Service;
use tower_lsp_server::{
    jsonrpc::{Request, Response},
    ClientSocket, LspService, UriExt,
};
use typednative_lsp::server::Backend;

async fn call(
    service: &mut typednative_lsp::protocol::DiagnosticRefreshService<LspService<Backend>>,
    method: &'static str,
    params: Value,
    id: Option<i64>,
) -> Option<Value> {
    let request = if let Some(id) = id {
        Request::build(method).params(params).id(id).finish()
    } else {
        Request::build(method).params(params).finish()
    };
    service
        .call(request)
        .await
        .unwrap()
        .map(|reply| reply.into_parts().1.unwrap())
}
async fn refresh(socket: &mut ClientSocket) -> Request {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let request = socket.next().await.unwrap();
            if request.method() == "workspace/diagnostic/refresh" {
                return request;
            }
        }
    })
    .await
    .expect("published diagnostics request foreground pull refresh")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn diagnostic_refresh_covers_frontend_errors_and_coalesces_while_client_is_pending() {
    let scratch = Scratch::new("lsp-diagnostic-refresh");
    let path = scratch.path().join("main.tn");
    let bad = "function main(): void { let value: i32 = true; print(value); }\n";
    std::fs::write(&path, bad).unwrap();
    let uri = tower_lsp_server::lsp_types::Uri::from_file_path(&path).unwrap();
    let (service, mut socket) = LspService::new(Backend::new);
    let mut service = typednative_lsp::protocol::DiagnosticRefreshService(service);
    call(&mut service,"initialize",json!({"processId":null,"rootUri":null,"capabilities":{"workspace":{"diagnostics":{"refreshSupport":true}}}}),Some(1)).await;
    call(&mut service, "initialized", json!({}), None).await;
    call(
        &mut service,
        "textDocument/didOpen",
        json!({"textDocument":{"uri":uri,"languageId":"typednative","version":1,"text":bad}}),
        None,
    )
    .await;
    let first = refresh(&mut socket).await;
    assert!(
        first.id().is_some(),
        "refresh is a request, not a notification"
    );
    let good = "function main(): void { let value: i32 = 42; print(value); }\n";
    call(
        &mut service,
        "textDocument/didChange",
        json!({"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":good}]}),
        None,
    )
    .await;
    // Do not acknowledge the first refresh until the worker publishes the fix.
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let event = socket.next().await.unwrap();
            assert_ne!(
                event.method(),
                "workspace/diagnostic/refresh",
                "only one refresh may be in flight"
            );
            if event.method() == "textDocument/publishDiagnostics"
                && event.params().unwrap()["diagnostics"] == json!([])
            {
                break;
            }
        }
    })
    .await
    .unwrap();
    let report = call(
        &mut service,
        "textDocument/diagnostic",
        json!({"textDocument":{"uri":uri}}),
        Some(2),
    )
    .await
    .unwrap();
    assert_eq!(
        report["items"],
        json!([]),
        "the pending refresh must not block analysis or queries"
    );
    socket
        .send(Response::from_ok(first.id().unwrap().clone(), Value::Null))
        .await
        .unwrap();
    let second = refresh(&mut socket).await;
    socket
        .send(Response::from_ok(second.id().unwrap().clone(), Value::Null))
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn diagnostic_refresh_is_not_requested_without_client_support() {
    let scratch = Scratch::new("lsp-diagnostic-no-refresh");
    let path = scratch.path().join("main.tn");
    let text = "function main(): i32 { return true; }\n";
    std::fs::write(&path, text).unwrap();
    let uri = tower_lsp_server::lsp_types::Uri::from_file_path(&path).unwrap();
    let (service, mut socket) = LspService::new(Backend::new);
    let mut service = typednative_lsp::protocol::DiagnosticRefreshService(service);
    call(
        &mut service,
        "initialize",
        json!({"processId":null,"capabilities":{}}),
        Some(1),
    )
    .await;
    call(&mut service, "initialized", json!({}), None).await;
    call(
        &mut service,
        "textDocument/didOpen",
        json!({"textDocument":{"uri":uri,"languageId":"typednative","version":1,"text":text}}),
        None,
    )
    .await;
    let mut published = false;
    while let Ok(Some(event)) =
        tokio::time::timeout(Duration::from_millis(300), socket.next()).await
    {
        assert_ne!(event.method(), "workspace/diagnostic/refresh");
        published |= event.method() == "textDocument/publishDiagnostics";
    }
    assert!(published);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn source_and_root_removal_refresh_foreground_caches_without_a_new_analysis_publication() {
    let root = "memfs://refresh-removal/project";
    let uri = format!("{root}/main.tn");
    let (service, mut socket) = LspService::build(Backend::new)
        .custom_method("typednative/remoteWorkspace", Backend::remote_workspace)
        .finish();
    let mut service = typednative_lsp::protocol::DiagnosticRefreshService(service);
    call(&mut service,"initialize",json!({"processId":null,"capabilities":{"workspace":{"diagnostics":{"refreshSupport":true}}},"workspaceFolders":[{"uri":root,"name":"root"}]}),Some(1)).await;
    call(&mut service, "initialized", json!({}), None).await;
    call(&mut service,"typednative/remoteWorkspace",json!({"rootUri":root,"generation":1,"files":[{"uri":uri,"relativePath":"main.tn","text":"function main(): i32 { return true; }\n"}]}),Some(2)).await;
    let first = refresh(&mut socket).await;
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let event = socket.next().await.unwrap();
            assert_ne!(event.method(), "workspace/diagnostic/refresh");
            if event.method() == "textDocument/publishDiagnostics"
                && event.params().unwrap()["diagnostics"]
                    .as_array()
                    .is_some_and(|items| !items.is_empty())
            {
                break;
            }
        }
    })
    .await
    .unwrap();
    call(
        &mut service,
        "typednative/remoteWorkspace",
        json!({"rootUri":root,"generation":2,"files":[]}),
        Some(3),
    )
    .await;
    let report = call(
        &mut service,
        "textDocument/diagnostic",
        json!({"textDocument":{"uri":uri}}),
        Some(4),
    )
    .await
    .unwrap();
    assert_eq!(report["items"], json!([]));
    socket
        .send(Response::from_ok(first.id().unwrap().clone(), Value::Null))
        .await
        .unwrap();
    let second = refresh(&mut socket).await;
    socket
        .send(Response::from_ok(second.id().unwrap().clone(), Value::Null))
        .await
        .unwrap();
    call(
        &mut service,
        "workspace/didChangeWorkspaceFolders",
        json!({"event":{"added":[],"removed":[{"uri":root,"name":"root"}]}}),
        None,
    )
    .await;
    let third = refresh(&mut socket).await;
    socket
        .send(Response::from_ok(third.id().unwrap().clone(), Value::Null))
        .await
        .unwrap();
}
