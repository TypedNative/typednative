//! Builtin member surface (Phase 56 rev 25, X1-X3): native value members,
//! type receivers and attributes in completion and hover.

use analysis::{AnalysisOptions, CompletionKind, Frontend, Level, Overlay, Project};
use test_support::scratch::Scratch;

const SOURCE: &str = r#"import core.atomic.Atomic;
import core.atomic.AtomicOrdering;
import std.sync;

struct Position {
    x: i32,
}

struct Velocity {
    dx: i32,
}

distinct Meters = i32;

struct Counter {
    total: i32,

    function zero(): Counter {
        return Counter { total: 0 };
    }

    function bump(write self): i32 {
        self.total = self.total + 1;
        return self.total;
    }
}

enum Shape {
    Circle(i32),
    Square(i32),
}

trusted function peek(p: Ptr<i32>): i32 {
    return p.raw_read();
}

function slice_info(xs: Slice<i32>): void {
    let n = xs.len();
    print(n);
}

function main(): void {
    let s = "hello";
    let l = s.len();
    let e = s.is_empty();
    let c = s.clone();
    let x: [i32; 3] = [1, 2, 3];
    let xn = x.len();
    let set = TypeSet<Position, Velocity>();
    let sn = set.len();
    let has = set.contains(Position.typeid());
    let col = Position.allocate(1);
    col.set(0, Position(1));
    let cn = col.len();
    let m = Meters.distinct(5);
    let u = m.underlying();
    let r: Result<i32, i32> = Ok(1);
    let mapped: Result<i32, i32> = r.map_error((move e) => e);
    let p = pin(7);
    let g = p.get();
    p.set(8);
    let a = p.address();
    let z = Counter.zero();
    let sh = Shape.Circle(1);
    let sz = Counter.Size;
    let id = Counter.typeid();
    let ha = Counter.has_attr("repr");
    let iid = i32.typeid();
    let ial = i32.Align;
    let counter = Atomic<i32>(0);
    let load = counter.load();
    counter.store(1);
    let added = counter.fetch_add(1);
    let subbed = counter.fetch_sub(1);
    let swapped = counter.compare_exchange(1, 2);
    let write shared = std.sync.Shared<i32, std.sync.Mutex>.new(7);
    shared.write((write value) => { value += 1; });
    shared.read((value) => { print(value); });
    print(l);
    print(e);
    print(c);
    print(xn);
    print(sn);
    print(has);
    print(cn);
    print(u);
    print(g);
    print(a);
    print(z.total);
    print(sz);
    print(id);
    print(ha);
    print(iid);
    print(ial);
    print(load);
    print(added);
    print(subbed);
    print(swapped);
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

/// The byte just after `needle`, searching from `anchor`.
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

fn candidate<'a>(
    candidates: &'a [analysis::CompletionCandidate],
    name: &str,
) -> &'a analysis::CompletionCandidate {
    candidates
        .iter()
        .find(|candidate| candidate.name == name)
        .unwrap_or_else(|| {
            panic!(
                "`{name}` is not in {:?}",
                candidates
                    .iter()
                    .map(|candidate| candidate.name.clone())
                    .collect::<Vec<_>>()
            )
        })
}

