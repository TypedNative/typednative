use std::process::Command;
use test_support::scratch::Scratch;

fn matrix(name: &str, program: &str) {
    let scratch = Scratch::new(name);
    let source = scratch.path().join("main.tn");
    std::fs::write(&source, program).unwrap();
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            let label = format!("{name} {opt} no_gc={no_gc}");
            let exe = scratch.path().join(format!("case{opt}-{no_gc}.exe"));
            let mut build = Command::new(&tn);
            build
                .args(["build", "--backend", "llvm", opt])
                .arg(&source)
                .arg("-o")
                .arg(&exe);
            if no_gc {
                build.arg("--no-gc");
            }
            let built = build.output().unwrap();
            assert!(
                built.status.success(),
                "{label}: {}",
                String::from_utf8_lossy(&built.stderr)
            );
            let run = Command::new(&exe)
                .env("TN_GC_THRESHOLD", "1")
                .output()
                .expect(&label);
            assert_eq!(
                run.status.code(),
                Some(0),
                "{label}: {}",
                String::from_utf8_lossy(&run.stderr)
            );
            eprintln!("{label} passed");
        }
    }
}

#[test]
fn numbers() {
    matrix("tn_locale_numbers", include_str!("locale_numbers.tn"));
}

#[test]
fn dates_and_times() {
    matrix("tn_locale_dates", include_str!("locale_dates.tn"));
}

#[test]
fn offsets() {
    matrix("tn_locale_offsets", include_str!("locale_offsets.tn"));
}

#[test]
fn patterns() {
    matrix("tn_locale_patterns", include_str!("locale_patterns.tn"));
}

#[test]
fn parsing() {
    matrix("tn_locale_parsing", include_str!("locale_parse.tn"));
}

#[test]
fn regional() {
    matrix("tn_locale_regional", include_str!("locale_regional.tn"));
}

#[test]
fn numeric_parsing() {
    matrix(
        "tn_locale_numeric_parsing",
        include_str!("locale_numeric_parse.tn"),
    );
}

#[test]
fn collation() {
    matrix("tn_locale_collation", include_str!("locale_collation.tn"));
}

#[test]
fn relative_time() {
    matrix(
        "tn_locale_relative_time",
        include_str!("locale_relative.tn"),
    );
}

#[test]
fn duration() {
    matrix("tn_locale_duration", include_str!("locale_duration.tn"));
}

#[test]
fn lists() {
    matrix("tn_locale_lists", include_str!("locale_list.tn"));
}

#[test]
fn plural_rules() {
    matrix("tn_locale_plural_rules", include_str!("locale_plural.tn"));
}

#[test]
fn segment_visitor_cannot_invalidate_its_input() {
    let scratch = Scratch::new("segment-loan");
    let source = scratch.join("bad.tn");
    let program = r#"import alloc.string as text;
import std.locale as locale;
function main(): i32 {
    let s: text.String = "Olá!";
    let br = locale.format(.PtBR);
    try br.visit_segments_slice(s.as_slice(), .Words, write s,
        (write out: text.String, span: locale.SegmentRange) => {
            out.push_str(text.string_view("!"));
            return locale.SegmentAction.Continue;
        }) else { return 1; };
    return 0;
}
"#;
    std::fs::write(&source, program).unwrap();
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            let mut build = Command::new(&tn);
            build
                .current_dir(&*scratch)
                .args(["build", "--backend", "llvm", opt, "bad.tn"]);
            if no_gc {
                build.arg("--no-gc");
            }
            let output = build.output().unwrap();
            let errors = String::from_utf8_lossy(&output.stderr);
            assert!(!output.status.success());
            assert!(
                errors
                    .lines()
                    .any(|line| line.contains("bad.tn:6:") && line.contains("error[E1101]")),
                "{opt} no_gc={no_gc}: {errors}"
            );
        }
    }
}
