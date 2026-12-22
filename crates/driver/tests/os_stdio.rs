//! Phase 51 rev 21, section 2.11: the standard streams end to end - `ProcessContext.stdio` hands out
//! `Stdin`, `Stdout` and `Stderr`, reads end at `0`, and writes keep their order with `print`.
//!
//! The program is built once and run with real piped input, because the corpus runner gives
//! programs no standard input.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use test_support::scratch::Scratch;

const PROGRAM: &str = r#"import std.context;
import std.stdio;
import core.io;
import alloc.array;

function main(ctx: std.context.ProcessContext): void {
    let write input = ctx.stdio.stdin();
    let write output = ctx.stdio.stdout();
    let write errors = ctx.stdio.stderr();
    let write chunk = alloc.array.Array<u8>.with_capacity(4);
    let write i = 0;
    while (i < 4) {
        chunk.push(0);
        i = i + 1;
    }
    // Reads in chunks of at most four bytes until end of input; counts bytes and chunks.
    let write total = 0;
    let write reads = 0;
    let write sum: i64 = 0;
    while (true) {
        match (input.read_bytes(write chunk.slice_mut())) {
            Ok(n) => {
                if (n == 0) {
                    break;
                }
                reads = reads + 1;
                total = total + n;
                let view = chunk.slice();
                let write j = 0;
                while (j < n) {
                    sum = sum + view[j];
                    j = j + 1;
                }
            },
            Err(_) => {
                println("read-error");
                break;
            },
        }
    }
    println("first");
    let write line = alloc.array.Array<u8>.with_capacity(8);
    line.push(115);
    line.push(101);
    line.push(99);
    line.push(10);
    match (output.write_bytes(line.slice())) {
        Ok(n) => { println(n); },
        Err(_) => { println("write-error"); },
    }
    println("third");
    match (output.flush()) {
        Ok(_) => { println("flushed"); },
        Err(_) => { println("flush-error"); },
    }
    match (errors.write_bytes(line.slice())) {
        Ok(_) => {},
        Err(_) => { println("stderr-error"); },
    }
    println(total);
    println(sum);
    println(reads > 0);
}
"#;

fn build(scratch: &Path) -> PathBuf {
    let source = scratch.join("stdio_probe.tn");
    std::fs::write(&source, PROGRAM).unwrap();
    let exe = scratch.join(if cfg!(windows) {
        "stdio_probe.exe"
    } else {
        "stdio_probe"
    });
    let compiler = std::env::var_os("TN_TEST_TN")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    let out = Command::new(compiler)
        .current_dir(scratch)
        .arg("build")
        .arg("-o")
        .arg(&exe)
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    exe
}

fn run(exe: &Path, input: Option<&[u8]>) -> (String, String) {
    let mut child = Command::new(exe)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Some(bytes) = input {
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(bytes).unwrap();
        // Dropping the handle closes the pipe: that is the end of input.
    }
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{:?}", out.status);
    (
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        String::from_utf8_lossy(&out.stderr).replace("\r\n", "\n"),
    )
}

#[test]
fn piped_input_is_read_in_chunks_and_output_keeps_its_order() {
    let s = Scratch::new("os_stdio");
    let exe = build(s.path());
    // Eleven bytes: more than one four-byte chunk, no newline translation.
    let bytes = b"ab\ncd\r\nefgh\x01";
    let expected_sum: u32 = bytes.iter().map(|b| *b as u32).sum();
    let (out, err) = run(&exe, Some(bytes));
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(
        lines,
        [
            "first",
            "sec",
            "4",
            "third",
            "flushed",
            &bytes.len().to_string(),
            &expected_sum.to_string(),
            "true",
        ],
        "output written through `Stdout` and by `println` shares one stream\n{out}"
    );
    assert_eq!(err, "sec\n", "bytes written to `Stderr`");
}

#[test]
fn an_empty_or_closed_input_is_end_of_input() {
    let s = Scratch::new("os_stdio_empty");
    let exe = build(s.path());
    for input in [Some(&b""[..]), None] {
        let (out, _) = run(&exe, input);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[5], "0", "no bytes read\n{out}");
        assert_eq!(lines[7], "false", "not a single successful read\n{out}");
    }
}