#[test]
fn native_value_members_complete_and_hover() {
    let scratch = Scratch::new("analysis-members-value");
    let (frontend, src) = analyze(&scratch, SOURCE);

    let cases: [(&str, &str, &[&str]); 10] = [
        ("function main", "s.", &["clone", "is_empty", "len"]),
        (
            "function slice_info",
            "xs.",
            &["get_unchecked", "len", "tail"],
        ),
        ("function main", "x.", &["len"]),
        (
            "function main",
            "set.",
            &[
                "len",
                "contains",
                "union",
                "intersection",
                "difference",
                "is_subset_of",
                "intersects",
            ],
        ),
        (
            "trusted function peek",
            "p.",
            &["address", "is_null", "raw_read", "raw_write", "raw_offset"],
        ),
        ("function main", "p.", &["get", "set", "address"]),
        (
            "function main",
            "col.",
            &["len", "capacity", "get", "set", "get_unchecked", "push"],
        ),
        ("function main", "m.", &["underlying"]),
        (
            "function main",
            "counter.",
            &[
                "load",
                "store",
                "fetch_add",
                "fetch_sub",
                "compare_exchange",
            ],
        ),
        ("function main", "shared.", &["read", "write"]),
    ];
    for (anchor, needle, expected) in cases {
        let byte = after(SOURCE, anchor, needle);
        let names = names(&frontend, src, byte);
        for name in expected {
            assert!(
                names.iter().any(|candidate| candidate == name),
                "`{needle}` is missing `{name}`: {names:?}"
            );
        }
    }

    let result = after(SOURCE, "function main", "r.map_error");
    let names = names(&frontend, src, result);
    assert!(
        names.iter().any(|candidate| candidate == "map_error"),
        "{names:?}"
    );

    let hovers = [
        ("function main", "s.len", "u64", "byte length"),
        ("function main", "set.contains", "bool", "type id"),
        ("trusted function peek", "p.raw_read", "i32", "trusted"),
        ("function main", "p.get", "i32", "pinned"),
        ("function main", "col.set", "void", "bounds"),
        ("function main", "m.underlying", "i32", "representation"),
        ("function main", "r.map_error", "Result", "error"),
        ("function main", "counter.load", "i32", "atomically"),
        ("function main", "shared.read", "R", "lock"),
    ];
    for (anchor, needle, type_part, doc_part) in hovers {
        let byte = after(SOURCE, anchor, needle) - needle.len() as u32 + needle.len() as u32 - 1;
        let hover = frontend.hover(src, byte).expect(needle);
        let type_name = hover.type_name.as_deref().unwrap_or("<none>");
        let documentation = hover.documentation.as_deref().unwrap_or("<none>");
        assert!(type_name.contains(type_part), "{needle}: type {type_name}");
        assert!(
            documentation.to_lowercase().contains(doc_part),
            "{needle}: docs {documentation}"
        );
    }
}

#[test]
fn type_receivers_offer_associated_functions_variants_and_properties() {
    let scratch = Scratch::new("analysis-members-type");
    let (frontend, src) = analyze(&scratch, SOURCE);

    let counter = frontend.completion(src, after(SOURCE, "function main", "Counter."));
    let counter_names: Vec<_> = counter.iter().map(|c| c.name.as_str()).collect();
    for expected in [
        "zero",
        "typeid",
        "size_of",
        "type_name",
        "Size",
        "Align",
        "has_attr",
    ] {
        assert!(
            counter_names.contains(&expected),
            "`Counter.` is missing `{expected}`: {counter_names:?}"
        );
    }
    assert!(
        !counter_names.contains(&"total") && !counter_names.contains(&"bump"),
        "`Counter.` offered instance members: {counter_names:?}"
    );
    assert_eq!(candidate(&counter, "zero").kind, CompletionKind::Function);
    assert_eq!(candidate(&counter, "Size").kind, CompletionKind::Property);

    let shape = frontend.completion(src, after(SOURCE, "function main", "Shape."));
    let shape_names: Vec<_> = shape.iter().map(|c| c.name.as_str()).collect();
    for expected in ["Circle", "Square", "typeid"] {
        assert!(
            shape_names.contains(&expected),
            "`Shape.` is missing `{expected}`: {shape_names:?}"
        );
    }
    assert_eq!(candidate(&shape, "Circle").kind, CompletionKind::EnumMember);

    let int = frontend.completion(src, after(SOURCE, "function main", "i32."));
    let int_names: Vec<_> = int.iter().map(|c| c.name.as_str()).collect();
    for expected in [
        "typeid",
        "size_of",
        "align_of",
        "type_name",
        "Size",
        "Align",
        "Copyable",
    ] {
        assert!(
            int_names.contains(&expected),
            "`i32.` is missing `{expected}`: {int_names:?}"
        );
    }
    assert!(
        !int_names.contains(&"Counter"),
        "`i32.` fell back to the global list: {int_names:?}"
    );

    let property = frontend
        .hover(src, after(SOURCE, "function main", "Counter.Size") - 1)
        .expect("Counter.Size hover");
    assert!(
        property
            .type_name
            .as_deref()
            .is_some_and(|name| name.contains("usize") || name.contains("u64")),
        "{property:?}"
    );
    assert!(
        property
            .documentation
            .as_deref()
            .is_some_and(|text| text.to_lowercase().contains("size")),
        "{property:?}"
    );

    let typeid = frontend
        .hover(src, after(SOURCE, "function main", "Counter.typeid") - 1)
        .expect("Counter.typeid hover");
    assert!(
        typeid
            .type_name
            .as_deref()
            .is_some_and(|name| name.contains("i64")),
        "{typeid:?}"
    );

    let has_attr = frontend
        .hover(src, after(SOURCE, "function main", "Counter.has_attr") - 1)
        .expect("Counter.has_attr hover");
    assert!(
        has_attr
            .type_name
            .as_deref()
            .is_some_and(|name| name.contains("bool")),
        "{has_attr:?}"
    );
}

