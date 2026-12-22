//! End-to-end stdio smoke for the real binary (Phase 56 section 4.1).

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

use serde_json::{json, Value};
use test_support::scratch::Scratch;
use tower_lsp_server::lsp_types::Uri as Url;
use tower_lsp_server::UriExt;

fn write(path: &std::path::Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

fn send(stdin: &mut std::process::ChildStdin, value: Value) {
    let text = value.to_string();
    write!(stdin, "Content-Length: {}\r\n\r\n{}", text.len(), text).unwrap();
    stdin.flush().unwrap();
}

fn reader(stream: std::process::ChildStdout) -> Receiver<Value> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stream);
        loop {
            let mut header = String::new();
            if reader.read_line(&mut header).is_err() || header.is_empty() {
                break;
            }
            let Some(length) = header
                .trim()
                .strip_prefix("Content-Length: ")
                .and_then(|length| length.parse::<usize>().ok())
            else {
                continue;
            };
            let mut blank = String::new();
            let _ = reader.read_line(&mut blank);
            let mut body = vec![0; length];
            if reader.read_exact(&mut body).is_err() {
                break;
            }
            let Ok(value) = serde_json::from_slice::<Value>(&body) else {
                break;
            };
            if tx.send(value).is_err() {
                break;
            }
        }
    });
    rx
}

fn next(receiver: &Receiver<Value>) -> Value {
    receiver
        .recv_timeout(Duration::from_secs(30))
        .expect("the server answered within 30s")
}

fn stop(mut child: Child, mut stdin: std::process::ChildStdin) {
    send(
        &mut stdin,
        json!({ "jsonrpc": "2.0", "id": 99, "method": "shutdown" }),
    );
    send(&mut stdin, json!({ "jsonrpc": "2.0", "method": "exit" }));
    drop(stdin);
    let _ = child.wait();
}

#[test]
fn the_binary_speaks_lsp_over_stdio() {
    let scratch = Scratch::new("lsp-stdio");
    let root = scratch.path().join("main.tn");
    let text = "function main(): void { let value: i32 = true; }\n";
    write(&root, text);

    let mut child = Command::new(env!("CARGO_BIN_EXE_typednative-lsp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("start typednative-lsp");
    let mut stdin = child.stdin.take().unwrap();
    let messages = reader(child.stdout.take().unwrap());

    let uri = Url::from_file_path(&root).expect("file uri").to_string();
    send(
        &mut stdin,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "processId": null, "rootUri": uri, "capabilities": {} }
        }),
    );
    loop {
        let message = next(&messages);
        if message["id"] == 1 {
            assert_eq!(message["result"]["capabilities"]["hoverProvider"], true);
            break;
        }
    }
    send(
        &mut stdin,
        json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": {
                    "uri": uri,
                    "languageId": "typednative",
                    "version": 1,
                    "text": text
                }
            }
        }),
    );
    loop {
        let message = next(&messages);
        if message["method"] != "textDocument/publishDiagnostics" {
            continue;
        }
        let diagnostics = message["params"]["diagnostics"]
            .as_array()
            .expect("diagnostics array");
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic["code"] == "E0301"),
            "{diagnostics:?}"
        );
        break;
    }
    stop(child, stdin);
}

#[test]
fn the_binary_reports_progress_for_the_analysis_stages() {
    let scratch = Scratch::new("lsp-stdio-progress");
    let root = scratch.path().join("main.tn");
    let text = "function main(): void { print(1); }\n";
    write(&root, text);
    let mut child = Command::new(env!("CARGO_BIN_EXE_typednative-lsp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("start typednative-lsp");
    let mut stdin = child.stdin.take().unwrap();
    let messages = reader(child.stdout.take().unwrap());
    let uri = Url::from_file_path(&root).expect("file uri").to_string();
    send(
        &mut stdin,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "processId": null,
                "rootUri": uri,
                "capabilities": { "window": { "workDoneProgress": true } }
            }
        }),
    );
    loop {
        let message = next(&messages);
        if message["id"] == 1 {
            break;
        }
    }
    send(
        &mut stdin,
        json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} }),
    );
    let create = loop {
        let message = next(&messages);
        if message["method"] == "window/workDoneProgress/create" {
            break message;
        }
    };
    send(
        &mut stdin,
        json!({ "jsonrpc": "2.0", "id": create["id"], "result": null }),
    );
    send(
        &mut stdin,
        json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": { "textDocument": {
                "uri": uri, "languageId": "typednative", "version": 1, "text": text
            }}
        }),
    );
    let mut began = false;
    let mut reported = false;
    let mut ended = false;
    while !ended {
        let message = next(&messages);
        if message["method"] != "$/progress" {
            continue;
        }
        let kind = &message["params"]["value"]["kind"];
        let message_text = message["params"]["value"]["message"].as_str().unwrap_or("");
        match kind.as_str() {
            Some("begin") => began = message_text == "front end",
            Some("report") => reported = message_text == "semantic analysis",
            Some("end") => ended = true,
            _ => {}
        }
        assert_eq!(message["params"]["token"], "typednative/analysis");
    }
    assert!(began && reported && ended);
    stop(child, stdin);
}

