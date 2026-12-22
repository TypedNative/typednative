//! Exercise ownership at runtime, including drop order and allocation counts.
use std::path::Path;
use std::process::Command;
use test_support::scratch::Scratch;

// Only the explicit bundle producer can defer execution to an ELF runner.
thread_local! {
    static EXPORT: std::cell::OnceCell<std::path::PathBuf> = const { std::cell::OnceCell::new() };
}

fn require_rejection(cmd: &mut Command, scratch: &Path) -> String {
    let exe = scratch.join("unexpected.exe");
    assert!(!exe.exists());
    EXPORT.with(|out| {
        if out.get().is_some() {
            cmd.arg("--target-triple=x86_64-unknown-linux-gnu");
        }
    });
    let result = cmd.arg("-o").arg(&exe).output().unwrap();
    let errors = String::from_utf8(result.stderr).unwrap();
    assert_eq!(result.status.code(), Some(1), "{errors}");
    assert!(
        !exe.exists() && !errors.contains("error[E9") && !errors.contains("panicked"),
        "{errors}"
    );
    errors
}

fn matrix(tag: &str, source: &str, expected: &str, counters: bool) {
    matrix_with_workers(tag, source, expected, counters, None);
}

fn matrix_with_workers(
    tag: &str,
    source: &str,
    expected: &str,
    counters: bool,
    workers: Option<usize>,
) {
    matrix_runs(tag, source, expected, counters, workers, &[None]);
}

fn matrix_runs(
    tag: &str,
    source: &str,
    expected: &str,
    counters: bool,
    workers: Option<usize>,
    faults: &[Option<&str>],
) {
    if let Some(out) = EXPORT.with(|cell| cell.get().cloned()) {
        assert_eq!(faults, &[None]);
        let name = tag.replace('-', "_");
        let path = out.join(&name);
        assert!(!path.with_extension("tn").exists());
        std::fs::write(path.with_extension("tn"), source).unwrap();
        std::fs::write(path.with_extension("expected"), expected.trim()).unwrap();
        std::fs::write(
            path.with_extension("kind"),
            if counters { "counts" } else { "text" },
        )
        .unwrap();
        return;
    }
    let scratch = Scratch::new(tag);
    std::fs::write(scratch.join("main.tn"), source).unwrap();
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            let label = format!("{opt} no_gc={no_gc}");
            let exe = scratch.join("probe.exe");
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
            cmd.current_dir(&*scratch)
                .args(["build", "--backend", "llvm", opt, "main.tn", "-o"])
                .arg(&exe);
            if no_gc {
                cmd.arg("--no-gc");
            }
            if faults.iter().any(Option::is_some) {
                cmd.env("TN_TEST_OS_FAULTS", "1");
            }
            let build = cmd.output().unwrap();
            assert!(
                build.status.success(),
                "{label}: {}",
                String::from_utf8_lossy(&build.stderr)
            );
            for fault in faults {
                let label = format!("{label} fault={fault:?}");
                let mut run = Command::new(&exe);
                if let Some(name) = fault {
                    run.env(name, "1");
                }
                if let Some(count) = workers {
                    run.env("TN_PARALLEL_WORKERS", count.to_string());
                }
                let run = run.env("TN_GC_THRESHOLD", "1").output().unwrap();
                assert!(
                    run.status.success(),
                    "{label}: {} {}",
                    run.status,
                    String::from_utf8_lossy(&run.stderr)
                );
                let output = String::from_utf8(run.stdout).unwrap();
                eprintln!("{label}: {}", output.trim());
                if counters {
                    let (events, counts) = output.trim().split_once('|').unwrap();
                    assert_eq!(events, expected, "{label}");
                    let (a, f) = counts.split_once('/').unwrap();
                    assert!(a.parse::<usize>().unwrap() > 0, "{label}");
                    if (tag == "channel-async" || fault.is_some()) && !no_gc {
                        let released = f.parse::<usize>().unwrap();
                        assert!(
                            (1..=a.parse::<usize>().unwrap()).contains(&released),
                            "{label}"
                        );
                    } else {
                        assert_eq!(f, if no_gc { a } else { "0" }, "{label}");
                    }
                } else {
                    assert_eq!(
                        output.trim().replace("\r\n", "\n"),
                        expected.trim().replace("\r\n", "\n"),
                        "{label}"
                    );
                }
            }
        }
    }
}

