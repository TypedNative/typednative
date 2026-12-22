//! `--explain-parallel`: the static DAG report (Phase 47 increment J, design §55).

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

/// The `--explain-parallel` report for a fixture under `tests/parallel`.
fn dump_for(fixture: &str) -> String {
    let path = repo_root().join("tests").join("parallel").join(fixture);
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--explain-parallel")
        .arg(&path)
        .output()
        .expect("launch tn");
    let dump = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert!(out.status.success(), "{dump}");
    dump
}

/// The report for a program with both region forms: the counts, the maximum static
/// width, each node's owned places, and the `join;` phase edges. Asserted verbatim,
/// because the phase's acceptance test asks for a *stable* dump.
///
/// A `parallel for` region is *one* node - the loop (D.1) - whichever schedule the
/// lowering picked, so the report shows the source's node shape rather than one node
/// per statement the lowering produced.
///
/// The header names the region's function and index rather than a source location:
/// MIR keeps a region's form and its §5 request, not a span, so the location the
/// design's example shows needs span plumbing (recorded assumption, increment J).
#[test]
fn the_static_dag_report_renders_nodes_edges_width_and_dependencies() {
    let dump = dump_for("explain_parallel.tn");
    let expected = r#"parallel region 0 in main (parallel for)

nodes: 1
edges: 0
maximum static width: 1

N0
    read items

parallel region 1 in main (parallel)

nodes: 3
edges: 2
maximum static width: 2

N0
    read items
    write counters[0]

N1
    read items
    write counters[1]

N2
    read items
    write counters[0]
    depends: N0 (join;), N1 (join;)

"#;
    assert_eq!(dump, expected);
}

/// A pooled `parallel for` is one node too - the loop, of which the per-slot storage, the
/// dispatch, and the join fold are the lowering's expansion. Before this the report showed
/// one node per expanded statement (six for the second region here, and a spurious static
/// width), so the tool described the lowering rather than the source.
#[test]
fn a_pooled_parallel_for_region_is_one_node() {
    let dump = dump_for("parallel_for_index.tn");
    let expected = r#"parallel region 0 in main (parallel for)

nodes: 1
edges: 0
maximum static width: 1

N0
    write picked

parallel region 1 in main (parallel for)

nodes: 1
edges: 0
maximum static width: 1

N0

"#;
    assert_eq!(dump, expected);
}

/// The outlined body of a pooled `parallel for` is part of its node (A47-12): the node owns
/// the captured places the body reads (`src`) and writes (`picked`). Before this the outlined
/// body's accesses were not attributed to the region, so the node listed no places at all.
#[test]
fn a_pooled_body_owns_its_captured_places() {
    let dump = dump_for("explain_pooled_body.tn");
    let expected = r#"parallel region 0 in main (parallel for)

nodes: 1
edges: 0
maximum static width: 1

N0
    read src
    write picked

"#;
    assert_eq!(dump, expected);
}

/// Phase 47 H2b (step 1): plain locals are places. `y = x + 1` reads what `x = 5` wrote, so the
/// report shows the dependency (and the width drops accordingly); `z = 9` touches a local nobody
/// else uses and stays independent. The report said `edges: 0` for this region before.
#[test]
fn plain_local_dependencies_are_edges() {
    let dump = dump_for("explain_parallel_locals.tn");
    let expected = r#"parallel region 0 in main (parallel)

nodes: 3
edges: 1
maximum static width: 2

N0
    write x

N1
    read x
    write y
    depends: N0 (read after write: x)

N2
    write z

"#;
    assert_eq!(dump, expected);
}

/// Phase 47 H2b (limit 1): moving a non-`Copy` local orders the node after an earlier reader of
/// it; the same shape with a `Copy` scalar (the lowering spells a copy as a move) stays free.
#[test]
fn a_move_of_a_non_copy_local_is_an_edge_but_a_copy_is_not() {
    let dump = dump_for("explain_parallel_move.tn");
    let expected = r#"parallel region 0 in main (parallel)

nodes: 2
edges: 1
maximum static width: 1

N0
    read w
    write n

N1
    write w
    depends: N0 (write after read: w)

performance note[E4717]: the region is serialized by its dependencies (static width 1); critical chain: N0 -> N1

parallel region 1 in main (parallel)

nodes: 2
edges: 0
maximum static width: 2

N0
    read x
    write m

N1

"#;
    assert_eq!(dump, expected);
}