#[test]
fn a_progress_cancel_abandons_the_analysis_and_the_server_recovers() {
    let scratch = Scratch::new("lsp-stdio-analysis-cancel");
    let root = scratch.path().join("main.tn");
    let text = "function main(): void { print(1); }\n";
    write(&root, text);
    let mut child = Command::new(env!("CARGO_BIN_EXE_typednative-lsp"))
        .env("TN_LSP_TEST_ANALYSIS_PAUSE_MS", "400")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("start typednative-lsp");
    let mut stdin = child.stdin.take().unwrap();
    let messages = reader(child.stdout.take().unwrap());
    let uri = Url::from_file_path(&root).expect("file uri").to_string();
    send(
        &mut stdin,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "processId": null,
                "rootUri": null,
                "capabilities": { "window": { "workDoneProgress": true } }
            }
        }),
    );
    loop {
        if next(&messages)["id"] == 1 {
            break;
        }
    }
    send(
        &mut stdin,
        json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} }),
    );
    let create = loop {
        let message = next(&messages);
        if message["method"] == "window/workDoneProgress/create" {
            break message;
        }
    };
    send(
        &mut stdin,
        json!({ "jsonrpc": "2.0", "id": create["id"], "result": null }),
    );
    send(
        &mut stdin,
        json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": { "textDocument": {
                "uri": uri, "languageId": "typednative", "version": 1, "text": text
            }}
        }),
    );
    // didOpen owns the sole generation; do not race it with an initial root analysis.
    let mut published = false;
    loop {
        let message = next(&messages);
        if message["method"] == "textDocument/publishDiagnostics" {
            published = true;
            continue;
        }
        if message["method"] != "$/progress" {
            continue;
        }
        if message["params"]["value"]["kind"] == "begin" {
            break;
        }
    }
    send(
        &mut stdin,
        json!({
            "jsonrpc": "2.0",
            "method": "window/workDoneProgress/cancel",
            "params": { "token": "typednative/analysis" }
        }),
    );
    let mut ended = false;
    while !ended {
        let message = next(&messages);
        if message["method"] == "textDocument/publishDiagnostics" {
            published = true;
            continue;
        }
        if message["method"] != "$/progress" {
            continue;
        }
        if message["params"]["value"]["kind"] == "end" {
            assert_eq!(
                message["params"]["value"]["message"], "analysis cancelled",
                "{message}"
            );
            ended = true;
        }
    }
    assert!(
        !published,
        "a cancelled generation publishes no diagnostics"
    );

    // The server survives the cancellation: the next analysis publishes the
    // type error instead of staying on the abandoned generation.
    send(
        &mut stdin,
        json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": uri, "version": 2 },
                "contentChanges": [{ "text": "function main(): void { let value: i32 = true; }\n" }]
            }
        }),
    );
    loop {
        let message = next(&messages);
        if message["method"] != "textDocument/publishDiagnostics" {
            continue;
        }
        let diagnostics = message["params"]["diagnostics"].as_array().unwrap();
        if diagnostics
            .iter()
            .any(|diagnostic| diagnostic["code"] == "E0301")
        {
            break;
        }
    }
    stop(child, stdin);
}

