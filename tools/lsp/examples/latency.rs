//! Manual F1 latency probe.
//!
//! Generates the same synthetic 2k-function source as the F0b analysis probe,
//! then times the LSP session's front end and full analysis. Run with:
//!
//! ```text
//! cargo run -p typednative-lsp --example latency --release
//! ```

use std::path::PathBuf;
use std::time::Instant;

use analysis::{AnalysisOptions, Overlay};
use typednative_lsp::session::Session;

fn source(functions: usize) -> String {
    let mut text = String::with_capacity(functions * 90);
    for index in 0..functions {
        text.push_str(&format!(
            "function f{index}(read a: i32): i32 {{\n    let b = a + 1;\n    let c = b * 2;\n    if (c > 10) {{ return c; }}\n    return c + 1;\n}}\n"
        ));
    }
    text.push_str("function main(): void { print(f0(1)); }\n");
    text
}

fn main() {
    let functions: usize = std::env::args()
        .nth(1)
        .and_then(|argument| argument.parse().ok())
        .unwrap_or(2000);
    let text = source(functions);
    let lines = text.lines().count();
    let directory = std::env::temp_dir()
        .join("opencode")
        .join(format!("lsp-latency-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("create the latency directory");
    let path: PathBuf = directory.join("bench.tn");
    std::fs::write(&path, &text).expect("write the benchmark source");

    let mut frontend_ms = Vec::new();
    let mut full_ms = Vec::new();
    for _ in 0..3 {
        let mut session = Session::new(AnalysisOptions::default());
        session.set_input(&path);
        let start = Instant::now();
        let diagnostics = session
            .analyze_frontend(1, &Overlay::default())
            .expect("front end");
        frontend_ms.push(start.elapsed().as_secs_f64() * 1000.0);
        if !diagnostics.is_empty() {
            eprintln!(
                "benchmark source has {} diagnostic(s); first: {}",
                diagnostics.values().flatten().count(),
                diagnostics
                    .values()
                    .flatten()
                    .next()
                    .map(|diagnostic| diagnostic.message.clone())
                    .unwrap_or_default()
            );
            break;
        }
        let start = Instant::now();
        let semantic = session.analyze_semantics(1).expect("semantics");
        full_ms.push(start.elapsed().as_secs_f64() * 1000.0);
        if !semantic.is_empty() {
            eprintln!("benchmark source has semantic diagnostics");
            break;
        }
    }
    let best = |values: &[f64]| values.iter().copied().fold(f64::INFINITY, f64::min);
    println!("source: {lines} lines, {functions} functions");
    if !frontend_ms.is_empty() {
        println!("LSP front end: {:.1} ms (best)", best(&frontend_ms));
    }
    if !full_ms.is_empty() {
        println!("LSP full analysis: {:.1} ms (best)", best(&full_ms));
    }
    println!("source path: {}", path.display());
}