#[test]
fn concurrent_map_parallel() {
    matrix_with_workers(
        "concurrent-map",
        include_str!("concurrent_map.tn"),
        "ok",
        true,
        Some(4),
    );
}

#[test]
fn concurrent_map_compound_keys_and_values() {
    matrix_with_workers(
        "map-compound",
        include_str!("concurrent_map_compound.tn"),
        "1000/1000",
        false,
        Some(4),
    );
    matrix_with_workers(
        "map-safe-hooks",
        include_str!("concurrent_map_effects.tn"),
        "done",
        false,
        Some(4),
    );
}

#[test]
fn concurrent_map_checks_each_hook_for_io_and_suspension() {
    let control = include_str!("concurrent_map_effects.tn").replace("// loop", "// E4720");
    for hook in ["hash", "equality", "drop", "callback", "inspect", "view"] {
        for effect in ["write_output", "pause_worker"] {
            let source = control
                .replace(&format!("/* {hook} */"), "probe();")
                .replace(
                    "probe(): void { }",
                    &format!("probe(): void {{ {effect}(); }}"),
                );
            rejected_matrix(&format!("map-{hook}-{effect}"), &source);
        }
    }
}

#[test]
fn concurrent_map_keeps_interface_ceiling_outside_the_map() {
    let source = include_str!("concurrent_map_effects.tn")
        .replace("// loop", "// E4720")
        .replace(
            "m.remove(Key(1));",
            "let write other = hash.DefaultHasher(0); hash_outside_map(write other);",
        );
    rejected_matrix("map-dynamic-hasher", &source);
}

#[test]
fn concurrent_map_contention_drops_each_owner_once() {
    matrix_with_workers(
        "map-contention",
        include_str!("concurrent_map_contention.tn"),
        "ok",
        true,
        Some(4),
    );
}

#[test]
fn concurrent_map_borrowed_queries() {
    matrix(
        "map-inspect",
        include_str!("concurrent_map_inspect.tn"),
        "ok",
        true,
    );
}

#[test]
fn concurrent_map_rejects_invalid_views() {
    rejected_matrix("map-readonly", include_str!("concurrent_map_readonly.tn"));
    rejected_matrix("map-escape", include_str!("concurrent_map_escape.tn"));
    rejected_matrix(
        "map-inspect-move",
        r#"import std.sync;
import alloc.string as s;
function main(): void {
    let m = sync.ConcurrentMap<i32, s.String>.new();
    m.inspect(1, (read v) => { let move stolen = v; }); // E2510
}"#,
    );
}

#[test]
fn concurrent_map_drop() {
    matrix(
        "concurrent-map-owned",
        include_str!("concurrent_map_owned.tn"),
        "D1D35D5endD4",
        true,
    );
}

#[test]
fn concurrent_map_rejects_invalid_access() {
    rejected_matrix("map-invalid", include_str!("concurrent_map_invalid.tn"));
    rejected_matrix("map-bound", include_str!("concurrent_map_bound.tn"));
    rejected_matrix("map-io", include_str!("concurrent_map_io.tn"));
}

#[test]
fn shared_synchronous_closure_slots() {
    matrix(
        "sync-closures",
        include_str!("sync_closure_slots.tn"),
        "409673endD7",
        true,
    );
}

#[test]
fn shared_default_map_parallel() {
    let source = include_str!("shared_parallel_map.tn");
    for policy in ["Mutex", "RwLock"] {
        matrix_with_workers(
            &format!("shared-parallel-{policy}"),
            &source.replace("sync.Mutex", &format!("sync.{policy}")),
            "3232",
            true,
            Some(4),
        );
    }
}

#[test]
fn shared_parallel_requires_protected_storage() {
    rejected_matrix(
        "shared-map-invalid",
        include_str!("shared_parallel_invalid.tn"),
    );
}

#[test]
fn shared_owns_and_drops_its_payload_once() {
    let source = include_str!("shared_ownership.tn");
    for policy in ["Mutex", "RwLock"] {
        matrix(
            &format!("shared-{policy}"),
            &source.replace("sync.Mutex", &format!("sync.{policy}")),
            "421D1D21MD342D51AD4811S87",
            true,
        );
    }
}

#[test]
fn shared_rejects_borrowed_owners_and_moved_sources() {
    rejected_matrix("shared-borrowed", include_str!("shared_borrowed.tn"));
    rejected_matrix("shared-moved", include_str!("shared_moved.tn"));
}