#[test]
fn a_cancelled_request_is_request_cancelled() {
    let scratch = Scratch::new("lsp-stdio-cancel");
    let root = scratch.path().join("main.tn");
    let text = "function main(): void { let value: i32 = true; }\n";
    write(&root, text);
    let mut child = Command::new(env!("CARGO_BIN_EXE_typednative-lsp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("start typednative-lsp");
    let mut stdin = child.stdin.take().unwrap();
    let messages = reader(child.stdout.take().unwrap());
    let uri = Url::from_file_path(&root).expect("file uri").to_string();
    send(
        &mut stdin,
        json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "processId": null, "rootUri": uri, "capabilities": {} }
        }),
    );
    loop {
        if next(&messages)["id"] == 1 {
            break;
        }
    }
    send(
        &mut stdin,
        json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": { "textDocument": {
                "uri": uri, "languageId": "typednative", "version": 1, "text": text
            }}
        }),
    );
    loop {
        let message = next(&messages);
        if message["method"] == "textDocument/publishDiagnostics" {
            break;
        }
    }
    let big: String = (0..3000)
        .map(|index| format!("struct P{index} {{ x: i32 }}\n"))
        .collect();
    send(
        &mut stdin,
        json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": uri, "version": 2 },
                "contentChanges": [{ "text": big }]
            }
        }),
    );
    send(
        &mut stdin,
        json!({
            "jsonrpc": "2.0", "id": 50, "method": "textDocument/hover",
            "params": {
                "textDocument": { "uri": uri },
                "position": { "line": 0, "character": 0 }
            }
        }),
    );
    std::thread::sleep(Duration::from_millis(20));
    send(
        &mut stdin,
        json!({
            "jsonrpc": "2.0", "method": "$/cancelRequest", "params": { "id": 50 }
        }),
    );
    loop {
        let message = next(&messages);
        if message["id"] != 50 {
            continue;
        }
        assert_eq!(message["error"]["code"], -32800, "{message}");
        break;
    }
    stop(child, stdin);
}

#[test]
fn cancelling_one_project_survives_another_project_starting() {
    let scratch = Scratch::new("lsp-cancel-project-isolation");
    let a = scratch.path().join("a");
    let b = scratch.path().join("b");
    for directory in [&a, &b] {
        std::fs::create_dir_all(directory).unwrap();
        write(
            &directory.join("main.tn"),
            "function main(): void { let n: i32 = true; }\n",
        );
    }
    let a_uri = Url::from_file_path(a.join("main.tn")).unwrap().to_string();
    let b_uri = Url::from_file_path(b.join("main.tn")).unwrap().to_string();
    let mut child = Command::new(env!("CARGO_BIN_EXE_typednative-lsp"))
        .env("TN_LSP_TEST_ANALYSIS_PAUSE_MS", "1000")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("start typednative-lsp");
    let mut stdin = child.stdin.take().unwrap();
    let messages = reader(child.stdout.take().unwrap());
    send(
        &mut stdin,
        json!({"jsonrpc":"2.0", "id":1, "method":"initialize", "params":{
            "processId":null, "rootUri":Url::from_file_path(&a).unwrap(),
            "workspaceFolders":[{"uri":Url::from_file_path(&a).unwrap(), "name":"a"}],
            "capabilities":{"window":{"workDoneProgress":true}}
        }}),
    );
    while next(&messages)["id"] != 1 {}
    send(
        &mut stdin,
        json!({"jsonrpc":"2.0", "method":"initialized", "params":{}}),
    );
    loop {
        let message = next(&messages);
        if message["method"] == "window/workDoneProgress/create" {
            send(
                &mut stdin,
                json!({"jsonrpc":"2.0", "id":message["id"], "result":null}),
            );
        }
        if message["method"] == "$/progress" && message["params"]["value"]["kind"] == "begin" {
            break;
        }
    }
    send(
        &mut stdin,
        json!({"jsonrpc":"2.0", "method":"window/workDoneProgress/cancel", "params":{"token":"typednative/analysis"}}),
    );
    // The second worker starts after the first one's cancellation was requested.
    send(
        &mut stdin,
        json!({"jsonrpc":"2.0", "method":"workspace/didChangeWorkspaceFolders", "params":{
            "event":{"removed":[], "added":[{"uri":Url::from_file_path(&b).unwrap(), "name":"b"}]}
        }}),
    );
    let mut cancelled = false;
    let mut b_published = false;
    let mut a_published = false;
    while !cancelled || !b_published {
        let message = next(&messages);
        if message["method"] == "textDocument/publishDiagnostics" {
            let uri = message["params"]["uri"].as_str().unwrap();
            a_published |= uri == a_uri;
            b_published |= uri == b_uri;
            if a_published {
                break;
            }
        }
        if message["method"] == "$/progress"
            && message["params"]["value"]["message"] == "analysis cancelled"
        {
            cancelled = true;
        }
    }
    stop(child, stdin);
    assert!(
        !a_published,
        "starting B must not clear A's pending cancellation"
    );
    assert!(cancelled, "A's progress must finish as cancelled");
    assert!(b_published, "cancelling A must not cancel B");
}

