//! Exercise the same parser, resolution and declaration checks used by tn check.
use span::SourceMap;

fn diagnostics(text: &str) -> Vec<diag::Diagnostic> {
    let mut sm = SourceMap::new();
    let src = sm.add("phase63_ct.tn", text);
    let parsed = parser::parse(&sm, src);
    if !parsed.errors.is_empty() {
        return parsed.errors;
    }
    let resolved = resolve::resolve(&parsed.ast, src);
    assert!(resolved.errors.is_empty(), "{text}: {:?}", resolved.errors);
    ty::check_with(&parsed.ast, &resolved.defs, &resolved.res, true).errors
}

#[test]
fn accepts_straight_line_values_and_leaves_other_functions_alone() {
    let errors = diagnostics(include_str!("phase63_ct.tn"));
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn rejects_misplaced_markers_before_attributes_can_be_discarded() {
    for text in [
        "@constant_time import core.io;",
        "struct S { @constant_time value:u32, }",
        "struct S { @constant_time function f(x:u32):u32 { return x; } }",
        "function f():void { @constant_time let x = 1; }",
        "@group_attr(@constant_time, @test) function f():void {}",
    ] {
        assert!(
            diagnostics(text).iter().any(|d| d.code == "E3213"),
            "{text}"
        );
    }
}

#[test]
fn rejects_out_of_subset_code_even_when_unused() {
    for source in [
        "function f(x:u32):u32 { if (true) { return x; } return 0; }",
        "function f(x:u32):u32 { while (false) {} return x; }",
        "function f(x:u32):u32 { return (x & 0) | helper(x); }",
        "function f(x:u32):u32 { return x ^ global_value; }",
        "function f(x:u32):u32 { return x / 2; }",
        "function f(x:u32):u32 { return x + 1; }",
        "function f(x:u32):u32 { return x << x; }",
        "function f(x:u32):bool { return x == 0; }",
        "function f(x:bool):bool { return false && x; }",
        "function f(x:u32):u32 { let y = x; y = 0; return y; }",
        "function f(x:u32):u32 { return x; return x; }",
        "function f(x:u32):u32 { return words[x]; }",
        "export function f(x:u32):u32 { return x / 2; }",
        "internal function f(x:u32):u32 { return x / 2; }",
        "function f(x:u32):u32 { let unused = helper(x); return x; }",
        "function f(x:u32):u32 { let y = words[0]; return y; }",
        "function f(x:f64):f64 { return x; }",
        "function f(write x:u32):u32 { return x; }",
        "function f<T>(x:T):T { return x; }",
        "trusted function f(x:u32):u32 { return x; }",
        "extern(native) function f(x:u32):u32;",
        "@constant_time function f(x:u32):u32 { return x; }",
        "(1) function f(x:u32):u32 { return x; }",
        "struct Bad { x:u32, }",
    ] {
        let text = format!(
            "let global_value:u32 = 1; let words:[u32; 2] = [1,2];\n\
            function helper(x:u32):u32 {{ return x; }}\n\
            @constant_time {source}\nfunction main():void {{}}"
        );
        let errors = diagnostics(&text);
        assert!(
            errors
                .iter()
                .any(|d| d.code == "E3213" && d.labels.iter().any(|l| l.primary)),
            "{source}: {errors:?}"
        );
    }
}
