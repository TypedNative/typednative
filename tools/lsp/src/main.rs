//! `typednative-lsp`: the TypedNative language server (Phase 56).
//!
//! The command line carries the analysis defaults `typednative.server.args`
//! forwards: the semantic switches (`--strict-memory`, `--no-gc`,
//! `--partial-moves`) and the target selection (`--target-triple=...`,
//! `--target-cpu=...`, `--target-feature=...`). The editor's
//! `initializationOptions` and `workspace/didChangeConfiguration` override them
//! (Phase 56 rev 37).

use analysis::AnalysisOptions;
use tower_lsp_server::{LspService, Server};
use typednative_lsp::server::Backend;

#[tokio::main]
async fn main() {
    let options = match parse_args(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("typednative-lsp: {message}");
            std::process::exit(2);
        }
    };
    let stdin = tokio::io::stdin();
    let stdout = tokio::io::stdout();
    let (service, socket) =
        LspService::build(move |client| Backend::with_options(client, options.clone()))
            .custom_method("typednative/stdlibContent", Backend::stdlib_content)
            .custom_method("typednative/sourceContent", Backend::source_content)
            .custom_method("typednative/remoteWorkspace", Backend::remote_workspace)
            .custom_method("typednative/explain", Backend::explain_code)
            .custom_method(
                "typednative/diagnosticsInRange",
                Backend::diagnostics_in_range,
            )
            .custom_method("window/workDoneProgress/cancel", Backend::cancel_progress)
            .finish();
    Server::new(stdin, stdout, socket)
        .serve(typednative_lsp::protocol::DiagnosticRefreshService(service))
        .await;
}

/// Parses the server's arguments into analysis defaults. Every value option
/// accepts `--name=value`; the switches take no value.
fn parse_args(args: impl Iterator<Item = String>) -> Result<AnalysisOptions, String> {
    let mut options = AnalysisOptions::default();
    for arg in args {
        match arg.as_str() {
            "--strict-memory" => options.strict_memory = true,
            "--no-gc" => options.no_gc = true,
            "--partial-moves" => options.partial_moves = true,
            "--deny-unknown-attrs" => options.deny_unknown_attrs = true,
            "--deny-trusted" => options.deny_trusted = true,
            // The transport is always stdio; vscode-languageclient appends this flag.
            "--stdio" => {}
            "--help" | "-h" => {
                return Err(
                    "usage: typednative-lsp [--strict-memory] [--no-gc] [--partial-moves] \
                     [--deny-unknown-attrs] [--deny-trusted] [--trusted-budget=N] \
                     [--target-triple=TRIPLE] [--target-cpu=CPU] [--target-feature=NAME] \
                     [--native-simd-lanes=N]"
                        .to_string(),
                );
            }
            other => {
                if let Some(value) = other.strip_prefix("--trusted-budget=") {
                    options.trusted_budget = Some(
                        value
                            .parse()
                            .map_err(|_| format!("`{value}` is not a trusted budget"))?,
                    );
                } else if let Some(value) = other.strip_prefix("--target-triple=") {
                    options.target_triple = Some(value.to_string());
                } else if let Some(value) = other.strip_prefix("--target-cpu=") {
                    options.target_cpu = Some(value.to_string());
                } else if let Some(value) = other.strip_prefix("--target-feature=") {
                    let (name, enabled) = match value.strip_prefix('-') {
                        Some(name) => (name, false),
                        None => (value, true),
                    };
                    options.target_features.push((name.to_string(), enabled));
                } else if let Some(value) = other.strip_prefix("--native-simd-lanes=") {
                    options.native_simd_lanes = value
                        .parse()
                        .map_err(|_| format!("`{value}` is not a SIMD lane count"))?;
                } else {
                    return Err(format!("unknown argument `{other}`"));
                }
            }
        }
    }
    Ok(options)
}

#[cfg(test)]
mod tests {
    use super::parse_args;

    fn parse(args: &[&str]) -> Result<analysis::AnalysisOptions, String> {
        parse_args(args.iter().map(|arg| arg.to_string()))
    }

    #[test]
    fn the_semantic_switches_and_the_target_are_parsed() {
        let options = parse(&[
            "--strict-memory",
            "--no-gc",
            "--partial-moves",
            "--target-triple=x86_64-unknown-linux-gnu",
            "--target-cpu=native",
            "--target-feature=avx2",
            "--target-feature=-sse4.1",
            "--trusted-budget=4",
        ])
        .expect("parsed");
        assert!(options.strict_memory);
        assert!(options.no_gc);
        assert!(options.partial_moves);
        assert_eq!(
            options.target_triple.as_deref(),
            Some("x86_64-unknown-linux-gnu")
        );
        assert_eq!(options.target_cpu.as_deref(), Some("native"));
        assert_eq!(
            options.target_features,
            vec![("avx2".to_string(), true), ("sse4.1".to_string(), false)]
        );
        assert_eq!(options.trusted_budget, Some(4));
    }

    #[test]
    fn an_unknown_argument_is_refused() {
        assert!(parse(&["--stdio"]).is_ok());
        assert!(parse(&["--bogus"]).is_err());
        assert!(parse(&["--target-triple"]).is_err());
    }
}