#[test]
fn promoted_optional_constructor_fields_drop_once() {
    matrix(
        "optional-ctor",
        include_str!("optional_ctor_ownership.tn"),
        "555-5",
        true,
    );
}

#[test]
fn channel_transfers_and_drops_exactly_once() {
    matrix(
        "channel-transfer",
        include_str!("channel_ownership.tn"),
        "S12D12C22D22RD324EED42PD52D62",
        true,
    );
}

#[test]
fn cli_long_options_and_watch_scope() {
    matrix(
        "cli-watch",
        include_str!("cli_watch_options.tn"),
        "ok",
        false,
    );
}

#[test]
fn duration_units_and_deadline_boundaries() {
    matrix(
        "duration-units",
        include_str!("duration_units.tn"),
        "ok",
        false,
    );
}

#[test]
fn channel_recovers_unsent_values() {
    matrix(
        "channel-recovery",
        include_str!("channel_recovery.tn"),
        "SFull12Closed3",
        true,
    );
}

#[test]
fn channel_dynamic_ring_and_large_elements() {
    matrix(
        "channel-dynamic",
        include_str!("channel_dynamic.tn"),
        "1024FIFO17ok23ok",
        true,
    );
}

#[test]
fn channel_cancel_and_timeout_preserve_ownership() {
    matrix(
        "channel-wait",
        include_str!("channel_wait.tn"),
        "TST2CT1C3E",
        true,
    );
}

#[test]
fn channel_split_async_release() {
    matrix(
        "channel-async",
        include_str!("channel_async.tn"),
        "123",
        true,
    );
}

#[test]
fn channel_async_recovers_wait_failures() {
    matrix_runs(
        "channel-wait-failures",
        include_str!("channel_wait_failures.tn"),
        "ok",
        true,
        None,
        &[
            Some("TN_OS_FAULT_WAIT_JOIN"),
            Some("TN_OS_FAULT_WAIT_TASK"),
            Some("TN_OS_FAULT_WAIT_PROVIDER"),
        ],
    );
}

#[test]
fn channel_existing_cases() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
    for case in [
        "layers/sync_channel_close",
        "layers/sync_channel_barrier_semaphore",
        "nested_optional/channel_try_receive",
    ] {
        let path = fixtures.join(case);
        matrix(
            "channel-existing",
            &std::fs::read_to_string(path.with_extension("tn")).unwrap(),
            &std::fs::read_to_string(path.with_extension("expected")).unwrap(),
            false,
        );
    }
}

