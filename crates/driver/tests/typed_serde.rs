use std::process::Command;
use test_support::scratch::Scratch;

const PROGRAM: &str = include_str!("typed_serde_cases.tn");

#[test]
fn explicit_json_and_toml_conversions_run_in_both_allocation_modes() {
    run_modes("tn_typed_serde", PROGRAM);
}

#[test]
fn derived_json_and_toml_round_trip_in_both_allocation_modes() {
    run_modes("tn_derived_serde", include_str!("derived_serde_cases.tn"));
}

#[test]
fn dates_explicit_conversions() {
    run_modes("tn_date_explicit", include_str!("date_serde_explicit.tn"));
}

#[test]
fn dates_derive_round_trips_and_error_paths() {
    run_modes("tn_date_derived", include_str!("date_serde_derived.tn"));
}

fn run_modes(tag: &str, program: &str) {
    run_backend(tag, program, "llvm", &[false, true]);
}

#[test]
fn const_interface_and_enum_abi() {
    let program = include_str!("const_interface_abi.tn");
    run_backend("tn_const_abi_c", program, "c", &[false]);
    run_backend("tn_const_abi_llvm", program, "llvm", &[false, true]);
}

fn run_backend(tag: &str, program: &str, backend: &str, modes: &[bool]) {
    let scratch = Scratch::new(tag);
    let source = scratch.path().join("typed_serde_cases.tn");
    std::fs::write(&source, program).unwrap();
    if matches!(tag, "tn_serde_groups" | "tn_serde_complete") {
        std::fs::write(
            scratch.path().join("flatten_model.tn"),
            include_str!("flatten_model.tn"),
        )
        .unwrap();
    }
    if tag == "tn_serde_complete" {
        for (name, source) in [
            ("facade.tn", include_str!("serde_modules/facade.tn")),
            ("bridge.tn", include_str!("serde_modules/bridge.tn")),
        ] {
            std::fs::write(scratch.path().join(name), source).unwrap();
        }
    }
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    let levels: &[&str] = if backend == "llvm" {
        &["-O0", "-O2"]
    } else {
        &["-O0"]
    };
    for &opt in levels {
        for &no_gc in modes {
            let exe = scratch
                .path()
                .join(if no_gc { "no_gc.exe" } else { "gc.exe" });
            let mut build = Command::new(&tn);
            build
                .args(["build", "--backend", backend])
                .arg(opt)
                .arg(&source)
                .arg("-o")
                .arg(&exe);
            if no_gc {
                build.arg("--no-gc");
            }
            let built = build.output().unwrap();
            assert!(
                built.status.success(),
                "{opt} no_gc={no_gc}: {}",
                String::from_utf8_lossy(&built.stderr)
            );
            let run = Command::new(exe)
                .env("TN_GC_THRESHOLD", "1")
                .output()
                .unwrap();
            if no_gc
                && matches!(
                    tag,
                    "tn_fixed_owned"
                        | "tn_composed_serde"
                        | "tn_serde_options"
                        | "tn_serde_directions"
                        | "tn_serde_flatten"
                        | "tn_serde_groups"
                        | "tn_serde_complete"
                        | "tn_serde_matrix"
                        | "tn_serde_nested"
                        | "tn_serde_precision"
                        | "tn_serde_hooks"
                        | "tn_serde_enums"
                        | "tn_date_explicit"
                        | "tn_date_derived"
                )
                && run.status.success()
            {
                assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "balanced");
            }
            assert_eq!(
                run.status.code(),
                Some(0),
                "{opt} no_gc={no_gc}: {} {}",
                String::from_utf8_lossy(&run.stdout),
                String::from_utf8_lossy(&run.stderr)
            );
        }
    }
}

#[test]
fn extended_derive_in_both_allocation_modes() {
    run_modes("tn_extended_serde", include_str!("extended_serde_cases.tn"));
}

#[test]
fn generic_derive_in_both_allocation_modes() {
    run_modes("tn_generic_serde", include_str!("generic_serde_cases.tn"));
}

#[test]
fn fixed_array_length_two_in_both_modes() {
    run_modes("tn_serde_two", include_str!("serde_fixed_pair.tn"));
}

#[test]
fn fixed_arrays_move_owners_and_drop_initialized_elements_in_both_modes() {
    run_modes("tn_fixed_owned", include_str!("owned_fixed_serde.tn"));
}

#[test]
fn composed_derive_preserves_owners_paths_and_numeric_limits() {
    run_modes("tn_composed_serde", include_str!("composed_serde_cases.tn"));
}

#[test]
fn field_policies_and_direct_text_conversions() {
    run_modes("tn_serde_options", include_str!("serde_options.tn"));
}

#[test]
fn flattened_structs_share_keys_and_release_partial_values() {
    run_modes("tn_serde_flatten", include_str!("serde_flatten.tn"));
}

#[test]
fn flatten_imports_generics_optionals_and_maps() {
    run_modes("tn_serde_groups", include_str!("serde_flatten_more.tn"));
}

#[test]
fn flatten_optional_maps_nested_collisions_and_reexports() {
    run_modes(
        "tn_serde_complete",
        include_str!("serde_flatten_complete.tn"),
    );
}

#[test]
fn serde_paths_and_numeric_policy() {
    run_modes("tn_serde_precision", include_str!("serde_precision.tn"));
}

#[test]
fn custom_field_codecs_and_lazy_defaults() {
    run_modes("tn_serde_hooks", include_str!("serde_hooks.tn"));
}

#[test]
fn enum_representations_and_ambiguity() {
    run_modes("tn_serde_enums", include_str!("serde_representations.tn"));
}

#[test]
fn one_way_interfaces_bounds_and_field_policies() {
    run_modes("tn_serde_directions", include_str!("serde_directions.tn"));
}

#[test]
fn one_way_derive_rejects_missing_interfaces_and_unsafe_predicates() {
    let scratch = Scratch::new("tn_serde_direction_errors");
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    let check = |program: &str, expected: &[&str]| {
        let source = scratch.path().join("reject.tn");
        std::fs::write(&source, program).unwrap();
        let result = Command::new(&tn)
            .arg("check")
            .arg(&source)
            .output()
            .unwrap();
        let errors = String::from_utf8_lossy(&result.stderr);
        assert_eq!(result.status.code(), Some(1), "{errors}");
        for needle in expected {
            assert!(errors.contains(needle), "{needle} missing in {errors}");
        }
    };
    check(
        r#"import std.json as j;
import std.toml as t;
@derive(ToJson, FromToml)
struct One { n: i32 }
function main(): void {
    let v = j.decode<One>("{}");
    let w = t.encode<One>(One(2));
}"#,
        &["E2406", "FromJson", "ToToml"],
    );
    let predicate = r#"import std.toml as t;
import alloc.string as s;
function omit(MODE x: s.String): bool { return x.len() == 0; }
@derive(ToToml)
struct Record { @serde(skip_serializing_if = omit) name: s.String }
function main(): void {}"#;
    check(&predicate.replace("MODE", "write"), &["E1001"]);
    check(&predicate.replace("MODE", "move"), &["E2510"]);
}

#[test]
fn matrix_const_arguments_and_flattened_hook_errors() {
    run_modes("tn_serde_matrix", include_str!("serde_matrix.tn"));
}

#[test]
fn nested_optional_field_presence() {
    run_modes("tn_serde_nested", include_str!("serde_nested.tn"));
}