#[test]
fn progress_cancel_targets_the_running_owner_when_a_new_generation_is_queued() {
    let scratch = Scratch::new("lsp-progress-running-owner");
    let path = scratch.path().join("main.tn");
    let first = "function main(): void { print(1); }\n";
    write(&path, first);
    let mut child = Command::new(env!("CARGO_BIN_EXE_typednative-lsp"))
        .env("TN_LSP_TEST_ANALYSIS_PAUSE_MS", "1000")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let messages = reader(child.stdout.take().unwrap());
    let uri = Url::from_file_path(&path).unwrap().to_string();
    send(
        &mut stdin,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "processId":null,"rootUri":null,"capabilities":{"window":{"workDoneProgress":true}}}}),
    );
    while next(&messages)["id"] != 1 {}
    send(
        &mut stdin,
        json!({"jsonrpc":"2.0","method":"initialized","params":{}}),
    );
    loop {
        let message = next(&messages);
        if message["method"] == "window/workDoneProgress/create" {
            send(
                &mut stdin,
                json!({"jsonrpc":"2.0","id":message["id"],"result":null}),
            );
            break;
        }
    }
    send(
        &mut stdin,
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{
        "textDocument":{"uri":uri,"languageId":"typednative","version":1,"text":first}}}),
    );
    loop {
        let message = next(&messages);
        if message["method"] == "$/progress" && message["params"]["value"]["kind"] == "begin" {
            break;
        }
    }
    send(
        &mut stdin,
        json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{
        "textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":"function main(): void { let successor: i32 = true; }\n"}]}}),
    );
    send(
        &mut stdin,
        json!({"jsonrpc":"2.0","method":"window/workDoneProgress/cancel","params":{"token":"typednative/analysis"}}),
    );
    let mut cancelled_owner = false;
    loop {
        let message = next(&messages);
        cancelled_owner |= message["method"] == "$/progress"
            && message["params"]["value"]["message"] == "analysis cancelled";
        if message["method"] == "textDocument/publishDiagnostics"
            && message["params"]["diagnostics"]
                .as_array()
                .is_some_and(|items| items.iter().any(|item| item["code"] == "E0301"))
        {
            break;
        }
    }
    stop(child, stdin);
    assert!(cancelled_owner, "the visible running generation was cancelled while its queued successor still produced diagnostics");
}

#[test]
fn registered_remote_root_never_loads_host_sentinel_before_first_snapshot() {
    use std::hash::{Hash, Hasher};
    let scratch = Scratch::new("lsp-remote-host-boundary");
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    "memfs://host-boundary".hash(&mut hash);
    let backing = scratch
        .path()
        .join("typednative-virtual")
        .join(format!("provider_{:016x}", hash.finish()))
        .join("tree/project");
    std::fs::create_dir_all(&backing).unwrap();
    write(
        &backing.join("host_fixture.tn"),
        "export function answer(): i32 { return 811; }",
    );
    let mut child = Command::new(env!("CARGO_BIN_EXE_typednative-lsp"))
        .env("TEMP", scratch.path())
        .env("TMP", scratch.path())
        .env("TMPDIR", scratch.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let messages = reader(child.stdout.take().unwrap());
    let root = "memfs://host-boundary/project";
    let uri = format!("{root}/main.tn");
    send(
        &mut stdin,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{},"workspaceFolders":[{"uri":root,"name":"root"}]}}),
    );
    while next(&messages)["id"] != 1 {}
    send(
        &mut stdin,
        json!({"jsonrpc":"2.0","method":"initialized","params":{}}),
    );
    send(
        &mut stdin,
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"languageId":"typednative","version":1,"text":"import host_fixture; function main(): i32 { return host_fixture.answer(); }"}}}),
    );
    loop {
        let message = next(&messages);
        if message["method"] == "textDocument/publishDiagnostics" && message["params"]["uri"] == uri
        {
            assert!(
                message["params"]["diagnostics"]
                    .to_string()
                    .contains("E4301"),
                "host sentinel must be absent from the remote snapshot: {message}"
            );
            break;
        }
    }
    stop(child, stdin);
}