// Each invalid expression gets its own function and line. A different failure in
// the same translation unit must not mask a missing loan.
#[test]
fn iterators_cannot_outlive_or_invalidate_their_source() {
    let scratch = Scratch::new("iterator-loans");
    let text = "let owner: strs.String = \"é\";";
    let map = "let owner = alloc.collections.Map<i32,i32>.new(); owner.insert(1,1);";
    let set = "let owner = alloc.collections.Set<i32>.new(); owner.insert(1);";
    let push = "text.push_char(write owner, 'x');";
    let ordered_map = "let owner = alloc.collections.OrderedMap<i32,i32>.new(); owner.insert(1,1);";
    let ordered_set = "let owner = alloc.collections.OrderedSet<i32>.new(); owner.insert(1);";
    let insert = "owner.insert(2,2);";
    let cases = [
        (text, "text.chars(owner.as_slice())", push, "std.text.Chars"),
        (
            text,
            "text.char_indices(owner.as_slice())",
            push,
            "std.text.CharIndices",
        ),
        (
            map,
            "owner.keys()",
            insert,
            "alloc.collections.MapKeyIter<i32,i32>",
        ),
        (
            map,
            "owner.values()",
            insert,
            "alloc.collections.MapValueIter<i32,i32>",
        ),
        (
            map,
            "owner.iter()",
            insert,
            "alloc.collections.MapIter<i32,i32>",
        ),
        (
            set,
            "owner.iter()",
            "owner.insert(2);",
            "alloc.collections.SetIter<i32>",
        ),
        (
            ordered_map,
            "owner.iter()",
            insert,
            "alloc.collections.OrderedMapIter<i32,i32>",
        ),
        (
            ordered_map,
            "owner.range(1,3)",
            "owner.remove(1);",
            "alloc.collections.OrderedMapIter<i32,i32>",
        ),
        (
            ordered_set,
            "owner.iter()",
            "owner.insert(2);",
            "alloc.collections.OrderedSetIter<i32>",
        ),
        (
            ordered_set,
            "owner.range(1,3)",
            "owner.remove(1);",
            "alloc.collections.OrderedSetIter<i32>",
        ),
    ];
    let mut source = String::from(
        "import alloc.array; import alloc.collections; import alloc.string as strs; import std.text;\nfunction main(): void {}\n",
    );
    let mut stores = source.clone();
    let mut store_errors = Vec::new();
    let mut expected = Vec::new();
    for (i, (setup, cursor, mutate, ty)) in cases.iter().enumerate() {
        for (kind, action, code) in [
            ("direct", format!("let it = {cursor}; {mutate}"), "E1101"),
            (
                "alias",
                format!("let first = {cursor}; let write it = first; {mutate}"),
                "E1101",
            ),
            (
                "copy",
                format!("let first = {cursor}; let it = first; {mutate}"),
                "E1101",
            ),
            (
                "consume",
                format!("let it = {cursor}; let move moved = owner;"),
                "E1103",
            ),
        ] {
            expected.push((source.lines().count() + 1, code));
            source.push_str(&format!(
                "function {kind}{i}(): void {{ {setup} {action} for x of it {{ print(1); }} }}\n"
            ));
        }
        expected.push((source.lines().count() + 1, "E1101"));
        source.push_str(&format!(
            "function branch{i}(flag: bool): void {{ {setup} let first = {cursor}; let it = first; {mutate} if (flag) {{ for x of it {{ print(1); }} }} }}\n"
        ));
        store_errors.push((stores.lines().count() + 1, "E5410"));
        stores.push_str(&format!(
            "function store{i}(): void {{ {setup} let held = alloc.array.Array<{ty}>.new(); let it = {cursor}; held.push(it); }}\n"
        ));
        store_errors.push((stores.lines().count() + 1, "E5410"));
        stores.push_str(&format!(
            "function store_copy{i}(): void {{ {setup} let held = alloc.array.Array<{ty}>.new(); let first = {cursor}; let copy = first; held.push(copy); }}\n"
        ));
        if *setup == ordered_map || *setup == ordered_set {
            expected.push((source.lines().count() + 1, "E1101"));
            source.push_str(&format!(
                "function during{i}(): void {{ {setup} for x of {cursor} {{ {mutate} print(1); }} }}\n"
            ));
        }
        if *setup == text {
            expected.push((source.lines().count() + 1, "E5410"));
            source.push_str(&format!(
                "function moved_owner{i}(move owner: strs.String): {ty} {{ return {cursor}; }}\n"
            ));
            let sliced = cursor.replace("owner.as_slice()", "view");
            expected.push((source.lines().count() + 1, "E1101"));
            source.push_str(&format!(
                "function sliced{i}(): void {{ {setup} let view = owner.as_slice(); let it = {sliced}; {mutate} for x of it {{ print(1); }} }}\n"
            ));
        }
        expected.push((source.lines().count() + 1, "E5410"));
        source.push_str(&format!(
            "function escape{i}(): {ty} {{ {setup} return {cursor}; }}\n"
        ));
    }
    // Type errors stop compilation before the MIR loan checks.
    for (file, program, expected) in [
        ("bad.tn", source, expected),
        ("store.tn", stores, store_errors),
    ] {
        std::fs::write(scratch.join(file), program).unwrap();
        for opt in ["-O0", "-O2"] {
            for no_gc in [false, true] {
                let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
                cmd.current_dir(&*scratch)
                    .args(["build", "--backend", "llvm", opt, file]);
                if no_gc {
                    cmd.arg("--no-gc");
                }
                let diagnostics = require_rejection(&mut cmd, &scratch);
                for (line, code) in &expected {
                    assert!(
                        diagnostics
                            .lines()
                            .any(|s| s.contains(&format!("{file}:{line}:"))
                                && s.contains(&format!("error[{code}]"))),
                        "{opt} no_gc={no_gc}: missing {code} in {file} at line {line}\n{diagnostics}"
                    );
                }
            }
        }
    }
}

#[test]
fn independent_cursors_end_at_last_use_and_drop_values_once() {
    matrix(
        "iterator-valid",
        include_str!("iterator_ownership.tn"),
        "972330145456A2422D8D5",
        true,
    );
}

#[test]
fn string_views_end_at_last_use() {
    matrix(
        "string-view-valid",
        include_str!("string_view_valid.tn"),
        "2",
        false,
    );
}

