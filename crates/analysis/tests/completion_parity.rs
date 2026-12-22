use analysis::{AnalysisOptions, CompletionCandidate, Overlay, Project};
use test_support::scratch::Scratch;

fn complete(text: &str, needle: &str) -> Vec<CompletionCandidate> {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let scratch = Scratch::new(&format!(
        "completion-parity-{}",
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let path = scratch.path().join("main.tn");
    std::fs::write(&path, text).unwrap();
    let frontend =
        Project::new(&path, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&path).unwrap();
    let start = text.rfind(needle).unwrap();
    if let Some(dot) = needle.rfind('.') {
        frontend.completion(src, (start + dot + 1) as u32)
    } else {
        let byte = start + 1;
        let context = format!("{}.{}", &text[..byte], &text[byte..]);
        frontend.completion_with_text(src, (byte + 1) as u32, &context)
    }
}

fn has(items: &[CompletionCandidate], name: &str) -> bool {
    items.iter().any(|item| item.name == name)
}

#[test]
fn specialized_extensions_match_receiver_arguments() {
    let items = complete(
        "struct Box<T> { value: T }\n\
         extension Box<i32> { function integer(read self): i32 { return 1; } }\n\
         extension Box<bool> { function boolean(read self): bool { return true; } }\n\
         function test(read b: Box<i32>): void { let v = b.value; }",
        "b.value",
    );
    assert!(has(&items, "integer"), "{items:?}");
    assert!(!has(&items, "boolean"), "{items:?}");
}

#[test]
fn extension_where_filters_concrete_receiver() {
    let items = complete(
        "struct Box<T> { value: T }\n\
         extension<T> Box<T> where T.Size == 4 { function copy_only(read self): i32 { return 1; } }\n\
         function test(read b: Box<bool>): void { let v = b.value; }",
        "b.value",
    );
    assert!(!has(&items, "copy_only"), "{items:?}");
}

#[test]
fn receiver_arguments_instantiate_method_details() {
    let items = complete(
        "struct Box<T> { value: T }\n\
         extension<T> Box<T> { function echo(read self, read value: T): T { return value; } }\n\
         function test(read b: Box<i32>): void { let v = b.value; }",
        "b.value",
    );
    assert_eq!(
        items
            .iter()
            .find(|item| item.name == "echo")
            .unwrap()
            .detail
            .as_deref(),
        Some("function(value: i32): i32")
    );
}

#[test]
fn enum_extensions_use_the_same_checker_dispatch_as_struct_extensions() {
    let items = complete(
        "enum Color { Red, Blue }\n\
         extension Color { function code(read self): i32 { return 1; } }\n\
         function test(read c: Color): void { let v = c.code(); }",
        "c.code",
    );
    assert!(has(&items, "code"), "{items:?}");
}

#[test]
fn generic_enum_extensions_match_patterns_and_instantiate_details() {
    let items = complete(
        "enum Box<T> { Full(T), Empty }\n\
         extension<T> Box<T> { function echo(read self, value: T): T { return value; } }\n\
         extension Box<bool> { function boolean(read self): bool { return true; } }\n\
         function test(read b: Box<i32>): void { let v = b.echo(7); }",
        "b.echo",
    );
    assert!(!has(&items, "boolean"), "{items:?}");
    assert_eq!(
        items
            .iter()
            .find(|item| item.name == "echo")
            .unwrap()
            .detail
            .as_deref(),
        Some("function(value: i32): i32")
    );
}

#[test]
fn enum_completion_filters_methods_that_require_stronger_receiver_access() {
    let items = complete(
        "enum Color { Red, Blue }\n\
         extension Color {\n\
           function code(read self): i32 { return 1; }\n\
           function replace(write self): void { self = Color.Blue; }\n\
           function consume(move self): i32 { return 1; }\n\
         }\n\
         function test(read c: Color): void { let v = c.code(); }",
        "c.code",
    );
    assert!(has(&items, "code"), "{items:?}");
    assert!(!has(&items, "replace"), "{items:?}");
    assert!(!has(&items, "consume"), "{items:?}");
}

#[test]
fn associated_type_receivers_instantiate_details_and_filter_where() {
    let items = complete(
        "struct Box<T> { value: T }\n\
         extension<T> Box<T> {\n\
           function echo(read value: T): T where T.Size == 4 { return value; }\n\
           function unavailable(read value: T): T where T.Size == 1 { return value; }\n\
         }\n\
         function test(): void { let v = Box<i32>.echo(7); }",
        "Box<i32>.echo",
    );
    assert_eq!(
        items
            .iter()
            .find(|item| item.name == "echo")
            .unwrap_or_else(|| panic!("{items:?}"))
            .detail
            .as_deref(),
        Some("function(value: i32): i32")
    );
    assert!(!has(&items, "unavailable"), "{items:?}");
}

#[test]
fn associated_calls_enforce_the_same_predicates_as_completion() {
    for (tag, declaration, diagnostic) in [
        ("method", "extension<T> Box<T> { function echo(value: T): T where T.Size == 4 { return value; } }", "E4804"),
        ("block", "extension<T> Box<T> where T.Size == 4 { function echo(value: T): T { return value; } }", "E4803"),
    ] {
        let scratch = Scratch::new(&format!("associated-predicate-{tag}"));
        let path = scratch.path().join("main.tn");
        let text = format!("struct Box<T> {{ value: T }}\n{declaration}\nfunction test(): void {{ let v = Box<bool>.echo(true); }}");
        std::fs::write(&path, text).unwrap();
        let frontend = Project::new(&path, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
        assert!(frontend.diagnostics.iter().any(|error| error.code == diagnostic), "{diagnostic}: {:?}", frontend.diagnostics);
    }
}

#[test]
fn descriptor_type_receivers_keep_the_concrete_generic_arguments() {
    let items = complete(
        "struct Box<T> { value: T }\nstruct Row { value: Box<i32> }\n\
         extension<T> Box<T> { function echo(value: T): T { return value; } }\n\
         function test(): void { for field f of Row.Fields { let n = f.Type.echo(5); } }",
        "f.Type.echo",
    );
    assert_eq!(
        items
            .iter()
            .find(|item| item.name == "echo")
            .unwrap()
            .detail
            .as_deref(),
        Some("function(value: i32): i32")
    );
}

#[test]
fn const_generic_associated_functions_are_not_offered_while_checker_rejects_calls() {
    let items = complete(
        "struct Buffer<const N: usize> { values: [i32; N] }\n\
         extension<const N: usize> Buffer<N> { function count(): usize { return 0; } }\n\
         function test(): void { let n = Buffer<4>.Size; }",
        "Buffer<4>.Size",
    );
    assert!(!has(&items, "count"), "{items:?}");
}

#[test]
fn field_handles_offer_metadata_members() {
    let items = complete(
        "struct Point { x: i32 }\n\
         function test(): void { for field f of Point.Fields { let n = f.name; } }",
        "f.name",
    );
    for name in ["name", "index", "Type", "has_attr"] {
        assert!(has(&items, name), "missing {name}: {items:?}");
    }
}

#[test]
fn method_where_filters_only_the_unavailable_method() {
    let items = complete(
        "struct Box<T> { value: T }\n\
         extension<T> Box<T> {\n\
           function small(read self): i32 where T.Size == 1 { return 1; }\n\
           function large(read self): i32 where T.Size == 4 { return 4; }\n\
         }\n\
         function test(read b: Box<i32>): void { let v = b.value; }",
        "b.value",
    );
    assert!(has(&items, "large"), "{items:?}");
    assert!(!has(&items, "small"), "{items:?}");
}

#[test]
fn repeated_receiver_parameters_require_structural_equality() {
    let items = complete(
        "struct Pair<A, B> { first: A, second: B }\n\
         extension<T> Pair<T, T> { function equal_types(read self): i32 { return 1; } }\n\
         function test(read p: Pair<i32, bool>): void { let v = p.first; }",
        "p.first",
    );
    assert!(!has(&items, "equal_types"), "{items:?}");
}

#[test]
fn const_receiver_patterns_and_details_are_instantiated() {
    let items = complete(
        "struct Buffer<const N: usize> { values: [i32; N] }\n\
         extension<const N: usize> Buffer<N> where N > 2 {\n\
           function array(read self, read value: [i32; N]): [i32; N] { return value; }\n\
         }\n\
         extension Buffer<2> { function two(read self): i32 { return 2; } }\n\
         function test(read b: Buffer<4>): void { let read v = b.values; }",
        "b.values",
    );
    assert!(!has(&items, "two"), "{items:?}");
    assert_eq!(
        items
            .iter()
            .find(|item| item.name == "array")
            .unwrap()
            .detail
            .as_deref(),
        Some("function(value: [i32; 4]): [i32; 4]")
    );
}

#[test]
fn interface_receiver_arguments_instantiate_contract_details() {
    let items = complete(
        "interface Readable<T> { function get(read self): T; }\n\
         function test(read r: Readable<i32>): void { let v = r.get(); }",
        "r.get",
    );
    assert_eq!(
        items
            .iter()
            .find(|item| item.name == "get")
            .unwrap()
            .detail
            .as_deref(),
        Some("function(): i32")
    );
}

#[test]
fn item_handles_and_sets_offer_only_their_metadata() {
    let text = "build input parts = items_with_attribute(@part);\n\
        @part struct Point { x: i32 }\n\
        function test(): void {\n\
          let n = parts.count;\n\
          for item c of parts { let name = c.name; }\n\
        }";
    let items = complete(text, "c.name");
    for name in ["name", "IsFunction", "IsType", "Type"] {
        assert!(has(&items, name), "missing {name}: {items:?}");
    }
    assert!(!has(&items, "index"), "{items:?}");
    let items = complete(text, "parts.count");
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(items[0].name, "count");
}

#[test]
fn implements_methods_require_a_direct_import_of_the_defining_module() {
    let scratch = Scratch::new("completion-parity-implements");
    let main = scratch.path().join("main.tn");
    let library = scratch.path().join("library.tn");
    let bridge = scratch.path().join("bridge.tn");
    std::fs::write(
        &library,
        "export struct Point { x: i32 }\n\
        interface Named { function label(read self): i32; }\n\
        Point implements Named { function label(read self): i32 { return self.x; } }",
    )
    .unwrap();
    std::fs::write(
        &bridge,
        "import library;\nexport function make(): library.Point { return library.Point(1); }",
    )
    .unwrap();
    for (direct, import) in [(false, ""), (true, "import library;\n")] {
        let text = format!("import bridge;\n{import}function test(): void {{ let p = bridge.make(); let x = p.x; }}");
        std::fs::write(&main, &text).unwrap();
        let frontend =
            Project::new(&main, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
        assert!(
            frontend.diagnostics.is_empty(),
            "{:?}",
            frontend.diagnostics
        );
        let src = frontend.source_id(&main).unwrap();
        let items = frontend.completion(src, (text.rfind("p.x").unwrap() + 2) as u32);
        assert_eq!(has(&items, "label"), direct, "{items:?}");
    }
}

#[test]
fn inherited_class_details_follow_the_base_instantiation() {
    let items = complete(
        "class Base<T> {\n\
           value: T,\n\
           function get(read self): T { return self.value; }\n\
         }\n\
         class Derived<T> extends Base<T> {}\n\
         function test(read d: Derived<i32>): void { let n = d.get(); }",
        "d.get",
    );
    assert_eq!(
        items
            .iter()
            .find(|item| item.name == "get")
            .unwrap()
            .detail
            .as_deref(),
        Some("function(): i32")
    );
}

#[test]
fn inherited_const_base_details_preserve_the_ancestor_arguments() {
    let items = complete(
        "class Base<const N: usize> { values: [i32; N], function get(read self): [i32; N] { return self.values; } }\n\
         class Derived<const M: usize> extends Base<M> {}\n\
         function test(read d: Derived<4>): void { let a: [i32; 4] = d.get(); }",
        "d.get",
    );
    assert_eq!(
        items
            .iter()
            .find(|item| item.name == "get")
            .unwrap()
            .detail
            .as_deref(),
        Some("function(): [i32; 4]")
    );
    for receiver in ["Base<i32, 4>", "Derived<4, i32>", "Leaf"] {
        let text = format!(
            "class Base<T, const N: usize> {{ values: [T; N], function get(read self): [T; N] {{ return self.values; }} }}\n\
             class Derived<const M: usize, U> extends Base<U, M> {{}}\n\
             class Leaf extends Derived<4, i32> {{}}\n\
             function test(read d: {receiver}): void {{ let read n = d.values; }}"
        );
        let items = complete(&text, "d.values");
        assert_eq!(
            items
                .iter()
                .find(|item| item.name == "get")
                .unwrap()
                .detail
                .as_deref(),
            Some("function(): [i32; 4]"),
            "{receiver}: {items:?}"
        );
    }
}

#[test]
fn inherited_const_base_calls_and_constraints_use_the_same_arguments() {
    let items = complete(
        "class Base<T, const N: usize> {\n\
           values: [T; N],\n\
           function get(read self): [T; N] { return self.values; }\n\
           function four(read self): usize where N == 4 { return 4; }\n\
           function five(read self): usize where N == 5 { return 5; }\n\
         }\n\
         class Derived<const M: usize, U> extends Base<U, M> {}\n\
         class Leaf extends Derived<4, i32> {}\n\
         function test(read d: Leaf): void { let a: [i32; 4] = d.get(); let n = d.four(); }",
        "d.get",
    );
    assert_eq!(
        items
            .iter()
            .find(|item| item.name == "get")
            .unwrap()
            .detail
            .as_deref(),
        Some("function(): [i32; 4]")
    );
    assert!(has(&items, "four"));
    assert!(!has(&items, "five"));
}

#[test]
fn interface_defaults_use_the_implemented_arguments() {
    let items = complete(
        "interface Sized<T> { function size(read self, read x: T): usize { return size_of<T>(); } }\n\
         struct Point { x: i32 }\n\
         Point implements Sized<i32> {}\n\
         function test(read p: Point): void { let n = p.x; }", "p.x");
    assert_eq!(
        items
            .iter()
            .find(|item| item.name == "size")
            .unwrap()
            .detail
            .as_deref(),
        Some("function(x: i32): usize")
    );
}

#[test]
fn structural_metadata_has_the_normal_completion_order() {
    let items = complete(
        "struct Point { x: i32 }\n\
         function test(): void { for field f of Point.Fields { let n = f.name; } }",
        "f.name",
    );
    assert_eq!(
        items
            .iter()
            .map(|item| item.name.as_str())
            .collect::<Vec<_>>(),
        vec!["Type", "index", "name", "has_attr"]
    );
}

#[test]
fn extension_header_bounds_use_the_implemented_interface_arguments() {
    let text = "interface Value<T> { function value(read self): T; }\n\
        struct Number { n: i32 }\n\
        Number implements Value<i32> { function value(read self): i32 { return self.n; } }\n\
        struct Box<T> { value: T }\n\
        extension<T: Value<i32>> Box<T> { function integer_value(read self): i32 { return 1; } }\n\
        extension<T: Value<bool>> Box<T> { function boolean_value(read self): bool { return true; } }\n\
        function test(read b: Box<Number>): void { let read v = b.value; }";
    let items = complete(text, "b.value");
    assert!(has(&items, "integer_value"), "{items:?}");
    assert!(!has(&items, "boolean_value"), "{items:?}");
}

#[test]
fn method_generics_remain_available_before_call_arguments_exist() {
    let items = complete(
        "struct Box<T> { value: T }\n\
         extension<T> Box<T> {\n\
           function choose<U>(read self, read value: U): U where U.Size == 4 { return value; }\n\
         }\n\
         function test(read b: Box<i32>): void { let v = b.value; }",
        "b.value",
    );
    assert_eq!(
        items
            .iter()
            .find(|item| item.name == "choose")
            .unwrap()
            .detail
            .as_deref(),
        Some("function(value: U): U")
    );
}

#[test]
fn rejected_same_named_specialization_does_not_hide_the_matching_one() {
    let items = complete(
        "struct Box<T> { value: T }\n\
         extension Box<bool> { function get(read self): bool { return self.value; } }\n\
         extension Box<i32> { function get(read self): i32 { return self.value; } }\n\
         function test(read b: Box<i32>): void { let v = b.value; }",
        "b.value",
    );
    assert_eq!(
        items
            .iter()
            .find(|item| item.name == "get")
            .unwrap()
            .detail
            .as_deref(),
        Some("function(): i32")
    );
}

#[test]
fn field_type_descriptors_offer_type_members_on_nested_receivers() {
    let items = complete(
        "struct Value { n: i32 }\n\
         struct Row { value: Value }\n\
         function test(): void { for field f of Row.Fields { let n = f.Type.Size; } }",
        "f.Type.Size",
    );
    for name in ["Size", "Copyable", "field_count", "allocate"] {
        assert!(has(&items, name), "missing {name}: {items:?}");
    }
    assert!(
        !has(&items, "n"),
        "type receivers do not offer instance fields: {items:?}"
    );
}

#[test]
fn item_type_descriptors_offer_type_members_on_nested_receivers() {
    let items = complete(
        "build input parts = items_with_attribute(@part);\n\
         @part struct Value { n: i32 }\n\
         function test(): void { for item c of parts { when (c.IsType) { let n = c.Type.Size; } else {} } }",
        "c.Type.Size");
    for name in ["Size", "Copyable", "field_count", "allocate"] {
        assert!(has(&items, name), "missing {name}: {items:?}");
    }
}

#[test]
fn nested_item_set_count_receivers_use_the_count_value_type() {
    let items = complete(
        "build input parts = items_with_attribute(@part);\n\
         @part struct Value { n: i32 }\n\
         extension usize { function next(read self): usize { return self + 1; } }\n\
         function test(): void { let n = parts.count.next(); }",
        "parts.count.next",
    );
    assert!(has(&items, "next"), "{items:?}");
    assert!(!has(&items, "count"), "{items:?}");
}

#[test]
fn descriptor_members_are_shared_across_every_structural_iteration() {
    for (text, needle) in [
        ("enum Color { Red }\nstruct Value { n: i32 }\nstruct Row { color: Color, value: Value }\n\
          function test(): void { for field f of Row.Fields { let n = f.Type.Size; } }", "f.Type.Size"),
        ("build input parts = items_with_attribute(@part);\n\
          @part enum Color { Red }\n@part struct Value { n: i32 }\n\
          function test(): void { for item c of parts { when (c.IsType) { let n = c.Type.Size; } else {} } }", "c.Type.Size"),
    ] {
        let items = complete(text, needle);
        assert!(has(&items, "Size"), "{items:?}");
        for unavailable in ["Red", "allocate", "field_count", "variant_count"] {
            assert!(!has(&items, unavailable), "{unavailable} is not shared: {items:?}");
        }
    }
}

#[test]
#[ignore = "manual completion latency measurement; timings are not a CI assertion"]
fn completion_query_latency() {
    for (count, rejected) in [(1, 0), (16, 0), (64, 0), (64, 64)] {
        let scratch = Scratch::new(&format!("completion-latency-{count}-{rejected}"));
        let path = scratch.path().join("main.tn");
        let mut text = String::from("struct Box<T> { value: T }\nextension<T> Box<T> {\n");
        for index in 0..count {
            text.push_str(&format!(
                "function method{index}(read self, read value: T): T {{ return value; }}\n"
            ));
        }
        text.push_str("}\nextension Box<bool> {\n");
        for index in 0..rejected {
            text.push_str(&format!(
                "function excluded{index}(read self): bool {{ return true; }}\n"
            ));
        }
        text.push_str("}\nfunction test(read b: Box<i32>): void { let v = b.value; }\n");
        std::fs::write(&path, &text).unwrap();
        let frontend =
            Project::new(&path, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
        assert!(
            frontend.diagnostics.is_empty(),
            "{:?}",
            frontend.diagnostics
        );
        let src = frontend.source_id(&path).unwrap();
        let byte = (text.rfind("b.value").unwrap() + 2) as u32;
        for _ in 0..3 {
            std::hint::black_box(frontend.completion(src, byte));
        }
        let mut samples = Vec::new();
        for _ in 0..31 {
            let start = std::time::Instant::now();
            let items = frontend.completion(src, byte);
            samples.push(start.elapsed().as_secs_f64() * 1000.0);
            assert_eq!(
                items
                    .iter()
                    .filter(|item| item.name.starts_with("method"))
                    .count(),
                count
            );
            assert!(!items.iter().any(|item| item.name.starts_with("excluded")));
            assert!(items
                .iter()
                .filter(|item| item.name.starts_with("method"))
                .all(|item| item.detail.as_deref() == Some("function(value: i32): i32")));
            std::hint::black_box(items);
        }
        eprintln!("completion methods={count}, rejected={rejected}, samples_ms={samples:?}");
        samples.sort_by(f64::total_cmp);
        eprintln!(
            "completion methods={count}, rejected={rejected}, median_ms={:.3}, p95_ms={:.3}",
            samples[15], samples[29]
        );
    }
}
