//! Unit tests of the checker (moved out of `check/mod.rs`, CR-ty-14).

use super::*;
use parser::parse;
use span::SourceMap;

#[test]
fn a_slice_element_move_is_refused_because_the_view_is_move_only() {
    // Phase 54 rev 17 (54-B1): `Slice<T>` is move-only, so moving an element
    // out of a fixed array through an index is E5408; a `read` projection
    // (`a[0].len()`) still borrows and is accepted.
    let (result, _) =
        check_text("function f(a: [Slice<i32>; 2]): void { let s = a[0]; print(s.len()); }");
    assert!(
        result.errors.iter().any(|d| d.code == "E5408"),
        "{:?}",
        result.errors
    );
    let (ok, _) = check_text("function f(a: [Slice<i32>; 2]): void { print(a[0].len()); }");
    assert!(ok.errors.is_empty(), "{:?}", ok.errors);
}

/// Number of E0501 warnings; asserts the source has no error-level diagnostic.
fn e0501_warnings(text: &str) -> usize {
    let (result, _) = check_text(text);
    assert!(
        result.errors.iter().all(|d| d.level != diag::Level::Error),
        "{:?}",
        result.errors
    );
    result.errors.iter().filter(|d| d.code == "E0501").count()
}

/// CR-ty-10: an unannotated binding whose type never closes is E0306 at the
/// binding (it used to survive as an `Infer` that downstream zeroed).
#[test]
fn an_open_binding_is_e0306() {
    for src in [
        "function main(): void { let o = none; print(0); }",
        "function main(): void { let r = Ok(1); print(0); }",
    ] {
        let (result, _) = check_text(src);
        assert!(
            result.errors.iter().any(|d| d.code == "E0306"),
            "{src}: {:?}",
            result.errors
        );
    }
    // A numeric literal still defaults, and an annotation closes the type.
    for src in [
        "function main(): void { let x = 1; print(x); }",
        "function main(): void { let o: i32? = none; print(0); }",
    ] {
        let (result, _) = check_text(src);
        assert!(
            result.errors.iter().all(|d| d.code != "E0306"),
            "{src}: {:?}",
            result.errors
        );
    }
}

/// Phase-03 §8 (CR-ty-10): the property "after checking, no `Infer`
/// remains (walk the type table)" over the shapes that mint inference
/// variables — numeric literals, generic calls, struct literals, closures,
/// vectors — and the sweep's own detection.
#[test]
fn no_inference_variable_survives_a_successful_check() {
    for src in [
        "function main(): void { let x = 1; let y = 2.5; print(x); print(y); }",
        "struct Box<T> { value: T }\n\
         function pick<T>(v: T): T { return v; }\n\
         function main(): void { let b = Box(1); print(pick(b.value)); }",
        "function main(): void { let f: function(i32) -> i32 = (x: i32) => x + 1; print(f(2)); }",
        "function main(): void { let v = vec3(1.0, 2.0, 3.0); print(dot(v, v)); }",
        "function main(): void { let o: i32? = none; if (let x = o) { print(x); } }",
        "function main(): void { let xs = [1, 2, 3]; print(xs[0]); }",
    ] {
        let (result, _) = check_text(src);
        assert!(
            result.errors.iter().all(|d| d.level != diag::Level::Error),
            "{src}: {:?}",
            result.errors
        );
        assert!(
            unbound_infers(&result).is_empty(),
            "{src}: {:?}",
            unbound_infers(&result)
        );
    }

    // The sweep really detects a surviving variable, so an empty result
    // above is evidence and not a no-op.
    let (mut result, _) = check_text("function main(): void { let x = 1; }");
    let leaked = result.cx.fresh();
    let node = result.types.keys().next().copied().expect("a type entry");
    result.types.insert(node, leaked);
    assert_eq!(unbound_infers(&result), vec![result.cx.resolve(leaked)]);
}

#[test]
fn e0501_reports_the_first_unreachable_statement_once() {
    // Phase 05 §7 (E0501): the warning anchors at the first statement after a
    // `return`; later statements of the same block are not reported again.
    assert_eq!(
        e0501_warnings("function f(): i32 {\n    return 1;\n    print(2);\n    return 3;\n}"),
        1
    );
}

#[test]
fn e0501_is_silent_on_reachable_code() {
    // A `break` leaves its own loop, a partly returning `if` falls through, and a
    // `while` on a non-literal condition can end: none of these is unreachable.
    for src in [
        "function f(c: bool): i32 {\n    while (true) {\n        if (c) { break; }\n    }\n    return 0;\n}",
        "function f(c: bool): i32 {\n    if (c) { return 1; }\n    return 2;\n}",
        "function f(c: bool): i32 {\n    while (c) { return 1; }\n    return 0;\n}",
    ] {
        assert_eq!(e0501_warnings(src), 0, "{src}");
    }
}

#[test]
fn e0501_is_not_raised_after_a_non_exhaustive_match() {
    // `Blue` falls through the match (E0311), so the statement after it is reachable:
    // the warning must not claim otherwise.
    let src = "enum Color { Red, Green, Blue }\n\
               function f(c: Color): i32 {\n    match (c) {\n        .Red() => { return 1; },\n        .Green() => { return 2; },\n    }\n    return 0;\n}";
    let (result, _) = check_text(src);
    assert!(
        result.errors.iter().any(|d| d.code == "E0311"),
        "{:?}",
        result.errors
    );
    assert!(
        result.errors.iter().all(|d| d.code != "E0501"),
        "{:?}",
        result.errors
    );
}

fn check_text_move(text: &str) -> CheckResult {
    let mut sm = SourceMap::new();
    let src = sm.add("t.tn", text);
    let parsed = parser::parse_with(
        &sm,
        src,
        parser::ParseFeatures {
            partial_moves: true,
        },
    );
    assert!(parsed.errors.is_empty(), "parse: {:?}", parsed.errors);
    let resolved = resolve::resolve(&parsed.ast, src);
    assert!(resolved.errors.is_empty(), "resolve: {:?}", resolved.errors);
    check(&parsed.ast, &resolved.defs, &resolved.res)
}

#[test]
fn a_constant_index_element_move_is_refused() {
    // Phase 54 §2.7 item 2 (rev 7): a consuming use of a non-`Copyable` element
    // through an index is E5408 whatever the index, and so is the `move(...)` form.
    // A `Copyable` element without storage may still be moved.
    for src in [
        "struct C { s: [i32] }\n\
         function f(a: [C; 2]): void { let move s = a[0]; print(s.s); }",
        "struct C { s: [i32] }\n\
         function f(a: [C; 2], i: i32): void { let move s = a[i]; print(s.s); }",
        "struct C { s: [i32] }\n\
         function f(a: [C; 2]): void { let s = move(a[0]); print(s.s); }",
    ] {
        let bad = check_text_move(src);
        assert!(
            bad.errors.iter().any(|e| e.code == "E5408"),
            "{src}: {:?}",
            bad.errors
        );
    }
    let ok = check_text_move(
        "function f(a: [i32; 2]): i32 { let move s = a[0]; return s + move(a[1]); }",
    );
    assert!(ok.errors.is_empty(), "{:?}", ok.errors);
}

fn check_text(text: &str) -> (CheckResult, Vec<Diagnostic>) {
    let mut sm = SourceMap::new();
    let src = sm.add("t.tn", text);
    let parsed = parse(&sm, src);
    assert!(parsed.errors.is_empty(), "parse: {:?}", parsed.errors);
    let resolved = resolve::resolve(&parsed.ast, src);
    assert!(resolved.errors.is_empty(), "resolve: {:?}", resolved.errors);
    let result = check(&parsed.ast, &resolved.defs, &resolved.res);
    (result, Vec::new())
}

/// True when a `TyKind::Param` is reachable from `ty` (test-side mirror of
/// `Checker::substitution_is_concrete`).
fn ty_has_param(cx: &TyCtx, ty: TyId, depth: u32) -> bool {
    if depth > 64 {
        return false;
    }
    let resolved = cx.resolve(ty);
    match cx.kind(resolved) {
        TyKind::Param(_) => true,
        TyKind::Struct(_, s) | TyKind::Enum(_, s) => {
            s.types().iter().any(|t| ty_has_param(cx, *t, depth + 1))
        }
        TyKind::Tuple(s) => s.iter().any(|t| ty_has_param(cx, *t, depth + 1)),
        TyKind::Slice(e) | TyKind::OwnedSlice(e) | TyKind::Array(e, _) | TyKind::Optional(e) => {
            ty_has_param(cx, *e, depth + 1)
        }
        TyKind::Result(a, b) => ty_has_param(cx, *a, depth + 1) || ty_has_param(cx, *b, depth + 1),
        _ => false,
    }
}

