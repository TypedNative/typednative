//! Manual F0b latency probe.
//!
//! Generates the synthetic package shape the Design measured (10k lines, 2k
//! functions), then times the front end and the full analysis. Run with:
//!
//! ```text
//! cargo run -p analysis --example latency --release
//! ```
//!
//! It is a measurement aid, not a gate: the targets in the Design are goals,
//! not guarantees, and real code (generics, collections) is slower.

use std::path::PathBuf;
use std::time::Instant;

use analysis::{AnalysisOptions, Overlay, Project};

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
        .join(format!("analysis-latency-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("create the latency directory");
    let path: PathBuf = directory.join("bench.tn");
    std::fs::write(&path, &text).expect("write the benchmark source");

    let project = Project::new(&path, AnalysisOptions::default());
    let overlay = Overlay::default();
    let mut frontend_ms = Vec::new();
    let mut full_ms = Vec::new();
    for _ in 0..3 {
        let start = Instant::now();
        let frontend = project.analyze_frontend(&overlay);
        frontend_ms.push(start.elapsed().as_secs_f64() * 1000.0);
        if !frontend.diagnostics.is_empty() {
            eprintln!(
                "benchmark source has {} diagnostic(s); first: {}",
                frontend.diagnostics.len(),
                frontend.diagnostics[0].message
            );
            break;
        }
        let start = Instant::now();
        let semantic = project.analyze(&overlay).expect("analysis");
        full_ms.push(start.elapsed().as_secs_f64() * 1000.0);
        if semantic.has_errors() {
            eprintln!("benchmark source has semantic errors");
            break;
        }
    }
    let best = |values: &[f64]| values.iter().copied().fold(f64::INFINITY, f64::min);
    println!("source: {lines} lines, {functions} functions");
    if !frontend_ms.is_empty() {
        println!("front end: {:.1} ms (best)", best(&frontend_ms));
    }
    if !full_ms.is_empty() {
        println!("full analysis: {:.1} ms (best)", best(&full_ms));
    }
    println!("source path: {}", path.display());
}
