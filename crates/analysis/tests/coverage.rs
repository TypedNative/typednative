//! Expression coverage (Phase 56 rev 26): hover on literals/operators/swizzles/
//! tuple/range/index/call chains and completion for chained receivers.

use analysis::{AnalysisOptions, Frontend, Level, Overlay, Project};
use test_support::scratch::Scratch;

const SOURCE: &str = r#"struct Point {
    x: f32,
    y: f32,
}

function make(read p: Point): Point {
    return p;
}

function apply(f: function(Point) -> Point, p: Point): Point {
    return f(p);
}

function main(): void {
    let v = vec3(1.0, 2.0, 3.0);
    let sw = v.xy;
    let tuple = (1, 2.5, "hi");
    let first = tuple.0;
    let range = 1..5;
    let a = range.start;
    let b = range.end;
    let p = Point { x: 1.0, y: 2.0 };
    let chained = make(p).x;
    let paren = (make(p)).x;
    let deep = v.xy.x;
    let words: [string; 2] = ["a", "b"];
    let len = words[0].len();
    let sum = 1 + 2;
    let closure = (q: Point) => q.x;
    let applied = apply((q: Point) => q, p);
    let set = TypeSet<Point, i32>();
    print(sw.x);
    print(first);
    print(a);
    print(b);
    print(chained);
    print(paren);
    print(deep);
    print(len);
    print(sum);
    print(closure(p));
    print(applied.x);
    print(set.len());
}
"#;

fn analyze(scratch: &Scratch, text: &str) -> (Frontend, span::SourceId) {
    let path = scratch.path().join("main.tn");
    std::fs::write(&path, text).unwrap();
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    let errors: Vec<_> = frontend
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.level == Level::Error)
        .map(|diagnostic| format!("{}: {}", diagnostic.code, diagnostic.message))
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    let src = frontend.source_id(&path).expect("source id");
    (frontend, src)
}

fn after(text: &str, anchor: &str, needle: &str) -> u32 {
    let base = text.find(anchor).unwrap_or_else(|| panic!("{anchor}"));
    let offset = text[base..]
        .find(needle)
        .unwrap_or_else(|| panic!("{needle}"));
    (base + offset + needle.len()) as u32
}

fn names(frontend: &Frontend, src: span::SourceId, byte: u32) -> Vec<String> {
    frontend
        .completion(src, byte)
        .into_iter()
        .map(|candidate| candidate.name)
        .collect()
}

#[test]
fn expressions_have_hover_and_chained_completion() {
    let scratch = Scratch::new("analysis-coverage-expressions");
    let (frontend, src) = analyze(&scratch, SOURCE);

    let hovers = [
        ("swizzle", after(SOURCE, "function main", "v.xy") - 1),
        ("tuple index", after(SOURCE, "function main", "tuple.0") - 1),
        (
            "range start",
            after(SOURCE, "function main", "range.start") - 1,
        ),
        (
            "call chain",
            after(SOURCE, "function main", "make(p).x") - 1,
        ),
        (
            "index member",
            after(SOURCE, "function main", "words[0].len") - 1,
        ),
        ("literal", after(SOURCE, "function main", "1 + 2") - 5),
        ("operator", after(SOURCE, "function main", "1 + 2") - 3),
    ];
    for (label, byte) in hovers {
        let hover = frontend
            .hover(src, byte)
            .unwrap_or_else(|| panic!("{label}"));
        assert!(
            hover.type_name.is_some() || hover.declaration.is_some(),
            "{label}: {hover:?}"
        );
    }

    let completions: [(&str, &str, &[&str]); 7] = [
        ("function main", "v.", &["x", "y", "z"]),
        ("function main", "tuple.", &["0", "1", "2"]),
        ("function main", "range.", &["start", "end"]),
        ("function main", "make(p).", &["x", "y"]),
        ("function main", "(make(p)).", &["x", "y"]),
        ("function main", "v.xy.", &["x", "y"]),
        ("function main", "words[0].", &["clone", "is_empty", "len"]),
    ];
    for (anchor, needle, expected) in completions {
        let byte = after(SOURCE, anchor, needle);
        let names = names(&frontend, src, byte);
        for name in expected {
            assert!(
                names.iter().any(|candidate| candidate == name),
                "`{needle}` is missing `{name}`: {names:?}"
            );
        }
    }
}

#[test]
fn type_text_names_nominal_types_inside_functions_and_type_sets() {
    let scratch = Scratch::new("analysis-coverage-typetext");
    let (frontend, src) = analyze(&scratch, SOURCE);

    let closure = frontend
        .hover(src, after(SOURCE, "function main", "closure") - 1)
        .expect("closure hover");
    let closure_type = closure.type_name.as_deref().unwrap_or("<none>");
    assert!(
        closure_type.contains("Point") && !closure_type.contains("struct"),
        "{closure_type}"
    );

    let function = frontend
        .hover(
            src,
            after(SOURCE, "function apply", "f: function") - "f: function".len() as u32,
        )
        .expect("function parameter hover");
    let function_type = function.type_name.as_deref().unwrap_or("<none>");
    assert!(
        function_type.contains("Point") && !function_type.contains("struct"),
        "{function_type}"
    );

    let set = frontend
        .hover(
            src,
            after(SOURCE, "function main", "set = TypeSet") - "set = TypeSet".len() as u32,
        )
        .expect("type set hover");
    let set_type = set.type_name.as_deref().unwrap_or("<none>");
    assert!(
        set_type.contains("TypeSet<") && set_type.contains("Point") && set_type.contains("i32"),
        "{set_type}"
    );
}