#[test]
fn attributes_complete_and_hover() {
    let scratch = Scratch::new("analysis-members-attributes");
    let text = "@repr(C)\n\
                struct Pair {\n\
                \x20   x: i32,\n\
                }\n\
                function main(): void { let p = Pair { x: 1 }; print(p.x); }\n";
    let (frontend, src) = analyze(&scratch, text);

    let candidates = frontend.completion(src, after(text, "@", "re"));
    let repr = candidate(&candidates, "repr");
    assert_eq!(repr.kind, CompletionKind::Attribute);

    let hover = frontend
        .hover(src, text.find("repr(C)").unwrap() as u32)
        .expect("attribute hover");
    assert!(
        hover
            .documentation
            .as_deref()
            .is_some_and(|text| text.to_lowercase().contains("representation")),
        "{hover:?}"
    );
    assert!(
        hover
            .declaration
            .as_deref()
            .is_some_and(|text| text.contains("@repr")),
        "{hover:?}"
    );
}

#[test]
fn prelude_builtins_carry_signatures_and_documentation() {
    let scratch = Scratch::new("analysis-members-builtins");
    let text = "function main(): void {\n\
                \x20   let n = size_of<i32>();\n\
                \x20   let v = vec3(1.0, 2.0, 3.0);\n\
                \x20   print(n);\n\
                \x20   print(v.x);\n\
                }\n";
    let (frontend, src) = analyze(&scratch, text);

    let size_of = frontend
        .hover(src, after(text, "function main", "size_of") - 1)
        .expect("size_of hover");
    assert!(
        size_of
            .type_name
            .as_deref()
            .is_some_and(|signature| signature.contains("usize")),
        "{size_of:?}"
    );
    assert!(
        size_of
            .documentation
            .as_deref()
            .is_some_and(|documentation| documentation.contains("size")),
        "{size_of:?}"
    );

    let print = frontend
        .hover(src, after(text, "function main", "print(n)") - 4)
        .expect("print hover");
    assert!(
        print
            .documentation
            .as_deref()
            .is_some_and(|documentation| documentation.contains("Prints")),
        "{print:?}"
    );

    let candidates = frontend.completion(src, after(text, "function main", "size_of") - 1);
    let size_of = candidate(&candidates, "size_of");
    assert!(
        size_of
            .detail
            .as_deref()
            .is_some_and(|detail| detail.contains("usize")),
        "{size_of:?}"
    );
    let vec3 = candidate(&candidates, "vec3");
    assert!(
        vec3.detail
            .as_deref()
            .is_some_and(|detail| detail.contains("vec<T, 3>")),
        "{vec3:?}"
    );
}