#[test]
fn string_views_cannot_outlive_or_invalidate_their_source() {
    rejected_matrix("string-view-loans", include_str!("string_view_invalid.tn"));
}

#[test]
fn array_comparator_borrows_non_comparable_owners() {
    matrix(
        "array-compare",
        include_str!("array_comparator.tn"),
        "DDDDDD",
        true,
    );
}

#[test]
fn array_edits_and_lower_bound_search() {
    matrix(
        "array-edits",
        include_str!("array_operations.tn"),
        "edges sorted",
        false,
    );
}

#[test]
fn array_edits_move_and_drop_each_owner_once() {
    matrix(
        "array-drops",
        include_str!("array_ownership.tn"),
        "R9D912341M2D2S1D143D3D6D5D4D2D78D89D9",
        true,
    );
}

#[test]
fn array_writes_respect_views_and_ordering_requires_comparable() {
    rejected_matrix("array-loans", include_str!("array_invalid.tn"));
    rejected_matrix("array-order", include_str!("array_unordered.tn"));
}

fn rejected_matrix(tag: &str, program: &str) {
    let scratch = Scratch::new(tag);
    std::fs::write(scratch.join("main.tn"), program).unwrap();
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
            cmd.current_dir(&*scratch)
                .args(["build", "--backend", "llvm", opt, "main.tn"]);
            if no_gc {
                cmd.arg("--no-gc");
            }
            let errors = require_rejection(&mut cmd, &scratch);
            let mut expected = 0;
            for (i, line) in program.lines().enumerate() {
                let Some((_, code)) = line.rsplit_once("// E") else {
                    continue;
                };
                expected += 1;
                let site = format!("main.tn:{}:", i + 1);
                assert!(
                    errors
                        .lines()
                        .any(|s| { s.contains(&site) && s.contains(&format!("error[E{code}]")) }),
                    "{opt} no_gc={no_gc}: missing E{code} at {site}\n{errors}"
                );
            }
            assert!(expected > 0);
            if tag == "io-domain" {
                // Both the missing type and its qualifier can be diagnosed.
                assert!(
                    errors
                        .lines()
                        .filter(|s| s.contains("error["))
                        .all(|s| s.contains("error[E0201]")),
                    "{errors}"
                );
            } else {
                assert_eq!(errors.matches("error[E").count(), expected, "{errors}");
            }
        }
    }
}

#[test]
fn io_paths_and_protocols() {
    let layers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/layers");
    for (prefix, count) in [("core_io_", 4), ("alloc_io_", 6), ("path_", 3)] {
        let mut cases = Vec::new();
        for entry in std::fs::read_dir(&layers).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap();
            if name.starts_with(prefix) && name.ends_with(".tn") {
                cases.push(path);
            }
        }
        cases.sort();
        assert_eq!(cases.len(), count);
        for path in cases {
            matrix(
                path.file_stem().unwrap().to_str().unwrap(),
                &std::fs::read_to_string(&path).unwrap(),
                &std::fs::read_to_string(path.with_extension("expected")).unwrap(),
                false,
            );
        }
    }
    let program = std::fs::read_to_string(layers.join("std_io_error_is_not_forked.tn")).unwrap();
    rejected_matrix(
        "io-domain",
        &program.replace(" //~ ERROR E0201", " // E0201"),
    );
}

#[test]
#[ignore = "bundle producer for scripts/test_platform_linux.py"]
fn export_platform_linux() {
    let out = std::path::PathBuf::from(std::env::var_os("TN_PLATFORM_OUT").unwrap());
    std::fs::create_dir(&out).unwrap();
    EXPORT.with(|cell| cell.set(out).unwrap());
    shared_owns_and_drops_its_payload_once();
    shared_default_map_parallel();
    shared_synchronous_closure_slots();
    independent_cursors_end_at_last_use_and_drop_values_once();
    string_views_end_at_last_use();
    cli_long_options_and_watch_scope();
    io_paths_and_protocols();
    shared_parallel_requires_protected_storage();
    shared_rejects_borrowed_owners_and_moved_sources();
    string_views_cannot_outlive_or_invalidate_their_source();
    array_writes_respect_views_and_ordering_requires_comparable();
    concurrent_map_rejects_invalid_views();
    concurrent_map_rejects_invalid_access();
    concurrent_map_checks_each_hook_for_io_and_suspension();
    concurrent_map_keeps_interface_ceiling_outside_the_map();
    iterators_cannot_outlive_or_invalidate_their_source();
}