#[test]
fn nominal_type_with_pending_const_argument_is_not_concrete() {
    let (result, _) = check_text(
        "struct Pair<const N: usize> { data: [i32; N] }
         function f<const N: usize>(a: Pair<N>, b: Pair<2>): void {}",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let sig = result
        .tables
        .fn_sigs
        .values()
        .find(|sig| sig.params.len() == 2)
        .unwrap();
    assert!(!crate::is_concrete(&result.cx, sig.params[0]));
    assert!(crate::is_concrete(&result.cx, sig.params[1]));
}

#[test]
fn const_enum_layout_uses_the_complete_instance_key() {
    let (result, _) = check_text(
        "enum Packet<T, const N: usize> { Empty, Data([T; N]) }
         function f(a: Packet<i32, 2>, b: Packet<i32, 5>): void {}",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let mut sizes = Vec::new();
    for inst in &result.struct_instances {
        let args = GenericArgs {
            types: inst.substs.clone(),
            consts: inst.consts.clone(),
        };
        let layout = crate::enum_layout(&result.tables, &result.cx, inst.def, &args);
        sizes.push(layout.payload_size);
    }
    sizes.sort();
    assert_eq!(sizes, [8, 20]);
}

#[test]
fn const_generic_instances_are_distinct_per_const_argument() {
    // Phase 54 §2.1 item 1 / §27: `Fixed<i32, 3>` and `Fixed<i32, 4>` are two
    // concrete instances, not one — same type arguments, different const
    // argument. Before the registry keys on the const channel they collide.
    let (result, _) = check_text(
        "struct Fixed<T, const N: usize> { first: T }\n\
         function g(a: Fixed<i32, 3>, b: Fixed<i32, 4>): i32 { return a.first + b.first; }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(
        result.struct_instances.len(),
        2,
        "{:?}",
        result.struct_instances
    );
}

#[test]
fn const_generic_function_calls_are_distinct_per_const_argument() {
    // Phase 54 §27: a generic `f<T, const N: usize>` instantiated at two `N`
    // values creates two concrete instances (same type argument, different
    // const argument).
    let (result, _) = check_text(
        "function f<T, const N: usize>(x: T): T { return x; }\n\
         function g(): i32 { return f<i32, 3>(1) + f<i32, 4>(2); }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(result.instances.len(), 2, "{:?}", result.instances);
}

#[test]
fn a_named_const_argument_resolves_to_its_value() {
    // Phase 54 §2.3 item 1: a `const` declaration is a legal const producer.
    // `Foo<i32, 4>` and `Foo<i32, FLAG>` (FLAG = 4) are one instance.
    let (result, _) = check_text(
        "const FLAG: usize = 4;\n\
         struct Foo<T, const N: usize> { x: T }\n\
         function g(a: Foo<i32, 4>, b: Foo<i32, FLAG>): i32 { return a.x + b.x; }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(
        result.struct_instances.len(),
        1,
        "{:?}",
        result.struct_instances
    );
}

#[test]
fn an_array_literal_types_against_a_fixed_array_target() {
    // Phase 54 §2.6 item 1: a fixed-array literal against an `[T; N]` target.
    let (result, _) = check_text("function f(): void { let x: [i32; 3] = [1, 2, 3]; }");
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn an_array_literal_with_the_wrong_count_is_e5404() {
    let (result, _) = check_text("function f(): void { let x: [i32; 3] = [1, 2]; }");
    assert!(
        result.errors.iter().any(|e| e.code == "E5404"),
        "{:?}",
        result.errors
    );
}

#[test]
fn a_constant_index_outside_the_fixed_length_is_e0301() {
    // Phase 54 §2.8 item 2: a constant index outside `N` (including `0` at
    // `N = 0`) is **E0301**.
    let (result, _) = check_text("function f(x: [i32; 3]): i32 { return x[5]; }");
    assert!(
        result.errors.iter().any(|e| e.code == "E0301"),
        "{:?}",
        result.errors
    );
    let (zero, _) = check_text("function f(x: [i32; 0]): i32 { return x[0]; }");
    assert!(
        zero.errors.iter().any(|e| e.code == "E0301"),
        "{:?}",
        zero.errors
    );
    // A54-04: a named `const` index is as constant as an integer literal
    // (Phase 54 §2.8 item 2, "after substitution").
    let (named, _) = check_text(
        "const K: usize = 5;\n\
         function f(x: [i32; 3]): i32 { return x[K]; }",
    );
    assert!(
        named.errors.iter().any(|e| e.code == "E0301"),
        "{:?}",
        named.errors
    );
}

#[test]
fn a_named_const_array_length_converges() {
    // Phase 54 §2.10 item 2: a `const` value and an array length converge on
    // one normalized representation — `[i32; N3]` (N3 = 3) and `[1, 2, 3]`
    // are the same `Array<i32, 3>`.
    let (result, _) = check_text(
        "const N3: usize = 3;\n\
         function f(): i32 { let x: [i32; N3] = [1, 2, 3]; return x[0]; }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn aligned_ptr_accepts_a_legal_alignment() {
    // Phase 54 §2.11: `AlignedPtr<T, N>` for a legal (positive power of two)
    // `N`; the alignment is part of the type.
    let (result, _) =
        check_text("trusted function f(p: AlignedPtr<u8, 8>): AlignedPtr<u8, 8> { return p; }");
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn aligned_ptr_with_an_illegal_alignment_is_e5405() {
    // Phase 54 §2.11 / §4: a non-power-of-two or zero `N` is **E5405**.
    for n in ["3", "0", "6"] {
        let (result, _) = check_text(&format!(
            "trusted function f(p: AlignedPtr<u8, {n}>): void {{}}"
        ));
        assert!(
            result.errors.iter().any(|e| e.code == "E5405"),
            "N = {n}: {:?}",
            result.errors
        );
    }
}

#[test]
fn aligned_ptr_alignments_are_part_of_identity() {
    // Phase 54 §2.11: the alignment participates in identity — two different
    // alignments are two distinct types that coexist without a conflict.
    let (result, _) =
        check_text("trusted function f(a: AlignedPtr<i32, 4>, b: AlignedPtr<i32, 8>): void {}");
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn a_concrete_array_length_is_a_canonical_const_term() {
    // Phase 54 symbolic-const layer 1: `TyKind::Array` carries a `ConstTerm`;
    // a concrete length round-trips through `ConstTerm::usize`/`as_usize`,
    // while a parameter term is not a concrete value.
    use crate::const_generic::{as_usize, ConstTerm};
    assert_eq!(as_usize(&ConstTerm::usize(3)), Some(3));
    assert_eq!(as_usize(&ConstTerm::usize(0)), Some(0));
    assert_eq!(as_usize(&ConstTerm::Param(0)), None);
}

#[test]
fn a_const_parameter_is_a_legal_array_length() {
    // Phase 54 symbolic-const layers 2–3: a const parameter is a legal field
    // length (`[i32; N]`) and is not an error at the generic declaration
    // (§56); it becomes concrete only after monomorphization substitutes it.
    let (result, _) = check_text("struct Buf<const N: usize> { data: [i32; N] }");
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn a_const_argument_substitutes_into_a_field_length() {
    // Phase 54 symbolic-const layer 4: `Buf<3>`'s field `[i32; N]` substitutes
    // to `[i32; 3]` in the instance registry at monomorphization.
    let (result, _) = check_text(
        "struct Buf<const N: usize> { data: [i32; N] }\n\
         function main(): void { let b = Buf<3>([1, 2, 3]); }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let field = result
        .struct_instances
        .iter()
        .find(|i| !i.fields.is_empty())
        .map(|i| i.fields[0])
        .expect("a registered struct instance with fields");
    match result.cx.kind(result.cx.resolve(field)).clone() {
        TyKind::Array(_, n) => assert_eq!(crate::const_generic::as_usize(&n), Some(3)),
        other => panic!("expected a concrete array field, got {other:?}"),
    }
}

#[test]
fn a_generic_call_substitutes_a_const_parameter_in_its_signature() {
    // Phase 54 symbolic-const layer 4c: `first<3>(b)` where `first<const N>`
    // takes `Buf<N>` — the call's signature substitutes `N`, so the concrete
    // `Buf<3>` argument matches (without it the call is E0301).
    let (result, _) = check_text(
        "struct Buf<const N: usize> { data: [i32; N] }\n\
         function first<const N: usize>(b: Buf<N>): i32 { return b.data[0]; }\n\
         function main(): void { let b = Buf<3>([1, 2, 3]); let x = first<3>(b); }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn a_const_generic_extend_block() {
    // Phase 48 I3 / Phase 54 §6 I5: `extension<const N: usize> Buf<N>` — a
    // const-generic block generic with the const parameter in the receiver.
    let (result, _) = check_text(
        "struct Buf<const N: usize> { data: [i32; N] }\n\
         extension<const N: usize> Buf<N> {\n\
             function first(self): i32 { return self.data[0]; }\n\
         }\n\
         function main(): void { let b = Buf<3>([1, 2, 3]); let x = b.first(); }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn a_const_predicate_is_evaluated_after_substitution() {
    // Phase 54 §2.4: `where N > 0` — a const comparison over a const
    // parameter, checked after substitution at the instantiation.
    let (ok, _) = check_text(
        "function f<const N: usize>(x: i32): i32 where N > 0 { return x; }\n\
         function main(): void { let y = f<3>(1); }",
    );
    assert!(ok.errors.is_empty(), "{:?}", ok.errors);
    let (bad, _) = check_text(
        "function f<const N: usize>(x: i32): i32 where N > 0 { return x; }\n\
         function main(): void { let y = f<0>(1); }",
    );
    assert!(
        bad.errors.iter().any(|e| e.code == "E4201"),
        "{:?}",
        bad.errors
    );
}

#[test]
fn a_consuming_element_move_is_e5408() {
    // Phase 54 §2.7 item 2 / rev 5: a `let` that owns a non-`Copyable`
    // element through an index is rejected, whatever the index; a Copyable
    // element is unaffected.
    let (bad, _) = check_text(
        "struct C { s: [i32] }\n\
         function f(a: [C; 2]): void { let s = a[0]; }",
    );
    assert!(
        bad.errors.iter().any(|e| e.code == "E5408"),
        "{:?}",
        bad.errors
    );
    let (ok, _) = check_text("function f(a: [i32; 2]): void { let s = a[0]; }");
    assert!(ok.errors.is_empty(), "{:?}", ok.errors);
}

#[test]
fn an_omitted_const_argument_is_e5406() {
    // Phase 54 §2.5: a const parameter is not inferred (structural inference
    // needs a parameter type that names it, which no surface produces yet), so
    // an omitted const argument is **E5406**.
    let (result, _) = check_text(
        "function f<T, const N: usize>(x: T): T { return x; }\n\
         function g(): i32 { return f(1); }",
    );
    assert!(
        result.errors.iter().any(|e| e.code == "E5406"),
        "{:?}",
        result.errors
    );
}

#[test]
fn a_partial_explicit_list_reports_e3506_without_e5406() {
    // Phase 54 rev 2: `f<i32>` for `f<T, const N>` miscounts the whole
    // generic list, so the existing E3506 fires and E5406 stays silent —
    // one omission is one diagnostic, not two.
    let (result, _) = check_text(
        "function f<T, const N: usize>(x: T): T { return x; }\n\
         function g(): i32 { return f<i32>(1); }",
    );
    assert!(
        result.errors.iter().any(|e| e.code == "E3506"),
        "{:?}",
        result.errors
    );
    assert!(
        result.errors.iter().all(|e| e.code != "E5406"),
        "{:?}",
        result.errors
    );
}

#[test]
fn a_non_constant_const_argument_is_e5407() {
    // Phase 54 §2.3 item 2: a const argument must be compile-time known. A
    // name that is neither a declared const parameter nor a const expression
    // is **E5407**, never a fabricated value.
    let (result, _) = check_text(
        "struct S { x: i32 }\n\
         function f<T, const N: usize>(x: T): T { return x; }\n\
         function g(): i32 { return f<i32, S>(1); }",
    );
    assert!(
        result.errors.iter().any(|e| e.code == "E5407"),
        "{:?}",
        result.errors
    );
}

#[test]
fn a_negative_array_length_is_e5403() {
    // Phase 54 §2.2 item 4: a fixed-array length must be a non-negative
    // compile-time integer; `Array<u8, -1>` is **E5403**.
    let (result, _) = check_text("function f(x: [i32; -1]): i32 { return 0; }");
    assert!(
        result.errors.iter().any(|e| e.code == "E5403"),
        "{:?}",
        result.errors
    );
}

#[test]
fn a_negative_const_argument_is_e5402() {
    // Phase 54 §2.2 item 2: a signed const argument is rejected with **E5402**
    // (the v1 const domain is `usize`).
    let (result, _) = check_text(
        "function f<T, const N: usize>(x: T): T { return x; }\n\
         function g(): i32 { return f<i32, -1>(1); }",
    );
    assert!(
        result.errors.iter().any(|e| e.code == "E5402"),
        "{:?}",
        result.errors
    );
}

#[test]
fn a_non_usize_named_const_argument_is_e5402() {
    // Phase 54 §2.2 item 2: a const argument's declared type must be
    // `usize`; `const K: i32 = 4` was accepted silently (A54-05).
    let (result, _) = check_text(
        "struct Buf<const N: usize> { data: [i32; N] }\n\
         const K: i32 = 4;\n\
         function main(): i32 { let b = Buf<K>([1, 2, 3, 4]); return b.data[0]; }",
    );
    assert!(
        result.errors.iter().any(|e| e.code == "E5402"),
        "{:?}",
        result.errors
    );
}

#[test]
fn infers_integer_literal_as_i32() {
    let (result, _) = check_text("function f(): void { let age = 30; }");
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn arithmetic_typechecks() {
    let (result, _) = check_text("function f(a: i32, b: i32): i32 { return a + b * 2; }");
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn assignment_type_mismatch_reports_e0301() {
    let (result, _) = check_text("function f(): void { let age = 30; age = \"30\"; }");
    assert!(result.errors.iter().any(|e| e.code == "E0301"));
}

/// A03-15/A03-16/A03-17/A22-09: the message text is the guard here (the
/// fixture directives match codes only), and each mistake is one error.
#[test]
fn builtin_mistake_messages_are_single_and_named() {
    let (result, _) =
        check_text("function f(): void { let s: string = \"a\"; let t = s.to_upper(); print(t); }");
    let msgs: Vec<_> = result.errors.iter().map(|e| e.message.clone()).collect();
    assert_eq!(
        msgs,
        vec!["no method `to_upper` on type `string`"],
        "{msgs:?}"
    );

    let (result, _) = check_text("function f(): void { let t = 5.foo(); print(t); }");
    assert!(
        result
            .errors
            .iter()
            .any(|e| e.message == "no method `foo` on type `i32`"),
        "{:?}",
        result.errors
    );

    let (result, _) = check_text(
        "function parse(t: string): Result<i32, string> { return Ok(1); }\n\
         function f(): void { let n: i32 = parse(\"4\") + 1; print(n); }",
    );
    assert_eq!(result.errors.len(), 1, "{:?}", result.errors);
    assert!(result.errors[0].message.contains("`Result<i32, string>`"));

    let (result, _) =
        check_text("function f(): void { let g: string = \"hi \" + \"there\"; print(g); }");
    assert_eq!(result.errors.len(), 1, "{:?}", result.errors);
    assert!(result.errors[0]
        .message
        .contains("`+` is not defined for the type `string`"));

    let (result, _) = check_text("function f(): void { let x: Result<i32> = Ok(1); }");
    assert!(
        result
            .errors
            .iter()
            .any(|e| e.message == "type `Result` takes 2 type argument(s), 1 supplied"),
        "{:?}",
        result.errors
    );
}

#[test]
fn unary_and_arithmetic_require_numeric_operands() {
    // Phase 03 §5.4a/b (A03-07): `-true`, `-"a"`, `~"a"`, `~1.5`, and
    // `true + false` used to be accepted.
    for src in [
        "function f(): void { let x = -true; }",
        "function f(): void { let x = -\"a\"; }",
        "function f(): void { let x = ~\"a\"; }",
        "function f(): void { let x = ~1.5; }",
        "function f(): void { let x = true + false; }",
    ] {
        let (result, _) = check_text(src);
        assert!(
            result.errors.iter().any(|e| e.code == "E0301"),
            "{src}: {:?}",
            result.errors
        );
    }
}

#[test]
fn range_bounds_must_be_numeric() {
    // Phase 03 §5.4l (A03-08): `"a".."b"`, `true..false` used to be
    // accepted and E0310 was never emitted.
    for src in [
        "function f(): void { let r = \"a\"..\"b\"; }",
        "function f(): void { let r = true..false; }",
    ] {
        let (result, _) = check_text(src);
        assert!(
            result.errors.iter().any(|e| e.code == "E0310"),
            "{src}: {:?}",
            result.errors
        );
    }
    let (result, _) = check_text("function f(): void { let r = 1..3; }");
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn is_requires_a_runtime_testable_scrutinee() {
    // Phase 03 §5.4g (A03-09): a scalar scrutinee has no runtime test.
    let (result, _) = check_text("function f(): void { let x = 5; let b = x is i32; }");
    assert!(
        result.errors.iter().any(|e| e.code == "E0301"),
        "{:?}",
        result.errors
    );
    let (result, _) = check_text(
        "enum E { A }\n\
         function f(e: E): void { if (e is E) { print(1); } }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn for_of_a_scalar_is_not_iterable() {
    // Phase 03 §5.9 (A03-10): an integer literal is an inference variable
    // at this point, but it will become a scalar, not an iterable.
    let (result, _) = check_text("function f(): void { for j of 5 { print(j); } }");
    assert!(
        result.errors.iter().any(|e| e.code == "E2401"),
        "{:?}",
        result.errors
    );
    let (result, _) = check_text("function f(): void { for j of 0..3 { print(j); } }");
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn non_bool_condition_reports_e0309() {
    let (result, _) = check_text("function f(): void { if (10) { } }");
    assert!(result.errors.iter().any(|e| e.code == "E0309"));
    assert!(!result.errors.iter().any(|e| e.code == "E0301"));
}

#[test]
fn bool_condition_ok() {
    let (result, _) = check_text("function f(a: i32): void { if (a > 0) { } }");
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn struct_field_types() {
    let (result, _) = check_text(
        "struct User { name: string, age: i32 }\n\
         function f(u: User): string { return u.name; }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn optional_narrowing_via_if_let() {
    let (result, _) = check_text(
        "struct User { name: string }\n\
         function f(opt: User?): string { if (let u = opt) { return u.name; } return \"\"; }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn narrowing_via_is() {
    let (result, _) = check_text(
        "struct User { name: string }\n\
         function f(value: unknown): string { if (value is User) { return value.name; } return \"\"; }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn result_and_try() {
    let (result, _) = check_text(
        "function load(): Result<i32, i32> { return Ok(1); }\n\
         function f(): Result<i32, i32> { let data = try load() else return; return Ok(data); }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn try_on_non_result_reports_e0307() {
    let (result, _) = check_text("function f(): i32 { let x = try 1 else return; return x; }");
    assert!(result.errors.iter().any(|e| e.code == "E0307"));
}

// -- aggregate/`string` program-storage contents (Phase 45 inc. 8, G12) --

#[test]
fn aggregate_storage_initializers_fold_and_conform() {
    let (result, _) = check_text(
        "struct P { v: i32, w: i32, }\n\
         let origin = P(1, 2);\n\
         let derived = origin.v + 10;\n\
         let pair = (3, \"x\");\n\
         let nums = [1, 2, 3];\n\
         function main(): void { print(derived); print(pair.0); print(nums[1]); }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    // Folded aggregate storages: struct (2 elems), tuple (2 elems), and
    // the slice-shaped array literal (3 elems); the projection-derived
    // global folds to a scalar.
    let mut shapes: Vec<usize> = result
        .tables
        .global_values
        .values()
        .filter_map(|v| match v {
            ConstVal::Aggregate(elems) => Some(elems.len()),
            _ => None,
        })
        .collect();
    shapes.sort_unstable();
    assert_eq!(shapes, vec![2, 2, 3], "{:?}", result.tables.global_values);
    // The tuple's second element is the folded `string` content.
    assert!(
        result.tables.global_values.values().any(|v| matches!(
            v,
            ConstVal::Aggregate(elems)
                if elems.len() == 2 && matches!(elems[1], ConstVal::Str(_))
        )),
        "{:?}",
        result.tables.global_values
    );
}

#[test]
fn aggregate_const_declaration_still_reports_e4213() {
    // Aggregate folding is a *storage* extension: a `const` keeps the
    // exact not-foldable path (recorded G10 boundary).
    let (result, _) = check_text("const AGG = (1, 2);\nfunction main(): void { print(1); }");
    assert!(result.errors.iter().any(|e| e.code == "E4213"));
    assert!(
        result.tables.const_values.is_empty(),
        "{:?}",
        result.tables.const_values
    );
}

#[test]
fn const_from_type_size_producer_folds() {
    // Phase 54 §2.1 item 1: the `Type.Size`/`Type.Align` producer converges
    // into the const-value position (`const N = Point.Size;`).
    let (result, _) = check_text(
        "struct Point { x: i32, y: i32 }\n\
         const SIZE: usize = Point.Size;\n\
         const ALIGN: usize = Point.Align;\n\
         function main(): void { print(SIZE); print(ALIGN); }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let mut vals: Vec<i64> = result
        .tables
        .const_values
        .values()
        .filter_map(|v| match v {
            ConstVal::Int(n) => Some(*n),
            _ => None,
        })
        .collect();
    vals.sort_unstable();
    assert_eq!(vals, vec![4, 8], "{:?}", result.tables.const_values);
}

#[test]
fn string_global_folds_but_type_mismatch_stays_e4502() {
    let (ok, _) = check_text("let s: string = \"hi\";\nfunction main(): void {}");
    assert!(ok.errors.is_empty(), "{:?}", ok.errors);
    assert!(ok
        .tables
        .global_values
        .values()
        .any(|v| matches!(v, ConstVal::Str(_))));
    let (bad, _) = check_text("let w: i32 = \"nope\";\nfunction main(): void {}");
    assert!(bad.errors.iter().any(|e| e.code == "E4502"));
}

#[test]
fn needs_drop_local_static_reports_exactly_one_e4510() {
    // The frozen §7 gate fires once; the old scalar-only list no longer
    // adds a second, spurious E4502. (S17: a `string` static is eligible now,
    // so the refused storage is a slice.)
    let (result, _) =
        check_text("function main(): void { static let s: [i32] = [1, 2]; print(s[0]); }");
    let e4510 = result.errors.iter().filter(|e| e.code == "E4510").count();
    let e4502 = result.errors.iter().filter(|e| e.code == "E4502").count();
    assert_eq!((e4510, e4502), (1, 0), "{:?}", result.errors);
}

#[test]
fn generic_struct_global_folds_against_annotation() {
    let (result, _) = check_text(
        "struct Boxed<T> { value: T, }\n\
         let b: Boxed<i32> = Boxed(3);\n\
         function main(): void { print(b.value); }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert!(result.tables.global_values.values().any(|v| matches!(
        v,
        ConstVal::Aggregate(elems) if elems.len() == 1
    )));
}

#[test]
fn range_typechecks() {
    let (result, _) = check_text("function f(): void { let r = 0..10; for x of r { print(x); } }");
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn nested_payload_literal_leaves_variant_uncovered() {
    // A46-11: `.Pair(a, 0)` covers only the `Pair` values whose second field is 0.
    let (result, _) = check_text(
        "enum Shape { Pair(i32, i32), Circle }
         function f(read s: Shape): i32 {
             match (s) { .Pair(a, 0) => { return a; }, .Circle => { return 0; }, }
         }",
    );
    assert!(
        result.errors.iter().any(|e| e.code == "E0311"),
        "{:?}",
        result.errors
    );
}

#[test]
fn nested_payload_arms_cover_variant_together() {
    // A46-11: a literal arm plus a binding arm covers the variant; an or-pattern
    // payload of nested variants covers its variant with the next arm.
    let (result, _) = check_text(
        "enum Dir { Up, Down }
         enum Cmd { Move(Dir, i32), Stop }
         function f(read s: Cmd): i32 {
             match (s) { .Move(.Up | .Down, let n) => { return n; }, .Stop => { return 0; }, }
         }
         function g(read s: Cmd): i32 {
             match (s) { .Move(.Up, let n) => { return n; }, .Move(.Down, _) => { return 1; }, .Stop => { return 0; }, }
         }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn unknown_payload_field_binding_does_not_cascade() {
    // A46-12: the arm's bindings take the error type after E0206, so `h + 1` is quiet.
    let (result, _) = check_text(
        "enum Slot { Full { h: i32, tag: i32 }, Empty }
         function f(read s: Slot): i32 {
             match (s) { .Full { h: let h, nope: let n } => { return h + 1; }, .Empty => { return 0; }, }
         }",
    );
    assert!(
        result.errors.iter().any(|e| e.code == "E0206"),
        "{:?}",
        result.errors
    );
    assert!(
        !result.errors.iter().any(|e| e.code == "E0301"),
        "{:?}",
        result.errors
    );
}

#[test]
fn unknown_field_reports_e0206() {
    let (result, _) = check_text(
        "struct User { name: string }\n\
         function f(u: User): i32 { return u.age; }",
    );
    assert!(result.errors.iter().any(|e| e.code == "E0206"));
}

#[test]
fn return_widens_to_optional() {
    let (result, _) = check_text(
        "struct User { name: string }\n\
         function f(u: User): User? { return u; }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn class_vtable_plan_names_base_instance_method() {
    // Phase 22 C5b: `F` (non-generic) inherits `get` from `B<i32>`, so its slot
    // names that method at the base's argument; `E<i64>` overrides it with its
    // own method, whose arguments are its own.
    let (mut result, _) = check_text(
        "class B<T> { a: T, virtual function get(read self): T { return self.a; } }\n\
         class E<U> extends B<U> { override function get(read self): U { return self.a; } }\n\
         class F extends B<i32> { b: i32 }\n\
         function main(): void { let e = E<i64>(3); let f = F(1, 2); }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let base = *result
        .tables
        .class_base
        .values()
        .next()
        .expect("a derived class");
    let base_get = result.tables.vtable_entries[&(base, 0)];
    let i32_ty = result.cx.mk(TyKind::Int(IntTy::I32));
    let i64_ty = result.cx.mk(TyKind::Int(IntTy::I64));
    let instances = result.struct_instances.clone();
    let plan = crate::tables::class_vtable_plan(&mut result.cx, &result.tables, &instances);
    let inherited = plan
        .iter()
        .filter(|((_, args), _)| args.types.is_empty())
        .find_map(|(_, entries)| entries[0].clone())
        .expect("F has a vtable slot");
    assert_eq!(inherited.0, base_get, "F inherits B's get");
    assert_eq!(inherited.1.types, vec![i32_ty], "at B<i32>");
    let overridden = plan
        .iter()
        // `B<i64>` (the base instance of `E<i64>`) has the same arguments; only `E<i64>` overrides.
        .filter(|((def, args), _)| *def != base && args.types == vec![i64_ty])
        .find_map(|(_, entries)| entries[0].clone())
        .expect("E<i64> has a vtable slot");
    assert_ne!(overridden.0, base_get, "E<i64> overrides get");
    assert_eq!(overridden.1.types, vec![i64_ty], "its own instance");
}

#[test]
fn vtable_slots_base_first() {
    let (result, _) = check_text(
        "class Animal {\n\
           virtual function speak(read self): string { return \"a\"; }\n\
           virtual function walk(read self): void { }\n\
         }\n\
         class Dog extends Animal {\n\
           override function speak(read self): string { return \"d\"; }\n\
           virtual function wag(read self): void { }\n\
         }\n\
         function main(): void { }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let mut sizes: Vec<u32> = result.tables.vtable_size.values().copied().collect();
    sizes.sort_unstable();
    assert_eq!(sizes, vec![2, 3]);
    let mut hist: HashMap<u32, u32> = HashMap::new();
    for slot in result.tables.vtable_slot.values() {
        *hist.entry(*slot).or_insert(0) += 1;
    }
    assert_eq!(hist.get(&0).copied(), Some(2));
    assert_eq!(hist.get(&1).copied(), Some(2));
    assert_eq!(hist.get(&2).copied(), Some(1));
}

#[test]
fn tuple_match_coverage_matrix() {
    // Phase 46 rev 19 (A46-01): a tuple is a product domain covered by the
    // standard matrix. `(true, true)` alone is non-exhaustive → E0311.
    let (result, _) = check_text(
        "function pick(read t: (bool, bool)): i32 {\n\
           match (t) { (true, true) => { return 1; }, }\n\
           return 0;\n\
         }\n\
         function main(): void { }",
    );
    assert!(
        result.errors.iter().any(|e| e.code == "E0311"),
        "{:?}",
        result.errors
    );
    // A product exhaustive without any irrefutable arm is accepted.
    let (result, _) = check_text(
        "enum C { A(i32), B(i32), D(i32) }\n\
         function f(read p: (C, i32)): i32 {\n\
           match (p) {\n\
             (.A(n) | .B(n), x) => { return n + x; },\n\
             (.D(n), x) => { return n - x; },\n\
           }\n\
         }\n\
         function main(): void { }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    // An arm no tuple value can select is unreachable → E4602.
    let (result, _) = check_text(
        "function pick(read t: (bool, bool)): i32 {\n\
           match (t) {\n\
             (true, _) => { return 1; },\n\
             (true, true) => { return 2; },\n\
             (_, _) => { return 3; },\n\
           }\n\
         }\n\
         function main(): void { }",
    );
    assert!(
        result.errors.iter().any(|e| e.code == "E4602"),
        "{:?}",
        result.errors
    );
}

#[test]
fn redefining_a_virtual_without_override_is_e2609() {
    // Phase 26 rev 3: no hiding. A derived method that shares a base
    // `virtual`'s name without `override` is E2609; sharing a base
    // *non-virtual* method's name stays ordinary static hiding.
    let (result, _) = check_text(
        "class Animal {\n\
           virtual function speak(read self): string { return \"a\"; }\n\
         }\n\
         class Dog extends Animal {\n\
           function speak(read self): string { return \"d\"; }\n\
         }\n\
         function main(): void { }",
    );
    assert!(
        result.errors.iter().any(|e| e.code == "E2609"),
        "{:?}",
        result.errors
    );
    // A different signature is still a redefinition.
    let (result, _) = check_text(
        "class Animal {\n\
           virtual function speak(read self): string { return \"a\"; }\n\
         }\n\
         class Cow extends Animal {\n\
           function speak(read self): i32 { return 1; }\n\
         }\n\
         function main(): void { }",
    );
    assert!(
        result.errors.iter().any(|e| e.code == "E2609"),
        "{:?}",
        result.errors
    );
    // Hiding a base *non-virtual* method is allowed.
    let (result, _) = check_text(
        "class Animal {\n\
           function speak(read self): string { return \"a\"; }\n\
         }\n\
         class Dog extends Animal {\n\
           function speak(read self): i32 { return 1; }\n\
         }\n\
         function main(): void { }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn class_layout_is_base_first() {
    let (result, _) = check_text(
        "class Animal { name: string }\n\
         class Dog extends Animal { breed: string }\n\
         function main(): void { }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    // The object starts with the vtable pointer (8 bytes); the Dog layout is
    // [Animal.name @ 8, Dog.breed @ 24].
    let dog = result
        .tables
        .class_layout
        .values()
        .find(|layout| layout.len() == 2)
        .expect("Dog layout");
    assert_eq!(dog[0].name.as_ref(), "name");
    assert_eq!(dog[0].offset, 8);
    assert_eq!(dog[1].name.as_ref(), "breed");
    assert_eq!(dog[1].offset, 24);
}

/// The registered instances of a generic class, found by a field it declares.
fn class_instances_with_field<'a>(result: &'a CheckResult, field: &str) -> Vec<&'a StructInstance> {
    result
        .struct_instances
        .iter()
        .filter(|i| {
            result
                .tables
                .class_layout
                .get(&i.def)
                .is_some_and(|layout| layout.iter().any(|f| f.name.as_ref() == field))
        })
        .collect()
}

#[test]
fn generic_class_instance_layout() {
    use crate::layout::{class_instance_layout, class_instance_object_size_align};
    // C1 (phase 22 P22.2.c2): an instance lays out like a class object, with
    // the vtable pointer first and the substituted field after it.
    let (result, _) = check_text(
        "class Box<T> { value: T }\n\
         function f(b: Box<i32>): void { }\n\
         function main(): void { }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let boxes = class_instances_with_field(&result, "value");
    assert_eq!(boxes.len(), 1, "{:?}", result.struct_instances.len());
    let inst = boxes[0];
    assert!(matches!(
        result.cx.kind(inst.fields[0]),
        TyKind::Int(IntTy::I32)
    ));
    let layout = class_instance_layout(
        &result.tables,
        &result.cx,
        &result.struct_instances,
        inst.def,
        &inst.substs,
        &inst.consts,
    )
    .expect("Box<i32> layout");
    assert_eq!(layout.len(), 1);
    assert_eq!(layout[0].name.as_ref(), "value");
    assert_eq!(layout[0].offset, 8);
    assert_eq!(
        class_instance_object_size_align(
            &result.tables,
            &result.cx,
            &result.struct_instances,
            inst.def,
            &inst.substs,
            &inst.consts,
        ),
        Some((16, 8))
    );
}

#[test]
fn generic_class_instances_dedup_by_arguments() {
    let (result, _) = check_text(
        "class Box<T> { value: T }\n\
         function f(a: Box<i32>, b: Box<i32>): void { }\n\
         function g(c: Box<i64>): void { }\n\
         function main(): void { }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let boxes = class_instances_with_field(&result, "value");
    assert_eq!(boxes.len(), 2, "Box<i32> once and Box<i64> once");
    let i64_count = boxes
        .iter()
        .filter(|i| matches!(result.cx.kind(i.fields[0]), TyKind::Int(IntTy::I64)))
        .count();
    assert_eq!(i64_count, 1);
}

#[test]
fn generic_class_registers_nested_instance() {
    let (result, _) = check_text(
        "class Box<T> { value: T }\n\
         class Holder<T> { b: Box<T> }\n\
         function f(h: Holder<i32>): void { }\n\
         function main(): void { }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(class_instances_with_field(&result, "b").len(), 1);
    let boxes = class_instances_with_field(&result, "value");
    assert_eq!(boxes.len(), 1, "Holder<i32> registers Box<i32>");
    assert!(matches!(
        result.cx.kind(boxes[0].fields[0]),
        TyKind::Int(IntTy::I32)
    ));
}

#[test]
fn generic_self_referential_class_terminates() {
    // `next: Node<T>?` is a class edge (a pointer), so the closure stops at
    // the dedup check instead of recursing forever.
    use crate::layout::class_instance_object_size_align;
    let (result, _) = check_text(
        "class Node<T> { v: T, next: Node<T>? }\n\
         function f(n: Node<i32>): void { }\n\
         function main(): void { }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let nodes = class_instances_with_field(&result, "next");
    assert_eq!(nodes.len(), 1);
    assert!(class_instance_object_size_align(
        &result.tables,
        &result.cx,
        &result.struct_instances,
        nodes[0].def,
        &nodes[0].substs,
        &nodes[0].consts,
    )
    .is_some());
}

#[test]
fn generic_class_without_attribute_is_accepted() {
    let (result, _) = check_text(
        "class Box<T> { value: T }\nfunction main(): void { let b = Box<i32>(7); print(b.value); }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert!(!class_instances_with_field(&result, "value").is_empty());
}

/// The base-first offsets of a class's layout as `(name, offset)` pairs.
fn offsets_of(fields: &[crate::tables::ClassField]) -> Vec<(String, u32)> {
    fields
        .iter()
        .map(|f| (f.name.as_ref().to_string(), f.offset))
        .collect()
}

#[test]
fn const_generic_base_layout_keeps_both_argument_channels() {
    let (result, _) = check_text(
        "class Base<T, const N: usize> { values: [T; N] }\n\
         class Middle<const M: usize, U> extends Base<U, M> {}\n\
         class Leaf extends Middle<4, i32> { marker: i32 }\n\
         function main(): void {}",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let (&leaf, fields) = result
        .tables
        .class_layout
        .iter()
        .find(|(_, fields)| fields.iter().any(|field| field.name.as_ref() == "marker"))
        .unwrap();
    assert_eq!(
        offsets_of(fields),
        [("values".into(), 8), ("marker".into(), 24)]
    );
    assert_eq!(
        crate::layout::class_object_size_align(&result.tables, &result.cx, leaf),
        (32, 8)
    );
    assert_eq!(result.cx.display(fields[0].ty), "[i32; 4]");
}

#[test]
fn generic_base_instance_layout_flattens_base_fields() {
    use crate::layout::{class_instance_layout, class_instance_object_size_align};
    // C5a (phase 22 P22.2.c2, S2): `D<U> extends B<U>` lays out B's field
    // first with B's argument substituted by D's, and registers B<i32>.
    let (result, _) = check_text(
        "class B<T> { a: T }\n\
         class D<U> extends B<U> { b: U }\n\
         function f(d: D<i32>): void { }\n\
         function main(): void { }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let derived = class_instances_with_field(&result, "b");
    assert_eq!(derived.len(), 1);
    let inst = derived[0];
    let layout = class_instance_layout(
        &result.tables,
        &result.cx,
        &result.struct_instances,
        inst.def,
        &inst.substs,
        &inst.consts,
    )
    .expect("D<i32> layout");
    assert_eq!(
        offsets_of(&layout),
        vec![("a".to_string(), 8), ("b".to_string(), 12)]
    );
    assert!(layout
        .iter()
        .all(|f| matches!(result.cx.kind(f.ty), TyKind::Int(IntTy::I32))));
    assert_eq!(
        class_instance_object_size_align(
            &result.tables,
            &result.cx,
            &result.struct_instances,
            inst.def,
            &inst.substs,
            &inst.consts,
        ),
        Some((16, 8))
    );
    // The base instance B<i32> is registered with only its own field.
    let base = result.struct_instances.iter().find(|i| {
        result
            .tables
            .class_layout
            .get(&i.def)
            .is_some_and(|l| l.len() == 1 && l[0].name.as_ref() == "a")
    });
    let base = base.expect("B<i32> instance");
    assert!(matches!(
        result.cx.kind(base.fields[0]),
        TyKind::Int(IntTy::I32)
    ));
}

#[test]
fn non_generic_class_over_generic_base_layout_is_flat() {
    use crate::layout::class_object_size_align;
    // C5a (S4 chain): `L extends M<i32>`, `M<U> extends B<U>`. The non-generic
    // L's flat layout substitutes both bases' arguments: a, m, l.
    let (result, _) = check_text(
        "class B<T> { a: T }\n\
         class M<U> extends B<U> { m: U }\n\
         class L extends M<i32> { l: i32 }\n\
         function main(): void { }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let (ldef, flat) = result
        .tables
        .class_layout
        .iter()
        .find(|(_, fields)| fields.iter().any(|f| f.name.as_ref() == "l"))
        .expect("L layout");
    assert_eq!(
        offsets_of(flat),
        vec![
            ("a".to_string(), 8),
            ("m".to_string(), 12),
            ("l".to_string(), 16)
        ]
    );
    assert!(flat
        .iter()
        .all(|f| matches!(result.cx.kind(f.ty), TyKind::Int(IntTy::I32))));
    assert_eq!(
        class_object_size_align(&result.tables, &result.cx, *ldef),
        (24, 8)
    );
    // M<i32> is registered as an instance (its base B<i32> too).
    let m = class_instances_with_field(&result, "m");
    assert_eq!(m.len(), 1);
    assert_eq!(
        class_instances_with_field(&result, "a").len(),
        2,
        "B<i32> and M<i32>"
    );
}

#[test]
fn generic_base_upcast_requires_agreeing_arguments() {
    // C5a: `D<i32>` is a `B<i32>`; it is not a `B<i64>` (E0301).
    let (ok, _) = check_text(
        "class B<T> { a: T }\n\
         class D<U> extends B<U> { b: U }\n\
         function f(d: D<i32>): void { let x: B<i32> = d; }\n\
         function main(): void { }",
    );
    assert!(ok.errors.is_empty(), "{:?}", ok.errors);
    let (bad, _) = check_text(
        "class B<T> { a: T }\n\
         class D<U> extends B<U> { b: U }\n\
         function f(d: D<i32>): void { let x: B<i64> = d; }\n\
         function main(): void { }",
    );
    assert!(
        format!("{:?}", bad.errors).contains("E0301"),
        "{:?}",
        bad.errors
    );
}

/// Sizes of every enum declared by `text`, sorted (HashMap order is
/// nondeterministic, so multi-enum sources assert on the sorted set).
fn enum_sizes_of(text: &str) -> (Vec<(u32, u32)>, CheckResult) {
    let (result, _) = check_text(text);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let mut sizes: Vec<(u32, u32)> = result
        .tables
        .enum_tys
        .values()
        .map(|ty| size_align(&result.tables, &result.cx, *ty))
        .collect();
    sizes.sort_unstable();
    (sizes, result)
}

/// The sole fixed-array type in a struct field (Phase 54 §2.2/§2.9).
#[test]
fn unknown_payload_scope_is_the_copy_predicate() {
    // The v1 scope of a boxed `unknown` value is the drop-free `Copy` predicate
    // (`tables::is_copy`, Phase 28's partial-move predicate), not the broader
    // `Copyable` (which includes `string`, a heap value with drop glue, Phase 16).
    // The `unknown_parameter.tn` fixture's type is in scope; a `string`-carrying
    // record is not (docs/design/unknown-runtime-representation-proposal.md, section 2).
    let mut sm = SourceMap::new();
    let text = "struct Id { id: i32 } struct Named { name: I } interface I { function f(read self): void; }";
    let src = sm.add("t.tn", text);
    let parsed = parse(&sm, src);
    let resolved = resolve::resolve(&parsed.ast, src);
    assert!(resolved.errors.is_empty(), "resolve: {:?}", resolved.errors);
    let result = check(&parsed.ast, &resolved.defs, &resolved.res);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let struct_ty = |name: &str| {
        let def = resolved
            .defs
            .iter()
            .find(|d| d.name.as_ref() == name && d.kind == resolve::DefKind::Struct)
            .expect("a declared struct")
            .id;
        result.tables.struct_tys[&def]
    };
    assert!(crate::tables::is_copy(&result, struct_ty("Id")));
    assert!(!crate::tables::is_copy(&result, struct_ty("Named")));
}

#[test]
fn copy_and_copyable_agree_on_generic_instances() {
    // CR-ty-07: `tables::is_copy` (the Phase 09 `Copy` classification) and
    // `meta::type_copyable_of` (the Phase 36 structural `Copyable` property)
    // must agree. They disagreed on a generic instance: `is_copy` read the
    // *declared* field/payload (`T`, a parameter, never `Copy`) while
    // `type_copyable_of` read the substituted one, so `Wrap<i32>`/`Box<i32>`
    // lowered an implicit copy as a move and the source read was E0801.
    let text = "struct Wrap<T> { v: T } \
                enum Box<T> { Empty, Full(T) } \
                function use(w: Wrap<i32>, b: Box<i32>, ws: Wrap<I>, bs: Box<I>) {} interface I { function f(read self): void; }";
    let (result, _) = check_text(text);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let mut nominal = 0usize;
    let mut copies = 0usize;
    let mut non_copies = 0usize;
    for index in 0..result.cx.interned_count() {
        let ty = TyId(index as u32);
        if !matches!(
            result.cx.kind(result.cx.resolve(ty)),
            TyKind::Struct(..) | TyKind::Enum(..)
        ) || !crate::layout::is_concrete(&result.cx, ty)
        {
            continue;
        }
        let is_copy = crate::tables::is_copy(&result, ty);
        let copyable =
            crate::meta::type_copyable_of(&result.cx, &result.tables, &result.struct_instances, ty);
        assert_eq!(is_copy, copyable, "the two predicates disagree");
        nominal += 1;
        if is_copy {
            copies += 1;
        } else {
            non_copies += 1;
        }
    }
    // The sample must exercise both a `Copy` and an owning nominal instance,
    // so the generic-`Copy` regression cannot silently pass by omission.
    assert!(
        nominal >= 2 && copies >= 1 && non_copies >= 1,
        "sample coverage: {nominal} nominal instance(s), {copies} `Copy`, {non_copies} not"
    );
}

#[test]
fn copyable_implies_no_drop_for_every_known_type() {
    // Phase 50 P50-07-R4: `Copyable ⇒ !NeedsDrop`. The two predicates disagreed on
    // `string` (`type_copyable_of` said copyable, `needs_drop_of` said drop), and that
    // let an element be moved out of an index. This walks every concrete type the
    // checker interned for a program that mentions each family of types, so a
    // predicate that breaks the law fails here instead of in a later audit.
    let text = "struct P { x: i32 } \
                struct S { s: string } \
                class C { n: i32 } \
                interface I { function f(read self): i32; } \
                enum E { A(string), B(i32), N } \
                function use_all(a: [string], b: [i32], t: (i32, string), o: i32?, \
                    r: Result<string, i32>, g: function(i32) -> i32, p: P, s: S, \
                    c: C, e: E, i: I, rg: Range<i32>): void {}";
    let (result, _) = check_text(text);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let mut seen_string = false;
    let mut violations = Vec::new();
    for index in 0..result.cx.interned_count() {
        let ty = TyId(index as u32);
        if !crate::layout::is_concrete(&result.cx, ty) {
            continue;
        }
        let kind = result.cx.kind(ty).clone();
        if matches!(kind, TyKind::Str) {
            seen_string = true;
        }
        let copyable =
            crate::meta::type_copyable_of(&result.cx, &result.tables, &result.struct_instances, ty);
        let drops =
            crate::meta::needs_drop_of(&result.cx, &result.tables, &result.struct_instances, ty);
        // Named exceptions, each an open question rather than a silent pass:
        // - `Slice<T>`: Phase 54 §1 calls a slice a non-owning view (copyable), while
        //   `needs_drop_of` follows Phase 16's "owned slice data is deallocated".
        // - `Func`: a closure value is copied as a bitwise handle (copyable), while
        //   `needs_drop_of` counts its environment, which Phase 16 frees.
        // - a type that mentions `string`: `type_copyable_of` calls `string` copyable
        //   (Phase 50 rev 23, which the pattern-binding read path relies on), while
        //   Phase 50 P50-07-R4 and Phase 16 say it is not. The decision is open: see
        //   the ledger item `string` copyability. Removing this exception is part of it.
        let exception =
            matches!(
                kind,
                TyKind::Slice(_) | TyKind::OwnedSlice(_) | TyKind::Func(_)
            ) || mentions_string(&result.cx, &result.tables, &result.struct_instances, ty, 0);
        if copyable && drops && !exception {
            violations.push(result.cx.display(ty));
        }
    }
    assert!(seen_string, "the sample must intern `string`");
    assert!(
        violations.is_empty(),
        "Copyable and NeedsDrop at once: {violations:?}"
    );
}

/// True when `string` occurs in `ty`, through tuples, arrays, optionals, results,
/// struct fields and enum payloads (the same structure `needs_drop_of` walks).
fn mentions_string(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    ty: TyId,
    depth: u32,
) -> bool {
    if depth > 32 {
        return false;
    }
    let recurse = |t: TyId| mentions_string(cx, tables, instances, t, depth + 1);
    match cx.kind(cx.resolve(ty)).clone() {
        TyKind::Str => true,
        TyKind::Tuple(elems) => elems.iter().any(|e| recurse(*e)),
        TyKind::Array(inner, _)
        | TyKind::Slice(inner)
        | TyKind::OwnedSlice(inner)
        | TyKind::Optional(inner)
        | TyKind::Range(inner, _)
        | TyKind::RangeTo(inner, _)
        | TyKind::RangeFrom(inner) => recurse(inner),
        TyKind::Result(ok, err) => recurse(ok) || recurse(err),
        TyKind::Struct(_, _) => crate::meta::type_fields_of(cx, tables, instances, ty)
            .iter()
            .any(|(_, f)| recurse(*f)),
        TyKind::Enum(def, substs) => crate::layout::enum_payload_tys(tables, cx, def, &substs)
            .iter()
            .flatten()
            .any(|f| recurse(*f)),
        _ => false,
    }
}

fn array_ty_of(text: &str) -> (TyId, CheckResult) {
    let (result, _) = check_text(text);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let ty = result
        .tables
        .struct_fields
        .values()
        .flat_map(|fields| fields.iter().map(|(_, _, t)| *t))
        .find(|t| matches!(result.cx.kind(result.cx.resolve(*t)), TyKind::Array(..)))
        .expect("a fixed-array field type");
    (ty, result)
}

#[test]
fn a_fixed_array_derives_size_and_align_from_its_element() {
    // Phase 54 §2.9 item 1: logical size `N * stride(T)`, alignment `align(T)`.
    let (ty, result) = array_ty_of("struct S { a: [i32; 3] }");
    assert_eq!(size_align(&result.tables, &result.cx, ty), (12, 4));
}

#[test]
fn a_zero_length_array_is_element_free() {
    // Phase 54 §2.2 item 5: `N = 0` is valid with no element storage.
    let (ty, result) = array_ty_of("struct S { a: [i32; 0] }");
    assert_eq!(size_align(&result.tables, &result.cx, ty), (0, 4));
}

#[test]
fn array_drop_follows_the_element_and_length() {
    // Phase 54 §2.7 item 3: `NeedsDrop = (N > 0 && T.NeedsDrop)`.
    let (drop_ty, r1) = array_ty_of("struct D { s: [i32] }\nstruct S { a: [D; 2] }");
    assert!(needs_drop_of(
        &r1.cx,
        &r1.tables,
        &r1.struct_instances,
        drop_ty
    ));
    let (zero_ty, r2) = array_ty_of("struct D { s: [i32] }\nstruct S { a: [D; 0] }");
    assert!(!needs_drop_of(
        &r2.cx,
        &r2.tables,
        &r2.struct_instances,
        zero_ty
    ));
}

#[test]
fn array_copyable_follows_the_element() {
    // Phase 54 §2.7 item 4: `Copyable([T; N]) == Copyable(T)`.
    let (ok_ty, r1) = array_ty_of("struct S { a: [i32; 3] }");
    assert!(crate::meta::type_copyable_of(
        &r1.cx,
        &r1.tables,
        &r1.struct_instances,
        ok_ty
    ));
    // The array mirrors its element, whatever that element's answer is: a
    // `Slice`/`string` element hits the draft §24 structural-`Copyable`
    // discrepancy, so compare against the element rather than a value.
    let (arr_ty, r2) = array_ty_of("struct S { a: [Slice<i32>; 2] }");
    let inner = match r2.cx.kind(r2.cx.resolve(arr_ty)) {
        TyKind::Array(inner, _) => *inner,
        _ => unreachable!(),
    };
    assert_eq!(
        crate::meta::type_copyable_of(&r2.cx, &r2.tables, &r2.struct_instances, arr_ty),
        crate::meta::type_copyable_of(&r2.cx, &r2.tables, &r2.struct_instances, inner)
    );
}

#[test]
fn array_relocation_follows_the_element() {
    // Phase 54 §2.7 item 4: `Movable`/`TriviallyRelocatable`/`FixedAddress`/
    // `FixedAfterPin` delegate to `T`.
    let (arr_ty, r) = array_ty_of("struct S { a: [i32; 3] }");
    let inner = match r.cx.kind(r.cx.resolve(arr_ty)) {
        TyKind::Array(inner, _) => *inner,
        _ => unreachable!(),
    };
    let arr = crate::meta::derive_relocation_of(&r.cx, &r.tables, &r.struct_instances, arr_ty);
    let elem = crate::meta::derive_relocation_of(&r.cx, &r.tables, &r.struct_instances, inner);
    assert_eq!(arr.movable, elem.movable);
    assert_eq!(arr.trivially_relocatable, elem.trivially_relocatable);
    assert_eq!(arr.needs_drop, elem.needs_drop);
}

#[test]
fn enum_layout_fieldless_is_tag_only() {
    let (sizes, _) = enum_sizes_of("enum Color { Red, Green, Blue, }");
    assert_eq!(sizes, vec![(4, 4)]);
}

#[test]
fn enum_layout_takes_max_payload() {
    // `string` is 16 bytes @ 8: payload base 8, payload 16, total 24 @ 8.
    let (sizes, result) = enum_sizes_of("enum Token { Word(string), Number(i32), }");
    assert_eq!(sizes, vec![(24, 8)]);
    // Discriminants are lexical: Word = 0, Number = 1.
    let def = result.tables.enum_tys.keys().copied().next().expect("def");
    let layout = enum_layout(
        &result.tables,
        &result.cx,
        def,
        &GenericArgs::types_only(vec![]),
    );
    assert_eq!(layout.payload_base, 8);
    assert_eq!(layout.payload_size, 16);
    assert_eq!(layout.variants.len(), 2);
    assert_eq!(layout.variants[0].field_offsets, vec![0]);
    assert_eq!(layout.variants[1].field_offsets, vec![0]);
}

#[test]
fn enum_layout_nested_payload() {
    // Inner `A`: max(i32, i64) -> base 8, payload 8, total 16 @ 8.
    // Outer holds `A` (16 @ 8) and a fieldless variant: base 8,
    // payload 16, total 24 @ 8.
    let (sizes, _) = enum_sizes_of(
        "enum A { X(i32), Y(i64), }\n\
         enum Outer { Wrap(A), Leaf, }",
    );
    assert_eq!(sizes, vec![(16, 8), (24, 8)]);
}

#[test]
fn enum_construction_checks_arity_and_types() {
    let (result, _) = check_text(
        "enum Color { Red, Green, }\n\
         enum Token { Word(string), Number(i32), }\n\
         function main(): void {\n\
             let a = Color.Red;\n\
             let b = Token.Word(\"hi\");\n\
             let c = Token.Number(1);\n\
         }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let (result, _) = check_text(
        "enum Color { Red, }\n\
         function main(): void { let a = Color.Red(1); }",
    );
    assert!(result.errors.iter().any(|e| e.code == "E0307"));
    let (result, _) = check_text(
        "enum Token { Word(string), }\n\
         function main(): void { let b = Token.Word(); }",
    );
    assert!(result.errors.iter().any(|e| e.code == "E0307"));
    let (result, _) = check_text(
        "enum Token { Number(i32), }\n\
         function main(): void { let n = Token.Number(\"s\"); }",
    );
    assert!(result.errors.iter().any(|e| e.code == "E0301"));
    let (result, _) = check_text(
        "enum Color { Red, }\n\
         function main(): void { let c = Color.Purple(); }",
    );
    assert!(result.errors.iter().any(|e| e.code == "E0208"));
}

#[test]
fn enum_generic_construction_substitutes() {
    let (result, _) = check_text(
        "enum Box<T> { Empty, Full(T), }\n\
         function wrap<T>(x: T): Box<T> { return Box.Full(x); }\n\
         function main(): void {\n\
             let a = wrap(7);\n\
             let b: Box<string> = Box<string>.Full(\"s\");\n\
             let e: Box<i32> = Box.Empty;\n\
         }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    // Both instantiations are recorded for layout/codegen, with
    // substituted payloads (`Full` holds `i32` / `string`).
    assert_eq!(result.struct_instances.len(), 2);
    assert_eq!(result.tables.enum_payloads.len(), 2);
    for payloads in result.tables.enum_payloads.values() {
        assert_eq!(payloads.len(), 2);
        assert!(payloads[0].is_empty());
        assert_eq!(payloads[1].len(), 1);
    }
    let mut full_is_i32 = false;
    let mut full_is_string = false;
    for payloads in result.tables.enum_payloads.values() {
        match result.cx.kind(result.cx.resolve(payloads[1][0])).clone() {
            TyKind::Int(IntTy::I32) => full_is_i32 = true,
            TyKind::Str => full_is_string = true,
            other => panic!("unexpected Full payload: {other:?}"),
        }
    }
    assert!(full_is_i32 && full_is_string);
}

#[test]
fn generic_instantiation_dedups_across_inferred_and_explicit_paths() {
    // G05: the same concrete `Pair<Box<i32>, string>` reached through an
    // explicit annotation and through an inferred constructor must yield
    // one instance. Before canonicalization the inferred path kept a
    // nested integer-literal variable inside `Box<…>`, producing a second
    // `Pair` instance with an identical layout (E0702/E0803 at codegen).
    let (result, _) = check_text(
        "enum Box<T> { Empty, Full(T), }\n\
         struct Pair<A, B> { a: A, b: B }\n\
         function main(): void {\n\
             let p: Pair<Box<i32>, string> = Pair(Box.Full(1), \"hi\");\n\
         }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    // One `Box<i32>` enum instance and one `Pair<Box<i32>, string>`
    // struct instance — not three.
    assert_eq!(
        result.struct_instances.len(),
        2,
        "{:?}",
        result.struct_instances
    );
    let pair_instances = result
        .struct_instances
        .iter()
        .filter(|i| !i.fields.is_empty())
        .count();
    assert_eq!(pair_instances, 1, "{:?}", result.struct_instances);
}

#[test]
fn nested_generic_field_only_registers_concrete_instances() {
    // G20: lowering the generic declaration's field type
    // `Pair<Box<T>, i32>` must not register an instance while `T` is a
    // parameter. The nested `Box<T>` has no instantiation, so the C
    // backend reported E0701 while LLVM silently emitted an unused
    // mis-laid-out `Pair<Box<T>, i32>`.
    let (result, _) = check_text(
        "enum Box<T> { Empty, Full(T), }\n\
         struct Pair<A, B> { a: A, b: B }\n\
         struct Outer<T> { inner: Pair<Box<T>, i32> }\n\
         function main(): void {\n\
             let o: Outer<i32> = Outer(Pair(Box.Full(7), 42));\n\
             print(o.inner.b);\n\
         }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    // Exactly the three concrete instances: `Box<i32>`,
    // `Pair<Box<i32>, i32>`, and `Outer<i32>`.
    assert_eq!(
        result.struct_instances.len(),
        3,
        "{:?}",
        result.struct_instances
    );
    for inst in &result.struct_instances {
        for ty in inst.substs.iter().chain(inst.fields.iter()) {
            assert!(
                !ty_has_param(&result.cx, *ty, 0),
                "instance {:?} carries a parameter in {ty:?}",
                inst
            );
        }
    }
    // The layout-facing mirror carries the two surviving struct
    // instances (`Pair<Box<i32>, i32>` and `Outer<i32>`); the enum
    // instance's substituted payloads live in `enum_payloads`.
    assert_eq!(
        result.tables.struct_instance_fields.len(),
        2,
        "{:?}",
        result.tables.struct_instance_fields
    );
}

#[test]
fn generic_struct_instance_layout_uses_concrete_fields() {
    // G19: `size_align` must lay out a generic instance's substituted
    // fields. `Outer2<string>` holds `Inner<string>` (16 bytes); the
    // declared parametric layout gave `Inner<T>` the `Param` default of 8,
    // so a heap slice `[Outer2<string>]` was undersized and LLVM wrote past
    // the allocation (0xC0000374 heap corruption).
    let (mut result, _) = check_text(
        "struct Inner<T> { x: T }\n\
         struct Outer2<T> { y: Inner<T> }\n\
         function make(s: string): Outer2<string> { return Outer2(Inner(s)); }\n\
         function main(): void {\n\
             let o: Outer2<string> = make(\"x\");\n\
             print(o.y.x);\n\
         }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let outer = result
        .struct_instances
        .iter()
        .find(|i| {
            i.fields.len() == 1
                && matches!(
                    result.cx.kind(result.cx.resolve(i.fields[0])),
                    TyKind::Struct(_, _)
                )
        })
        .cloned()
        .expect("Outer2<string> instance");
    let outer_ty = result.cx.mk(TyKind::Struct(
        outer.def,
        GenericArgs::types_only(outer.substs.clone()),
    ));
    assert_eq!(
        size_align(&result.tables, &result.cx, outer_ty),
        (16, 8),
        "concrete instance layout must use the substituted field types"
    );
    assert_eq!(
        result.tables.struct_instance_fields.get(&(
            outer.def,
            outer
                .substs
                .iter()
                .map(|t| result.cx.resolve(*t))
                .collect::<Vec<_>>(),
            outer.consts.clone()
        )),
        Some(&outer.fields),
        "{:?}",
        result.tables.struct_instance_fields
    );
}

#[test]
fn a_layout_requested_at_emission_for_a_param_is_e2203() {
    // A22-02 (Phase 22 §5.2/§7): `size_align` gives a bare non-concrete type
    // a defensive `(8, 8)`, but a backend asking for a layout **at
    // emission** must report the internal **E2203** ("unresolved generic
    // parameter in codegen") rather than silently emit a mis-laid-out
    // value.
    let (mut result, _) = check_text("function main(): void { print(1); }");
    let param = result.cx.mk(TyKind::Param(resolve::DefId(9999)));
    let err = emission_size_align(&result.tables, &result.cx, param)
        .expect_err("a non-concrete layout must not be emitted silently");
    assert_eq!(err.code, "E2203");
    // The non-emission query keeps its defensive value: the checker still
    // folds `size_of` in a generic body without aborting.
    assert_eq!(size_align(&result.tables, &result.cx, param), (8, 8));
    // A composite whose layout does not depend on the parameter is a real
    // codegen type: `Ptr<T>` is a fixed 8-byte handle (the LLVM backend
    // emits it at a generic class's declaration parameters), so it must not
    // be rejected — the check is deliberately narrower than `is_concrete`.
    let ptr_param = result.cx.mk(TyKind::Ptr(param));
    assert_eq!(
        emission_size_align(&result.tables, &result.cx, ptr_param).unwrap(),
        (8, 8)
    );
    // A concrete type lays out normally at emission.
    assert_eq!(
        emission_size_align(&result.tables, &result.cx, result.cx.i32_id()).unwrap(),
        (4, 4)
    );
}

#[test]
fn nested_generic_field_registration_is_closed() {
    // G19/G20 closure: registering `Outer2<string>` must also register its
    // nested field type `Inner<string>`, even when `Inner<string>` is never
    // spelled. Otherwise `size_align` falls back to the parametric layout
    // (stride 8 instead of 16) and the C backend names an unregistered
    // type (`unknown type name 'tn_s99'`).
    let (mut result, _) = check_text(
        "struct Inner<T> { x: T }\n\
         struct Outer2<T> { y: Inner<T> }\n\
         function main(): void { let xs: [Outer2<string>] = []; print(\"ok\"); }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    // Both `Outer2<string>` and its nested `Inner<string>` are registered.
    assert_eq!(
        result.tables.struct_instance_fields.len(),
        2,
        "{:?}",
        result.tables.struct_instance_fields
    );
    let outer = result
        .struct_instances
        .iter()
        .find(|i| {
            i.fields.len() == 1
                && matches!(
                    result.cx.kind(result.cx.resolve(i.fields[0])),
                    TyKind::Struct(_, _)
                )
        })
        .cloned()
        .expect("Outer2<string> instance");
    let outer_ty = result.cx.mk(TyKind::Struct(
        outer.def,
        GenericArgs::types_only(outer.substs.clone()),
    ));
    assert_eq!(size_align(&result.tables, &result.cx, outer_ty), (16, 8));
}

#[test]
fn virtual_calls_are_classified() {
    let (result, _) = check_text(
        "class Animal {\n\
           virtual function speak(read self): string { return \"a\"; }\n\
         }\n\
         class Dog extends Animal {\n\
           override function speak(read self): string { return \"d\"; }\n\
         }\n\
         function onAnimal(read a: Animal): string { return a.speak(); }\n\
         function onDog(read d: Dog): string { return d.speak(); }\n\
         function main(): void { }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    // `a.speak()` (receiver statically `Animal`, overridden by `Dog`) is
    // dynamic; `d.speak()` (concrete `Dog`, no subclass override) is static.
    assert_eq!(result.virtual_calls.len(), 1);
    assert_eq!(result.virtual_calls.values().next().copied(), Some(0));
}

#[test]
fn needs_drop_predicate() {
    let (mut result, _) = check_text("function f(): void { }");
    let str_ty = result.cx.str_id();
    let i32_ty = result.cx.i32_id();
    let unit_ty = result.cx.unit_id();

    // S17: a `string` is a handle to an allocator-owned buffer and owns
    // nothing, so it is not a drop obligation.
    assert!(!needs_drop(&result, str_ty));
    assert!(!needs_drop(&result, i32_ty));

    let func_ty = result.cx.mk(TyKind::Func(FnSig {
        abi: FunctionAbi::Internal,
        param_access: Vec::new(),
        params: Vec::new(),
        ret: unit_ty,
        generics: Vec::new(),
    }));
    assert!(needs_drop(&result, func_ty));

    let slice_ty = result.cx.mk(TyKind::Slice(str_ty));
    assert!(!needs_drop(&result, slice_ty));

    let tuple_ty = result.cx.mk(TyKind::Tuple(vec![i32_ty, i32_ty]));
    assert!(!needs_drop(&result, tuple_ty));

    // Phase 54 rev 17 (54-B1): the owned `[T]` owns its block and keeps the
    // positive case; the view above is drop-free.
    let owned_slice = result.cx.mk(TyKind::OwnedSlice(i32_ty));
    assert!(needs_drop(&result, owned_slice));
    let result_ty = result.cx.mk(TyKind::Result(i32_ty, owned_slice));
    assert!(needs_drop(&result, result_ty));
}

#[test]
fn needs_drop_through_struct_field() {
    let (mut result, _) = check_text(
        "struct S { s: [i32] }\n\
         function f(): void { }",
    );
    let def = *result.tables.struct_fields.keys().next().expect("struct S");
    let ty = result
        .cx
        .mk(TyKind::Struct(def, GenericArgs::types_only(Vec::new())));
    assert!(needs_drop(&result, ty));
    assert!(type_properties(&result, ty).needs_drop);
    assert!(derive_relocation(&result, ty).needs_drop);
}

#[test]
fn needs_drop_through_enum_payload() {
    // G07 rev 11: an enum owns heap state when any variant's payload does.
    let (result, _) = check_text(
        "enum Holder { S([i32]), N }\n\
         function f(): void { }",
    );
    let holder = result
        .tables
        .enum_tys
        .values()
        .next()
        .copied()
        .expect("enum Holder");
    assert!(needs_drop(&result, holder));
    assert!(type_properties(&result, holder).needs_drop);
    assert!(derive_relocation(&result, holder).needs_drop);

    // A fieldless enum owns nothing and is not a drop obligation.
    let (plain_result, _) = check_text(
        "enum Plain { A, B }\n\
         function f(): void { }",
    );
    let plain = plain_result
        .tables
        .enum_tys
        .values()
        .next()
        .copied()
        .expect("enum Plain");
    assert!(!needs_drop(&plain_result, plain));
    assert!(!type_properties(&plain_result, plain).needs_drop);
}

#[test]
fn relocation_through_enum_payload() {
    // G21: an enum's relocation properties combine its per-variant payload
    // types (`type_fields_of` is empty for enums), so an enum whose payload
    // holds a `@fixed_address` / `@fixed_after_pin` value matches the
    // equivalent struct. `NeedsDrop` descends payloads already (G07 rev 11).
    let (result, _) = check_text(
        "@fixed_address\n\
         struct Fixed { v: i32 }\n\
         @fixed_after_pin\n\
         struct PinnedValue { v: i32 }\n\
         enum EFixed { F(Fixed), NoF }\n\
         enum EPinned { P(PinnedValue), NoP }\n\
         enum EPlain { A(i32), B }\n\
         function f(): void { }",
    );
    let mut props: Vec<(bool, bool)> = result
        .tables
        .enum_tys
        .values()
        .map(|ty| {
            let info = derive_relocation(&result, *ty);
            (info.movable, info.trivially_relocatable)
        })
        .collect();
    props.sort_unstable();
    assert_eq!(
        props,
        vec![(false, false), (true, false), (true, true)],
        "EFixed non-movable, EPinned movable non-trivial, EPlain movable trivial"
    );

    // The compact runtime `TypeInfo` flags inherit the same derivation
    // (Phase 38 consumer).
    for ty in result.tables.enum_tys.values() {
        let info = derive_relocation(&result, *ty);
        let flags = typeinfo_flags(&result, *ty);
        assert_eq!(flags & TYPEINFO_MOVABLE != 0, info.movable);
        assert_eq!(
            flags & TYPEINFO_TRIVIALLY_RELOCATABLE != 0,
            info.trivially_relocatable
        );
    }
}

#[test]
fn thread_properties_derive_structurally() {
    // Phase 47 increment A (design §§28–29): `@thread_bound` makes a nominal
    // type neither transferable nor shareable; aggregates combine by
    // component; reference/closure/raw handles are transferable but
    // conservatively not shareable; scalars are both.
    let (mut result, _) = check_text(
        "@thread_bound\n\
         struct UiContext { id: i64 }\n\
         struct Plain { a: i32, s: string }\n\
         struct HoldsBound { ui: UiContext }\n\
         struct HoldsPtr { p: Ptr<i32> }\n\
         enum Payload { Value(i32), Empty }\n\
         class Obj { v: i32 }\n\
         function f(): void { }",
    );

    let both = ThreadProperties {
        transferable: true,
        shareable: true,
    };

    // Scalars are transferable and shareable.
    assert_eq!(derive_thread_properties(&result, result.cx.i32_id()), both);

    // Structs, in any iteration order (HashMap keys are unordered):
    // UiContext (thread-bound) and HoldsBound (contains it) are
    // (false,false); HoldsPtr is (true,false); Plain is (true,true).
    // Build the `TyId`s first so the only borrows overlap is sequential.
    let struct_defs: Vec<DefId> = result.tables.struct_fields.keys().copied().collect();
    let struct_tys: Vec<TyId> = struct_defs
        .iter()
        .map(|def| {
            result
                .cx
                .mk(TyKind::Struct(*def, GenericArgs::types_only(Vec::new())))
        })
        .collect();
    let mut props: Vec<(bool, bool)> = struct_tys
        .iter()
        .map(|ty| {
            let p = derive_thread_properties(&result, *ty);
            (p.transferable, p.shareable)
        })
        .collect();
    props.sort_unstable();
    assert_eq!(
        props,
        vec![
            (false, false),
            (false, false),
            (true, false),
            (true, true),
            (true, true)
        ],
        "UiContext + HoldsBound (false,false), HoldsPtr (true,false), \
         Plain (true,true); `struct_fields` also lists the class's own fields"
    );

    // An enum with a scalar payload stays thread-safe.
    let payload = *result.tables.enum_tys.values().next().expect("Payload");
    assert_eq!(derive_thread_properties(&result, payload), both);

    // A class handle may transfer but is conservatively not shareable
    // (design §31: GC does not imply thread safety).
    let class_def = *result.tables.class_layout.keys().next().expect("Obj");
    let class_ty = result.cx.mk(TyKind::Class(
        class_def,
        GenericArgs::types_only(Vec::new()),
    ));
    assert_eq!(
        derive_thread_properties(&result, class_ty),
        ThreadProperties {
            transferable: true,
            shareable: false,
        }
    );
}

#[test]
fn const_eligibility_is_structural_and_transitive() {
    let (mut result, _) = check_text("function f(): void { }");
    let i32_ty = result.cx.i32_id();
    let str_ty = result.cx.str_id();
    assert!(const_eligible_of(
        &result.cx,
        &result.tables,
        &result.struct_instances,
        i32_ty
    ));
    // S17: a `string` folds - it owns nothing - so the type that is not
    // `ConstEligible` is one that needs drop.
    assert!(const_eligible_of(
        &result.cx,
        &result.tables,
        &result.struct_instances,
        str_ty
    ));
    let owned_slice = result.cx.mk(TyKind::OwnedSlice(i32_ty));
    assert!(!const_eligible_of(
        &result.cx,
        &result.tables,
        &result.struct_instances,
        owned_slice
    ));
    assert_eq!(
        const_ineligible_reason_of(
            &result.cx,
            &result.tables,
            &result.struct_instances,
            owned_slice
        ),
        Some(ConstIneligible::HeapView)
    );

    // A struct containing a `NeedsDrop` field is itself ineligible.
    let (mut result, _) = check_text(
        "struct Wrapper { s: [i32] }\n\
         function f(): void { }",
    );
    let def = *result
        .tables
        .struct_fields
        .keys()
        .next()
        .expect("struct Wrapper");
    let ty = result
        .cx
        .mk(TyKind::Struct(def, GenericArgs::types_only(Vec::new())));
    assert_eq!(
        const_ineligible_reason_of(&result.cx, &result.tables, &result.struct_instances, ty),
        Some(ConstIneligible::NeedsDrop)
    );

    // `@fixed_address` propagates structurally: the enclosing type is
    // ineligible even though it carries the attribute only transitively.
    let (mut result, _) = check_text(
        "@fixed_address\n\
         struct Fixed { id: i64 }\n\
         struct HoldsFixed { f: Fixed }\n\
         function f(): void { }",
    );
    let defs: Vec<DefId> = result.tables.struct_fields.keys().copied().collect();
    assert_eq!(defs.len(), 2);
    for def in defs {
        let ty = result
            .cx
            .mk(TyKind::Struct(def, GenericArgs::types_only(Vec::new())));
        assert_eq!(
            const_ineligible_reason_of(&result.cx, &result.tables, &result.struct_instances, ty),
            Some(ConstIneligible::FixedAddress)
        );
    }
}

#[test]
fn layout_and_property_meta_fields() {
    assert_eq!(property_field_of("Size"), Some(MetaField::Size));
    assert_eq!(property_field_of("Align"), Some(MetaField::Align));
    assert_eq!(
        property_field_of("FixedAddress"),
        Some(MetaField::IsNonMovable)
    );
    assert_eq!(
        property_field_of("FixedAfterPin"),
        Some(MetaField::IsAddressSensitive)
    );
    assert_eq!(property_field_of("Copyable"), Some(MetaField::IsCopyable));
    assert_eq!(
        property_field_of("ThreadTransferable"),
        Some(MetaField::IsThreadTransferable)
    );
    assert_eq!(
        property_field_of("ThreadShareable"),
        Some(MetaField::IsThreadShareable)
    );
    assert_eq!(meta_field_result(MetaField::Size), MetaResult::Int);
    assert_eq!(meta_field_result(MetaField::Align), MetaResult::Int);
    assert_eq!(meta_field_result(MetaField::IsNonMovable), MetaResult::Bool);
    assert_eq!(
        meta_field_result(MetaField::IsThreadTransferable),
        MetaResult::Bool
    );
    assert_eq!(
        meta_field_result(MetaField::IsAddressSensitive),
        MetaResult::Bool
    );
    for field in [MetaField::Size, MetaField::Align] {
        assert_eq!(MetaField::from_code(field.code()), Some(field));
    }
}

#[test]
fn enum_variant_meta_fields() {
    // phase-46 rev 14: the enum-introspection queries are ordinary
    // `TypeMeta` fields, with `variant_index_of` taking the same constant
    // string designator as `attr_index_of`.
    assert_eq!(
        meta_field_of("variant_count"),
        Some(MetaField::VariantCount)
    );
    assert_eq!(
        meta_field_of("variant_index_of"),
        Some(MetaField::VariantIndexOf)
    );
    assert_eq!(meta_field_result(MetaField::VariantCount), MetaResult::Int);
    assert_eq!(
        meta_field_result(MetaField::VariantIndexOf),
        MetaResult::Int
    );
    assert!(!meta_field_takes_str_arg(MetaField::VariantCount));
    assert!(meta_field_takes_str_arg(MetaField::VariantIndexOf));
    for field in [MetaField::VariantCount, MetaField::VariantIndexOf] {
        assert_eq!(MetaField::from_code(field.code()), Some(field));
    }
}

/// Shared prelude for the interface-collection tests (Phase 27 rev 3,
/// G08): a `Shape` interface with a struct and a class implementer.
fn collection_prelude() -> &'static str {
    "interface Shape {\n\
     function area(read self): i32;\n\
     }\n\
     struct Rect { w: i32, h: i32, }\n\
     class Circle { r: i32, }\n\
     Rect implements Shape {\n\
     function area(read self): i32 { return self.w * self.h; }\n\
     }\n\
     Circle implements Shape {\n\
     function area(read self): i32 { return 3 * self.r * self.r; }\n\
     }\n"
}

#[test]
fn interface_slice_literal_coerces_per_element() {
    // Heterogeneous concrete elements against a `[Shape]` target check
    // cleanly in `let` and call-argument positions, and the literal is
    // retargeted to the interface slice. The returned slice below is
    // class-only: struct element `data` is a frame address and must not
    // escape through a return (see
    // `struct_data_interface_slice_return_is_e2511`).
    let prelude = collection_prelude();
    let (result, _) = check_text(&format!(
        "{prelude}\
         function total(read shapes: [Shape]): i32 {{ return shapes[0].area(); }}\n\
         function make(): [Shape] {{ return [Circle(1), Circle(2)]; }}\n\
         function main(): void {{\n\
         let shapes: [Shape] = [Rect(2, 3), Circle(2)];\n\
         print(total(shapes));\n\
         print(total([Rect(1, 2), Circle(1)]));\n\
         }}\n"
    ));
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let found = result.types.values().any(|ty| {
        matches!(
            result.cx.kind(result.cx.resolve(*ty)),
            TyKind::Slice(_) | TyKind::OwnedSlice(_)
        )
    });
    assert!(found, "expected a slice type in the checked program");
}

#[test]
fn contextual_variant_overload() {
    let defs = "enum Mode { Quick, Slow }
        enum Other { Quick }
        function by_mode(m: Mode): i32 { return 1; }
        function by_int(n: i32): i32 { return 2; }
        function by_other(m: Other): i32 { return 3; }";
    let (result, _) = check_text(&format!(
        "{defs}
        function pick = overload {{ by_mode, by_int }};
        function main(): void {{ print(pick(.Quick)); }}"
    ));
    assert!(result.errors.is_empty(), "{:?}", result.errors);

    let (result, _) = check_text(&format!(
        "{defs}
        function pick = overload {{ by_mode, by_other }};
        function main(): void {{ print(pick(.Quick)); }}"
    ));
    assert!(result.errors.iter().any(|e| e.code == "E2702"));
}

#[test]
fn interface_slice_literal_ranks_against_overload() {
    // Phase 24 rev 6 (G08): an array literal of implementers ranks as an
    // allowed conversion against a `[Shape]` parameter in a free-group
    // overload, while an exact element-type match still wins an integer
    // literal.
    let prelude = collection_prelude();
    let (result, _) = check_text(&format!(
        "{prelude}\
         function show_shapes(read xs: [Shape]): i32 {{ return xs[0].area(); }}\n\
         function show_ints(read xs: [i32]): i32 {{ return xs[0]; }}\n\
         function show = overload {{ show_shapes, show_ints }};\n\
         function main(): void {{\n\
         print(show([Rect(1, 2), Circle(2)]));\n\
         print(show([7, 8]));\n\
         }}\n"
    ));
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    // The literal argument of the first call is claimed to `[Shape]`.
    let claimed = result.types.values().any(|ty| {
        matches!(
            result.cx.kind(result.cx.resolve(*ty)),
            TyKind::Slice(e) | TyKind::OwnedSlice(e)
                if matches!(result.cx.kind(result.cx.resolve(*e)), TyKind::Interface(_, _))
        )
    });
    assert!(
        claimed,
        "expected the literal to be claimed as an interface slice"
    );
}

#[test]
fn interface_slice_literal_ranks_against_method_overload() {
    // Same per-element ranking on the `extension` method-overload resolver.
    let prelude = collection_prelude();
    let (result, _) = check_text(&format!(
        "{prelude}\
         struct Canvas {{ n: i32, }}\n\
         extension Canvas {{\n\
         function draw_shapes(read self, xs: [Shape]): i32 {{ return xs[0].area(); }}\n\
         function draw_ints(read self, xs: [i32]): i32 {{ return xs[0]; }}\n\
         function draw = overload {{ draw_shapes, draw_ints }};\n\
         }}\n\
         function main(): void {{\n\
         let c = Canvas(1);\n\
         print(c.draw([Rect(1, 2), Circle(2)]));\n\
         print(c.draw([7, 8]));\n\
         }}\n"
    ));
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

/// Phase 24 rev 7 (G08): the constrained generic outranks the unconstrained
/// generic in the free-group resolver (frozen §5.4).
#[test]
fn constrained_generic_outranks_unconstrained() {
    let (result, _) = check_text(
        "interface Drawable { function draw(read self): i32; }\n\
         struct Shape { v: i32, }\n\
         Shape implements Drawable { function draw(read self): i32 { return self.v; } }\n\
         function pick_c<T: Drawable>(read x: T): i32 { return 1; }\n\
         function pick_u<U>(read x: U): i32 { return 2; }\n\
         function pick = overload { pick_c, pick_u };\n\
         function main(): void { print(pick(Shape(7))); }\n",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

/// A provably unmet bound is filtered before ordering, so the unconstrained
/// member wins instead of an E2702 tie or an E2406 bound error.
#[test]
fn unmet_generic_bound_is_filtered_before_ranking() {
    let (result, _) = check_text(
        "interface Drawable { function draw(read self): i32; }\n\
         struct Plain { v: i32, }\n\
         function pick_c<T: Drawable>(read x: T): i32 { return 1; }\n\
         function pick_u<U>(read x: U): i32 { return 2; }\n\
         function pick = overload { pick_c, pick_u };\n\
         function main(): void { print(pick(Plain(7))); }\n",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

/// Two equally constrained generics are genuinely equal candidates: the
/// ranking adds no hidden tie-break, so the tie stays E2702.
#[test]
fn equally_constrained_generics_stay_ambiguous() {
    let (result, _) = check_text(
        "interface Drawable { function draw(read self): i32; }\n\
         struct Shape { v: i32, }\n\
         Shape implements Drawable { function draw(read self): i32 { return self.v; } }\n\
         function a<T: Drawable>(read x: T): i32 { return 1; }\n\
         function b<T: Drawable>(read x: T): i32 { return 2; }\n\
         function pick = overload { a, b };\n\
         function main(): void { print(pick(Shape(7))); }\n",
    );
    assert!(
        result.errors.iter().any(|e| e.code == "E2702"),
        "{:?}",
        result.errors
    );
}

/// Phase 24 rev 7 (G08): a default `for` element binding is `read`
/// (Phase 13 §5.2/§11.2), so a `write self` method call through it reports
/// E2803 while a `read self` call is accepted.
#[test]
fn loop_element_binding_is_read_for_receiver_access() {
    let (result, _) = check_text(
        "struct Item { v: i32, }\n\
         extension Item { function bump(write self): i32 { self.v = self.v + 1; return self.v; } }\n\
         function main(): void {\n\
         let items: [Item] = [Item(1)];\n\
         for it of items { print(it.bump()); }\n\
         }\n",
    );
    assert!(
        result.errors.iter().any(|e| e.code == "E2803"),
        "{:?}",
        result.errors
    );
    let (ok, _) = check_text(
        "struct Item { v: i32, }\n\
         extension Item { function peek(read self): i32 { return self.v; } }\n\
         function main(): void {\n\
         let items: [Item] = [Item(1)];\n\
         for it of items { print(it.peek()); }\n\
         }\n",
    );
    assert!(ok.errors.is_empty(), "{:?}", ok.errors);
}

#[test]
fn interface_slice_literal_ranking_rejects_non_implementer() {
    // A literal overload argument with a non-implementer element is never
    // accepted by the read-only ranking probe: no candidate matches
    // (E2701) and the unclaimed heterogeneous literal reports the existing
    // E0301. The probe never silently prefers an unsound candidate.
    let prelude = collection_prelude();
    let (result, _) = check_text(&format!(
        "{prelude}\
         struct Label {{ text: string, }}\n\
         function show_shapes(read xs: [Shape]): i32 {{ return xs[0].area(); }}\n\
         function show = overload {{ show_shapes }};\n\
         function main(): void {{ print(show([Rect(1, 2), Label(\"hi\")])); }}\n"
    ));
    assert!(
        result.errors.iter().any(|e| e.code == "E2701"),
        "{:?}",
        result.errors
    );
    assert!(
        result.errors.iter().any(|e| e.code == "E0301"),
        "{:?}",
        result.errors
    );
}

#[test]
fn interface_slice_literal_rejects_non_implementer() {
    // A non-implementer element reports the existing E0301 shape.
    let prelude = collection_prelude();
    let (result, _) = check_text(&format!(
        "{prelude}\
         struct Label {{ text: string, }}\n\
         function main(): void {{\n\
         let shapes: [Shape] = [Rect(2, 3), Label(\"hi\")];\n\
         }}\n"
    ));
    assert!(
        result.errors.iter().any(|e| e.code == "E0301"),
        "{:?}",
        result.errors
    );
}

#[test]
fn struct_data_interface_slice_return_is_e2511() {
    // Struct element `data` is a frame address, so a struct-`data`
    // interface slice must not escape through a return — neither as a
    // direct literal nor through a local holding one. Class-only
    // slices (heap-stable `data`) stay clean. (Rev 8: the code is E2511,
    // not the overloaded E0301.)
    let prelude = collection_prelude();
    let (result, _) = check_text(&format!(
        "{prelude}\
         function make(): [Shape] {{ return [Rect(1, 1)]; }}\n\
         function main(): void {{ }}\n"
    ));
    assert!(
        result.errors.iter().any(|e| e.code == "E2511"),
        "{:?}",
        result.errors
    );
    let (result, _) = check_text(&format!(
        "{prelude}\
         function make(): [Shape] {{\n\
         let xs: [Shape] = [Rect(1, 1), Circle(1)];\n\
         return xs;\n\
         }}\n\
         function main(): void {{ }}\n"
    ));
    assert!(
        result.errors.iter().any(|e| e.code == "E2511"),
        "{:?}",
        result.errors
    );
    // Reassigning the local to a class-only slice clears the tracking.
    let (result, _) = check_text(&format!(
        "{prelude}\
         function make(): [Shape] {{\n\
         let xs: [Shape] = [Rect(1, 1)];\n\
         xs = [Circle(1), Circle(2)];\n\
         return xs;\n\
         }}\n\
         function main(): void {{ }}\n"
    ));
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let (result, _) = check_text(&format!(
        "{prelude}\
         function make(): [Shape] {{ return [Circle(1), Circle(2)]; }}\n\
         function main(): void {{ }}\n"
    ));
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn struct_data_tracking_covers_chains_and_destructuring() {
    // The return rejection extends through unannotated transfers
    // (`let ys = xs`), tuple destructuring (positional and via a tracked
    // tuple local), and `for` element bindings drawn from a tracked
    // collection. Scalar leaves destructured out of a carrying composite
    // stay clean.
    let prelude = collection_prelude();
    for body in [
        "let xs: [Shape] = [Rect(1, 1)];\nlet ys = xs;\nreturn ys;",
        "let xs: [Shape] = [Rect(1, 1)];\nlet (a, b) = (xs, 1);\nreturn a;",
        "let xs: [Shape] = [Rect(1, 1)];\nlet p = (xs, 1);\nlet (a, b) = p;\nreturn a;",
        "let xs: [Shape] = [Rect(1, 1)];\nfor s of xs {\nreturn [s];\n}",
    ] {
        let (result, _) = check_text(&format!(
            "{prelude}\
             function leak(): [Shape] {{\n\
             {body}\n\
             }}\n\
             function main(): void {{ }}\n"
        ));
        assert!(
            result.errors.iter().any(|e| e.code == "E2511"),
            "expected E2511 for `{body}`, got {:?}",
            result.errors
        );
    }
    // Scalar leaves and class-only flows stay clean.
    let (result, _) = check_text(&format!(
        "{prelude}\
         function second(): i32 {{\n\
         let xs: [Shape] = [Rect(1, 1)];\n\
         let (a, b) = (xs, 1);\n\
         return b;\n\
         }}\n\
         function main(): void {{ }}\n"
    ));
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let (result, _) = check_text(&format!(
        "{prelude}\
         function make(): [Shape] {{\n\
         let xs: [Shape] = [Circle(1)];\n\
         let ys = xs;\n\
         return ys;\n\
         }}\n\
         function main(): void {{ }}\n"
    ));
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn single_value_struct_backed_interface_return_is_e2511() {
    // A struct implementer's `data` is a frame address, so a single
    // interface value backed by it must not escape through a return
    // (Phase 27 rev 4; rev 8 code E2511): directly, through a `let`, or
    // through an assignment chain. Class implementers (heap-stable `data`)
    // stay clean, and reassigning the binding to a class clears the
    // tracking.
    let prelude = collection_prelude();
    for body in [
        "return Rect(1, 1);",
        "let r = Rect(1, 1);\nlet s: Shape = r;\nreturn s;",
        "let s: Shape = Rect(1, 1);\nreturn s;",
        "let s: Shape = Rect(1, 1);\ns = Rect(2, 2);\nreturn s;",
    ] {
        let (result, _) = check_text(&format!(
            "{prelude}\
             function leak(): Shape {{\n\
             {body}\n\
             }}\n\
             function main(): void {{ }}\n"
        ));
        assert!(
            result.errors.iter().any(|e| e.code == "E2511"),
            "expected E2511 for `{body}`, got {:?}",
            result.errors
        );
    }
    // A concrete (non-interface) struct return is not an interface escape.
    let (result, _) = check_text(&format!(
        "{prelude}\
         function rect(): Rect {{ return Rect(1, 1); }}\n\
         function main(): void {{ }}\n"
    ));
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    // Class-backed values and cleared tracking stay clean.
    for body in [
        "return Circle(1);",
        "let s: Shape = Circle(1);\nreturn s;",
        "let s: Shape = Rect(1, 1);\ns = Circle(1);\nreturn s;",
    ] {
        let (result, _) = check_text(&format!(
            "{prelude}\
             function make(): Shape {{\n\
             {body}\n\
             }}\n\
             function main(): void {{ }}\n"
        ));
        assert!(
            result.errors.is_empty(),
            "expected clean for `{body}`, got {:?}",
            result.errors
        );
    }
}

#[test]
fn struct_data_escape_covers_aggregate_param_closure_call() {
    // Phase 27 rev 8: the rev 4 frame-escape rule extends to a value that
    // reaches the `return` through an aggregate, an interface-typed
    // parameter, a closure capture, or a call that launders a frame-backed
    // value. Each is E2511.
    let prelude = collection_prelude();
    let cases = [
        // Aggregate: a struct implementer stored in a returned aggregate.
        "struct Holder { s: Shape }\n\
         function leak(): Holder { let r = Rect(1, 1); let h = Holder(r); return h; }",
        // Parameter provenance: an interface-typed parameter is unknown.
        "function leak(read s: Shape): Shape { return s; }",
        // Closure capture: the returned closure captures a frame local.
        "function leak(): function() -> i32 { let s: Shape = Rect(1, 1); return () => s.area(); }",
        // Call chain: a struct value crosses the call boundary.
        "function pass(read s: Shape): Shape { return Circle(1); }\n\
         function leak(): Shape { let r = Rect(1, 1); return pass(r); }",
    ];
    for case in cases {
        let (result, _) = check_text(&format!(
            "{prelude}\
             {case}\n\
             function main(): void {{ }}\n"
        ));
        assert!(
            result.errors.iter().any(|e| e.code == "E2511"),
            "expected E2511 for `{case}`, got {:?}",
            result.errors
        );
    }
    // Class-backed aggregates and heap-stable call results stay clean.
    let (result, _) = check_text(&format!(
        "{prelude}\
         struct Holder {{ s: Shape }}\n\
         function make(read s: Shape): Shape {{ return Circle(1); }}\n\
         function ok_agg(): Holder {{ let h = Holder(Circle(1)); return h; }}\n\
         function ok_call(): Shape {{ return make(Circle(1)); }}\n\
         function main(): void {{ }}\n"
    ));
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn single_value_non_implementer_reports_one_e0301() {
    // The rev 4 tracking must not double-report a non-implementer: only
    // the mismatch path fires.
    let prelude = collection_prelude();
    let (result, _) = check_text(&format!(
        "{prelude}\
         class Other {{ x: i32, }}\n\
         function main(): void {{\n\
         let o = Other(1);\n\
         let s: Shape = o;\n\
         }}\n"
    ));
    let e0301 = result.errors.iter().filter(|e| e.code == "E0301").count();
    assert_eq!(e0301, 1, "{:?}", result.errors);
}

#[test]
fn empty_interface_slice_literal_is_clean() {
    // The empty literal carries no elements to wrap or trace; retargeting
    // it to the interface-element slice is a no-op that checks cleanly.
    let prelude = collection_prelude();
    let (result, _) = check_text(&format!(
        "{prelude}\
         function main(): void {{\n\
         let xs: [Shape] = [];\n\
         }}\n"
    ));
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn heterogeneous_literal_without_target_is_e0301() {
    // With no interface-element target, mixed concrete elements are
    // E0301 (previously silent), while homogeneous literals are clean.
    let prelude = collection_prelude();
    let (result, _) = check_text(&format!(
        "{prelude}\
         function main(): void {{\n\
         let mixed = [Rect(2, 3), Circle(2)];\n\
         }}\n"
    ));
    assert!(
        result.errors.iter().any(|e| e.code == "E0301"),
        "{:?}",
        result.errors
    );
    let (result, _) = check_text(&format!(
        "{prelude}\
         function main(): void {{\n\
         let pair = [Rect(2, 3), Rect(1, 1)];\n\
         }}\n"
    ));
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

// -- E0313 / stringable classification (Phase 3 rev 5, G01) ----------

#[test]
fn interpolation_accepts_stringable_composites() {
    // Concrete structs, tuples, and array/slice literals whose
    // components are stringable interpolate; a generic struct
    // instantiated with a concrete argument is classified through its
    // substitution (`Box<i32>`), not its declared `T`.
    let (result, _) = check_text(
        "struct Point { x: i32, s: string }\n\
         struct Box<T> { v: T }\n\
         function show(b: Box<i32>): void {\n\
             let text = `b=${b}`;\n\
         }\n\
         function main(): void {\n\
             let p = Point(1, \"a\");\n\
             let a = `p=${p} t=${(7, p)} l=${[1, 2]}`;\n\
         }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn interpolation_rejects_non_stringable_component() {
    // An enum component has no textual form, so the whole struct is
    // not stringable (Phase 7 §4.8): E0313 at the template definition.
    let (result, _) = check_text(
        "enum Color { Red, Green }\n\
         struct Pen { color: Color, n: i32 }\n\
         function main(): void {\n\
             let pen = Pen(Color.Red, 1);\n\
             let text = `pen=${pen}`;\n\
         }",
    );
    assert!(
        result.errors.iter().any(|e| e.code == "E0313"),
        "{:?}",
        result.errors
    );
}

#[test]
fn interpolation_rejects_unconstrained_generic_at_definition() {
    // A bare type parameter, and a generic struct whose field is still
    // `T`, are rejected before monomorphization.
    let (result, _) = check_text(
        "function describe<T>(value: T): string {\n\
             return `value=${value}`;\n\
         }",
    );
    assert!(
        result.errors.iter().any(|e| e.code == "E0313"),
        "{:?}",
        result.errors
    );
    let (result, _) = check_text(
        "struct Box<T> { v: T }\n\
         function wrap<T>(b: Box<T>): string {\n\
             return `b=${b}`;\n\
         }",
    );
    assert!(
        result.errors.iter().any(|e| e.code == "E0313"),
        "{:?}",
        result.errors
    );
}

#[test]
fn method_generics_reach_fn_sig_and_where() {
    let src = "interface Show { function s(read self): i32; }\n\
               struct B { v: i32 }\n\
               extension B {\n\
                   function pick<T>(read self, read x: T): T where T.Implements(Show) { return x; }\n\
               }";
    let (result, _) = check_text(src);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let (pick_def, pick) = result
        .tables
        .fn_sigs
        .iter()
        .find(|(_, s)| s.generics.len() == 1 && s.params.len() == 2)
        .expect("a method with one generic parameter and a receiver");
    assert_eq!(pick.generics.len(), 1);
    // The `where` clause is keyed on the method DefId (the `FnSig` key),
    // mirroring the `Item::Fn` path.
    assert!(
        result.tables.where_clauses.contains_key(pick_def),
        "method where must key on the method DefId"
    );
}

#[test]
fn method_header_bounds_reach_param_bounds() {
    let src = "interface Show { function s(read self): i32; }\n\
               struct B { v: i32 }\n\
               extension B {\n\
                   function pick<T: Show>(read self, read x: T): T { return x; }\n\
               }";
    let (result, _) = check_text(src);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let pick = result
        .tables
        .fn_sigs
        .values()
        .find(|s| s.generics.len() == 1 && s.params.len() == 2)
        .expect("a method with one bounded generic parameter and a receiver");
    assert_eq!(
        result
            .tables
            .param_bounds
            .get(&pick.generics[0])
            .map(Vec::len),
        Some(1),
        "the method generic's header bound must be recorded"
    );
}

#[test]
fn implements_method_generics_reach_fn_sig_and_where() {
    let src = "interface Show { function s(read self): i32; }\n\
               struct B { v: i32 }\n\
               B implements Show {\n\
                   function s(read self): i32 { return self.v; }\n\
                   function pick<T>(read self, read x: T): T where T.Implements(Show) { return x; }\n\
               }";
    let (result, _) = check_text(src);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let (pick_def, _) = result
        .tables
        .fn_sigs
        .iter()
        .find(|(_, s)| s.generics.len() == 1 && s.params.len() == 2)
        .expect("an implements method with one generic parameter and a receiver");
    assert!(
        result.tables.where_clauses.contains_key(pick_def),
        "implements method where must key on the method DefId"
    );
}

#[test]
fn a_class_inheritance_cycle_is_reported_at_the_first_class_in_source_order() {
    // E2603 used to anchor on either class of A <-> B, depending on the
    // `class_base` hash iteration order: two analyses of one file could put the
    // error on different lines (and the editor compares two analyses).
    let src = "class A extends B { x: i32 }\n\
               class B extends A { y: i32 }\n\
               function main(): void {}\n";
    let first = u32::try_from(src.find("class A").unwrap()).unwrap();
    for run in 0..32 {
        let (result, _) = check_text(src);
        let diagnostic = result
            .errors
            .iter()
            .find(|diagnostic| diagnostic.code == "E2603")
            .expect("cyclic inheritance is rejected");
        let span = diagnostic.anchor().expect("the cycle is anchored");
        assert_eq!(
            span.lo.0, first,
            "run {run}: the first class in source order, got {:?}",
            result.errors
        );
    }
}

fn check_async_modules(text: &str) -> CheckResult {
    let mut sm = SourceMap::new();
    let src = sm.add("t.tn", text);
    let mut loader = resolve::loader::FsModuleLoader::new(".");
    let mut discovered = resolve::loader::discover(&mut loader, &mut sm, src);
    assert!(
        discovered
            .diagnostics
            .iter()
            .all(|d| d.level != diag::Level::Error),
        "{:?}",
        discovered.diagnostics
    );
    let resolved = resolve::resolve_modules(&discovered.graph, &mut discovered.asts);
    assert!(resolved.errors.is_empty(), "{:?}", resolved.errors);
    let mut combined = discovered.asts.remove(0);
    for module in discovered.asts {
        combined.items.extend(module.items);
    }
    combined.items = combined
        .items
        .into_iter()
        .map(|item| item.unexport().clone())
        .collect();
    check(&combined, &resolved.defs, &resolved.res)
}

#[test]
fn async_call_is_a_task_and_body_checks_logical_output() {
    let result = check_async_modules("async function answer(): i32 { return 42; } function main(): void { let t = answer(); let n: i32 = await t; }");
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert!(
        result.tables.fn_sigs.values().any(|sig| matches!(
            result.cx.kind(result.cx.resolve(sig.ret)),
            TyKind::Struct(_, _)
        )),
        "async call still has its logical result type"
    );
}

#[test]
fn async_call_cannot_be_used_as_the_ready_output() {
    let result = check_async_modules("async function answer(): i32 { return 42; } function main(): void { let n: i32 = answer(); }");
    assert!(
        result.errors.iter().any(|d| d.code == "E0301"),
        "{:?}",
        result.errors
    );
}

#[test]
fn async_foreign_callable_is_explicitly_rejected() {
    let mut sm = SourceMap::new();
    let src = sm.add(
        "ffi.tn",
        "extern(native) function answer(): i32 { return 42; }",
    );
    let mut parsed = parse(&sm, src);
    assert!(parsed.errors.is_empty());
    // The current grammar refuses the combined modifiers; validate the semantic
    // boundary too, for AST producers and the async-method parser integration.
    let Item::Fn(decl) = &mut parsed.ast.items[0] else {
        panic!("function")
    };
    decl.is_async = true;
    let resolved = resolve::resolve(&parsed.ast, src);
    let result = check(&parsed.ast, &resolved.defs, &resolved.res);
    assert!(
        result
            .errors
            .iter()
            .any(|d| d.code == "E4901" && d.message.contains("async")),
        "{:?}",
        result.errors
    );
}

#[test]
fn async_task_is_owned_thread_bound_and_has_generic_drop() {
    let result = check_async_modules("import core.task; async function answer<T>(move x: T): T { return x; } function main(): void { let t = answer(42); let n: i32 = await t; let y = task.yield_now(); await y; }");
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let (&def, &output) = result
        .tables
        .async_outputs
        .iter()
        .next()
        .expect("async output");
    let task = result.tables.fn_sigs[&def].ret;
    assert_eq!(
        crate::task_output(&result.cx, &result.tables, task),
        Some(output)
    );
    let task_def = result.tables.task_def.unwrap();
    assert!(result.tables.destructors.contains_key(&task_def));
    assert!(result
        .struct_instances
        .iter()
        .any(|i| i.def == task_def && i.substs == vec![result.cx.i32_id()]));
    assert!(crate::needs_drop(&result, task));
    assert!(!crate::is_copy(&result, task));
    let props = crate::derive_thread_properties(&result, task);
    assert!(!props.transferable && !props.shareable);
}

#[test]
fn async_body_return_is_checked_against_logical_output() {
    let result = check_async_modules("async function answer(): bool { return 42; }");
    assert!(
        result.errors.iter().any(|d| d.code == "E0301"),
        "{:?}",
        result.errors
    );
}

#[test]
fn generic_ready_await_keeps_projection_until_specialization() {
    let result = check_async_modules(
        "function drive<T>(x: T): void { let y = await x; } function main(): void { drive(42); }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert!(result
        .types
        .values()
        .any(|t| matches!(result.cx.kind(*t), TyKind::Awaited(_))));
}

#[test]
fn await_ready_numeric_literals_preserve_contextual_inference() {
    let result = check_async_modules("function id<T>(x: T): T { return x; } function main(): void { let n: i32 = await id(42); let f: f64 = await id(2.5); print(n); print(f); }");
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn same_named_task_is_ready_and_canonical_task_is_not_fabricable() {
    let ready = check_async_modules("import core.task; struct Task<T> { value: T } function main(): void { let x = Task(42); let y: Task<i32> = await x; }");
    assert!(ready.errors.is_empty(), "{:?}", ready.errors);
    let bad = check_async_modules("import core.task; function main(): void { let t = task.Task<i32>(Ptr<u8>.from_address(0)); }");
    assert!(
        bad.errors.iter().any(|d| d.code == "E4009"),
        "{:?}",
        bad.errors
    );
}

#[test]
fn async_borrowed_output_does_not_make_the_cold_task_a_view() {
    let result = check_async_modules("import core.task; async function borrowed(read xs: Slice<i32>): read Slice<i32> { return xs; } function take(move t: task.Task<read Slice<i32>>): void {} function build(read xs: Slice<i32>): void { let t = borrowed(xs); take(move t); }");
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let (&def, _) = result.tables.async_outputs.iter().next().unwrap();
    assert!(!crate::returns_view(&result, def));
}

#[test]
fn async_methods_wrap_every_signature_and_keep_logical_returns() {
    let result = check_async_modules("struct S { async function inherent(self): i32 { return 42; } async function make(): i32 { return 42; } } extension S { async function extra<T>(self, x: T): T { return x; } } class C { virtual async function value(self): i32 { return 42; } } interface I { async function id<T>(self, x: T): T; async function get(self): i32; async function fallback(self): i32 { return 42; } } S implements I { async function id<U>(self, x: U): U { return x; } async function get(self): i32 { return 42; } } function drive<T: I>(x: T): i32 { return await x.get(); } function main(): void { let s = S(); let a: i32 = await s.inherent(); let b: i32 = await s.extra(42); let c: i32 = await s.get(); let d: i32 = await s.fallback(); let e: i32 = await S.make(); let f: i32 = drive(s); let g: i32 = await s.id(42); }");
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(result.tables.async_outputs.len(), 9);
    for (&def, &output) in &result.tables.async_outputs {
        assert_eq!(
            crate::task_output(&result.cx, &result.tables, result.tables.fn_sigs[&def].ret),
            Some(output)
        );
    }
}

#[test]
fn async_methods_reject_ready_assignment_and_wrong_body_output() {
    for source in [
        "struct S { async function get(self): i32 { return 42; } } function main(): void { let s = S(); let n: i32 = s.get(); }",
        "struct S { async function get(self): bool { return 42; } }",
        "interface I { async function get(self): i32; } struct S {} S implements I { function get(self): i32 { return 42; } }",
    ] {
        let result = check_async_modules(source);
        assert!(!result.errors.is_empty(), "accepted {source}");
    }
}

#[test]
fn async_spawn_body_has_its_own_void_return_boundary() {
    let accepted = check_async_modules(
        "function parent(): i32 { concurrent { spawn { return; } } return 42; }",
    );
    assert!(accepted.errors.is_empty(), "{:?}", accepted.errors);
    let rejected = check_async_modules(
        "function parent(): i32 { concurrent { spawn { return 42; } } return 42; }",
    );
    assert!(
        rejected.errors.iter().any(|e| e.code == "E0301"),
        "{:?}",
        rejected.errors
    );
    let bad_break = check_async_modules(
        "function parent(): void { while (true) { concurrent { spawn { break; } } break; } }",
    );
    assert!(
        bad_break.errors.iter().any(|e| e.code == "E0312"),
        "{:?}",
        bad_break.errors
    );
}

#[test]
fn malformed_effect_ceilings_are_e4722() {
    for args in [
        "",
        "()",
        "(true)",
        "(none)",
        "(call = \"none\")",
        "(\"\")",
        "(\"opaque_io,may_suspend\")",
        "(\"may_suspend, opaque_io\")",
        "(\"none\", \"none\", \"none\")",
    ] {
        let (result, _) = check_text(&format!("@effect_ceiling{args} function f(): void {{}}"));
        assert!(
            result.tables.effect_ceilings.is_empty(),
            "malformed input must not become an empty ceiling"
        );
        assert!(
            result.errors.iter().any(|d| d.code == "E4722"),
            "{args}: {:?}",
            result.errors
        );
    }
    for source in [
        "@effect_ceiling(\"none\") struct S {}",
        "@effect_ceiling(\"none\") class C {}",
        "@effect_ceiling(\"none\") enum E { A }",
        "enum E { @effect_ceiling(\"none\") A }",
        "@effect_ceiling(\"none\") distinct D = i32;",
        "@effect_ceiling(\"none\") let x: i32 = 1;",
        "extension S { @effect_ceiling(\"none\") function g = overload { f }; function f(self): void {} } struct S {}",

        "struct S { @effect_ceiling(\"none\") x: i32 }",
        "@effect_ceiling(\"none\") const x: i32 = 1;",
        "function f(): void { @effect_ceiling(\"none\") let x = 1; }",
        "@effect_ceiling(\"none\") @effect_ceiling(\"none\") function f(): void {}",
    ] {
        let (result, _) = check_text(source);
        assert!(result.errors.iter().any(|d| d.code == "E4722"), "{source}: {:?}", result.errors);
    }
}

#[test]
fn effect_ceilings_are_canonical_for_every_callable_kind() {
    let (result, _) = check_text(
        r#"@effect_ceiling("none") function free(): void {} struct S { @effect_ceiling("may_suspend") function own(self): void {} } class C { @effect_ceiling("opaque_io") virtual function virtual_call(self): void {} } extension S { @effect_ceiling("may_suspend,opaque_io") function extra(self): void {} } interface I { @effect_ceiling("none", "may_suspend") function get(self): void; @effect_ceiling("opaque_io", "may_suspend,opaque_io") function fallback(self): void {} } S implements I { @effect_ceiling("none", "may_suspend") function get(self): void {} } extern(native) function unknown(): void;"#,
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let ceilings = &result.tables.effect_ceilings;
    assert_eq!(ceilings.len(), 7);
    assert!(ceilings
        .values()
        .any(|c| c.call == EffectSet::default() && c.latent == EffectSet::default()));
    assert!(ceilings
        .values()
        .any(|c| c.call.may_suspend && !c.call.opaque_io && c.latent == EffectSet::default()));
    assert!(ceilings
        .values()
        .any(|c| !c.call.may_suspend && c.call.opaque_io));
    assert!(ceilings
        .values()
        .any(|c| c.call.may_suspend && c.call.opaque_io));
    assert_eq!(
        ceilings.values().filter(|c| c.latent.may_suspend).count(),
        3
    );
    let unknown = result.tables.extern_fns.keys().next().unwrap();
    assert!(
        !ceilings.contains_key(unknown),
        "unknown native calls must remain conservative"
    );
}

#[test]
fn effect_ceilings_are_known_under_strict_attribute_checking() {
    let mut sm = SourceMap::new();
    let src = sm.add(
        "strict.tn",
        r#"@effect_ceiling("none") function f(): void {}"#,
    );
    let parsed = parse(&sm, src);
    let resolved = resolve::resolve(&parsed.ast, src);
    let checked = check_with(&parsed.ast, &resolved.defs, &resolved.res, true);
    assert!(checked.errors.is_empty(), "{:?}", checked.errors);
    assert_eq!(checked.tables.effect_ceilings.len(), 1);
}

#[test]
fn embedded_native_effect_ceilings_and_yield_latent_contract() {
    let result = check_async_modules("import core.atomic; import core.mem; import alloc.allocator; import std.fs; import std.env; import std.process; import std.stdio; import std.time; import std.net; import core.task;");
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    for (name, expected) in [
        ("tn_atomic_usize_load", EffectCeiling::default()),
        ("tn_default_memcpy", EffectCeiling::default()),
        ("tn_system_alloc", EffectCeiling::default()),
        (
            "tn_os_open",
            EffectCeiling {
                call: EffectSet {
                    may_suspend: true,
                    opaque_io: true,
                },
                latent: EffectSet::default(),
            },
        ),
        (
            "tn_net_connect",
            EffectCeiling {
                call: EffectSet {
                    may_suspend: true,
                    opaque_io: true,
                },
                latent: EffectSet::default(),
            },
        ),
        (
            "tn_async_yield_task",
            EffectCeiling {
                call: EffectSet::default(),
                latent: EffectSet {
                    may_suspend: true,
                    opaque_io: false,
                },
            },
        ),
    ] {
        let (&def, _) = result
            .tables
            .extern_fns
            .iter()
            .find(|(_, f)| f.symbol == name)
            .expect(name);
        assert_eq!(
            result.tables.effect_ceilings.get(&def),
            Some(&expected),
            "{name}"
        );
    }
    // The wrapper and the native handle producer both carry the latent contract.
    let yielding = result
        .tables
        .effect_ceilings
        .iter()
        .filter(|(_, c)| {
            !c.call.may_suspend && !c.call.opaque_io && c.latent.may_suspend && !c.latent.opaque_io
        })
        .collect::<Vec<_>>();
    assert_eq!(yielding.len(), 2);
}

#[test]
fn embedded_interface_slots_have_explicit_effect_ceilings() {
    let modules = [
        "core.cmp",
        "core.default",
        "core.iter",
        "core.hash",
        "core.ops",
        "core.parse",
        "core.io",
        "core.encoding",
        "alloc.allocator",
        "alloc.rc",
        "alloc.arc",
        "alloc.array",
        "alloc.string",
        "alloc.collections",
        "alloc.io",
        "alloc.encoding",
        "alloc.scratch",
        "std.path",
        "std.net",
    ];
    let source = modules
        .iter()
        .enumerate()
        .map(|(i, path)| format!("import {path} as m{i}; "))
        .collect::<String>();
    let checked = check_async_modules(&source);
    assert!(checked.errors.is_empty(), "{:?}", checked.errors);
    let mut count = 0;
    for method in checked.tables.interfaces.values().flat_map(|i| &i.methods) {
        count += 1;
        assert!(
            checked.tables.effect_ceilings.contains_key(&method.def),
            "missing library slot ceiling for {}",
            method.name
        );
    }
    assert!(
        count >= 140,
        "expected full embedded interface inventory, saw {count}"
    );
}

#[test]
fn incremental_effect_ceiling_changes_invalidate_stale_metadata() {
    let mut before_sm = SourceMap::new();
    let before_src = before_sm.add(
        "cache.tn",
        r#"@effect_ceiling("none") function f(): void {}"#,
    );
    let before = parse(&before_sm, before_src);
    let before_res = resolve::resolve(&before.ast, before_src);
    let cached = check_configured_incremental(
        &before.ast,
        &before_res.defs,
        &before_res.res,
        false,
        4,
        None,
        None,
    );
    assert!(cached.checked.errors.is_empty());
    let mut after_sm = SourceMap::new();
    let after_src = after_sm.add(
        "cache.tn",
        r#"@effect_ceiling("may_suspend,opaque_io") function f(): void {}"#,
    );
    let after = parse(&after_sm, after_src);
    let after_res = resolve::resolve(&after.ast, after_src);
    let changed_sources = HashSet::new();
    let reuse = IncrementalCheck {
        cached: &cached.checked,
        reused_diagnostics: &cached.reused_diagnostics,
        declaration_type_count: cached.declaration_type_count,
        changed_sources: &changed_sources,
    };
    let checked = check_configured_incremental(
        &after.ast,
        &after_res.defs,
        &after_res.res,
        false,
        4,
        None,
        Some(&reuse),
    );
    assert!(
        !checked.reused,
        "equal type prefixes cannot hide changed effect contracts"
    );
    assert!(checked.checked.errors.is_empty());
    let ceiling = checked
        .checked
        .tables
        .effect_ceilings
        .values()
        .next()
        .unwrap();
    assert!(ceiling.call.may_suspend && ceiling.call.opaque_io);
}

#[test]
fn cpu_runtime_boundaries_have_explicit_empty_effect_ceilings() {
    let checked = check_async_modules("import std.parallel; import core.cancellation; import core.atomic; import core.parse; import alloc.allocator; import alloc.scratch; import std.thread; import std.fs; import std.process; import std.stdio; import std.net;");
    assert!(checked.errors.is_empty(), "{:?}", checked.errors);
    let cpu = [
        "tn_pfail_begin",
        "tn_pfail_slot",
        "tn_pfail_slot_at",
        "tn_pfail_serial_step",
        "tn_pfail_count",
        "tn_pfail_index",
        "tn_pfail_ptr",
        "tn_pfail_end",
        "tn_cancel_new",
        "tn_cancel_clone",
        "tn_cancel_release",
        "tn_cancel_signal",
        "tn_cancel_is_set",
        "tn_atomic_usize_load",
        "tn_atomic_usize_fetch_add",
        "tn_atomic_usize_fetch_sub",
        "tn_atomic_usize_cas",
        "tn_parse_f64",
        "tn_parse_f32",
        "tn_default_alloc",
        "tn_default_alloc_atomic",
        "tn_default_dealloc",
        "tn_default_memcpy",
        "tn_default_memset",
        "tn_default_resize",
        "tn_default_remap",
        "tn_default_abort",
        "tn_gc_alloc",
        "tn_gc_alloc_atomic",
        "tn_system_alloc",
        "tn_system_free",
        "tn_system_resize",
        "tn_system_realloc",
        "tn_fixed_allocate",
        "tn_fixed_deallocate",
        "tn_fixed_reset",
        "tn_fixed_drop",
        "tn_arena_allocate",
        "tn_arena_deallocate",
        "tn_arena_reset",
        "tn_arena_used",
        "tn_arena_drop",
        "tn_mutex_lock",
        "tn_mutex_unlock",
        "tn_rwlock_read_lock",
        "tn_rwlock_read_unlock",
        "tn_rwlock_write_lock",
        "tn_rwlock_write_unlock",
        "tn_barrier_wait",
        "tn_semaphore_acquire",
        "tn_semaphore_try_acquire",
        "tn_semaphore_release",
        "tn_channel_init",
        "tn_channel_send",
        "tn_channel_receive",
        "tn_channel_close",
        "tn_channel_is_closed",
        "tn_channel_receive_or_closed",
        "tn_channel_try_take",
        "tn_channel_alloc",
        "tn_channel_free",
        "tn_channel_send_status",
        "tn_channel_receive_status",
    ];
    for name in cpu {
        let (&def, _) = checked
            .tables
            .extern_fns
            .iter()
            .find(|(_, f)| f.symbol == name)
            .expect(name);
        assert_eq!(
            checked.tables.effect_ceilings.get(&def),
            Some(&EffectCeiling::default()),
            "CPU runtime boundary {name} must not become async or opaque I/O"
        );
    }
    for name in [
        "tn_os_read_at",
        "tn_os_write_at",
        "tn_os_pipe_read",
        "tn_os_pipe_write",
        "tn_stdio_read",
        "tn_stdio_write",
        "tn_net_read",
        "tn_net_write",
    ] {
        let (&def, _) = checked
            .tables
            .extern_fns
            .iter()
            .find(|(_, f)| f.symbol == name)
            .expect(name);
        let ceiling = checked.tables.effect_ceilings[&def];
        assert!(
            ceiling.call.may_suspend && ceiling.call.opaque_io,
            "OS reader/writer {name} must retain both effects"
        );
    }
}

#[test]
fn readonly_clock_has_empty_cpu_effects_but_remains_runtime_only() {
    let checked = check_async_modules("import std.time; function read_clock(): i64 { return time.Instant.now().nanos; } function main(): void { parallel { let stamp = read_clock(); } }");
    assert!(checked.errors.is_empty(), "{:?}", checked.errors);
    let (&def, _) = checked
        .tables
        .extern_fns
        .iter()
        .find(|(_, f)| f.symbol == "tn_clock_monotonic_ns")
        .expect("canonical clock provider");
    assert_eq!(
        checked.tables.effect_ceilings.get(&def),
        Some(&EffectCeiling::default()),
        "Phase51 section2.9 item3 permits read-only clock observations in CPU work"
    );
    assert_eq!(
        checked.tables.fn_sigs[&def].ret,
        checked.cx.i64_id(),
        "preserve nanosecond timestamp representation"
    );
    let meta = check_async_modules("import std.time; meta function stamp(): i64 { let t = time.Instant.now(); return t.nanos; } const AT_BUILD: i64 = stamp(); function main(): void {}");
    assert!(
        meta.errors.iter().any(|e| e.code == "E4213"),
        "read-only effects must not make time a compile-time constant: {:?}",
        meta.errors
    );
}

#[test]
fn async_output_access_survives_moves_wrappers_and_generic_forwarding() {
    let checked = check_async_modules("import core.task; struct Value { n: i32 } struct Wrap<T> { task: T } trusted async function borrow(write v: Value): write Value { return place(Ptr<Value>.from_address(address_of(v))); } function id<T>(move v: T): T { return v; } function forward(move t: task.Task<write Value>): task.Task<write Value> { return move t; } trusted function main(): void { let v = Value(41); let t = borrow(write v); let w = Wrap(move t); let write r = await forward(id(w.task)); r.n = 42; }");
    assert!(checked.errors.is_empty(), "{:?}", checked.errors);
    assert_eq!(
        checked.place_calls.len(),
        1,
        "the await result is a place even after its task's origin is erased"
    );
}

#[test]
fn async_output_access_keeps_task_types_distinct_and_checks_place_body() {
    for (source, code) in [
        ("import core.task; struct V { n: i32 } trusted async function borrow(write v: V): write V { return place(Ptr<V>.from_address(address_of(v))); } function bad(move t: task.Task<write V>): task.Task<V> { return move t; }", "E0301"),
        ("struct V { n: i32 } async function borrow(write v: V): write V { return v; }", "E0301"),
        ("struct V { n: i32 } trusted async function borrow(read v: V): write V { return place(Ptr<V>.from_address(address_of(v))); }", "E4110"),
        ("struct V { n: i32 } trusted async function borrow(): write V { let v = V(1); return place(Ptr<V>.from_address(address_of(v))); }", "E4012"),
    ] {
        let checked = check_async_modules(source);
        assert!(checked.errors.iter().any(|d| d.code == code), "expected {code} for {source}: {:?}", checked.errors);
    }
}

#[test]
fn async_output_access_preserves_read_views_and_rejects_strengthening() {
    for tail in ["let write r = await t;", "let r = await t; take(move r);"] {
        let checked = check_async_modules(&format!("import core.task; struct H {{ task: task.Task<void> }} async function borrow(read h: H): read H {{ return h; }} function take(move h: H): void {{}} function main(): void {{ let h = H(task.yield_now()); let t = borrow(h); {tail} }}"));
        let expected = if tail.starts_with("let write") {
            "E1001"
        } else {
            "E2510"
        };
        assert!(
            checked.errors.iter().any(|d| d.code == expected),
            "{tail}: {:?}",
            checked.errors
        );
    }
    let ok = check_async_modules("import core.task; struct H { task: task.Task<void> } async function borrow(read h: H): read H { return h; } function observe(read h: H): void {} function main(): void { let h = H(task.yield_now()); let r = await borrow(h); observe(r); }");
    assert!(ok.errors.is_empty(), "{:?}", ok.errors);
    for (&def, &value) in &ok.tables.async_outputs {
        let output =
            crate::task_output_info(&ok.cx, &ok.tables, ok.tables.fn_sigs[&def].ret).unwrap();
        assert_eq!(output.access, Some(Access::Read));
        assert_eq!(output.ty, value);
        assert!(
            !crate::returns_view(&ok, def),
            "the constructor itself is still owned"
        );
        assert!(!crate::tables::returns_place(&ok.cx, &ok.tables, def));
    }
}

#[test]
fn qualified_task_outputs_do_not_enable_qualifiers_on_unrelated_types() {
    let checked = check_async_modules(
        "import core.task; struct Other<T> { value: T } function bad(x: Other<write i32>): void {}",
    );
    assert!(
        checked.errors.iter().any(|d| d.code == "E3502"),
        "{:?}",
        checked.errors
    );
    let checked = check_async_modules("import core.task; function bad(move x: task.Task<read i32>): task.Task<write i32> { return move x; }");
    let mismatch = checked
        .errors
        .iter()
        .find(|d| d.code == "E0301")
        .expect("access is part of type identity");
    assert!(
        mismatch.message.contains("read i32") && mismatch.message.contains("write i32"),
        "{}",
        mismatch.message
    );
}

#[test]
fn async_output_access_survives_methods_interfaces_and_nested_tasks() {
    let checked = check_async_modules("import core.task; struct V { n: i32 } struct Helper { trusted async function borrow(write v: V): write V { return place(Ptr<V>.from_address(address_of(v))); } } interface Lender { async function borrow(write self): write V; } V implements Lender { trusted async function borrow(write self): write V { return place(Ptr<V>.from_address(address_of(self))); } } extension V { trusted async function ext(write self): write V { return place(Ptr<V>.from_address(address_of(self))); } } async function nest(move t: task.Task<write V>): task.Task<write V> { return move t; } function id<T>(move t: task.Task<write T>): task.Task<write T> { return move t; } trusted function main(): void { let v = V(41); let write a = await id(Helper.borrow(write v)); let write b = await v.borrow(); let write c = await v.ext(); let t = await nest(Helper.borrow(write v)); let write d = await t; }");
    assert!(checked.errors.is_empty(), "{:?}", checked.errors);
    assert_eq!(checked.place_calls.len(), 4);
    let mismatch = check_async_modules("struct V { n: i32 } interface Lender { async function borrow(write self): write V; } V implements Lender { async function borrow(write self): V { return V(42); } }");
    assert!(
        mismatch.errors.iter().any(|d| d.code == "E2505"),
        "{:?}",
        mismatch.errors
    );
}

#[test]
fn generic_task_extractor_preserves_inferred_output_access() {
    let checked = check_async_modules("import core.task; struct V { n: i32 } trusted async function borrow(write v: V): write V { return place(Ptr<V>.from_address(address_of(v))); } function extract<T>(move t: task.Task<T>): T { return await t; } trusted function main(): void { let v = V(41); let write r = extract(borrow(write v)); r.n += 1; }");
    assert!(checked.errors.is_empty(), "{:?}", checked.errors);
    assert_eq!(
        checked.place_calls.len(),
        1,
        "ordinary extractor call must retain its inferred place category"
    );
}

#[test]
fn generic_task_extractor_preserves_read_borrow_and_owned_controls() {
    for tail in [
        "let write r = extract(t);",
        "let r = extract(t); take(move r);",
    ] {
        let checked = check_async_modules(&format!("import core.task; struct H {{ task: task.Task<void> }} async function borrow(read h: H): read H {{ return h; }} function extract<T>(move t: task.Task<T>): T {{ return await t; }} function take(move h: H): void {{}} function main(): void {{ let h = H(task.yield_now()); let t = borrow(h); {tail} }}"));
        let expected = if tail.starts_with("let write") {
            "E1001"
        } else {
            "E2510"
        };
        assert!(
            checked.errors.iter().any(|d| d.code == expected),
            "{tail}: {:?}",
            checked.errors
        );
    }
    let owned = check_async_modules("import core.task; struct V { n: i32 } async function value(): V { return V(41); } function extract<T>(move t: task.Task<T>): T { return await t; } function main(): void { let v = extract(value()); v.n = 42; }");
    assert!(owned.errors.is_empty(), "{:?}", owned.errors);
    assert!(owned.place_calls.is_empty());
    let copied_read = check_async_modules("import core.task; async function borrow(read n: i32): read i32 { return n; } function extract<T>(move t: task.Task<T>): T { return await t; } function main(): void { let v = extract(borrow(41)); v += 1; }");
    assert!(copied_read.errors.is_empty(), "{:?}", copied_read.errors);
    let discarded = check_async_modules("import core.task; struct V { n: i32 } trusted async function borrow(write v: V): write V { return place(Ptr<V>.from_address(address_of(v))); } function extract<T>(move t: task.Task<T>): T { return await t; } trusted function main(): void { let v = V(41); extract(borrow(write v)); }");
    assert!(
        discarded.errors.iter().any(|d| d.code == "E4110"),
        "{:?}",
        discarded.errors
    );
}

#[test]
fn generic_extractor_call_output_contract_distinguishes_borrowed_and_owned() {
    let checked = check_async_modules("import core.task; struct V { n: i32 } function extract<T>(move t: task.Task<T>): T { return await t; } trusted async function borrow(write v: V): write V { return place(Ptr<V>.from_address(address_of(v))); }");
    assert!(checked.errors.is_empty(), "{:?}", checked.errors);
    let mut cx = checked.cx.clone();
    let (&extract, sig) = checked
        .tables
        .fn_sigs
        .iter()
        .find(|(def, _)| {
            !checked.tables.async_outputs.contains_key(def)
                && matches!(
                    checked.cx.kind(checked.tables.fn_sigs[def].ret),
                    crate::TyKind::Param(_)
                )
                && checked.tables.fn_sigs[def].params.first().is_some_and(|p| {
                    crate::task_output_info(&checked.cx, &checked.tables, *p).is_some()
                })
        })
        .unwrap();
    let (&borrow, &logical) = checked.tables.async_outputs.iter().next().unwrap();
    let write = cx.mk(crate::TyKind::QualifiedOutput(logical, ast::Access::Write));
    let read = cx.mk(crate::TyKind::QualifiedOutput(logical, ast::Access::Read));
    let output = crate::call_output_info(&cx, &checked.tables, extract, write);
    assert!(output.is_place(&cx));
    assert_eq!(output.ty, logical);
    let output = crate::call_output_info(&cx, &checked.tables, extract, read);
    assert_eq!(output.access, Some(ast::Access::Read));
    assert!(!output.is_place(&cx));
    assert_eq!(
        crate::call_output_info(&cx, &checked.tables, extract, logical).access,
        None
    );
    assert_eq!(
        crate::call_output_info(
            &cx,
            &checked.tables,
            borrow,
            checked.tables.fn_sigs[&borrow].ret
        )
        .access,
        None,
        "async constructor still owns its Task"
    );
    assert!(
        !crate::tables::returns_place(&cx, &checked.tables, extract),
        "the generic template has no fixed place ABI: classify the substituted return"
    );
    assert!(matches!(cx.kind(sig.ret), crate::TyKind::Param(_)));
}
