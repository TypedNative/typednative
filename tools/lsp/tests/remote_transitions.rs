use futures_util::StreamExt;
use serde_json::{json, Value};
use std::time::Duration;
use tower::Service;
use tower_lsp_server::{
    jsonrpc::{Error, Request},
    LspService,
};
use typednative_lsp::server::Backend;

async fn rpc(
    service: &mut LspService<Backend>,
    method: &'static str,
    params: Value,
) -> Result<Value, Error> {
    service
        .call(Request::build(method).params(params).id(1).finish())
        .await
        .unwrap()
        .unwrap()
        .into_parts()
        .1
}
async fn notify(service: &mut LspService<Backend>, method: &'static str, params: Value) {
    service
        .call(Request::build(method).params(params).finish())
        .await
        .unwrap();
}
async fn definition(service: &mut LspService<Backend>, uri: &str, text: &str, name: &str) -> Value {
    for _ in 0..300 {
        let result = rpc(service,"textDocument/definition", json!({"textDocument":{"uri":uri},"position":{"line":0,"character":text.rfind(name).unwrap()+1}})).await.unwrap();
        if !result.is_null() {
            return result;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("no definition for {name} in {uri}");
}
fn source(root: &str, relative: &str, text: &str) -> Value {
    json!({"uri":format!("{root}/{relative}"),"relativePath":relative,"text":text})
}
async fn folders(service: &mut LspService<Backend>, added: &[&str], removed: &[&str]) {
    notify(
        service,
        "workspace/didChangeWorkspaceFolders",
        json!({"event":{
        "added":added.iter().map(|uri|json!({"uri":uri,"name":"root"})).collect::<Vec<_>>(),
        "removed":removed.iter().map(|uri|json!({"uri":uri,"name":"root"})).collect::<Vec<_>>()}}),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn registering_a_root_rehomes_a_document_opened_before_the_folder_notification() {
    let root = "memfs://early-open/project";
    let uri = format!("{root}/loose.tn");
    let live = "function buffered_file(): void {}\n";
    let (mut service, mut socket) = LspService::build(Backend::new)
        .custom_method("typednative/remoteWorkspace", Backend::remote_workspace)
        .finish();
    let drain = tokio::spawn(async move { while socket.next().await.is_some() {} });
    rpc(
        &mut service,
        "initialize",
        json!({"processId":null,"rootUri":null,"workspaceFolders":[],"capabilities":{}}),
    )
    .await
    .unwrap();
    notify(&mut service, "initialized", json!({})).await;
    notify(
        &mut service,
        "textDocument/didOpen",
        json!({"textDocument":{
            "uri":uri,"languageId":"typednative","version":1,"text":live
        }}),
    )
    .await;
    assert_eq!(
        definition(&mut service, &uri, live, "buffered_file").await["uri"],
        uri
    );
    eprintln!("standalone document resolved before root registration");
    folders(&mut service, &[root], &[]).await;
    rpc(
        &mut service,
        "typednative/remoteWorkspace",
        json!({"rootUri":root,"generation":1,"files":[
            source(root,"main.tn","function main(): void {}"),
            source(root,"loose.tn","function disk(): void {}")
        ]}),
    )
    .await
    .unwrap();
    assert_eq!(
        definition(&mut service, &uri, live, "buffered_file").await["uri"],
        uri
    );
    drain.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_catalogue_source_replaces_a_closed_standalone_diagnostic_marker() {
    let root = "memfs://closed-catalogue/project";
    let uri = format!("{root}/loose.tn");
    let text = "function main(): void { let x: i32 = true; print(x); }";
    let (mut service, mut socket) = LspService::build(Backend::new)
        .custom_method("typednative/remoteWorkspace", Backend::remote_workspace)
        .finish();
    let drain = tokio::spawn(async move { while socket.next().await.is_some() {} });
    rpc(
        &mut service,
        "initialize",
        json!({"processId":null,"rootUri":null,"capabilities":{}}),
    )
    .await
    .unwrap();
    notify(&mut service, "initialized", json!({})).await;
    notify(
        &mut service,
        "textDocument/didOpen",
        json!({"textDocument":{
            "uri":uri,"languageId":"typednative","version":1,"text":text
        }}),
    )
    .await;
    notify(
        &mut service,
        "textDocument/didClose",
        json!({"textDocument":{"uri":uri}}),
    )
    .await;
    folders(&mut service, &[root], &[]).await;
    rpc(
        &mut service,
        "typednative/remoteWorkspace",
        json!({"rootUri":root,"generation":1,
        "files":[source(root,"loose.tn",text)]}),
    )
    .await
    .unwrap();
    let report = rpc(
        &mut service,
        "workspace/diagnostic",
        json!({"previousResultIds":[]}),
    )
    .await
    .unwrap();
    let reports: Vec<_> = report["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["uri"] == uri)
        .collect();
    assert_eq!(
        reports.len(),
        1,
        "a live catalogue URI must not also receive a retirement report: {report}"
    );
    assert!(reports[0]["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["code"] == "E0301"));
    drain.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nested_root_addition_and_removal_rehome_unsaved_text_and_preserve_surviving_mappings() {
    let root = "memfs://transitions/project";
    let child = format!("{root}/nested");
    let uri = format!("{child}/main.tn");
    let peer = format!("{child}/peer.tn");
    let saved = "function main(): void { let saved: i32 = 1; print(saved); }\n";
    let live = "function main(): void { let unsaved: i32 = 77; print(unsaved); }\n";
    let (mut service, mut socket) = LspService::build(Backend::new)
        .custom_method("typednative/remoteWorkspace", Backend::remote_workspace)
        .finish();
    let drain = tokio::spawn(async move { while socket.next().await.is_some() {} });
    rpc(&mut service,"initialize",json!({"processId":null,"capabilities":{},"workspaceFolders":[{"uri":root,"name":"parent"}]})).await.unwrap();
    notify(&mut service, "initialized", json!({})).await;
    rpc(&mut service,"typednative/remoteWorkspace",json!({"rootUri":root,"generation":1,"files":[source(root,"main.tn",saved),source(root,"nested/main.tn",saved)]})).await.unwrap();
    notify(
        &mut service,
        "textDocument/didOpen",
        json!({"textDocument":{"uri":uri,"languageId":"typednative","version":1,"text":live}}),
    )
    .await;
    let before = definition(&mut service, &uri, live, "unsaved").await;
    assert_eq!(
        before["range"]["end"]["character"].as_u64().unwrap()
            - before["range"]["start"]["character"].as_u64().unwrap(),
        7
    );
    folders(&mut service, &[&child], &[]).await;
    assert_eq!(
        definition(&mut service, &uri, live, "unsaved").await["uri"],
        uri
    );
    rpc(&mut service,"typednative/remoteWorkspace",json!({"rootUri":child,"generation":1,"files":[source(&child,"main.tn",saved),source(&child,"peer.tn","export function peer(): i32 { return 1; }\n")]})).await.unwrap();
    assert_eq!(
        definition(&mut service, &uri, live, "unsaved").await["uri"],
        uri
    );
    // Removing the parent must keep the registered child's open input and mappings.
    folders(&mut service, &[], &[root]).await;
    assert_eq!(
        definition(&mut service, &uri, live, "unsaved").await["uri"],
        uri
    );
    // Re-add the parent, then remove the child: unsaved ownership moves upward.
    folders(&mut service, &[root], &[]).await;
    folders(&mut service, &[], &[&child]).await;
    assert_eq!(
        definition(&mut service, &uri, live, "unsaved").await["uri"],
        uri
    );
    // No previous parent snapshot ever contained peer; its historical child mapping must expire.
    rpc(
        &mut service,
        "typednative/remoteWorkspace",
        json!({"rootUri":root,"generation":1,"files":[source(root,"main.tn",saved)]}),
    )
    .await
    .unwrap();
    assert_eq!(
        definition(&mut service, &uri, live, "unsaved").await["uri"],
        uri,
        "open text wins even when absent from the new snapshot"
    );
    let report = rpc(
        &mut service,
        "textDocument/diagnostic",
        json!({"textDocument":{"uri":peer}}),
    )
    .await
    .unwrap();
    assert!(
        report["resultId"].is_null(),
        "a removed mapping must not route to an owning project: {report:?}"
    );
    drain.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn directory_catalogues_validate_atomically_and_keep_legacy_snapshots_working() {
    let root = "memfs://catalogues/project";
    let text = "function main(): void { let value: i32 = 1; print(value); }\n";
    let (mut service, mut socket) = LspService::build(Backend::new)
        .custom_method("typednative/remoteWorkspace", Backend::remote_workspace)
        .finish();
    let drain = tokio::spawn(async move { while socket.next().await.is_some() {} });
    rpc(
        &mut service,
        "initialize",
        json!({"processId":null,"capabilities":{},"workspaceFolders":[{"uri":root,"name":"root"}]}),
    )
    .await
    .unwrap();
    notify(&mut service, "initialized", json!({})).await;
    let files = json!([source(root, "main.tn", text)]);
    assert_eq!(
        rpc(
            &mut service,
            "typednative/remoteWorkspace",
            json!({"rootUri":root,"generation":1,"files":files})
        )
        .await
        .unwrap()["accepted"],
        true
    );
    for directories in [
        json!([{"uri":root,"relativePath":""},{"uri":root,"relativePath":""}]),
        json!([{"uri":format!("{root}/main.tn"),"relativePath":"main.tn"}]),
        json!([{"uri":format!("{root}/main.tn/child"),"relativePath":"main.tn/child"}]),
        json!([{"uri":"memfs://other/outside","relativePath":"empty"}]),
        json!([{"uri":format!("{root}/empty"),"relativePath":"../empty"}]),
    ] {
        assert!(rpc(
            &mut service,
            "typednative/remoteWorkspace",
            json!({"rootUri":root,"generation":2,"files":files,"directories":directories})
        )
        .await
        .is_err());
    }
    let dirs = json!([{"uri":root,"relativePath":""},{"uri":format!("{root}/empty"),"relativePath":"empty"}]);
    assert_eq!(
        rpc(
            &mut service,
            "typednative/remoteWorkspace",
            json!({"rootUri":root,"generation":2,"files":files,"directories":dirs})
        )
        .await
        .unwrap()["accepted"],
        true,
        "invalid requests must not advance generation"
    );
    let uri = format!("{root}/main.tn");
    assert_eq!(
        definition(&mut service, &uri, text, "value").await["uri"],
        uri
    );
    let child = format!("{root}/nested");
    folders(&mut service, &[&child], &[]).await;
    assert!(rpc(&mut service,"typednative/remoteWorkspace",json!({"rootUri":root,"generation":3,"files":files,"directories":[{"uri":child,"relativePath":"nested"}]})).await.is_err(),"the longest registered root owns its own directory");
    assert_eq!(
        rpc(
            &mut service,
            "typednative/remoteWorkspace",
            json!({"rootUri":root,"generation":3,"files":files})
        )
        .await
        .unwrap()["accepted"],
        true
    );
    drain.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn removed_remote_root_keeps_each_open_dirty_buffer_in_an_explicit_standalone_project() {
    let root = "memfs://orphans/project";
    let a = format!("{root}/a.tn");
    let b = format!("{root}/b.tn");
    let closed = format!("{root}/closed.tn");
    let first = "function main(): void { let first_dirty: i32 = 1; print(first_dirty); }\n";
    let second = "function main(): void { let second_dirty: i32 = 2; print(second_dirty); }\n";
    let saved = "function saved(): void {}\n";
    let (mut service, mut socket) = LspService::build(Backend::new)
        .custom_method("typednative/remoteWorkspace", Backend::remote_workspace)
        .finish();
    let drain = tokio::spawn(async move { while socket.next().await.is_some() {} });
    rpc(
        &mut service,
        "initialize",
        json!({"processId":null,"capabilities":{},"workspaceFolders":[{"uri":root,"name":"root"}]}),
    )
    .await
    .unwrap();
    notify(&mut service, "initialized", json!({})).await;
    rpc(&mut service,"typednative/remoteWorkspace",json!({"rootUri":root,"generation":1,"files":[source(root,"a.tn",saved),source(root,"b.tn",saved),source(root,"closed.tn",saved)]})).await.unwrap();
    for (uri, text) in [(&a, first), (&b, second)] {
        notify(
            &mut service,
            "textDocument/didOpen",
            json!({"textDocument":{"uri":uri,"languageId":"typednative","version":1,"text":text}}),
        )
        .await;
    }
    folders(&mut service, &[], &[root]).await;
    assert_eq!(
        definition(&mut service, &a, first, "first_dirty").await["uri"],
        a
    );
    assert_eq!(
        definition(&mut service, &b, second, "second_dirty").await["uri"],
        b
    );
    let closed_report = rpc(
        &mut service,
        "textDocument/diagnostic",
        json!({"textDocument":{"uri":closed}}),
    )
    .await
    .unwrap();
    assert!(
        closed_report["resultId"].is_null(),
        "closed catalogue-only sources are discarded"
    );
    assert!(rpc(
        &mut service,
        "typednative/remoteWorkspace",
        json!({"rootUri":root,"generation":2,"files":[]})
    )
    .await
    .is_err());
    notify(
        &mut service,
        "textDocument/didClose",
        json!({"textDocument":{"uri":a}}),
    )
    .await;
    assert!(rpc(&mut service,"textDocument/definition",json!({"textDocument":{"uri":a},"position":{"line":0,"character":first.rfind("first_dirty").unwrap()+1}})).await.unwrap().is_null());
    assert_eq!(
        definition(&mut service, &b, second, "second_dirty").await["uri"],
        b
    );
    drain.abort();
}

async fn wait_code(
    service: &mut LspService<Backend>,
    uri: &str,
    code: &str,
    present: bool,
) -> Value {
    for _ in 0..300 {
        let report = rpc(
            service,
            "textDocument/diagnostic",
            json!({"textDocument":{"uri":uri}}),
        )
        .await
        .unwrap();
        if report["resultId"].is_string() && report.to_string().contains(code) == present {
            return report;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("diagnostic {code} present={present} never reached for {uri}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dependency_catalogue_updates_reanalyze_consumers_without_editing_them() {
    let app = "memfs://boundary/dependency-app";
    let lib = "memfs://boundary/dependency-lib";
    let uri = format!("{app}/src/main.tn");
    let text = "import dep.value; function main(): i32 { return value.answer(); }";
    let (mut service, mut socket) = LspService::build(Backend::new)
        .custom_method("typednative/remoteWorkspace", Backend::remote_workspace)
        .finish();
    let drain = tokio::spawn(async move { while socket.next().await.is_some() {} });
    rpc(&mut service,"initialize",json!({"capabilities":{},"workspaceFolders":[{"uri":app,"name":"app"},{"uri":lib,"name":"lib"}]})).await.unwrap();
    notify(&mut service, "initialized", json!({})).await;
    rpc(&mut service,"typednative/remoteWorkspace",json!({"rootUri":lib,"generation":1,"files":[source(lib,"package.tn.json",r#"{"name":"lib","version":"1.0.0"}"#),source(lib,"src/value.tn","export function answer(): i32 { return 42; }")]})).await.unwrap();
    rpc(&mut service,"typednative/remoteWorkspace",json!({"rootUri":app,"generation":1,"files":[
        source(app,"package.tn.json",r#"{"name":"app","version":"1.0.0","dependencies":{"lib":{"path":"../dependency-lib"}}}"#),
        source(app,"build.tn",r#"import std.build; export function build(write b: build.Context) { let d = b.dependency("lib"); let t = b.executable("app", b.source("src/main.tn")); t.namespace("dep", d.namespace()); }"#),
        source(app,"src/main.tn",text)]})).await.unwrap();
    notify(
        &mut service,
        "textDocument/didOpen",
        json!({"textDocument":{"uri":uri,"languageId":"typednative","version":1,"text":text}}),
    )
    .await;
    assert_eq!(
        definition(&mut service, &uri, text, "answer").await["uri"],
        format!("{lib}/src/value.tn")
    );
    wait_code(&mut service, &uri, "E0301", false).await;
    rpc(&mut service,"typednative/remoteWorkspace",json!({"rootUri":lib,"generation":2,"files":[source(lib,"package.tn.json",r#"{"name":"lib","version":"1.0.0"}"#),source(lib,"src/value.tn","export function answer(): bool { return true; }")]})).await.unwrap();
    wait_code(&mut service, &uri, "E0301", true).await;
    drain.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn empty_child_catalogue_masks_parent_sources_on_reanalysis() {
    let parent = "memfs://boundary/nested";
    let child = format!("{parent}/nested");
    let uri = format!("{parent}/main.tn");
    let text = "import nested.value; function main(): i32 { return value.answer(); }";
    let (mut service, mut socket) = LspService::build(Backend::new)
        .custom_method("typednative/remoteWorkspace", Backend::remote_workspace)
        .finish();
    let drain = tokio::spawn(async move { while socket.next().await.is_some() {} });
    rpc(
        &mut service,
        "initialize",
        json!({"capabilities":{},"workspaceFolders":[{"uri":parent,"name":"parent"}]}),
    )
    .await
    .unwrap();
    notify(&mut service, "initialized", json!({})).await;
    rpc(&mut service,"typednative/remoteWorkspace",json!({"rootUri":parent,"generation":1,"files":[source(parent,"main.tn",text),source(parent,"nested/value.tn","export function answer(): i32 { return 42; }")]})).await.unwrap();
    notify(
        &mut service,
        "textDocument/didOpen",
        json!({"textDocument":{"uri":uri,"languageId":"typednative","version":1,"text":text}}),
    )
    .await;
    definition(&mut service, &uri, text, "answer").await;
    folders(&mut service, &[&child], &[]).await;
    rpc(&mut service,"typednative/remoteWorkspace",json!({"rootUri":child,"generation":1,"files":[],"directories":[{"uri":child,"relativePath":""}]})).await.unwrap();
    notify(
        &mut service,
        "textDocument/didChange",
        json!({"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":text}]}),
    )
    .await;
    wait_code(&mut service, &uri, "E4301", true).await;
    drain.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn provider_prefixed_user_directory_does_not_change_provider_identity() {
    let app = "memfs://boundary/work/provider_notes/app";
    let lib = "memfs://boundary/work/lib";
    let uri = format!("{app}/main.tn");
    let (mut service, mut socket) = LspService::build(Backend::new)
        .custom_method("typednative/remoteWorkspace", Backend::remote_workspace)
        .finish();
    let drain = tokio::spawn(async move { while socket.next().await.is_some() {} });
    rpc(&mut service,"initialize",json!({"capabilities":{},"workspaceFolders":[{"uri":app,"name":"app"},{"uri":lib,"name":"lib"}]})).await.unwrap();
    notify(&mut service, "initialized", json!({})).await;
    rpc(&mut service,"typednative/remoteWorkspace",json!({"rootUri":lib,"generation":1,"files":[source(lib,"package.tn.json",r#"{"name":"lib","version":"1.0.0"}"#)]})).await.unwrap();
    rpc(&mut service,"typednative/remoteWorkspace",json!({"rootUri":app,"generation":1,"files":[source(app,"package.tn.json",r#"{"name":"app","version":"1.0.0","dependencies":{"lib":{"path":"../../lib"}}}"#),source(app,"main.tn","function main(): void {}")]})).await.unwrap();
    let report = wait_code(&mut service, &uri, "E4406", false).await;
    assert_eq!(report["items"], json!([]));
    drain.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn empty_directory_metadata_reaches_snapshot_namespace_and_scope_validation() {
    let root = "memfs://boundary/directories";
    let uri = format!("{root}/src/main.tn");
    let build = format!("{root}/build.tn");
    let text = "function main(): void {}";
    let files = vec![
        source(
            root,
            "package.tn.json",
            r#"{"name":"app","version":"1.0.0"}"#,
        ),
        source(root, "src/main.tn", text),
        source(
            root,
            "build.tn",
            r#"import std.build; export function build(write b: build.Context) { let t = b.executable("app", b.source("src/main.tn")); t.namespace_path("empty", "empty"); t.scope_path("assets", "empty"); }"#,
        ),
    ];
    let (mut service, mut socket) = LspService::build(Backend::new)
        .custom_method("typednative/remoteWorkspace", Backend::remote_workspace)
        .finish();
    let drain = tokio::spawn(async move { while socket.next().await.is_some() {} });
    rpc(
        &mut service,
        "initialize",
        json!({"capabilities":{},"workspaceFolders":[{"uri":root,"name":"root"}]}),
    )
    .await
    .unwrap();
    notify(&mut service, "initialized", json!({})).await;
    let dirs = |empty: bool| {
        let mut dirs = vec![
            json!({"uri":root,"relativePath":""}),
            json!({"uri":format!("{root}/src"),"relativePath":"src"}),
        ];
        if empty {
            dirs.push(json!({"uri":format!("{root}/empty"),"relativePath":"empty"}));
        }
        dirs
    };
    rpc(
        &mut service,
        "typednative/remoteWorkspace",
        json!({"rootUri":root,"generation":1,"files":files,"directories":dirs(true)}),
    )
    .await
    .unwrap();
    definition(&mut service, &uri, text, "main").await;
    wait_code(&mut service, &build, "E4435", false).await;
    rpc(
        &mut service,
        "typednative/remoteWorkspace",
        json!({"rootUri":root,"generation":2,"files":files,"directories":dirs(false)}),
    )
    .await
    .unwrap();
    wait_code(&mut service, &build, "E4435", true).await;
    rpc(
        &mut service,
        "typednative/remoteWorkspace",
        json!({"rootUri":root,"generation":3,"files":files,"directories":dirs(true)}),
    )
    .await
    .unwrap();
    definition(&mut service, &uri, text, "main").await;
    wait_code(&mut service, &build, "E4435", false).await;
    drain.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn local_root_recreation_reloads_clean_text_but_keeps_unsaved_text() {
    use tower_lsp_server::lsp_types::Uri;
    use tower_lsp_server::UriExt;
    for mode in ["clean", "edited", "opened-unsaved", "reverted"] {
        let dirty = matches!(mode, "edited" | "opened-unsaved");
        let scratch = test_support::scratch::Scratch::new("lsp-local-root-buffer-state");
        let file = scratch.path().join("main.tn");
        let saved = "function DiskOld(): void {}";
        let unsaved = "function Unsaved(): void {}";
        std::fs::write(&file, saved).unwrap();
        let root = Uri::from_file_path(scratch.path()).unwrap().to_string();
        let uri = Uri::from_file_path(&file).unwrap().to_string();
        let (mut service, mut socket) = LspService::build(Backend::new).finish();
        let drain = tokio::spawn(async move { while socket.next().await.is_some() {} });
        rpc(
            &mut service,
            "initialize",
            json!({"capabilities":{},"workspaceFolders":[{"uri":root,"name":"local"}]}),
        )
        .await
        .unwrap();
        notify(&mut service, "initialized", json!({})).await;
        notify(
            &mut service,
            "textDocument/didOpen",
            json!({"textDocument":{"uri":uri,"languageId":"typednative","version":1,"text":if mode == "opened-unsaved" {unsaved} else {saved}}}),
        )
        .await;
        if matches!(mode, "edited" | "reverted") {
            notify(
                &mut service,
                "textDocument/didChange",
                json!({"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":unsaved}]}),
            )
            .await;
        }
        if mode == "reverted" {
            notify(
                &mut service,
                "textDocument/didChange",
                json!({"textDocument":{"uri":uri,"version":3},"contentChanges":[{"text":saved}]}),
            )
            .await;
        }
        let expected_before = if dirty { "Unsaved" } else { "DiskOld" };
        definition(
            &mut service,
            &uri,
            if dirty { unsaved } else { saved },
            expected_before,
        )
        .await;
        folders(&mut service, &[], &[&root]).await;
        std::fs::write(&file, "function DiskNew(): void {}").unwrap();
        folders(&mut service, &[&root], &[]).await;
        let mut symbols = json!([]);
        for _ in 0..300 {
            symbols = rpc(
                &mut service,
                "textDocument/documentSymbol",
                json!({"textDocument":{"uri":uri}}),
            )
            .await
            .unwrap();
            if symbols.as_array().is_some_and(|items| !items.is_empty()) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(symbols[0]["name"],if dirty {"Unsaved"} else {"DiskNew"},"root recreation must distinguish unsaved text from an unchanged didOpen cache: {symbols}");
        drain.abort();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ranged_client_edit_uses_open_text_after_external_disk_change_and_file_move() {
    use tower_lsp_server::lsp_types::Uri;
    use tower_lsp_server::UriExt;
    for moved in [false, true] {
        let scratch = test_support::scratch::Scratch::new("lsp-client-text-authority");
        let old = scratch.path().join("main.tn");
        let new = scratch.path().join("moved.tn");
        std::fs::write(&old, "function Original(): void {}").unwrap();
        let olduri = Uri::from_file_path(&old).unwrap().to_string();
        let newuri = Uri::from_file_path(&new).unwrap().to_string();
        let root = Uri::from_file_path(scratch.path()).unwrap().to_string();
        let (mut service, mut socket) = LspService::build(Backend::new).finish();
        let drain = tokio::spawn(async move { while socket.next().await.is_some() {} });
        rpc(
            &mut service,
            "initialize",
            json!({"capabilities":{},"workspaceFolders":[{"uri":root,"name":"root"}]}),
        )
        .await
        .unwrap();
        notify(&mut service, "initialized", json!({})).await;
        notify(&mut service,"textDocument/didOpen",json!({"textDocument":{"uri":olduri,"languageId":"typednative","version":1,"text":"function Original(): void {}"}})).await;
        definition(
            &mut service,
            &olduri,
            "function Original(): void {}",
            "Original",
        )
        .await;
        std::fs::write(
            &old,
            "// external text has a much longer prefix\nfunction DiskOnly(): void {}",
        )
        .unwrap();
        if moved {
            std::fs::rename(&old, &new).unwrap();
            notify(
                &mut service,
                "workspace/didRenameFiles",
                json!({"files":[{"oldUri":olduri,"newUri":newuri}]}),
            )
            .await;
        }
        let uri = if moved { &newuri } else { &olduri };
        notify(&mut service,"textDocument/didChange",json!({"textDocument":{"uri":uri,"version":2},"contentChanges":[{"range":{"start":{"line":0,"character":9},"end":{"line":0,"character":17}},"text":"ClientNew"}]})).await;
        for _ in 0..300 {
            let symbols = rpc(
                &mut service,
                "textDocument/documentSymbol",
                json!({"textDocument":{"uri":uri}}),
            )
            .await
            .unwrap();
            if symbols[0]["name"] == "ClientNew" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let symbols = rpc(
            &mut service,
            "textDocument/documentSymbol",
            json!({"textDocument":{"uri":uri}}),
        )
        .await
        .unwrap();
        assert_eq!(symbols[0]["name"],"ClientNew","incremental offsets belong to the client version, including after a file move: {symbols}");
        drain.abort();
    }
}
