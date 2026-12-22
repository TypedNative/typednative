//! Sequential build server with stdio and local automatic modes.
#[path = "auto.rs"]
pub(crate) mod auto;
use analysis::{AnalysisPanic, BuildCache, Overlay, Project, Semantic};
use std::cell::RefCell;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Default)]
struct Worker {
    root: PathBuf,
    cache: BuildCache,
    llvm: codegen_llvm::EmissionCache,
    ready: bool,
}

thread_local! {
    static WORKER: RefCell<Option<Worker>> = const { RefCell::new(None) };
}

pub(crate) fn begin_request() {
    WORKER.with(|slot| {
        if let Some(worker) = slot.borrow_mut().as_mut() {
            worker.ready = false;
        }
    });
}

pub(crate) fn emit(
    mir: &mir::Mir,
    inputs: &codegen_llvm::BackendInputs,
) -> codegen_llvm::LlvmResult {
    WORKER.with(|slot| {
        let mut worker = slot.borrow_mut();
        if let Some(w) = worker.as_mut().filter(|w| w.ready) {
            w.ready = false;
            if std::env::var("TN_LLVM_CACHE").as_deref() != Ok("0") {
                return codegen_llvm::emit_incremental(mir, inputs, &mut w.llvm);
            }
        }
        codegen_llvm::emit_executable(mir, inputs)
    })
}

pub(crate) fn analyze(project: Project, overlay: &Overlay) -> Result<Arc<Semantic>, AnalysisPanic> {
    WORKER.with(|slot| {
        let mut worker = slot.borrow_mut();
        let Some(state) = worker.as_mut() else {
            return project.analyze(overlay).map(Arc::new);
        };
        if state.root != project.input() {
            state.root = project.input().to_owned();
            state.cache = BuildCache::default();
        }
        let before = state.cache.body_hits;
        let result = state
            .cache
            .analyze(project.input(), project.options().clone(), overlay);
        if std::env::var("TN_INCR_LOG").as_deref() == Ok("1") {
            eprintln!(
                "reuse bodies={} checks={}",
                state.cache.body_hits - before,
                state.cache.analysis_hits()
            );
        }
        state.ready = result.as_ref().is_ok_and(|s| !s.has_errors());
        state.llvm.retain_replayed(&state.cache.replayed);
        if !state.ready {
            state.llvm = Default::default();
        }
        if result.is_err() {
            state.cache = BuildCache::default();
        }
        result
    })
}

fn words(line: &str) -> Result<Vec<String>, &'static str> {
    let mut args = Vec::new();
    let mut quoted = false;
    let mut arg = String::new();
    let mut started = false;
    for ch in line.chars() {
        if ch == '"' {
            quoted = !quoted;
            started = true;
        } else if !quoted && ch.is_whitespace() {
            if started {
                args.push(std::mem::take(&mut arg));
                started = false;
            }
        } else {
            arg.push(ch);
            started = true;
        }
    }
    if quoted {
        return Err("unclosed double quote");
    }
    if started {
        args.push(arg);
    }
    Ok(args)
}

const HELP:&str="tn daemon [--stdio]\nOne command per line: build FILE [OPTIONS], check FILE [OPTIONS], stats, clear, quit.\nUse double quotes for paths with spaces. Backslashes are literal.\nReplies on stdout: ready, then done <exit-code> after each request. Diagnostics use stderr.";

fn serve() -> io::Result<()> {
    WORKER.with(|slot| *slot.borrow_mut() = Some(Worker::default()));
    writeln!(io::stdout(), "ready")?;
    io::stdout().flush()?;
    for line in io::stdin().lock().lines() {
        let line = line?;
        let args = words(&line);
        let mut stop = false;
        let status = match args.as_deref() {
            Ok([]) => continue,
            Ok([cmd]) if cmd == "quit" => {
                stop = true;
                0
            }
            Ok([cmd]) if cmd == "clear" => {
                WORKER.with(|slot| *slot.borrow_mut() = Some(Worker::default()));
                0
            }
            Ok([cmd]) if cmd == "stats" => {
                WORKER.with(|slot| {
                    let worker = slot.borrow();
                    let state = worker.as_ref().expect("active daemon");
                    let cache = &state.cache;
                    let (p, t) = cache.stats();
                    let (loans, references, effects) = cache.phase_hits();
                    println!("parse_hits={} parse_misses={} sources={} type_hits={} type_misses={} incremental={} body_hits={} analysis_hits={} loan_hits={loans} reference_hits={references} effect_hits={effects} llvm_hits={} semantic_hits={}",
                        p.hits, p.misses, p.sources, t.hits, t.misses, t.incremental, cache.body_hits,cache.analysis_hits(),state.llvm.hits,cache.semantic_hits);
                });
                0
            }
            Ok(request @ [cmd, ..]) if cmd == "check" || cmd == "build" => crate::run(request),
            Ok(_) => {
                eprintln!("{HELP}");
                2
            }
            Err(error) => {
                eprintln!("tn daemon: {error}");
                2
            }
        };
        writeln!(io::stdout(), "done {status}")?;
        io::stdout().flush()?;
        if stop {
            break;
        }
    }
    Ok(())
}

pub(crate) fn run(args: &[String]) -> u8 {
    match args {
        [flag, id, rest @ ..] if flag == "--worker" => {
            return match auto::worker(id, rest) {
                Ok(()) => 0,
                Err(_) => 1,
            }
        }
        [] => {}
        [arg] if arg == "--stdio" => {}
        [arg] if arg == "--help" || arg == "-h" => {
            println!("{HELP}");
            return 0;
        }
        _ => {
            eprintln!("{HELP}");
            return 2;
        }
    }
    match serve() {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("tn daemon: {e}");
            1
        }
    }
}
