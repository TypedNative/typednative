//! MIR-level assertions about the compiler-recognized markers.

use std::path::PathBuf;
use std::process::Command;

/// The workspace root, derived from this crate's manifest directory (`crates/driver`).
fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .expect("workspace root")
}

/// A06-05 (phase-06 §5.13/§9.5): the canonical MIR dump is **stable** — the same
/// program renders byte-identically across runs, with one `fn` header per body in
/// lowering order and one `bb` block header per block in CFG order.
///
/// The dump walks `mir.bodies`/`body.blocks` (both `Vec`s); `read_spans` is a
/// `HashMap`, so this test fails the moment any pass or the printer starts
/// iterating one for output.
#[test]
fn the_mir_dump_is_deterministic() {
    let dir = repo_root()
        .join("target")
        .join("tn_tests")
        .join("mir_dump_determinism");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("dump.tn");
    std::fs::write(
        &path,
        concat!(
            "struct Pair { a: i32, b: i32 }\n",
            "function sum(read p: Pair): i32 {\n",
            "    return p.a + p.b;\n",
            "}\n",
            "function twice(n: i32): i32 {\n",
            "    if (n > 0) { return n * 2; }\n",
            "    return 0;\n",
            "}\n",
            "function main(): void {\n",
            "    let p = Pair(1, 2);\n",
            "    print(sum(p));\n",
            "    print(twice(3));\n",
            "}\n",
        ),
    )
    .unwrap();
    let render = || {
        let out = Command::new(env!("CARGO_BIN_EXE_tn"))
            .arg("check")
            .arg("--emit-mir")
            .arg(&path)
            .output()
            .expect("launch tn");
        assert!(out.status.success(), "check failed");
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let first = render();
    let second = render();
    assert_eq!(first, second, "the MIR dump must be byte-identical");
    // One `fn` header per body, in source (lowering) order.
    let fns: Vec<&str> = first
        .lines()
        .filter(|line| line.starts_with("fn "))
        .collect();
    assert_eq!(fns.len(), 3, "{first}");
    assert!(fns[0].contains("sum"), "{first}");
    assert!(fns[1].contains("twice"), "{first}");
    assert!(fns[2].contains("main"), "{first}");
    // Blocks are numbered in CFG order, once each.
    assert!(first.contains("bb0:"), "{first}");
    assert!(first.contains("bb1:"), "{first}");
}

#[test]
fn a_cancellation_checkpoint_lowers_to_its_marker() {
    // Phase 47 §35.2: `cancellation.check()` is recognized by owning module path, the way
    // the `core.ops.Drop` protocol is, and it lowers to the MIR `CancelCheck` marker rather
    // than a call to the library declaration body: the marker is what makes the enclosing
    // body `CancellationObservable`, so a call would lose the whole point. Without the
    // recognition this program shows a call and no marker, which the count below
    // discriminates.
    let dir = repo_root()
        .join("target")
        .join("tn_tests")
        .join("cancelcheck_mir");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("cancel.tn");
    std::fs::write(
        &path,
        concat!(
            "import core.cancellation;\n",
            "function checkpoint(): void {\n",
            "    core.cancellation.check();\n",
            "}\n",
            "function main(): void {\n",
            "    checkpoint();\n",
            "    print(1);\n",
            "}\n",
        ),
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--emit-mir")
        .arg(&path)
        .output()
        .expect("launch tn");
    let mir = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{mir}");
    assert_eq!(
        mir.matches("CancelCheck").count(),
        1,
        "the checkpoint must lower to its marker:\n{mir}"
    );
}

/// A parsed MIR block: its statements in order and its (single) terminator.
struct MirBlock {
    stmts: Vec<String>,
    term: String,
}

/// Parses the `--emit-mir` text into one block list per function, in dump order.
fn parse_mir_functions(mir: &str) -> Vec<Vec<MirBlock>> {
    let mut functions: Vec<Vec<MirBlock>> = Vec::new();
    let mut blocks: Vec<MirBlock> = Vec::new();
    let mut current: Option<MirBlock> = None;
    for line in mir.lines() {
        if line.starts_with("fn ") {
            if let Some(block) = current.take() {
                blocks.push(block);
            }
            if !blocks.is_empty() {
                functions.push(std::mem::take(&mut blocks));
            }
            continue;
        }
        if line.starts_with("  bb") && line.ends_with(':') {
            if let Some(block) = current.take() {
                blocks.push(block);
            }
            current = Some(MirBlock {
                stmts: Vec::new(),
                term: String::new(),
            });
            continue;
        }
        if line.starts_with("    ") {
            if let Some(block) = current.as_mut() {
                let text = line.trim_start().to_string();
                let is_term = text.starts_with("goto ")
                    || text.starts_with("branch ")
                    || text.starts_with("return")
                    || text == "unreachable";
                if is_term {
                    block.term = text;
                } else {
                    block.stmts.push(text);
                }
            }
        }
    }
    if let Some(block) = current.take() {
        blocks.push(block);
    }
    if !blocks.is_empty() {
        functions.push(blocks);
    }
    functions
}

/// Verifies that a marker stack is balanced on every path: no `exit` without a live
/// `enter`, and every `return` sits at depth zero. This is the invariant an early
/// `return`/`break`/`continue` out of a `region {}` (Phase 21 §5.4) or a `parallel {}`
/// (Phase 47 §5/§6) used to break. `enter` is matched as a prefix so the marker's payload
/// (`ParallelEnter(iteration = …)`) is accepted.
fn marker_stack_is_balanced(
    functions: &[Vec<MirBlock>],
    enter: &str,
    exit: &str,
    label: &str,
) -> Result<(), String> {
    use std::collections::HashMap;
    for (fi, blocks) in functions.iter().enumerate() {
        let mut seen: HashMap<usize, i32> = HashMap::new();
        let mut work = vec![(0usize, 0i32)];
        while let Some((index, entry_depth)) = work.pop() {
            if let Some(&known) = seen.get(&index) {
                if known != entry_depth {
                    return Err(format!(
                        "fn {fi} bb{index} reached at {label} depth {known} and {entry_depth}"
                    ));
                }
                continue;
            }
            seen.insert(index, entry_depth);
            let mut depth = entry_depth;
            for stmt in &blocks[index].stmts {
                if stmt.starts_with(enter) {
                    depth += 1;
                } else if stmt == exit {
                    depth -= 1;
                    if depth < 0 {
                        return Err(format!("fn {fi} bb{index}: {exit} without a {label}"));
                    }
                }
            }
            let term = &blocks[index].term;
            if term.starts_with("return") {
                if depth != 0 {
                    return Err(format!(
                        "fn {fi} bb{index}: return with {depth} {label}(s) still open"
                    ));
                }
            } else if let Some(target) = term.strip_prefix("goto bb") {
                work.push((target.parse().unwrap(), depth));
            } else if let Some(rest) = term.strip_prefix("branch ") {
                let parts: Vec<&str> = rest.split(',').collect();
                let then = parts[parts.len() - 2].trim().strip_prefix("bb").unwrap();
                let els = parts[parts.len() - 1].trim().strip_prefix("bb").unwrap();
                work.push((then.parse().unwrap(), depth));
                work.push((els.parse().unwrap(), depth));
            }
        }
    }
    Ok(())
}

#[test]
fn early_exits_inside_a_region_close_it_on_every_path() {
    // RC-06 / A21-01: a `return`/`break`/`continue` out of a `region {}` used to skip
    // `RegionExit`, leaving the region on the runtime stack (an arena leak, and a later
    // pop taking the wrong region). The MIR is the only place the defect shows, so the
    // test checks the region stack is balanced on every path.
    let dir = repo_root()
        .join("target")
        .join("tn_tests")
        .join("region_early_exit_mir");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("region_early_exit.tn");
    std::fs::write(
        &path,
        concat!(
            // A conditional return leaves a separate block; that block must close the region.
            "function early_return(c: bool): i32 {\n",
            "    region {\n",
            "        let s = `abc`;\n",
            "        if (c) { return 1; }\n",
            "        print(s);\n",
            "    }\n",
            "    return 0;\n",
            "}\n",
            // A `break` that leaves the loop from inside the region crosses the region.
            "function early_break(): i32 {\n",
            "    let i = 0;\n",
            "    while (i < 3) {\n",
            "        region {\n",
            "            i = i + 1;\n",
            "            break;\n",
            "        }\n",
            "    }\n",
            "    return i;\n",
            "}\n",
            // A `continue` that crosses the region, and a region whose body ends on the
            // early exit (the exit must not be emitted twice).
            "function early_continue(): i32 {\n",
            "    let i = 0;\n",
            "    while (i < 3) {\n",
            "        region {\n",
            "            i = i + 1;\n",
            "            continue;\n",
            "        }\n",
            "    }\n",
            "    return i;\n",
            "}\n",
            // Nested regions left by one return: inner first, then outer.
            "function nested_return(): i32 {\n",
            "    region {\n",
            "        let a = `a`;\n",
            "        region {\n",
            "            let b = `b`;\n",
            "            if (true) { return 7; }\n",
            "            print(b);\n",
            "        }\n",
            "        print(a);\n",
            "    }\n",
            "    return 0;\n",
            "}\n",
            "function main(): i32 {\n",
            "    return early_return(false) + early_break() + early_continue() + nested_return();\n",
            "}\n",
        ),
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--emit-mir")
        .arg(&path)
        .output()
        .expect("launch tn");
    let mir = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{mir}");
    assert!(
        mir.contains("RegionEnter") && mir.contains("RegionExit"),
        "the fixture must contain regions:\n{mir}"
    );
    let functions = parse_mir_functions(&mir);
    marker_stack_is_balanced(&functions, "RegionEnter", "RegionExit", "region")
        .unwrap_or_else(|e| panic!("{e}\n{mir}"));
}

#[test]
fn early_exits_inside_a_parallel_region_close_it_on_every_path() {
    // RC-06 / A47-11: a `return`/`break`/`continue` out of a `parallel {}` used to skip
    // `ParallelExit`, leaving the runtime frame (`tn_parallel_region_enter`) on the stack.
    // The MIR is the only place the defect shows, so the test checks the parallel-region
    // stack is balanced on every path.
    let dir = repo_root()
        .join("target")
        .join("tn_tests")
        .join("parallel_early_exit_mir");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("parallel_early_exit.tn");
    std::fs::write(
        &path,
        concat!(
            // A conditional return leaves a separate block; that block must close the region.
            "function early_return(c: bool): i32 {\n",
            "    parallel {\n",
            "        if (c) { return 1; }\n",
            "    }\n",
            "    return 0;\n",
            "}\n",
            // A `break` that leaves the loop from inside the region crosses the region.
            "function early_break(): i32 {\n",
            "    let i = 0;\n",
            "    while (i < 3) {\n",
            "        parallel {\n",
            "            i = i + 1;\n",
            "            if (i == 1) { break; }\n",
            "        }\n",
            "    }\n",
            "    return i;\n",
            "}\n",
            // A `continue` that crosses the region, and a region whose body ends on the
            // early exit (the exit must not be emitted twice).
            "function early_continue(): i32 {\n",
            "    let i = 0;\n",
            "    while (i < 3) {\n",
            "        parallel {\n",
            "            i = i + 1;\n",
            "            if (i == 1) { continue; }\n",
            "        }\n",
            "    }\n",
            "    return i;\n",
            "}\n",
            // Nested regions left by one return: inner first, then outer.
            "function nested_return(): i32 {\n",
            "    parallel {\n",
            "        parallel {\n",
            "            if (true) { return 7; }\n",
            "        }\n",
            "    }\n",
            "    return 0;\n",
            "}\n",
            "function main(): i32 {\n",
            "    return early_return(false) + early_break() + early_continue() + nested_return();\n",
            "}\n",
        ),
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--emit-mir")
        .arg(&path)
        .output()
        .expect("launch tn");
    let mir = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{mir}");
    assert!(
        mir.contains("ParallelEnter") && mir.contains("ParallelExit"),
        "the fixture must contain parallel regions:\n{mir}"
    );
    let functions = parse_mir_functions(&mir);
    marker_stack_is_balanced(
        &functions,
        "ParallelEnter",
        "ParallelExit",
        "parallel region",
    )
    .unwrap_or_else(|e| panic!("{e}\n{mir}"));
}
