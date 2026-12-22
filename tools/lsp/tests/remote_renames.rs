use futures_util::StreamExt;
use serde_json::{json, Value};
use std::time::Duration;
use tower::Service;
use tower_lsp_server::{jsonrpc::Request, LspService};
use typednative_lsp::server::Backend;

async fn rpc(s: &mut LspService<Backend>, method: &'static str, params: Value) -> Value {
    s.call(Request::build(method).params(params).id(1).finish())
        .await
        .unwrap()
        .unwrap()
        .into_parts()
        .1
        .unwrap()
}
async fn notify(s: &mut LspService<Backend>, method: &'static str, params: Value) {
    s.call(Request::build(method).params(params).finish())
        .await
        .unwrap();
}
fn file(root: &str, path: &str, text: &str) -> Value {
    json!({"uri":format!("{root}/{path}"),"relativePath":path,"text":text})
}
fn moves(old: &str, new: &str) -> Value {
    json!({"files":[{"oldUri":old,"newUri":new}]})
}
async fn open(s: &mut LspService<Backend>, uri: &str, text: &str) {
    notify(
        s,
        "textDocument/didOpen",
        json!({"textDocument":{"uri":uri,"languageId":"typednative","version":1,"text":text}}),
    )
    .await;
}
async fn symbol(s: &mut LspService<Backend>, uri: &str, expected: &str) {
    for _ in 0..300 {
        let result = rpc(
            s,
            "textDocument/documentSymbol",
            json!({"textDocument":{"uri":uri}}),
        )
        .await;
        if result[0]["name"] == expected {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("missing {expected} in {uri}");
}
async fn absent(s: &mut LspService<Backend>, uri: &str) {
    let result = rpc(
        s,
        "textDocument/documentSymbol",
        json!({"textDocument":{"uri":uri}}),
    )
    .await;
    assert!(
        result.is_null() || result == json!([]),
        "old/unregistered URI must expose no symbols: {result}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn remote_file_move_rehomes_dirty_document_before_and_after_replacement_catalogue() {
    let root = "memfs://renames/files";
    let old = format!("{root}/main.tn");
    let new = format!("{root}/moved.tn");
    let (mut s, mut socket) = LspService::build(Backend::new)
        .custom_method("typednative/remoteWorkspace", Backend::remote_workspace)
        .finish();
    let drain = tokio::spawn(async move { while socket.next().await.is_some() {} });
    rpc(
        &mut s,
        "initialize",
        json!({"capabilities":{},"workspaceFolders":[{"uri":root,"name":"root"}]}),
    )
    .await;
    notify(&mut s, "initialized", json!({})).await;
    rpc(&mut s,"typednative/remoteWorkspace",json!({"rootUri":root,"generation":1,"files":[file(root,"main.tn","function disk(): void {}")]})).await;
    open(&mut s, &old, "function buffered(): void {}").await;
    symbol(&mut s, &old, "buffered").await;
    rpc(&mut s, "workspace/willRenameFiles", moves(&old, &new)).await;
    open(&mut s, &new, "function buffered(): void {}").await;
    notify(&mut s, "workspace/didRenameFiles", moves(&old, &new)).await;
    notify(
        &mut s,
        "textDocument/didClose",
        json!({"textDocument":{"uri":old}}),
    )
    .await;
    symbol(&mut s, &new, "buffered").await;
    absent(&mut s, &old).await;
    rpc(&mut s,"typednative/remoteWorkspace",json!({"rootUri":root,"generation":2,"files":[file(root,"moved.tn","function newer_disk(): void {}")]})).await;
    symbol(&mut s, &new, "buffered").await;
    absent(&mut s, &old).await;
    notify(
        &mut s,
        "textDocument/didClose",
        json!({"textDocument":{"uri":new}}),
    )
    .await;
    symbol(&mut s, &new, "newer_disk").await;
    drain.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn remote_folder_move_keeps_both_dirty_imported_bodies_and_returns_real_import_edits() {
    let root = "memfs://renames/folder";
    let main = format!("{root}/main.tn");
    let before="import render.camera; import render.helper; function main(): i32 { return camera.draw() + helper.amount(); }";
    let after = before.replace("render.", "graphics.");
    let camera = "export function draw(): i32 { return 1; }";
    let helper = "export function amount(): i32 { return 2; }";
    let (mut s, mut socket) = LspService::build(Backend::new)
        .custom_method("typednative/remoteWorkspace", Backend::remote_workspace)
        .finish();
    let drain = tokio::spawn(async move { while socket.next().await.is_some() {} });
    rpc(
        &mut s,
        "initialize",
        json!({"capabilities":{},"workspaceFolders":[{"uri":root,"name":"root"}]}),
    )
    .await;
    notify(&mut s, "initialized", json!({})).await;
    rpc(&mut s,"typednative/remoteWorkspace",json!({"rootUri":root,"generation":1,"files":[file(root,"main.tn",before),file(root,"render/camera.tn",camera),file(root,"render/helper.tn",helper)]})).await;
    open(
        &mut s,
        &format!("{root}/render/camera.tn"),
        "export function draw(): i32 { return 99; }",
    )
    .await;
    open(
        &mut s,
        &format!("{root}/render/helper.tn"),
        "export function amount(): i32 { return 88; }",
    )
    .await;
    open(&mut s, &main, before).await;
    symbol(&mut s, &main, "main").await;
    let pair = moves(&format!("{root}/render"), &format!("{root}/graphics"));
    let edits = rpc(&mut s, "workspace/willRenameFiles", pair.clone()).await;
    assert_eq!(
        edits["changes"][&main].as_array().unwrap().len(),
        2,
        "both actual import paths must be edited: {edits}"
    );
    notify(
        &mut s,
        "textDocument/didChange",
        json!({"textDocument":{"uri":main,"version":2},"contentChanges":[{"text":after}]}),
    )
    .await;
    open(
        &mut s,
        &format!("{root}/graphics/camera.tn"),
        "export function draw(): i32 { return 99; }",
    )
    .await;
    open(
        &mut s,
        &format!("{root}/graphics/helper.tn"),
        "export function amount(): i32 { return 88; }",
    )
    .await;
    notify(&mut s, "workspace/didRenameFiles", pair).await;
    for module in ["camera", "helper"] {
        notify(
            &mut s,
            "textDocument/didClose",
            json!({"textDocument":{"uri":format!("{root}/render/{module}.tn")}}),
        )
        .await;
    }
    rpc(&mut s,"typednative/remoteWorkspace",json!({"rootUri":root,"generation":2,"files":[file(root,"main.tn",before),file(root,"graphics/camera.tn",camera),file(root,"graphics/helper.tn",helper)]})).await;
    symbol(&mut s, &main, "main").await;
    for (name, value, module) in [("draw", "99", "camera"), ("amount", "88", "helper")] {
        let params = json!({"textDocument":{"uri":main},"position":{"line":0,"character":after.rfind(name).unwrap()+1}});
        let hover = rpc(&mut s, "textDocument/hover", params.clone()).await;
        assert!(
            hover.to_string().contains(value),
            "unsaved imported body must survive: {hover}"
        );
        assert_eq!(
            rpc(&mut s, "textDocument/definition", params).await["uri"],
            format!("{root}/graphics/{module}.tn")
        );
        absent(&mut s, &format!("{root}/render/{module}.tn")).await;
    }
    drain.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn remote_root_move_composes_with_folder_events_snapshot_counters_and_empty_directories() {
    for folders_first in [false, true] {
        let old = "memfs://renames/old-root";
        let new = "memfs://renames/new-root";
        let oldfile = format!("{old}/src/main.tn");
        let newfile = format!("{new}/src/main.tn");
        let (mut s, mut socket) = LspService::build(Backend::new)
            .custom_method("typednative/remoteWorkspace", Backend::remote_workspace)
            .finish();
        let drain = tokio::spawn(async move { while socket.next().await.is_some() {} });
        rpc(
            &mut s,
            "initialize",
            json!({"capabilities":{},"workspaceFolders":[{"uri":old,"name":"root"}]}),
        )
        .await;
        notify(&mut s, "initialized", json!({})).await;
        let snapshot = |root: &str, generation: u64| json!({"rootUri":root,"generation":generation,"files":[file(root,"src/main.tn","function disk(): void {}"),file(root,"package.tn.json",r#"{"name":"app","version":"1.0.0"}"#),file(root,"build.tn",r#"import std.build; export function build(write b: build.Context) { let t = b.executable("app", b.source("src/main.tn")); t.scope_path("assets", "empty"); }"#)],"directories":[{"uri":root,"relativePath":""},{"uri":format!("{root}/src"),"relativePath":"src"},{"uri":format!("{root}/empty"),"relativePath":"empty"}]});
        rpc(&mut s, "typednative/remoteWorkspace", snapshot(old, 41)).await;
        let independent = "untitled:Independent";
        open(&mut s, independent, "function independent(): void {}").await;
        symbol(&mut s, independent, "independent").await;
        open(&mut s, &oldfile, "function buffered_root(): void {}").await;
        symbol(&mut s, &oldfile, "buffered_root").await;
        let event = json!({"event":{"removed":[{"uri":old,"name":"old"}],"added":[{"uri":new,"name":"new"}]}});
        rpc(&mut s, "workspace/willRenameFiles", moves(old, new)).await;
        if folders_first {
            notify(&mut s, "workspace/didChangeWorkspaceFolders", event.clone()).await;
        }
        open(&mut s, &newfile, "function buffered_root(): void {}").await;
        notify(&mut s, "workspace/didRenameFiles", moves(old, new)).await;
        notify(
            &mut s,
            "textDocument/didClose",
            json!({"textDocument":{"uri":oldfile}}),
        )
        .await;
        symbol(&mut s, &newfile, "buffered_root").await;
        absent(&mut s, &oldfile).await;
        if !folders_first {
            notify(&mut s, "workspace/didChangeWorkspaceFolders", event).await;
        }
        assert_eq!(
            rpc(&mut s, "typednative/remoteWorkspace", snapshot(new, 1)).await["accepted"],
            true
        );
        symbol(&mut s, &newfile, "buffered_root").await;
        absent(&mut s, &oldfile).await;
        let stale = s
            .call(
                Request::build("typednative/remoteWorkspace")
                    .params(snapshot(old, 42))
                    .id(3)
                    .finish(),
            )
            .await
            .unwrap()
            .unwrap()
            .into_parts()
            .1;
        assert!(stale.is_err(), "the moved old root must stay unregistered");
        symbol(&mut s, independent, "independent").await;
        drain.abort();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cross_provider_and_readonly_pairs_cannot_relocate_open_remote_documents() {
    let root = "memfs://renames/guard";
    let old = format!("{root}/main.tn");
    let (mut s, mut socket) = LspService::build(Backend::new)
        .custom_method("typednative/remoteWorkspace", Backend::remote_workspace)
        .finish();
    let drain = tokio::spawn(async move { while socket.next().await.is_some() {} });
    rpc(
        &mut s,
        "initialize",
        json!({"capabilities":{},"workspaceFolders":[{"uri":root,"name":"root"}]}),
    )
    .await;
    notify(&mut s, "initialized", json!({})).await;
    rpc(&mut s,"typednative/remoteWorkspace",json!({"rootUri":root,"generation":1,"files":[file(root,"main.tn","function disk(): void {}")]})).await;
    open(&mut s, &old, "function buffered(): void {}").await;
    symbol(&mut s, &old, "buffered").await;
    for new in [
        "memfs://foreign/guard/new.tn",
        "typednative-generated:/new.tn",
        "typednative-stdlib:/alloc.array",
        "memfs://renames/guard/.tn-generated/new.tn",
        "memfs://renames/outside/new.tn",
    ] {
        assert!(rpc(&mut s, "workspace/willRenameFiles", moves(&old, new))
            .await
            .is_null());
        notify(&mut s, "workspace/didRenameFiles", moves(&old, new)).await;
        symbol(&mut s, &old, "buffered").await;
        absent(&mut s, new).await;
    }
    drain.abort();
}

#[tokio::test]
async fn wildcard_file_operation_filters_omit_scheme_on_the_actual_wire() {
    let (service, _socket) = LspService::new(Backend::new);
    let mut service = typednative_lsp::protocol::DiagnosticRefreshService(service);
    let response = service
        .call(
            Request::build("initialize")
                .params(json!({"capabilities":{}}))
                .id(1)
                .finish(),
        )
        .await
        .unwrap()
        .unwrap()
        .into_parts()
        .1
        .unwrap();
    for method in ["willRename", "didRename"] {
        let filters = response["capabilities"]["workspace"]["fileOperations"][method]["filters"]
            .as_array()
            .unwrap();
        assert!(filters.iter().all(|filter|filter.get("scheme").is_none()),"omitted scheme matches every provider; null matches none in languageclient9: {filters:?}");
        assert!(filters
            .iter()
            .any(|filter| filter["pattern"]["matches"] == "folder"));
    }
}