/// Phase 47 rev 69: each edge names its reason, and a region left at static width 1 carries the
/// E4717 note with its critical chain.
#[test]
fn every_edge_names_its_reason_and_a_serialized_region_is_noted() {
    let dump = dump_for("explain_parallel_reasons.tn");
    let expected = r#"parallel region 0 in main (parallel)

nodes: 3
edges: 2
maximum static width: 1

N0
    write a

N1
    read a
    write b
    depends: N0 (read after write: a)

N2
    read b
    write c
    depends: N1 (read after write: b)

performance note[E4717]: the region is serialized by its dependencies (static width 1); critical chain: N0 -> N1 -> N2

parallel region 1 in main (parallel)

nodes: 2
edges: 1
maximum static width: 1

N0
    write d

N1
    write d
    depends: N0 (write after write: d)

performance note[E4717]: the region is serialized by its dependencies (static width 1); critical chain: N0 -> N1

parallel region 2 in main (parallel)

nodes: 2
edges: 1
maximum static width: 1

N0
    write e

N1
    write f
    depends: N0 (join;)

performance note[E4717]: the region is serialized by its dependencies (static width 1); critical chain: N0 -> N1

parallel region 3 in main (parallel)

nodes: 2
edges: 1
maximum static width: 1

N0
    read tick

N1
    write e
    depends: N0 (N0 has opaque effects)

performance note[E4717]: the region is serialized by its dependencies (static width 1); critical chain: N0 -> N1

parallel region 4 in main (parallel)

nodes: 2
edges: 0
maximum static width: 2

N0
    read counter
    write counter

N1
    write g

"#;
    assert_eq!(dump, expected);
}

/// Phase 47 H2b (limit 2b): a call is ordered by the places its callee's summary names on the
/// call's own arguments, not by "touches some state": different arguments are independent, one
/// argument is a write dependence, and two disjoint fields of one struct stay independent.
#[test]
fn a_call_is_ordered_by_its_argument_places() {
    let dump = dump_for("explain_parallel_call_places.tn");
    let expected = r#"parallel region 0 in main (parallel)

nodes: 2
edges: 0
maximum static width: 2

N0
    read x
    write x

N1
    read y
    write y

parallel region 1 in main (parallel)

nodes: 2
edges: 1
maximum static width: 1

N0
    read z
    write z

N1
    read z
    write z
    depends: N0 (write after write: z)

performance note[E4717]: the region is serialized by its dependencies (static width 1); critical chain: N0 -> N1

parallel region 2 in main (parallel)

nodes: 2
edges: 0
maximum static width: 2

N0
    read p.a
    write p.a

N1
    write p.b

"#;
    assert_eq!(dump, expected);
}

/// Phase 47 rev 70: a nested region is named by the path of the node it sits in, at any depth,
/// and its header says where; the top-level regions around it print as before.
#[test]
fn a_nested_region_names_its_nodes_by_path() {
    let dump = dump_for("explain_parallel_nested.tn");
    let expected = r#"parallel region 0 in main (parallel)

nodes: 2
edges: 0
maximum static width: 2

N0
    write a

N1
    read c
    write b
    write c
    write d

parallel region 1 in main (parallel) inside region 0 N1

nodes: 2
edges: 0
maximum static width: 2

N1.N0
    write b

N1.N1
    read c
    write c
    write d

parallel region 2 in main (parallel) inside region 1 N1.N1

nodes: 2
edges: 1
maximum static width: 1

N1.N1.N0
    write c

N1.N1.N1
    read c
    write d
    depends: N1.N1.N0 (read after write: c)

performance note[E4717]: the region is serialized by its dependencies (static width 1); critical chain: N1.N1.N0 -> N1.N1.N1

parallel region 3 in main (parallel)

nodes: 1
edges: 0
maximum static width: 1

N0
    write e

"#;
    assert_eq!(dump, expected);
}
