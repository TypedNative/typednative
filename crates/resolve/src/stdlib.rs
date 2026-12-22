//! Phase 50 I1 (50-R1): the minimal `core`/`alloc`/`std` module-tree skeleton.
//!
//! Phase 50 §2.1 fixes the **layer assignment** of every standard-library
//! declaration but leaves exact module packaging implementation-defined. This
//! module ships a small, freestanding skeleton following Design §32's proposed
//! organization, embedded as source text (like the synthetic `std.build`
//! module) so it needs no filesystem layout and no runtime/library bootstrap.
//!
//! The skeleton exists to exercise the layering rules: `alloc` modules depend
//! on `core`, and `std` modules depend on `core`/`alloc`, while `core` depends
//! on nothing above it. The full library surface (protocols, allocator,
//! collections) is later Phase 50 increments (I2–I5) and is not defined here;
//! what this increment fixes is the layer graph and its enforcement.
//!
//! ## Why some modules are empty
//!
//! The spec's module tree names types that are already **compiler-provided** in
//! this implementation (`Result`, `Range`, `Ptr`, `NonNull` are prelude types;
//! `Slice<T>` has a compiler representation). A library module may not redeclare
//! a prelude type (name resolution rejects the duplicate), so those modules are
//! present as reserved leaf modules whose declarations await the values/
//! memory increments (P50-06). They still participate in the layer graph.

use diag::Diagnostic;

use crate::layers::Layer;
use crate::modules::{ModuleGraph, ModulePath};

/// `core` — allocation-free foundations (Design §32).
///
/// Phase 50 §3.2 fixes the comparison/equality protocol declarations here.
/// `Ordering` is prelude-active (§2.5); `Equatable`/`Comparable` are
/// always-importable but **not** prelude-active. Conformance is nominal and
/// explicit via `implements` with no operator overloading (Phase 24).
/// The v1 scalar implementer set (§3.5) declares its `Equatable` half here;
/// `core.hash` declares the `Hashable` half for the same scalars.
pub const CORE_CMP: &str = "\
export enum Ordering { Less, Equal, Greater }

export interface Equatable {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function equals(read self, read other: Self): bool;
}

export interface Comparable {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function compare(read self, read other: Self): Ordering;
}

// v1 implementer set (Phase 50 §3.5): the primitive scalars conform to
// `Equatable`. `usize`/`isize` lower to the `u64`/`i64` kinds, so both
// spellings are registered. `char`'s `Hashable` half lives in `core.hash`,
// where it discriminates through ordered comparisons (recorded there).
bool implements Equatable {
    function equals(read self, read other: Self): bool {
        return self == other;
    }
}

char implements Equatable {
    function equals(read self, read other: Self): bool {
        return self == other;
    }
}

i8 implements Equatable {
    function equals(read self, read other: Self): bool {
        return self == other;
    }
}

i16 implements Equatable {
    function equals(read self, read other: Self): bool {
        return self == other;
    }
}

i32 implements Equatable {
    function equals(read self, read other: Self): bool {
        return self == other;
    }
}

i64 implements Equatable {
    function equals(read self, read other: Self): bool {
        return self == other;
    }
}

u8 implements Equatable {
    function equals(read self, read other: Self): bool {
        return self == other;
    }
}

u16 implements Equatable {
    function equals(read self, read other: Self): bool {
        return self == other;
    }
}

u32 implements Equatable {
    function equals(read self, read other: Self): bool {
        return self == other;
    }
}

u64 implements Equatable {
    function equals(read self, read other: Self): bool {
        return self == other;
    }
}

usize implements Equatable {
    function equals(read self, read other: Self): bool {
        return self == other;
    }
}

isize implements Equatable {
    function equals(read self, read other: Self): bool {
        return self == other;
    }
}

f32 implements Equatable {
    function equals(read self, read other: Self): bool {
        return self == other;
    }
}

f64 implements Equatable {
    function equals(read self, read other: Self): bool {
        return self == other;
    }
}

// The `Comparable` half of the v1 scalar implementer set (§3.2/§3.5): the
// ordering follows the built-in `<`/`>` for `char` and the numeric kinds, and
// `false < true` for `bool`. A `NaN` operand satisfies neither `<` nor `>`, so
// float `compare` yields `Ordering.Equal` — a defined outcome, matching the
// float policy that already makes `NaN` unequal to itself and unusable as a
// `Map`/`Set` key (§3.5).

bool implements Comparable {
    function compare(read self, read other: Self): Ordering {
        if (self == other) {
            return Ordering.Equal;
        }
        if (self) {
            return Ordering.Greater;
        }
        return Ordering.Less;
    }
}

char implements Comparable {
    function compare(read self, read other: Self): Ordering {
        if (self < other) {
            return Ordering.Less;
        }
        if (self > other) {
            return Ordering.Greater;
        }
        return Ordering.Equal;
    }
}

i8 implements Comparable {
    function compare(read self, read other: Self): Ordering {
        if (self < other) {
            return Ordering.Less;
        }
        if (self > other) {
            return Ordering.Greater;
        }
        return Ordering.Equal;
    }
}

i16 implements Comparable {
    function compare(read self, read other: Self): Ordering {
        if (self < other) {
            return Ordering.Less;
        }
        if (self > other) {
            return Ordering.Greater;
        }
        return Ordering.Equal;
    }
}

i32 implements Comparable {
    function compare(read self, read other: Self): Ordering {
        if (self < other) {
            return Ordering.Less;
        }
        if (self > other) {
            return Ordering.Greater;
        }
        return Ordering.Equal;
    }
}

i64 implements Comparable {
    function compare(read self, read other: Self): Ordering {
        if (self < other) {
            return Ordering.Less;
        }
        if (self > other) {
            return Ordering.Greater;
        }
        return Ordering.Equal;
    }
}

u8 implements Comparable {
    function compare(read self, read other: Self): Ordering {
        if (self < other) {
            return Ordering.Less;
        }
        if (self > other) {
            return Ordering.Greater;
        }
        return Ordering.Equal;
    }
}

u16 implements Comparable {
    function compare(read self, read other: Self): Ordering {
        if (self < other) {
            return Ordering.Less;
        }
        if (self > other) {
            return Ordering.Greater;
        }
        return Ordering.Equal;
    }
}

u32 implements Comparable {
    function compare(read self, read other: Self): Ordering {
        if (self < other) {
            return Ordering.Less;
        }
        if (self > other) {
            return Ordering.Greater;
        }
        return Ordering.Equal;
    }
}

u64 implements Comparable {
    function compare(read self, read other: Self): Ordering {
        if (self < other) {
            return Ordering.Less;
        }
        if (self > other) {
            return Ordering.Greater;
        }
        return Ordering.Equal;
    }
}

usize implements Comparable {
    function compare(read self, read other: Self): Ordering {
        if (self < other) {
            return Ordering.Less;
        }
        if (self > other) {
            return Ordering.Greater;
        }
        return Ordering.Equal;
    }
}

isize implements Comparable {
    function compare(read self, read other: Self): Ordering {
        if (self < other) {
            return Ordering.Less;
        }
        if (self > other) {
            return Ordering.Greater;
        }
        return Ordering.Equal;
    }
}

f32 implements Comparable {
    function compare(read self, read other: Self): Ordering {
        if (self < other) {
            return Ordering.Less;
        }
        if (self > other) {
            return Ordering.Greater;
        }
        // A NaN operand satisfies neither `<` nor `>`. NaN is ordered after every
        // number and equal to itself, so `compare` is a total order (A50-values-protocols-05).
        let self_nan = self != self;
        let other_nan = other != other;
        if (self_nan && !other_nan) {
            return Ordering.Greater;
        }
        if (!self_nan && other_nan) {
            return Ordering.Less;
        }
        return Ordering.Equal;
    }
}

f64 implements Comparable {
    function compare(read self, read other: Self): Ordering {
        if (self < other) {
            return Ordering.Less;
        }
        if (self > other) {
            return Ordering.Greater;
        }
        // A NaN operand satisfies neither `<` nor `>`. NaN is ordered after every
        // number and equal to itself, so `compare` is a total order (A50-values-protocols-05).
        let self_nan = self != self;
        let other_nan = other != other;
        if (self_nan && !other_nan) {
            return Ordering.Greater;
        }
        if (!self_nan && other_nan) {
            return Ordering.Less;
        }
        return Ordering.Equal;
    }
}

// S18 (phase 50 rev 102): identity, not equality. `same(a, b)` answers whether
// two **class handles** denote the same object; `Equatable.equals` answers
// whether two values are equal. Phase 25 rev 5 keeps identity out of the
// operators, so it is a named function: `cmp.same(a, b)`.
//
// A handle is copied, so both arguments are handles to the same object. A
// **value** type is copied into each `read` parameter, so the two addresses are
// always different (even for the same local): `same` is a handle test, and a
// value is compared with `equals`, never with `same`.
export trusted function same<T>(read a: T, read b: T): bool {
    return address_of(a) == address_of(b);
}
";

/// `core.testing` - assertions (Phase 03 section 5.13, Phase 50 section 3.6).
///
/// Imported explicitly; none of the names is a prelude name. A failed assertion writes
/// `typednative: assertion failed` to stderr and terminates through the Phase 53 abort, so
/// `expect_abort` (when native tests land) can match it. Recorded limits of this library
/// form: the failure line carries no `<file>:<line>` (a library function cannot see its caller's
/// span), the optional message goes to stdout, and `assert_eq` never prints the operands
/// (there is no `Display` protocol, P50-08-R6); a compiler-known `assert_eq` would lift the
/// last two. `assert_no_leak` is checked at run time, not by E2006.
pub const CORE_TESTING: &str = "\
import core.cmp;
import core.mem;

@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_assert_fail(): void;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_assert_eq_fail(): void;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_assert_no_leak_unavailable(): void;
@effect_ceiling(\"none\")
extern(native) function tn_no_gc_mode(): u64;

// The expectation marker of a native test (Phase 32 section 5.7). It has no run-time effect:
// `tn test` reads it from the source. Anywhere but the first statement of an `@test`
// function it is E3209.
export function expect_abort(message: string): void {
}

export trusted function assert_condition(condition: bool): void {
    if (!condition) {
        tn_assert_fail();
    }
}

export trusted function assert_message(condition: bool, message: string): void {
    if (!condition) {
        println(message);
        tn_assert_fail();
    }
}

export function assert = overload { assert_condition, assert_message };

export trusted function assert_eq_values<T: cmp.Equatable>(read actual: T, read expected: T): void {
    if (actual != expected) {
        tn_assert_eq_fail();
    }
}

export trusted function assert_eq_message<T: cmp.Equatable>(read actual: T, read expected: T, message: string): void {
    if (actual != expected) {
        println(message);
        tn_assert_eq_fail();
    }
}

export function assert_eq = overload { assert_eq_values, assert_eq_message };

// Runs `f` and fails when it allocated more default-path blocks than it freed. Only the
// no-GC mode releases on dealloc; in a collecting build the call aborts (never a silent pass).
export trusted function assert_no_leak(f: function() -> void): void {
    if (tn_no_gc_mode() == 0) {
        tn_assert_no_leak_unavailable();
    }
    let allocated_before = mem.alloc_count();
    let freed_before = mem.free_count();
    f();
    let allocated = mem.alloc_count() - allocated_before;
    let freed = mem.free_count() - freed_before;
    if (allocated != freed) {
        print(`leak: allocated `);
        print(allocated);
        print(`, freed `);
        println(freed);
        tn_assert_fail();
    }
}
";

/// `core.result` — `Result<T,E>` is compiler-provided (Phase 46 prelude); the
/// library placement of its helpers awaits the values increment (P50-06).
pub const CORE_RESULT: &str = "// `Result<T,E>` is compiler-provided (Phase 46).\n";

/// `core.iter` — the fundamental iterator protocol (Design §9, Phase 50 §3.4).
///
/// The receiver is `write self`; each `next` may mutate cursor state. The
/// signature is P50-03's `next(write self) -> T?`. This is the source spelling of
/// the same language protocol frozen Phase 24 names `IterProtocol`
/// (`next(read|write self) -> Optional<E>`); the name/signature reconciliation is
/// **P50-06-R5** (Phase 50 §8.4). `Iterator<T>` is prelude-active (§2.5).
pub const CORE_ITER: &str = "\
export interface Iterator<T> {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function next(write self): T?;
}

// ## The iterator-adapter pack (§3.4, P50-08; S20)
//
// Activated by the explicit named-extension import `import
// core.iter_adapters.IteratorMethods;` — importing `core.iter` alone does not
// activate it: the pack is declared by a module other than its receiver type's,
// so it is foreign and the same-module rule of Phase 48 §5.6 rev 15 does not
// apply (the opt-in of Phase 50 §2.5). The member set is fixed by §3.4:
// `map`, `filter`, `fold`, `enumerate`, `take`, `skip`.
//
// The lazy adapters are state-only (`take`/`skip`/`enumerate`) or hold the
// caller's callable (`map`/`filter`); an adapter's `next` calls that callable
// only after the inner cursor access has completed. `fold` cannot: its loop
// holds the cursor's `write` access across the reducer call, and an indirect
// call with unknown effects conflicts with a live access (Phase 23/24, E1101),
// so the call routes through the direct helper `apply_fold`, whose effect
// summary the analysis resolves. `filter` needs the same route for its in-loop
// predicate call.
export struct TakeIter<T> {
    inner: Iterator<T>,
    remaining: usize,
}

TakeIter<T> implements Iterator<T> {
    function next(write self): T? {
        if (self.remaining == 0) {
            return none;
        }
        self.remaining = self.remaining - 1;
        return self.inner.next();
    }
}

export struct SkipIter<T> {
    inner: Iterator<T>,
    remaining: usize,
}

SkipIter<T> implements Iterator<T> {
    function next(write self): T? {
        let write skipping = true;
        while (skipping) {
            if (self.remaining == 0) {
                skipping = false;
            } else {
                match (self.inner.next()) {
                    some(_) => { self.remaining = self.remaining - 1; },
                    none => { self.remaining = 0; return none; },
                }
            }
        }
        return self.inner.next();
    }
}

export struct EnumerateIter<T> {
    inner: Iterator<T>,
    index: usize,
}

EnumerateIter<T> implements Iterator<(usize, T)> {
    function next(write self): (usize, T)? {
        match (self.inner.next()) {
            some(v) => {
                let i = self.index;
                self.index = i + 1;
                return (i, v);
            },
            none => { return none; },
        }
    }
}

export struct MapIter<T, U> {
    inner: Iterator<T>,
    f: function(T) -> U,
}

MapIter<T, U> implements Iterator<U> {
    function next(write self): U? {
        match (self.inner.next()) {
            some(v) => {
                let f = self.f;
                return f(v);
            },
            none => { return none; },
        }
    }
}

export struct FilterIter<T> {
    inner: Iterator<T>,
    keep: function(T) -> bool,
}

FilterIter<T> implements Iterator<T> {
    function next(write self): T? {
        let write looking = true;
        while (looking) {
            match (self.inner.next()) {
                some(v) => {
                    let keep = self.keep;
                    if (apply_pred<T>(keep, v)) {
                        return v;
                    }
                },
                none => { looking = false; },
            }
        }
        return none;
    }
}

function apply_pred<T>(read f: function(T) -> bool, v: T): bool {
    return f(v);
}

";

/// `core.iter_adapters` — the iterator-adapter pack (Phase 50 §3.4, P50-08; S20).
///
/// It lives in its own module so the pack is **foreign** to `Iterator<T>` and keeps
/// the explicit opt-in of Phase 50 §2.5: importing `core.iter` does not activate
/// it, and a module that wants the adapters imports this pack by name (Phase 48
/// §5.6 rev 15). The member set and the signatures are unchanged.
pub const CORE_ITER_ADAPTERS: &str = "\
import core.iter;

// The pack's receiver and its result types belong to `core.iter`: only the pack
// moves, so a caller keeps `import core.iter;` for the protocol and the adapter
// types and adds this pack's named import to activate it (Phase 50 §2.5).
function apply_fold<S, T>(read f: function(S, T) -> S, a: S, v: T): S {
    return f(a, v);
}

export extension<T> IteratorMethods for iter.Iterator<T> {
    function take(write self, n: usize): iter.TakeIter<T> {
        return iter.TakeIter<T>(self, n);
    }

    function skip(write self, n: usize): iter.SkipIter<T> {
        return iter.SkipIter<T>(self, n);
    }

    function enumerate(write self): iter.EnumerateIter<T> {
        return iter.EnumerateIter<T>(self, 0);
    }

    function map<U>(write self, f: function(T) -> U): iter.MapIter<T, U> {
        return iter.MapIter<T, U>(self, f);
    }

    function filter(write self, keep: function(T) -> bool): iter.FilterIter<T> {
        return iter.FilterIter<T>(self, keep);
    }

    function fold<S>(write self, init: S, read f: function(S, T) -> S): S {
        let write acc = init;
        while (let v = self.next()) {
            acc = apply_fold<S, T>(f, acc, v);
        }
        return acc;
    }
}
";

/// `core.range` — `Range<T>` is a prelude type (Phase 54); construction sugar
/// and endpoint families await P50-06.
pub const CORE_RANGE: &str = "// `Range<T>` is a compiler-provided prelude type.\n";

/// `core.hash` — the hashing protocol (Phase 50 §3.5; closes P50-06-R3).
///
/// `Hashable extends Equatable` (flat conformance), the `Hasher` sink, and the
/// concrete `DefaultHasher`. These are **always-importable but not
/// prelude-active** (§2.5): they are nameable only after `import core.hash;`.
///
/// ## Law and v1 status
///
/// The library contract is `a.equals(b) ⇒ hash(a) == hash(b)`. The concrete
/// `DefaultHasher` algorithm is implementation-defined (P50-10) and
/// deterministic/seedless in v1 (P50-08-R1). Its required property is
/// determinism: equal values drive the same `write_*` sequence, so they reach
/// the same accumulator. Every integer width widens through the exact
/// `try_cast` and reaches `write_u64` with its whole value (a signed value
/// zigzag-folded), so keys that differ hash apart; floats and `bool` stay
/// deterministic contributors (they satisfy the law; full float-bit mixing awaits
/// a float-to-bits conversion — see the Phase 50 I2 report). `f32`/`f64` signed zero is canonicalized (`-0.0 == 0.0`
/// takes the same path); `NaN`, being unequal to itself, is a defined non-key
/// (§3.5). `DefaultHasher.new()` is the associated-function spelling (Phase 48
/// rev 9); the positional struct constructor remains valid v1 construction.
///
/// ## Recorded deviations (this increment)
///
/// * `DefaultHasher.state` is **public** and constructed positionally
///   (`DefaultHasher(0)`); the spec calls it an "implementation-private
///   accumulator" and names `DefaultHasher.new()`. The language has no field
///   visibility so the state stays public, and both spellings construct the
///   same zero state: the positional form is positional-compatible, while
///   `.new()` (an associated function per Phase 48 rev 9, as proven by the
///   codec constructors and `Layout.new`/`StringSlice.from_utf8`) is the
///   spec-sanctioned spelling.
/// * The **scalar half** of the §3.5 implementer set is declared in this module
///   (the blocks below, plus `core.cmp`'s `Equatable` half). The
///   `String`/`StringSlice` halves have landed; only the `Array`/`Slice`
///   halves are not declared yet (recorded roadblock, §3.5).
///   `char` conforms to `Hashable` through ordered comparisons: the language
///   has no `char` -> integer or byte conversion, so a `char` cannot name its
///   scalar value and instead discriminates into ranges that drive distinct
///   `write_u64` constants (equal chars take the same branch, so the
///   `equals => equal hash` law holds; recorded in the I2 report).
pub const CORE_HASH: &str = "\
import core.cmp;

export interface Hashable extends cmp.Equatable {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function hash(read self, write hasher: Hasher): void;
}

export interface Hasher {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function write_bool(write self, value: bool): void;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function write_i8(write self, value: i8): void;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function write_i16(write self, value: i16): void;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function write_i32(write self, value: i32): void;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function write_i64(write self, value: i64): void;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function write_isize(write self, value: isize): void;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function write_u8(write self, value: u8): void;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function write_u16(write self, value: u16): void;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function write_u32(write self, value: u32): void;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function write_u64(write self, value: u64): void;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function write_usize(write self, value: usize): void;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function write_f32(write self, value: f32): void;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function write_f64(write self, value: f64): void;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function write_bytes(write self, bytes: Slice<u8>): void;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function finish(read self): u64;
}

export struct DefaultHasher {
    state: u64,
}

DefaultHasher implements Hasher {
    function write_bool(write self, value: bool): void {
        if (value) {
            self.state = self.state ^ 1;
        }
        self.state = wrapping_mul(self.state, 1099511628211);
    }

    // Every integer width reaches `write_u64` with its whole value (A50-owning-storage-07:
    // a sign-only mix sent every non-negative key to one hash, so a table could not help).
    // A signed value is zigzag-folded (`2m` for `m >= 0`, `2(-m - 1) + 1` for a negative
    // one), which keeps distinct values distinct and equal values equal.
    function write_i8(write self, value: i8): void {
        let wide = try try_cast<i64>(value) else {
            0
        };
        self.write_i64(wide);
    }

    function write_i16(write self, value: i16): void {
        let wide = try try_cast<i64>(value) else {
            0
        };
        self.write_i64(wide);
    }

    function write_i32(write self, value: i32): void {
        let wide = try try_cast<i64>(value) else {
            0
        };
        self.write_i64(wide);
    }

    function write_i64(write self, value: i64): void {
        if (value < 0) {
            let m = try try_cast<u64>(0 - (value + 1)) else {
                0
            };
            self.write_u64(m * 2 + 1);
        } else {
            let m = try try_cast<u64>(value) else {
                0
            };
            self.write_u64(m * 2);
        }
    }

    function write_isize(write self, value: isize): void {
        let wide = try try_cast<i64>(value) else {
            0
        };
        self.write_i64(wide);
    }

    function write_u8(write self, value: u8): void {
        let wide = try try_cast<u64>(value) else {
            0
        };
        self.write_u64(wide);
    }

    function write_u16(write self, value: u16): void {
        let wide = try try_cast<u64>(value) else {
            0
        };
        self.write_u64(wide);
    }

    function write_u32(write self, value: u32): void {
        let wide = try try_cast<u64>(value) else {
            0
        };
        self.write_u64(wide);
    }

    function write_u64(write self, value: u64): void {
        self.state = self.state ^ value;
        self.state = wrapping_mul(self.state, 1099511628211);
    }

    function write_usize(write self, value: usize): void {
        self.state = self.state ^ value;
        self.state = wrapping_mul(self.state, 1099511628211);
    }

    function write_f32(write self, value: f32): void {
        if (value == 0.0) {
            self.state = self.state ^ 1;
        }
        self.state = wrapping_mul(self.state, 1099511628211);
    }

    function write_f64(write self, value: f64): void {
        if (value == 0.0) {
            self.state = self.state ^ 1;
        }
        self.state = wrapping_mul(self.state, 1099511628211);
    }

    function write_bytes(write self, bytes: Slice<u8>): void {
        for b of bytes {
            let wide = try try_cast<u64>(b) else {
                0
            };
            self.write_u64(wide);
        }
    }

    // The multiply leaves the low bits the weakest; folding the high half down keeps a
    // power-of-two table well spread.
    function finish(read self): u64 {
        return self.state ^ (self.state >> 32);
    }
}

extension DefaultHasher {
    function new(): DefaultHasher {
        return DefaultHasher(0);
    }
}

// v1 implementer set (Phase 50 §3.5): the primitive scalars conform to
// `Hashable`, which flattens to `Equatable`, so every block also supplies the
// required `equals`. That `equals` duplicates `core.cmp`'s scalar block: the
// language cannot call another module's method body, and both bodies are the
// built-in `==`, so the duplication is required by contract flattening rather
// than an approximation. `usize`/`isize` lower to the
// `u64`/`i64` kinds and both spellings are registered. `char` cannot name its
// scalar value (no char -> integer/byte conversion exists), so its block
// discriminates through ordered comparisons into ranges that drive distinct
// `write_u64` constants; equal chars take the same branch, so the
// `equals => equal hash` law holds, and finer per-scalar mixing awaits scalar
// conversion intrinsics (see the Phase 50 I2 report).
bool implements Hashable {
    function hash(read self, write hasher: Hasher): void {
        hasher.write_bool(self);
    }
}

char implements Hashable {
    function hash(read self, write hasher: Hasher): void {
        if (self < '0') {
            hasher.write_u64(0);
        } else if (self < 'A') {
            hasher.write_u64(1);
        } else if (self < '[') {
            hasher.write_u64(2);
        } else if (self < 'a') {
            hasher.write_u64(3);
        } else if (self < '{') {
            hasher.write_u64(4);
        } else if (self < '\\u{80}') {
            hasher.write_u64(5);
        } else if (self < '\\u{800}') {
            hasher.write_u64(6);
        } else {
            hasher.write_u64(7);
        }
    }
}

i8 implements Hashable {
    function hash(read self, write hasher: Hasher): void {
        hasher.write_i8(self);
    }
}

i16 implements Hashable {
    function hash(read self, write hasher: Hasher): void {
        hasher.write_i16(self);
    }
}

i32 implements Hashable {
    function hash(read self, write hasher: Hasher): void {
        hasher.write_i32(self);
    }
}

i64 implements Hashable {
    function hash(read self, write hasher: Hasher): void {
        hasher.write_i64(self);
    }
}

u8 implements Hashable {
    function hash(read self, write hasher: Hasher): void {
        hasher.write_u8(self);
    }
}

u16 implements Hashable {
    function hash(read self, write hasher: Hasher): void {
        hasher.write_u16(self);
    }
}

u32 implements Hashable {
    function hash(read self, write hasher: Hasher): void {
        hasher.write_u32(self);
    }
}

u64 implements Hashable {
    function hash(read self, write hasher: Hasher): void {
        hasher.write_u64(self);
    }
}

usize implements Hashable {
    function hash(read self, write hasher: Hasher): void {
        hasher.write_usize(self);
    }
}

isize implements Hashable {
    function hash(read self, write hasher: Hasher): void {
        hasher.write_isize(self);
    }
}

f32 implements Hashable {
    function hash(read self, write hasher: Hasher): void {
        // §3.5: canonicalize signed zero so `-0.0 == 0.0` implies equal
        // hashes; `NaN` is unequal to itself and so is not a usable key.
        if (self == 0.0) {
            hasher.write_f32(0.0);
        } else {
            hasher.write_f32(self);
        }
    }
}

f64 implements Hashable {
    function hash(read self, write hasher: Hasher): void {
        // §3.5: canonicalize signed zero so `-0.0 == 0.0` implies equal
        // hashes; `NaN` is unequal to itself and so is not a usable key.
        if (self == 0.0) {
            hasher.write_f64(0.0);
        } else {
            hasher.write_f64(self);
        }
    }
}

";

/// `core.mem` — memory helpers (`size_of`/`align_of`/`swap`/`replace`).
/// `core.mem` — the ordinary memory helpers (Phase 50 §4.1; Design §10).
///
/// `size_of`/`align_of` are compiler primitives. `swap`/`replace` are ordinary
/// library functions whose signatures and move/drop behavior are frozen here
/// (P50-I3-R2): both move values through ordinary places, never raw bytes, so
/// `T`'s drop glue runs exactly once per value (Phase 37 move state), no
/// `trusted` boundary is required, and `replace` transfers the previous value's
/// drop obligation to its caller.
pub const CORE_MEM: &str = "\
export function swap<T>(write a: T, write b: T): void where T.Movable {
    let move tmp = a;
    a = move b;
    b = move tmp;
}

export function replace<T>(write dest: T, move value: T): T where T.Movable {
    let move old = dest;
    dest = move value;
    return old;
}

// Phase 50 section 4.1.1: an identity the optimizer cannot see through. The value goes
// through a slot whose address reaches an opaque runtime call, so its computation cannot be
// removed, hoisted out of a loop or folded across the call.
@effect_ceiling(\"none\")
extern(native) function tn_black_box(read slot: Ptr<u8>): void;

export trusted function black_box<T>(move value: T): T {
    let slot = value;
    tn_black_box(Ptr<u8>.from_address(address_of(slot)));
    return slot;
}

// Phase 18 section 14: the allocation counters. They exist only in a build that calls them (the
// driver links the counting runtime when the emitted program calls either function), so a
// program that never reads a counter pays nothing. In the collecting runtime `tn_dealloc` is a
// no-op: `alloc_count` is then churn and `free_count` stays zero; under `--no-gc` the
// difference is the number of live default-path blocks.
@effect_ceiling(\"none\")
extern(native) function tn_alloc_count(): u64;
@effect_ceiling(\"none\")
extern(native) function tn_free_count(): u64;

export trusted function alloc_count(): u64 {
    return tn_alloc_count();
}

export trusted function free_count(): u64 {
    return tn_free_count();
}
";

/// `core.ptr` — `Ptr<T>`/`NonNull<T>` are prelude types (Phase 40).
pub const CORE_PTR: &str = "// `Ptr<T>`/`NonNull<T>` are compiler-provided prelude types.\n";

/// `core.ops` — explicit dereference and raw-address exposure protocols (§4.3).
/// The returned access (`read T`/`write T`) is spelled in the signatures below (Phase 41 rev 8).
pub const CORE_OPS: &str = "\
export interface Deref<T> {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function deref(read self): read T;
}

export interface DerefWrite<T> extends Deref<T> {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function deref_write(write self): write T;
}

export interface AsPtr<T> {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function as_ptr(read self): Ptr<T>;
}

// Phase 50 I4 (P50-07-R4): the compiler-known destructor protocol. A type that
// implements it is NeedsDrop and not Copyable, and its drop method is the
// type's whole-object destructor (design §11). The compiler recognizes the
// owning module (core.ops), not the interface name.
export interface Drop {
    @trusted_access
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function drop(read self): void;
}
";

/// `core.slice` — `Slice<T>` is non-owning and compiler-represented (Phase 54).
pub const CORE_SLICE: &str = "// `Slice<T>` is a compiler-provided view type.\n";

/// `core.atomic` — fundamental atomics (Design §18). `Atomic<T>` placement and
/// target capability diagnostics stay with Phase 47 (**E4714**).
/// `core.cancellation` — the cooperative cancellation surface (Phase 47 §35.2). The
/// design's explicit checkpoint is `cancellation.check()`: it observes whether the
/// current task has been asked to stop, and it is the producer of the transitive
/// `CancellationObservable` effect (§8) that increment A landed with its union and
/// classification. The request side and the drop-glue obligation are increment H's, so
/// on v1 the operation observes nothing — and what it carries is the effect, which is
/// what makes a caller's region node order against its siblings: a call that may stop
/// early cannot be reordered with the work around it.
///
/// `CancelToken` (Phase 51 section 2.23) is the request side as a value: a handle to a flag shared
/// between its clones that goes from clear to set once. It is observed by the cancellable process waits
/// and by `is_cancelled`; `check()` does not observe it (increment H3b).
pub const CORE_CANCELLATION: &str = "\
import core.ops;

// Internal wake handles are CPU synchronization, not application I/O.
@effect_ceiling(\"none\")
extern(native) function tn_cancel_new(wake: i64): i64;
@effect_ceiling(\"none\")
extern(native) function tn_cancel_clone(token: i64): i64;
@effect_ceiling(\"none\")
extern(native) function tn_cancel_release(token: i64): i64;
@effect_ceiling(\"none\")
extern(native) function tn_cancel_signal(token: i64): i64;
@effect_ceiling(\"none\")
extern(native) function tn_cancel_is_set(token: i64): i64;

export function check(): void {
}

// The state is synchronised by the runtime (an atomic flag and a counted owner list), so a handle is
// shared across threads (`@thread_safe`).
@thread_safe
export struct CancelToken {
    handle: i64,
}

export extension CancelTokenMethods for CancelToken {
    // A polled token: no operating-system resource, observed by reading the flag.
    trusted function new(): CancelToken {
        return CancelToken(tn_cancel_new(0));
    }

    // A token that also owns an event, so a blocked wait wakes at once. If the system refuses the
    // event it is a polled token.
    trusted function signaled(): CancelToken {
        return CancelToken(tn_cancel_new(1));
    }

    // Another handle to the same state.
    trusted function clone(read self): CancelToken {
        return CancelToken(tn_cancel_clone(self.handle));
    }

    // Sets the flag (idempotent, any thread) and raises the event of a signaled token.
    trusted function cancel(read self): void {
        let ignored = tn_cancel_signal(self.handle);
    }

    trusted function is_cancelled(read self): bool {
        return tn_cancel_is_set(self.handle) != 0;
    }
}

CancelToken implements ops.Drop {
    trusted function drop(read self): void {
        let ignored = tn_cancel_release(self.handle);
    }
}
";

pub const CORE_ATOMIC: &str = "\
export enum AtomicOrdering { Relaxed, Acquire, Release, AcqRel, SeqCst }


// Phase 47 §20: `Atomic<T>` is the library declaration of a value updated by whole
// atomic operations. The operations (`load`/`store`/`fetch_add`/`fetch_sub`) are
// compiler-known primitives rather than calls, so a region recognizes them: the
// canonical `counter.fetch_add(1)` inside a `parallel for` is the legal
// cross-iteration path the E4701 diagnostic names. `AtomicOrdering` above is the
// ordering argument's type; v1 supports the integer kinds.
export struct Atomic<T> {
    value: T,
}
@effect_ceiling(\"none\")
extern(native) function tn_atomic_usize_load(read addr: Ptr<usize>): usize;
@effect_ceiling(\"none\")
extern(native) function tn_atomic_usize_fetch_add(read addr: Ptr<usize>, read value: usize): usize;
@effect_ceiling(\"none\")
extern(native) function tn_atomic_usize_fetch_sub(read addr: Ptr<usize>, read value: usize): usize;
@effect_ceiling(\"none\")
extern(native) function tn_atomic_usize_cas(read addr: Ptr<usize>, read expected: usize, read desired: usize): usize;

internal trusted function load_usize(addr: Ptr<usize>): usize { return tn_atomic_usize_load(addr); }
internal trusted function fetch_add_usize(addr: Ptr<usize>, value: usize): usize { return tn_atomic_usize_fetch_add(addr, value); }
internal trusted function fetch_sub_usize(addr: Ptr<usize>, value: usize): usize { return tn_atomic_usize_fetch_sub(addr, value); }
internal trusted function cas_usize(addr: Ptr<usize>, expected: usize, desired: usize): bool { return tn_atomic_usize_cas(addr, expected, desired) != 0; }
";

/// `core.default` — the `Default` protocol (Phase 52 52A, rev 2). `default()` constructs a
/// semantically valid default value; it is not a zero fill of the representation. The method
/// has no receiver, so it is an associated function: `C.default()` on a type that implements
/// the protocol, and `T.default()` through a `T: Default` bound.
pub const CORE_DEFAULT: &str = "export interface Default {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function default(): Self;
}
";

/// `core.parse` (Phase 50 section 5.13, rev 116): strict text-to-value conversion. `FromText` is
/// implemented for every integer width, `f32`, `f64` and `bool`. The grammar is decimal only, with no
/// leading `+`, no surrounding whitespace and no `_`; an unsigned type rejects `-`; a float is
/// `[-]digits[.digits][(e|E)[-|+]digits]` (no `nan`, `inf`, hexadecimal or bare `.`); a value the type
/// cannot hold, or a float that rounds to infinity, is `OutOfRange`; `bool` is exactly `true` or
/// `false`. No input aborts. `usize`/`isize` are checked at the target pointer width.
pub const CORE_PARSE: &str = "\
// Numeric conversion and its fatal runtime checks carry no source async/I/O effects.
@effect_ceiling(\"none\")
extern(native) function tn_parse_f64(ptr: usize, len: usize): f64;
@effect_ceiling(\"none\")
extern(native) function tn_parse_f32(ptr: usize, len: usize): f32;

export enum ParseError { Empty, Invalid, OutOfRange }

export interface FromText {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function from_text(text: string): Result<Self, ParseError>;
}

// A `string` is two words: the address of its bytes and their count.
trusted function text_base(read text: string): usize {
    let words = Ptr<usize>.from_address(address_of(text));
    return words.raw_read();
}

trusted function text_len(read text: string): usize {
    let words = Ptr<usize>.from_address(address_of(text));
    return words.raw_offset(1).raw_read();
}

trusted function byte_at(read text: string, i: usize): u8 {
    return Ptr<u8>.from_address(text_base(text) + i).raw_read();
}

function is_digit(b: u8): bool {
    return b >= 48 && b <= 57;
}

// The index after the run of decimal digits that starts at `start`.
function digits_end(read text: string, start: usize): usize {
    let n = text_len(text);
    let i = start;
    while (i < n && is_digit(byte_at(text, i))) {
        i = i + 1;
    }
    return i;
}

// Every byte from `start` to the end is a digit (at least one), and the value is at most `limit`.
// The whole text is checked for digits first, so a long malformed text is `Invalid`, not `OutOfRange`.
function parse_magnitude(read text: string, start: usize, limit: u64): Result<u64, ParseError> {
    let n = text_len(text);
    if (start >= n || digits_end(text, start) != n) {
        return Err(ParseError.Invalid);
    }
    let v: u64 = 0;
    let i = start;
    while (i < n) {
        let d: u64 = byte_at(text, i) - 48;
        if (v > (limit - d) / 10) {
            return Err(ParseError.OutOfRange);
        }
        v = v * 10 + d;
        i = i + 1;
    }
    return Ok(v);
}

function parse_unsigned(read text: string): Result<u64, ParseError> {
    if (text_len(text) == 0) {
        return Err(ParseError.Empty);
    }
    return parse_magnitude(text, 0, 18446744073709551615);
}

function parse_signed(read text: string): Result<i64, ParseError> {
    if (text_len(text) == 0) {
        return Err(ParseError.Empty);
    }
    let negative = byte_at(text, 0) == 45;
    let start: usize = 0;
    let limit: u64 = 9223372036854775807;
    if (negative) {
        start = 1;
        limit = 9223372036854775808;
    }
    let m = try parse_magnitude(text, start, limit) else (let e) {
        return Err(e);
    };
    if (negative && m == 9223372036854775808) {
        return Ok(-9223372036854775807 - 1);
    }
    match (try_cast<i64>(m)) {
        some(x) => {
            if (negative) {
                return Ok(-x);
            }
            return Ok(x);
        },
        none => { return Err(ParseError.OutOfRange); },
    }
}

// `[-]digits[.digits][(e|E)[-|+]digits]`, the whole text.
function float_grammar(read text: string): bool {
    let n = text_len(text);
    let i: usize = 0;
    if (byte_at(text, 0) == 45) {
        i = 1;
    }
    let whole = digits_end(text, i);
    if (whole == i) {
        return false;
    }
    i = whole;
    if (i < n && byte_at(text, i) == 46) {
        let fraction = digits_end(text, i + 1);
        if (fraction == i + 1) {
            return false;
        }
        i = fraction;
    }
    if (i < n && (byte_at(text, i) == 101 || byte_at(text, i) == 69)) {
        i = i + 1;
        if (i < n && (byte_at(text, i) == 45 || byte_at(text, i) == 43)) {
            i = i + 1;
        }
        let exponent = digits_end(text, i);
        if (exponent == i) {
            return false;
        }
        i = exponent;
    }
    return i == n;
}

internal trusted function parse_f64_span(ptr: usize, len: usize): f64 {
    return tn_parse_f64(ptr, len);
}

trusted function convert_f64(read text: string): f64 {
    return tn_parse_f64(text_base(text), text_len(text));
}

trusted function convert_f32(read text: string): f32 {
    return tn_parse_f32(text_base(text), text_len(text));
}

f64 implements FromText {
    function from_text(text: string): Result<Self, ParseError> {
        if (text_len(text) == 0) {
            return Err(ParseError.Empty);
        }
        if (!float_grammar(text)) {
            return Err(ParseError.Invalid);
        }
        let v = convert_f64(text);
        // Infinity minus itself is NaN, so this is the overflow test.
        if (v - v != 0.0) {
            return Err(ParseError.OutOfRange);
        }
        return Ok(v);
    }
}

f32 implements FromText {
    function from_text(text: string): Result<Self, ParseError> {
        if (text_len(text) == 0) {
            return Err(ParseError.Empty);
        }
        if (!float_grammar(text)) {
            return Err(ParseError.Invalid);
        }
        let v = convert_f32(text);
        if (v - v != 0.0) {
            return Err(ParseError.OutOfRange);
        }
        return Ok(v);
    }
}

bool implements FromText {
    function from_text(text: string): Result<Self, ParseError> {
        let n = text_len(text);
        if (n == 0) {
            return Err(ParseError.Empty);
        }
        if (n == 4 && byte_at(text, 0) == 116 && byte_at(text, 1) == 114 && byte_at(text, 2) == 117 &&
            byte_at(text, 3) == 101) {
            return Ok(true);
        }
        if (n == 5 && byte_at(text, 0) == 102 && byte_at(text, 1) == 97 && byte_at(text, 2) == 108 &&
            byte_at(text, 3) == 115 && byte_at(text, 4) == 101) {
            return Ok(false);
        }
        return Err(ParseError.Invalid);
    }
}

i8 implements FromText {
    function from_text(text: string): Result<Self, ParseError> {
        let v = try parse_signed(text) else (let e) {
            return Err(e);
        };
        match (try_cast<i8>(v)) {
            some(x) => { return Ok(x); },
            none => { return Err(ParseError.OutOfRange); },
        }
    }
}

i16 implements FromText {
    function from_text(text: string): Result<Self, ParseError> {
        let v = try parse_signed(text) else (let e) {
            return Err(e);
        };
        match (try_cast<i16>(v)) {
            some(x) => { return Ok(x); },
            none => { return Err(ParseError.OutOfRange); },
        }
    }
}

i32 implements FromText {
    function from_text(text: string): Result<Self, ParseError> {
        let v = try parse_signed(text) else (let e) {
            return Err(e);
        };
        match (try_cast<i32>(v)) {
            some(x) => { return Ok(x); },
            none => { return Err(ParseError.OutOfRange); },
        }
    }
}

i64 implements FromText {
    function from_text(text: string): Result<Self, ParseError> {
        let v = try parse_signed(text) else (let e) {
            return Err(e);
        };
        match (try_cast<i64>(v)) {
            some(x) => { return Ok(x); },
            none => { return Err(ParseError.OutOfRange); },
        }
    }
}

isize implements FromText {
    function from_text(text: string): Result<Self, ParseError> {
        let v = try parse_signed(text) else (let e) {
            return Err(e);
        };
        match (try_cast<isize>(v)) {
            some(x) => { return Ok(x); },
            none => { return Err(ParseError.OutOfRange); },
        }
    }
}

u8 implements FromText {
    function from_text(text: string): Result<Self, ParseError> {
        let v = try parse_unsigned(text) else (let e) {
            return Err(e);
        };
        match (try_cast<u8>(v)) {
            some(x) => { return Ok(x); },
            none => { return Err(ParseError.OutOfRange); },
        }
    }
}

u16 implements FromText {
    function from_text(text: string): Result<Self, ParseError> {
        let v = try parse_unsigned(text) else (let e) {
            return Err(e);
        };
        match (try_cast<u16>(v)) {
            some(x) => { return Ok(x); },
            none => { return Err(ParseError.OutOfRange); },
        }
    }
}

u32 implements FromText {
    function from_text(text: string): Result<Self, ParseError> {
        let v = try parse_unsigned(text) else (let e) {
            return Err(e);
        };
        match (try_cast<u32>(v)) {
            some(x) => { return Ok(x); },
            none => { return Err(ParseError.OutOfRange); },
        }
    }
}

u64 implements FromText {
    function from_text(text: string): Result<Self, ParseError> {
        let v = try parse_unsigned(text) else (let e) {
            return Err(e);
        };
        match (try_cast<u64>(v)) {
            some(x) => { return Ok(x); },
            none => { return Err(ParseError.OutOfRange); },
        }
    }
}

usize implements FromText {
    function from_text(text: string): Result<Self, ParseError> {
        let v = try parse_unsigned(text) else (let e) {
            return Err(e);
        };
        match (try_cast<usize>(v)) {
            some(x) => { return Ok(x); },
            none => { return Err(ParseError.OutOfRange); },
        }
    }
}
";

/// `core.numeric` — primitive numeric helpers.
pub const CORE_NUMERIC: &str = "\
export function numeric_add_u64(a: u64, b: u64): u64 {
    return a + b;
}
";

/// `core.metadata` — supported reflection helpers (Phase 38, Design §32 names
/// the module `core.meta`). The segment `meta` is a compiler keyword in this
/// implementation, so it cannot name an import path; the module is spelled
/// `core.metadata`. Package spelling is implementation-defined (Phase 50 §2.1).
///
/// A38-03: `TypeInfo` is the typed view of the runtime descriptor that `T.typeinfo()`
/// yields. The descriptor is `{ id, size, alignment, flags, move_fn, drop_fn }` (six
/// machine words, emitted on demand by both backends); the methods below are the only
/// place that knows those word offsets, so a program reads `info.size()` instead of
/// `p.raw_offset(1).raw_read()`. The flag predicates mirror the `T.Movable`,
/// `T.NeedsDrop`, ... properties (`ty::TYPEINFO_*`). Construction goes through the
/// `trusted` `from_raw`, so ordinary code cannot fabricate a view over a stray pointer.
pub const CORE_META: &str = "\
@trusted_access
export struct TypeInfo {
    raw: Ptr<i64>,
}

export extension TypeInfoMethods for TypeInfo {
    trusted function from_raw(raw: Ptr<i64>): TypeInfo {
        return TypeInfo(raw);
    }

    trusted function id(read self): i64 {
        return self.raw.raw_offset(0).raw_read();
    }

    trusted function size(read self): i64 {
        return self.raw.raw_offset(1).raw_read();
    }

    trusted function alignment(read self): i64 {
        return self.raw.raw_offset(2).raw_read();
    }

    trusted function flags(read self): i64 {
        return self.raw.raw_offset(3).raw_read();
    }

    trusted function is_movable(read self): bool {
        return (self.flags() & 1) != 0;
    }

    trusted function is_trivially_relocatable(read self): bool {
        return (self.flags() & 2) != 0;
    }

    trusted function needs_drop(read self): bool {
        return (self.flags() & 4) != 0;
    }

    trusted function is_fixed_after_pin(read self): bool {
        return (self.flags() & 8) != 0;
    }

    trusted function is_fixed_address(read self): bool {
        return (self.flags() & 16) != 0;
    }

    trusted function is_copyable(read self): bool {
        return (self.flags() & 32) != 0;
    }
}
";

/// `alloc.allocator` — the `Allocator` capability, `Layout`, and `AllocError`
/// (Phase 50 §5.1; Design §22; the P50-07 resolution).
///
/// `Layout` uses the Phase 40 §3 shape (`size`/`align`); `usize` is this
/// implementation's `u64`. `Allocator`/`ThreadSafeAllocator` are object-safe
/// capability interfaces, so a capability is a stored, non-owning dynamic value.
///
/// ## Landed surface
///
/// * `Layout.new` / `of<T>` / `array<T>` are **associated functions**
///   (receiver-less `extension` functions, Phase 48 rev 9) with the §5.1
///   signatures: `of` is the infallible `{ size_of<T>(), align_of<T>() }`,
///   and `new`/`array` validate and return `Result<Layout, AllocError>`.
/// * `reallocate` is the §5.1 **default method** (Phase 24 §2): it allocates
///   `new`, preserves `min(old.size, new.size)` bytes through the runtime byte
///   copy, and deallocates `old`. An implementer inherits it and declares only
///   `allocate`/`deallocate`.
/// * `DefaultAllocator` **implements `ThreadSafeAllocator`** on the shipped
///   runtime (**P50-07-R2**): a refused allocation is `Err(OutOfMemory)`, never
///   a fabricated pointer, and `deallocate` calls the runtime release hook. The
///   runtime bindings are plain `extern(native)` declarations — the TypedNative
///   ABI, not a platform binding (§2.3/E5002) — with no import-time work (§2.4).
/// * `allocate_or_abort` is the infallible-path adapter and is `internal`, not
///   public library surface: a failed allocation takes the runtime abort entry
///   point (§6.1 `panic` ⇒ abort; **P50-08-R4**) rather than manufacturing an
///   owner.
pub const ALLOC_ALLOCATOR: &str = "\
@trusted_access
export struct Layout {
    size: usize,
    align: usize,
}

export enum AllocError {
    OutOfMemory,
    SizeOverflow,
    InvalidLayout,
}

export interface Allocator {
    @effect_ceiling(\"none\") function allocate(write self, layout: Layout): Result<NonNull<u8>, AllocError>;
    // Default method (Phase 50 rev N): a block the caller promises will never hold a pointer
    // the collector must follow (`T.PointerFree` element storage). An allocator that does not
    // distinguish the two kinds of block keeps this default, which is a plain `allocate`; the
    // shipped `DefaultAllocator` returns a block the collector does not scan.
    @effect_ceiling(\"none\") trusted function allocate_atomic(write self, layout: Layout): Result<NonNull<u8>, AllocError> {
        return self.allocate(layout);
    }
    @effect_ceiling(\"none\") function deallocate(write self, ptr: NonNull<u8>, layout: Layout): void;
    // Default method (Phase 24 §2, §5.1): allocate `new`, preserve
    // `min(old.size, new.size)` bytes, deallocate `old`. Byte storage only;
    // typed element storage relocates its elements through Phase 37 (§5.5).
    // The body is library `trusted` code.
    @effect_ceiling(\"none\") trusted function reallocate(write self, ptr: NonNull<u8>, old: Layout, new: Layout): Result<NonNull<u8>, AllocError> {
        match (self.allocate(new)) {
            Ok(fresh) => {
                let dst = Ptr<u8>.from_ptr(fresh);
                let src = Ptr<u8>.from_ptr(ptr);
                // The shorter of the two extents is what can be preserved; the
                // branch keeps the count an immutable read of a `Layout` field,
                // so no `write` place is live across the byte copy (E1102).
                if (old.size < new.size) {
                    tn_default_memcpy(dst, src, old.size);
                } else {
                    tn_default_memcpy(dst, src, new.size);
                }
                self.deallocate(ptr, old);
                return Ok(fresh);
            },
            Err(e) => {
                return Err(e);
            },
        }
    }
    // Phase 50 rev 108 (§5.11): grow or shrink in place. `true` means the block
    // is still valid at the same address; `false` leaves it untouched.
    @effect_ceiling(\"none\") function resize(write self, ptr: NonNull<u8>, old: Layout, new: Layout): bool {
        return false;
    }
    // Phase 50 rev 108 (§5.11): grow or shrink the block, possibly moving it; the
    // bytes are preserved and `none` leaves the old block untouched.
    @effect_ceiling(\"none\") function remap(write self, ptr: NonNull<u8>, old: Layout, new: Layout): NonNull<u8>? {
        return none;
    }
    // Phase 50 rev 108 (§5.11): `allocate` followed by a zero fill.
    @effect_ceiling(\"none\") trusted function allocate_zeroed(write self, layout: Layout): Result<NonNull<u8>, AllocError> {
        match (self.allocate(layout)) {
            Ok(p) => {
                tn_default_memset(Ptr<u8>.from_ptr(p), 0, layout.size);
                return Ok(p);
            },
            Err(e) => {
                return Err(e);
            },
        }
    }
}

export interface ThreadSafeAllocator extends Allocator {
}

// P50-07-R1: an untraced, non-owning allocator capability. The allocator
// object must outlive every use of this handle and every allocation it makes.
// Layout contract: `data` is the interface value's word 0 and `itable` its
// word 1, so an owning type reconstructs the interface with
// `Allocator.raw_read(address_of(handle))` in `trusted` code (and only after
// proving the handle came from a live allocator and was not modified).
export struct AllocatorHandle {
    data: Ptr<u8>,
    itable: Ptr<u8>,
}

export trusted function erase_allocator(read value: Allocator): AllocatorHandle {
    let words = Ptr<Ptr<u8>>.from_address(address_of(value));
    return AllocatorHandle(words.raw_read(), words.raw_offset(1).raw_read());
}

internal trusted function erase_thread_safe_allocator(read value: ThreadSafeAllocator): AllocatorHandle {
    let words = Ptr<Ptr<u8>>.from_address(address_of(value));
    return AllocatorHandle(words.raw_read(), words.raw_offset(1).raw_read());
}

// Native allocation and fatal runtime checks carry no source async/I/O effects.
// P50-07-R2: the target default capability. `extern(native)` is the
// TypedNative ABI rather than a platform binding (§2.3/E5002), so binding the
// shipped runtime adds no libc/OS dependency and no import-time work (§2.4);
// these declarations are not a hidden global an owner could be re-routed to
// (§5.1).
@effect_ceiling(\"none\")
extern(native) function tn_default_alloc(read size: usize, read align: usize): Ptr<u8>;
@effect_ceiling(\"none\")
extern(native) function tn_default_alloc_atomic(read size: usize, read align: usize): Ptr<u8>;
@effect_ceiling(\"none\")
extern(native) function tn_default_dealloc(read ptr: Ptr<u8>): void;
@effect_ceiling(\"none\")
extern(native) function tn_default_memcpy(read dst: Ptr<u8>, read src: Ptr<u8>, read size: usize): void;
@effect_ceiling(\"none\")
extern(native) function tn_default_memset(read dst: Ptr<u8>, read value: u8, read size: usize): void;
@effect_ceiling(\"none\")
extern(native) function tn_default_resize(read ptr: Ptr<u8>, read old_size: usize, read new_size: usize, read align: usize): i32;
@effect_ceiling(\"none\")
extern(native) function tn_default_remap(read ptr: Ptr<u8>, read old_size: usize, read new_size: usize, read align: usize): Ptr<u8>;
@effect_ceiling(\"none\")
extern(native) function tn_default_abort(): void;
@effect_ceiling(\"none\")
extern(native) function tn_gc_alloc(read size: usize, read align: usize): Ptr<u8>;
@effect_ceiling(\"none\")
extern(native) function tn_gc_alloc_atomic(read size: usize, read align: usize): Ptr<u8>;
@effect_ceiling(\"none\")
extern(native) function tn_system_alloc(read size: usize, read align: usize): Ptr<u8>;
@effect_ceiling(\"none\")
extern(native) function tn_system_free(read ptr: Ptr<u8>, read align: usize): void;
@effect_ceiling(\"none\")
extern(native) function tn_system_resize(read ptr: Ptr<u8>, read old_size: usize, read new_size: usize, read align: usize): i32;
@effect_ceiling(\"none\")
extern(native) function tn_system_realloc(read ptr: Ptr<u8>, read old_size: usize, read new_size: usize, read align: usize): Ptr<u8>;
// Phase 44 §24: the program's global allocator, when one is declared. The LLVM
// backend emits these two accessors (the context and the `ThreadSafeAllocator`
// itable of the declared value); without a declaration both return null and
// `DefaultAllocator` stays on the runtime default.
@effect_ceiling(\"none\")
extern(native) function tn_global_allocator_context(): Ptr<u8>;
@effect_ceiling(\"none\")
extern(native) function tn_global_allocator_itable(): Ptr<u8>;

internal trusted function program_allocator_handle(): AllocatorHandle {
    return AllocatorHandle(tn_global_allocator_context(), tn_global_allocator_itable());
}

export struct DefaultAllocator {
}

DefaultAllocator implements ThreadSafeAllocator {
    trusted function allocate(write self, layout: Layout): Result<NonNull<u8>, AllocError> {
        let handle = program_allocator_handle();
        if (!handle.data.is_null()) {
            let write a = ThreadSafeAllocator.raw_read(address_of(handle));
            return a.allocate(layout);
        }
        let p = tn_default_alloc(layout.size, layout.align);
        if (p.is_null()) {
            return Err(AllocError.OutOfMemory);
        }
        return Ok(NonNull<u8>.from_ptr(p));
    }

    trusted function allocate_atomic(write self, layout: Layout): Result<NonNull<u8>, AllocError> {
        let handle = program_allocator_handle();
        if (!handle.data.is_null()) {
            let write a = ThreadSafeAllocator.raw_read(address_of(handle));
            return a.allocate_atomic(layout);
        }
        let p = tn_default_alloc_atomic(layout.size, layout.align);
        if (p.is_null()) {
            return Err(AllocError.OutOfMemory);
        }
        return Ok(NonNull<u8>.from_ptr(p));
    }

    trusted function deallocate(write self, ptr: NonNull<u8>, layout: Layout): void {
        let handle = program_allocator_handle();
        if (!handle.data.is_null()) {
            let write a = ThreadSafeAllocator.raw_read(address_of(handle));
            a.deallocate(ptr, layout);
            return;
        }
        // The shipped runtime owns reclamation, so this is its release hook
        // rather than a `free`; the exact `(ptr, layout)` provenance is still
        // discharged here (§5.1 invariants 1-2).
        tn_default_dealloc(Ptr<u8>.from_ptr(ptr));
    }

    // Phase 50 rev 108 (§5.11): the mode default forwards the in-place and moving
    // growth hooks to the runtime; the collecting runtime refuses both.
    trusted function resize(write self, ptr: NonNull<u8>, old: Layout, new: Layout): bool {
        let handle = program_allocator_handle();
        if (!handle.data.is_null()) {
            let write a = ThreadSafeAllocator.raw_read(address_of(handle));
            return a.resize(ptr, old, new);
        }
        return tn_default_resize(Ptr<u8>.from_ptr(ptr), old.size, new.size, old.align) != 0;
    }

    trusted function remap(write self, ptr: NonNull<u8>, old: Layout, new: Layout): NonNull<u8>? {
        let handle = program_allocator_handle();
        if (!handle.data.is_null()) {
            let write a = ThreadSafeAllocator.raw_read(address_of(handle));
            return a.remap(ptr, old, new);
        }
        let p = tn_default_remap(Ptr<u8>.from_ptr(ptr), old.size, new.size, old.align);
        if (p.is_null()) {
            return none;
        }
        return NonNull<u8>.from_ptr(p);
    }
}

// Phase 50 rev 108 (§5.11): the collector-backed allocator that `DefaultAllocator`
// was before the split. Explicit `GcAllocator` use is E2005 in the no-GC mode.
export struct GcAllocator {
}

GcAllocator implements ThreadSafeAllocator {
    trusted function allocate(write self, layout: Layout): Result<NonNull<u8>, AllocError> {
        let p = tn_gc_alloc(layout.size, layout.align);
        if (p.is_null()) {
            return Err(AllocError.OutOfMemory);
        }
        return Ok(NonNull<u8>.from_ptr(p));
    }

    trusted function allocate_atomic(write self, layout: Layout): Result<NonNull<u8>, AllocError> {
        let p = tn_gc_alloc_atomic(layout.size, layout.align);
        if (p.is_null()) {
            return Err(AllocError.OutOfMemory);
        }
        return Ok(NonNull<u8>.from_ptr(p));
    }

    trusted function deallocate(write self, ptr: NonNull<u8>, layout: Layout): void {
        // The collector reclaims; the explicit collector has no per-value release.
    }
}

// Phase 50 rev 108 (§5.11): plain system blocks, outside the collector's list.
export struct SystemAllocator {
}

SystemAllocator implements ThreadSafeAllocator {
    trusted function allocate(write self, layout: Layout): Result<NonNull<u8>, AllocError> {
        let p = tn_system_alloc(layout.size, layout.align);
        if (p.is_null()) {
            return Err(AllocError.OutOfMemory);
        }
        return Ok(NonNull<u8>.from_ptr(p));
    }

    trusted function deallocate(write self, ptr: NonNull<u8>, layout: Layout): void {
        tn_system_free(Ptr<u8>.from_ptr(ptr), layout.align);
    }

    trusted function resize(write self, ptr: NonNull<u8>, old: Layout, new: Layout): bool {
        return tn_system_resize(Ptr<u8>.from_ptr(ptr), old.size, new.size, old.align) != 0;
    }

    trusted function remap(write self, ptr: NonNull<u8>, old: Layout, new: Layout): NonNull<u8>? {
        let p = tn_system_realloc(Ptr<u8>.from_ptr(ptr), old.size, new.size, old.align);
        if (p.is_null()) {
            return none;
        }
        return NonNull<u8>.from_ptr(p);
    }
}

// §5.1/§6.1: the infallible path treats a failed allocation as fatal and takes
// the runtime abort entry point (P50-08-R4). The value after the abort is
// unreachable; a null `Ptr` keeps this helper total. `internal`: this is not
// part of the public library surface (§6.1 adds no panic API).
internal trusted function allocate_or_abort(write a: Allocator, layout: Layout): Ptr<u8> {
    match (a.allocate(layout)) {
        Ok(p) => {
            return Ptr<u8>.from_ptr(p);
        },
        Err(e) => {
            tn_default_abort();
            return Ptr<u8>.from_address(0);
        },
    }
}

// `reallocate` for a block of pointer-free bytes (a `String` buffer): the new block comes from
// `allocate_atomic`. A free function rather than a fourth interface method: it needs no slot of its own.
internal trusted function reallocate_atomic(write a: Allocator, ptr: NonNull<u8>, old: Layout, new: Layout): Result<NonNull<u8>, AllocError> {
    match (a.allocate_atomic(new)) {
        Ok(fresh) => {
            let dst = Ptr<u8>.from_ptr(fresh);
            let src = Ptr<u8>.from_ptr(ptr);
            if (old.size < new.size) {
                tn_default_memcpy(dst, src, old.size);
            } else {
                tn_default_memcpy(dst, src, new.size);
            }
            a.deallocate(ptr, old);
            return Ok(fresh);
        },
        Err(e) => {
            return Err(e);
        },
    }
}

// Phase 50 rev N: element storage for `T` asks for a block the collector need not scan when
// `T.PointerFree` (integers, floats, `bool`, `char`, vectors and the arrays, tuples, structs
// and enums built from them). The decision is per instantiation and folds at compile time.
internal trusted function allocate_array<T>(write a: Allocator, layout: Layout): Result<NonNull<u8>, AllocError> {
    if (T.PointerFree) {
        return a.allocate_atomic(layout);
    }
    return a.allocate(layout);
}

internal trusted function allocate_array_or_abort<T>(write a: Allocator, layout: Layout): Ptr<u8> {
    match (allocate_array<T>(write a, layout)) {
        Ok(p) => {
            return Ptr<u8>.from_ptr(p);
        },
        Err(e) => {
            tn_default_abort();
            return Ptr<u8>.from_address(0);
        },
    }
}

internal trusted function allocate_thread_safe_or_abort(write a: ThreadSafeAllocator, layout: Layout): Ptr<u8> {
    match (a.allocate(layout)) {
        Ok(p) => { return Ptr<u8>.from_ptr(p); },
        Err(e) => {
            tn_default_abort();
            return Ptr<u8>.from_address(0);
        },
    }
}

// §6.1: the library-internal fatal path, for an infallible operation that must
// not fail and for a violated library invariant. A sibling `alloc` module takes
// it without naming the module-private runtime binding.
internal trusted function abort_fatal(): void {
    tn_default_abort();
}

// I4-B: `Layout` construction + validation (Phase 50 §5.1). A zero `align` or a
// non-power-of-two `align` is `InvalidLayout`; a zero `size` is valid (§5.1
// invariant 5). `SizeOverflow` belongs to `array`/reallocation arithmetic.
extension Layout {
    function new(size: usize, align: usize): Result<Layout, AllocError> {
        if (align == 0) {
            return Err(AllocError.InvalidLayout);
        }
        if ((align & (align - 1)) != 0) {
            return Err(AllocError.InvalidLayout);
        }
        return Ok(Layout(size, align));
    }

    // §5.1 declares `of` infallible: it is the layout of a real type, whose
    // size/align are valid by construction (unlike a caller-supplied pair).
    function of<T>(): Layout {
        return Layout(T.size_of(), T.align_of());
    }

    function array<T>(count: usize): Result<Layout, AllocError> {
        let size: usize = T.size_of();
        if (count == 0) {
            return Layout.new(0, T.align_of());
        }
        let total = count * size;
        if (total / count != size) {
            return Err(AllocError.SizeOverflow);
        }
        return Layout.new(total, T.align_of());
    }
}
";

/// `alloc.unique` — `UniquePtr<T>` (Phase 50 §5.2; Design §14).
///
/// The unique-owning indirect pointer: an indirect value plus the erased,
/// non-owning capability that allocated it (§5.1, **P50-07-R1**). The
/// capability is stored as the untraced `AllocatorHandle` word pair, not as a
/// traced interface-typed field (§5.1 representation constraint); a
/// reconstruction of the interface is owning-type `trusted` code.
///
/// The `read T`/`write T` dereference surface lands through the §4.3
/// protocols, spelled with the return-access form (`: read T`/`: write T`,
/// Phase 41 rev 8): the result is a **view**, so a caller's binding acquires no
/// drop obligation. The view is realized as a non-owning copy of the pointee
/// (a true reference return type is not modelled yet).
///
/// The §5.2 constructors and drop glue remain: `new`/`try_new` need the
/// target default capability and the abort entry point (**P50-07-R2**), and
/// deallocation on drop needs the owning-value drop hook plus the
/// `Copyable` opt-out (**P50-07-R4**).
///
/// The declaration carries Phase 47's **`@thread_follows`** attribute
/// (§5.2/P50.5.2.4, rev 59): each thread property follows the corresponding
/// property of `T`, so the handle is transferable iff `T` is and shareable iff
/// `T` is. The structural derivation cannot express this — it reads the
/// `NonNull<T>` field as transferable-but-not-shareable and discards `T`.
pub const ALLOC_UNIQUE: &str = "\
import alloc.allocator;
import core.ops;

@thread_follows
export struct UniquePtr<T> {
    ptr: NonNull<T>,
    alloc: allocator.AllocatorHandle,
}

UniquePtr<T> implements ops.Drop, ops.Deref<T>, ops.DerefWrite<T>, ops.AsPtr<T> {
    trusted function deref(read self): read T {
        return self.ptr.raw_read();
    }

    trusted function deref_write(write self): write T {
        return place(Ptr<T>.from_ptr(self.ptr));
    }

    trusted function as_ptr(read self): Ptr<T> {
        return Ptr<T>.from_ptr(self.ptr);
    }

    // Phase 50 §5.2 (P50.5.2.1, A50-owning-storage-05): the capability that
    // allocated the pointee. The stored handle is the erased word pair; the
    // interface value is reconstructed from it exactly as the destructor does,
    // so a caller reads the *same* capability the allocation used.
    trusted function allocator(read self): allocator.Allocator {
        let parts = self.alloc;
        return allocator.Allocator.raw_read(address_of(parts));
    }

    // §5.2/§5.7: on drop, run `T`'s drop glue exactly once on the pointee, then
    // deallocate the storage through the originating capability with the exact
    // layout (§5.1 provenance invariants 1-2). The destructor runs before the
    // owning value's field drops, which are inert here (`NonNull`/
    // `AllocatorHandle` hold no owned storage).
    trusted function drop(read self): void {
        T.drop_range(self.ptr.address(), 1);
        let parts = self.alloc;
        let write alloc = allocator.Allocator.raw_read(address_of(parts));
        alloc.deallocate(
            NonNull<u8>.from_ptr(self.ptr),
            allocator.Layout(T.size_of(), T.align_of()),
        );
    }
}

extension<T> UniquePtr<T> {
    // §5.2: the four §5.1 constructor forms. The `try_*` pair returns the
    // allocation failure; the infallible pair aborts through the runtime entry
    // point (§6.1 panic policy, P50-07-R2/P50-08-R4). Both explicit-capability
    // forms store the erased handle of the capability that allocated the value,
    // so the destructor releases it through the same capability (§5.1
    // provenance invariants 1-2).
    trusted function try_with_allocator(
        write a: allocator.Allocator,
        move value: T,
    ): Result<UniquePtr<T>, allocator.AllocError> {
        let layout = allocator.Layout.of<T>();
        let handle = allocator.erase_allocator(a);
        match (a.allocate(layout)) {
            Ok(ptr) => {
                let slot = NonNull<T>.from_ptr(ptr);
                slot.raw_write(move value);
                return Ok(UniquePtr<T>(slot, handle));
            },
            Err(e) => {
                return Err(e);
            },
        }
    }

    trusted function with_allocator(
        write a: allocator.Allocator,
        move value: T,
    ): UniquePtr<T> {
        let layout = allocator.Layout.of<T>();
        let handle = allocator.erase_allocator(a);
        let slot = NonNull<T>.from_ptr(allocator.allocate_or_abort(write a, layout));
        slot.raw_write(move value);
        return UniquePtr<T>(slot, handle);
    }

    // The `DefaultAllocator`-bound pair. The default capability is stateless, so
    // the handle it stores is a borrow of a zero-sized value whose address is
    // never dereferenced by `allocate`/`deallocate` (P50-07-R5 tracks the
    // general borrow contract).
    trusted function try_new(move value: T): Result<UniquePtr<T>, allocator.AllocError> {
        let write a = allocator.DefaultAllocator();
        return UniquePtr<T>.try_with_allocator(write a, move value);
    }

    trusted function new(move value: T): UniquePtr<T> {
        let write a = allocator.DefaultAllocator();
        return UniquePtr<T>.with_allocator(write a, move value);
    }
}

";

/// `alloc.rc` — `Rc<T>`/`Weak<T>` (Design §§15–16).
pub const ALLOC_RC: &str = "\
import alloc.allocator;
import core.ops;

struct RcStorage<T> {
    strong: usize,
    weak: usize,
    value: T,
}

@trusted_access
@thread_bound
export struct Rc<T> {
    ptr: NonNull<u8>,
    value: Ptr<T>,
    alloc: allocator.AllocatorHandle,
}

@thread_bound
export struct Weak<T> {
    ptr: NonNull<u8>,
    value: Ptr<T>,
    alloc: allocator.AllocatorHandle,
}

export interface RcAccess<T> {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function clone(read self): Rc<T>;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function strong_count(read self): usize;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function weak_count(read self): usize;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function is_unique(read self): bool;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function get_mut(write self): write T?;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function downgrade(read self): Weak<T>;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function allocator(read self): allocator.Allocator;
}

export interface WeakAccess<T> {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function clone(read self): Weak<T>;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function upgrade(read self): Rc<T>?;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function strong_count(read self): usize;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function weak_count(read self): usize;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function allocator(read self): allocator.Allocator;
}

Rc<T> implements RcAccess<T>, ops.Drop, ops.Deref<T>, ops.AsPtr<T> {
    trusted function clone(read self): Rc<T> {
        let counts = Ptr<usize>.from_address(self.ptr.address());
        let n = counts.raw_read();
        counts.raw_write(n + 1);
        return Rc<T>(self.ptr, self.value, self.alloc);
    }

    trusted function strong_count(read self): usize {
        return Ptr<usize>.from_address(self.ptr.address()).raw_read();
    }

    trusted function weak_count(read self): usize {
        return Ptr<usize>.from_address(self.ptr.address()).raw_offset(1).raw_read();
    }

    trusted function is_unique(read self): bool {
        return self.strong_count() == 1 && self.weak_count() == 0;
    }

    // §5.3/§4.3: the uniqueness-gated mutable view. The `write T?` return
    // makes the yielded payload a view (Phase 41 rev 8), so the binding owns
    // nothing and the container keeps the drop obligation.
    trusted function get_mut(write self): write T? {
        if (self.is_unique()) {
            return self.value.raw_read();
        }
        return none;
    }

    trusted function downgrade(read self): Weak<T> {
        let counts = Ptr<usize>.from_address(self.ptr.address()).raw_offset(1);
        let n = counts.raw_read();
        counts.raw_write(n + 1);
        return Weak<T>(self.ptr, self.value, self.alloc);
    }

    trusted function as_ptr(read self): Ptr<T> {
        return self.value;
    }

    trusted function drop(read self): void {
        let counts = Ptr<usize>.from_address(self.ptr.address());
        let n = counts.raw_read() - 1;
        counts.raw_write(n);
        if (n == 0) {
            T.drop_range(self.value.address(), 1);
            if (self.weak_count() == 0) {
                let parts = self.alloc;
                let write alloc = allocator.Allocator.raw_read(address_of(parts));
                alloc.deallocate(self.ptr, allocator.Layout.of<RcStorage<T>>());
            }
        }
    }

    // §5.3/§4.3: `Rc<T>` dereferences for reading only (the §9.1 accepted
    // case), and the provenance accessor returns the capability that allocated
    // the control block.
    trusted function deref(read self): read T {
        return self.value.raw_read();
    }

    trusted function allocator(read self): allocator.Allocator {
        let parts = self.alloc;
        return allocator.Allocator.raw_read(address_of(parts));
    }
}

Weak<T> implements WeakAccess<T>, ops.Drop {
    trusted function clone(read self): Weak<T> {
        let counts = Ptr<usize>.from_address(self.ptr.address()).raw_offset(1);
        let n = counts.raw_read();
        counts.raw_write(n + 1);
        return Weak<T>(self.ptr, self.value, self.alloc);
    }

    trusted function upgrade(read self): Rc<T>? {
        let counts = Ptr<usize>.from_address(self.ptr.address());
        let n = counts.raw_read();
        if (n == 0) {
            return none;
        }
        counts.raw_write(n + 1);
        return Rc<T>(self.ptr, self.value, self.alloc);
    }

    trusted function strong_count(read self): usize {
        return Ptr<usize>.from_address(self.ptr.address()).raw_read();
    }

    trusted function weak_count(read self): usize {
        return Ptr<usize>.from_address(self.ptr.address()).raw_offset(1).raw_read();
    }

    trusted function drop(read self): void {
        let counts = Ptr<usize>.from_address(self.ptr.address()).raw_offset(1);
        let n = counts.raw_read() - 1;
        counts.raw_write(n);
        if (n == 0 && self.strong_count() == 0) {
            let parts = self.alloc;
            let write alloc = allocator.Allocator.raw_read(address_of(parts));
            alloc.deallocate(self.ptr, allocator.Layout.of<RcStorage<T>>());
        }
    }

    trusted function allocator(read self): allocator.Allocator {
        let parts = self.alloc;
        return allocator.Allocator.raw_read(address_of(parts));
    }
}

extension<T> Rc<T> {
    trusted function try_with_allocator(write a: allocator.Allocator, move value: T): Result<Rc<T>, allocator.AllocError> {
        let layout = allocator.Layout.of<RcStorage<T>>();
        let handle = allocator.erase_allocator(a);
        match (a.allocate(layout)) {
            Ok(raw) => {
                let prefix = 2 * size_of<usize>();
                let align = align_of<T>();
                let offset = ((prefix + align - 1) / align) * align;
                let counts = Ptr<usize>.from_address(raw.address());
                counts.raw_write(1);
                counts.raw_offset(1).raw_write(0);
                let slot = Ptr<T>.from_address(raw.address() + offset);
                slot.raw_write(move value);
                return Ok(Rc<T>(raw, slot, handle));
            },
            Err(e) => { return Err(e); },
        }
    }

    trusted function with_allocator(write a: allocator.Allocator, move value: T): Rc<T> {
        let layout = allocator.Layout.of<RcStorage<T>>();
        let handle = allocator.erase_allocator(a);
        let ptr = NonNull<u8>.from_ptr(allocator.allocate_or_abort(write a, layout));
        let prefix = 2 * size_of<usize>();
        let align = align_of<T>();
        let offset = ((prefix + align - 1) / align) * align;
        let counts = Ptr<usize>.from_address(ptr.address());
        counts.raw_write(1);
        counts.raw_offset(1).raw_write(0);
        let slot = Ptr<T>.from_address(ptr.address() + offset);
        slot.raw_write(move value);
        return Rc<T>(ptr, slot, handle);
    }

    trusted function try_new(move value: T): Result<Rc<T>, allocator.AllocError> {
        let write a = allocator.DefaultAllocator();
        return Rc<T>.try_with_allocator(write a, move value);
    }

    trusted function new(move value: T): Rc<T> {
        let write a = allocator.DefaultAllocator();
        return Rc<T>.with_allocator(write a, move value);
    }
}
";

/// `alloc.arc` — `Arc<T>` and its counted companion `ArcWeak<T>` (Phase 50
/// §5.4; Design §17). Its atomics come from `core.atomic`, so `alloc` depends
/// on `core` but never on `std`. The P50-08-R8 reconciliation adds the missing
/// `ArcWeak<T>` name.
pub const ALLOC_ARC: &str = "\
import alloc.allocator;
import core.ops;
import core.atomic;

struct ArcStorage<T> {
    strong: usize,
    weak: usize,
    value: T,
}

// Phase 50 §5.4 + P50-07-R3: `Arc`'s storage is an atomically counted control block
// behind a raw handle, so the *library* asserts the shared-handle contract with the
// positive thread-property assertion rather than leaving it to the structural
// derivation (a raw-pointer field reads as transferable-but-not-shareable, which would
// understate it). The assertion is conditional: `Arc<T>` is both exactly when `T` is.
@thread_safe
export struct Arc<T> {
    ptr: NonNull<u8>,
    value: Ptr<T>,
    alloc: allocator.AllocatorHandle,
}

// The weak companion carries the same synchronized control block, so the same
// conditional assertion applies (Phase 50 §5.4).
@thread_safe
export struct ArcWeak<T> {
    ptr: NonNull<u8>,
    value: Ptr<T>,
    alloc: allocator.AllocatorHandle,
}

export interface ArcAccess<T> {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function clone(read self): Arc<T>;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function strong_count(read self): usize;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function weak_count(read self): usize;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function is_unique(read self): bool;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function get_mut(write self): write T?;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function downgrade(read self): ArcWeak<T>;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function allocator(read self): allocator.ThreadSafeAllocator;
}

export interface ArcWeakAccess<T> {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function clone(read self): ArcWeak<T>;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function upgrade(read self): Arc<T>?;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function strong_count(read self): usize;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function weak_count(read self): usize;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function allocator(read self): allocator.ThreadSafeAllocator;
}

Arc<T> implements ArcAccess<T>, ops.Drop, ops.Deref<T>, ops.AsPtr<T> {
    trusted function clone(read self): Arc<T> {
        let counts = Ptr<usize>.from_address(self.ptr.address());
        atomic.fetch_add_usize(counts, 1);
        return Arc<T>(self.ptr, self.value, self.alloc);
    }

    trusted function strong_count(read self): usize {
        return atomic.load_usize(Ptr<usize>.from_address(self.ptr.address()));
    }

    trusted function weak_count(read self): usize {
        return atomic.load_usize(Ptr<usize>.from_address(self.ptr.address()).raw_offset(1));
    }

    trusted function is_unique(read self): bool {
        return self.strong_count() == 1 && self.weak_count() == 0;
    }

    // §5.4: `some(write T)` only while this handle is the unique owner.
    // `is_unique` observes `strong == 1 && weak == 0` with atomic loads, so a
    // concurrent release is seen before the view is handed out; the `write T?`
    // return makes the binding a view (Phase 41 rev 8).
    trusted function get_mut(write self): write T? {
        if (self.is_unique()) {
            return self.value.raw_read();
        }
        return none;
    }

    trusted function downgrade(read self): ArcWeak<T> {
        let counts = Ptr<usize>.from_address(self.ptr.address()).raw_offset(1);
        atomic.fetch_add_usize(counts, 1);
        return ArcWeak<T>(self.ptr, self.value, self.alloc);
    }

    trusted function as_ptr(read self): Ptr<T> {
        return self.value;
    }

    // §5.4/§4.3: `Arc<T>` dereferences for reading only; it does not implement
    // `DerefWrite<T>` (mutable access goes through `get_mut`, which requires
    // unique ownership). The `read T` return is the Phase 41 rev 8 view form.
    trusted function deref(read self): read T {
        return self.value.raw_read();
    }

    // §5.4 provenance accessor: the capability that allocated the block,
    // reconstructed from the stored untraced handle pair (§5.1, P50-07-R1).
    // The reconstruction borrows the caller's capability value, which must
    // outlive the handle (P50-07-R5); the default capability is stateless, so
    // its word is never dereferenced.
    trusted function allocator(read self): allocator.ThreadSafeAllocator {
        let parts = self.alloc;
        return allocator.ThreadSafeAllocator.raw_read(address_of(parts));
    }

    trusted function drop(read self): void {
        let counts = Ptr<usize>.from_address(self.ptr.address());
        let n = atomic.fetch_sub_usize(counts, 1) - 1;
        if (n == 0) {
            T.drop_range(self.value.address(), 1);
            if (self.weak_count() == 0) {
                let parts = self.alloc;
                let write alloc = allocator.Allocator.raw_read(address_of(parts));
                alloc.deallocate(self.ptr, allocator.Layout.of<ArcStorage<T>>());
            }
        }
    }
}

ArcWeak<T> implements ArcWeakAccess<T>, ops.Drop {
    trusted function clone(read self): ArcWeak<T> {
        let counts = Ptr<usize>.from_address(self.ptr.address()).raw_offset(1);
        atomic.fetch_add_usize(counts, 1);
        return ArcWeak<T>(self.ptr, self.value, self.alloc);
    }

    trusted function upgrade(read self): Arc<T>? {
        let counts = Ptr<usize>.from_address(self.ptr.address());
        while (true) {
            let n = atomic.load_usize(counts);
            if (n == 0) {
                return none;
            }
            if (atomic.cas_usize(counts, n, n + 1)) {
                return Arc<T>(self.ptr, self.value, self.alloc);
            }
        }
    }

    trusted function allocator(read self): allocator.ThreadSafeAllocator {
        let parts = self.alloc;
        return allocator.ThreadSafeAllocator.raw_read(address_of(parts));
    }

    trusted function strong_count(read self): usize {
        return atomic.load_usize(Ptr<usize>.from_address(self.ptr.address()));
    }

    trusted function weak_count(read self): usize {
        return atomic.load_usize(Ptr<usize>.from_address(self.ptr.address()).raw_offset(1));
    }

    trusted function drop(read self): void {
        let counts = Ptr<usize>.from_address(self.ptr.address()).raw_offset(1);
        let n = atomic.fetch_sub_usize(counts, 1) - 1;
        if (n == 0 && self.strong_count() == 0) {
            let parts = self.alloc;
            let write alloc = allocator.Allocator.raw_read(address_of(parts));
            alloc.deallocate(self.ptr, allocator.Layout.of<ArcStorage<T>>());
        }
    }
}

extension<T> Arc<T> {
    trusted function try_with_allocator(write a: allocator.ThreadSafeAllocator, move value: T): Result<Arc<T>, allocator.AllocError> {
        let layout = allocator.Layout.of<ArcStorage<T>>();
        let handle = allocator.erase_thread_safe_allocator(a);
        match (a.allocate(layout)) {
            Ok(raw) => {
                let prefix = 2 * size_of<usize>();
                let align = align_of<T>();
                let offset = ((prefix + align - 1) / align) * align;
                let counts = Ptr<usize>.from_address(raw.address());
                counts.raw_write(1);
                counts.raw_offset(1).raw_write(0);
                let slot = Ptr<T>.from_address(raw.address() + offset);
                slot.raw_write(move value);
                return Ok(Arc<T>(raw, slot, handle));
            },
            Err(e) => { return Err(e); },
        }
    }

    trusted function with_allocator(write a: allocator.ThreadSafeAllocator, move value: T): Arc<T> {
        let layout = allocator.Layout.of<ArcStorage<T>>();
        let handle = allocator.erase_thread_safe_allocator(a);
        let ptr = NonNull<u8>.from_ptr(allocator.allocate_thread_safe_or_abort(write a, layout));
        let prefix = 2 * size_of<usize>();
        let align = align_of<T>();
        let offset = ((prefix + align - 1) / align) * align;
        let counts = Ptr<usize>.from_address(ptr.address());
        counts.raw_write(1);
        counts.raw_offset(1).raw_write(0);
        let slot = Ptr<T>.from_address(ptr.address() + offset);
        slot.raw_write(move value);
        return Arc<T>(ptr, slot, handle);
    }

    trusted function try_new(move value: T): Result<Arc<T>, allocator.AllocError> {
        let write a = allocator.DefaultAllocator();
        return Arc<T>.try_with_allocator(write a, move value);
    }

    trusted function new(move value: T): Arc<T> {
        let write a = allocator.DefaultAllocator();
        return Arc<T>.with_allocator(write a, move value);
    }
}
";

/// `alloc.array` — dynamic owning `Array<T>` (Phase 50 §5.5; Design §24).
///
/// The first non-byte owning container: typed element storage, so growth
/// relocates each live element with the Phase 37 move glue and releases the old
/// block through the capability that allocated it. Element counts and offsets
/// reach the raw surface through the exact `try_cast<i64>` (Phase 52 52B), whose
/// `none` maps to `SizeOverflow` before any allocation or indexing. The
/// capacity-0 construction is the §5.1 invariant-5 zero-size allocation, so the
/// pointer is always a real, non-null `NonNull<T>`.
pub const ALLOC_ARRAY: &str = "\
import alloc.allocator;
import core.iter;
import core.cmp;
import core.ops;

// The dynamic owning sequence (§5.5; Design §24). Its storage is *typed*
// element storage, so growth relocates each live element with the Phase 37 move
// glue — never a raw byte copy of a non-trivially-relocatable `T` — through the
// capability that allocated it; a type that cannot be relocated makes the
// instantiation's `move_range` an E3701 failure. `Array<T>` and Phase 54's
// fixed `Array<T, N>` stay distinct types, and the existing slice-producing
// literal is untouched (§5.5's P54-11/C3 migration is a Phase 54 decision).
@trusted_access
export struct Array<T> {
    ptr: NonNull<T>,
    length: usize,
    capacity: usize,
    alloc: allocator.AllocatorHandle,
}

// Move the initialized prefix only after the exact-length check. The typed
// range move uses the fixed destination's length and the same relocation
// glue as Array growth. The emptied source releases its own allocation.
internal trusted function into_fixed<T, const N: usize>(move items: Array<T>): [T; N]? {
    let out: [T; N] = undefined;
    if (items.len() != out.len()) { return none; }
    T.move_range(out, items.ptr);
    items.length = 0;
    return out;
}

// §5.5: the borrowed cursor `iter()` yields. It is a *view* — `base`/`length`
// mirror the array's storage, which must outlive the iterator (the §5.1 borrow
// contract, P50-07-R5) — and `next` reads each element without taking
// ownership of it. The element type name is an implementation choice (the plans
// fix the surface, not the iterator type).
export struct ArrayIter<T> {
    base: NonNull<T>,
    length: usize,
    at: usize,
}

ArrayIter<T> implements iter.Iterator<T> {
    // The element is a **view** (`read T?`, Phase 41 rev 8): the iterator
    // borrows the array's storage, so a loop binding owns nothing and the array
    // keeps the drop obligation for every element. §5.5/§5.8 fix `iter` as a
    // borrowing accessor, and the default element access is read-only.
    trusted function next(write self): read T? {
        if (self.at >= self.length) {
            return none;
        }
        let i = try try_cast<i64>(self.at) else {
            return none;
        };
        let value = self.base.raw_offset(i).raw_read();
        self.at = self.at + 1;
        return value;
    }
}

// The **mutable** cursor (Phase 24 rev 27, BLK-3 slice 2): the same borrow contract as
// `ArrayIter`, but `next` returns a **place** (`write T`, Phase 41 P41.3.8) instead of a
// view, so `for write v of a` writes the element in place. `has_next` is pure; `next` past the
// end aborts like an out-of-range index.
export struct ArrayIterMut<T> {
    base: NonNull<T>,
    length: usize,
    at: usize,

    function has_next(read self): bool {
        return self.at < self.length;
    }

    trusted function next(write self): write T {
        if (self.at >= self.length) {
            allocator.abort_fatal();
        }
        let i = try try_cast<i64>(self.at) else {
            allocator.abort_fatal();
            return place(Ptr<T>.from_address(0));
        };
        let slot = self.base.raw_offset(i);
        self.at = self.at + 1;
        return place(Ptr<T>.from_ptr(slot));
    }
}

// The v1 surface (§5.5). Declared through a nominal interface for the same
// E5004 activation reason as the string surfaces. `get` is the borrowed
// bounds-checked read and `iter` the borrowed cursor (both through the §4.3
// return-access form, Phase 41 rev 8); `resize` copies a `Copyable` fill value
// into new slots.
export interface ArrayAccess<T> {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function len(read self): usize;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function is_empty(read self): bool;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function capacity(read self): usize;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function slice(read self): Slice<T>;
    // Phase 50 rev 80: the writable view (`write self`), the `iter`/`iter_mut` pattern. Its
    // result is writable because the receiver is (Phase 54 rev 10, condition 5).
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function slice_mut(write self): Slice<T>;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function get(read self, index: usize): read T?;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function iter(read self): read ArrayIter<T>;
    // Phase 24 rev 27: the mutable cursor, so `for write v of a` works over the array.
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function iter_mut(write self): read ArrayIterMut<T>;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function try_reserve(write self, additional: usize): Result<usize, allocator.AllocError>;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function reserve(write self, additional: usize): void;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function try_resize(write self, new_len: usize, read fill: T): Result<usize, allocator.AllocError> where T.Copyable;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function resize(write self, new_len: usize, read fill: T): void where T.Copyable;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function try_push(write self, move value: T): Result<usize, allocator.AllocError>;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function push(write self, move value: T): void;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function pop(write self): T?;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function clear(write self): void;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function remove(write self, index: usize): T?;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function swap_remove(write self, index: usize): T?;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function swap(write self, a: usize, b: usize): bool;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function truncate(write self, new_len: usize): void;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function reverse(write self): void;
}

Array<T> implements ArrayAccess<T>, ops.Drop {
    trusted function len(read self): usize {
        return self.length;
    }

    trusted function is_empty(read self): bool {
        return self.length == 0;
    }

    trusted function capacity(read self): usize {
        return self.capacity;
    }

    // §5.5: a `Slice<T>` view of the live elements. `from_raw_parts` takes a
    // `usize` length and `address()` is a `usize` (frozen Phase 40 §4).
    trusted function slice(read self): Slice<T> {
        return from_raw_parts(self.ptr, self.length);
    }

    // Phase 50 rev 80: the writable view of the live elements (see the interface note).
    trusted function slice_mut(write self): Slice<T> {
        return from_raw_parts(self.ptr, self.length);
    }

    // §5.5/§4.3: the bounds-checked borrowed read. `read T?` makes the result a
    // view (Phase 41 rev 8), so the binding owns nothing. The index reaches the
    // raw surface as an `i64` through the exact `try_cast`; an index that does
    // not fit cannot be in bounds, so it is simply `none`.
    trusted function get(read self, index: usize): read T? {
        if (index >= self.length) {
            return none;
        }
        let i = try try_cast<i64>(index) else {
            return none;
        };
        return self.ptr.raw_offset(i).raw_read();
    }

    trusted function iter(read self): read ArrayIter<T> {
        return ArrayIter<T>(self.ptr, self.length, 0);
    }

    trusted function iter_mut(write self): read ArrayIterMut<T> {
        return ArrayIterMut<T>(self.ptr, self.length, 0);
    }

    // §5.1/§5.5: growth allocates the new extent through the stored capability,
    // relocates the live elements with the Phase 37 move glue, and releases the
    // old block. The element count reaches that glue as an `i64` through the
    // exact `try_cast`: a count that does not fit cannot describe a live array,
    // so it is `SizeOverflow` before any allocation or indexing.
    trusted function try_reserve(write self, additional: usize): Result<usize, allocator.AllocError> {
        let want = self.length + additional;
        if (want <= self.capacity) {
            return Ok(self.capacity);
        }
        return self.grow_to(want);
    }

    // The cold half of `try_reserve`: kept out of the inlined fast path (`push` and
    // `try_push` test the capacity themselves), so the common push is a compare, a store
    // and an increment instead of a call that returns a `Result` by value.
    trusted function grow_to(write self, want: usize): Result<usize, allocator.AllocError> {
        let old_cap = self.capacity;
        let newcap = old_cap;
        if (newcap < 4) {
            newcap = 4;
        }
        while (newcap < want) {
            newcap = newcap * 2;
        }
        let layout = try allocator.Layout.array<T>(newcap) else return;
        let parts = self.alloc;
        let write alloc = allocator.Allocator.raw_read(address_of(parts));
        // Phase 50 rev 108 (§5.11): try the in-place resize first, then the moving
        // remap when a byte copy is correct for `T`, and only then the
        // allocate/relocate/deallocate path.
        if (old_cap != 0) {
            let old_layout = allocator.Layout(old_cap * T.size_of(), T.align_of());
            let old_ptr = NonNull<u8>.from_ptr(Ptr<u8>.from_ptr(self.ptr));
            if (alloc.resize(old_ptr, old_layout, layout)) {
                self.capacity = newcap;
                return Ok(newcap);
            }
            when (T.TriviallyRelocatable) {
                match (alloc.remap(old_ptr, old_layout, layout)) {
                    some(fresh) => {
                        self.ptr = NonNull<T>.from_ptr(fresh);
                        self.capacity = newcap;
                        return Ok(newcap);
                    },
                    none => {
                    },
                }
            } else { }
        }
        match (allocator.allocate_array<T>(write alloc, layout)) {
            Ok(fresh) => {
                if (self.length != 0) {
                    T.move_range(fresh.address(), self.ptr.address(), self.length);
                }
                alloc.deallocate(
                    NonNull<u8>.from_ptr(Ptr<u8>.from_ptr(self.ptr)),
                    allocator.Layout(old_cap * T.size_of(), T.align_of()),
                );
                self.ptr = NonNull<T>.from_ptr(fresh);
                self.capacity = newcap;
                return Ok(newcap);
            },
            Err(e) => {
                return Err(e);
            },
        }
    }

    trusted function reserve(write self, additional: usize): void {
        match (self.try_reserve(additional)) {
            Ok(_) => {
            },
            Err(e) => {
                allocator.abort_fatal();
            },
        }
    }

    trusted function try_resize(write self, new_len: usize, read fill: T): Result<usize, allocator.AllocError> where T.Copyable {
        if (new_len <= self.length) {
            self.length = new_len;
            return Ok(new_len);
        }
        let end = try try_cast<i64>(new_len) else {
            return Err(allocator.AllocError.SizeOverflow);
        };
        let at = try try_cast<i64>(self.length) else {
            return Err(allocator.AllocError.SizeOverflow);
        };
        match (self.try_reserve(new_len - self.length)) {
            Ok(_) => {
            },
            Err(e) => {
                return Err(e);
            },
        }
        while (at < end) {
            self.ptr.raw_offset(at).raw_write(fill);
            at = at + 1;
        }
        self.length = new_len;
        return Ok(new_len);
    }

    trusted function resize(write self, new_len: usize, read fill: T): void where T.Copyable {
        match (self.try_resize(new_len, fill)) {
            Ok(_) => {
            },
            Err(e) => {
                allocator.abort_fatal();
            },
        }
    }

    trusted function try_push(write self, move value: T): Result<usize, allocator.AllocError> {
        let at = try try_cast<i64>(self.length) else {
            return Err(allocator.AllocError.SizeOverflow);
        };
        if (self.length < self.capacity) {
            self.ptr.raw_offset(at).raw_write(value);
            self.length = self.length + 1;
            return Ok(self.length);
        }
        match (self.grow_to(self.length + 1)) {
            Ok(_) => {
                self.ptr.raw_offset(at).raw_write(value);
                self.length = self.length + 1;
                return Ok(self.length);
            },
            Err(e) => {
                return Err(e);
            },
        }
    }

    trusted function push(write self, move value: T): void {
        if (self.length < self.capacity) {
            let at = try try_cast<i64>(self.length) else {
                allocator.abort_fatal();
                return;
            };
            self.ptr.raw_offset(at).raw_write(value);
            self.length = self.length + 1;
            return;
        }
        self.push_grow(value);
    }

    // The cold half of `push`: out of line, so the fast path above stays small enough for the
    // optimizer to inline into the caller's loop.
    trusted function push_grow(write self, move value: T): void {
        match (self.try_push(value)) {
            Ok(_) => {
            },
            Err(e) => {
                allocator.abort_fatal();
            },
        }
    }

    // §5.5: `pop` moves the last element out of the storage — a raw read, so the
    // slot becomes uninitialized and the shortened length keeps it out of any
    // later drop glue — and returns it as an `Optional` (`none` when empty: a
    // defined negative result, never an error).
    trusted function pop(write self): T? {
        if (self.length == 0) {
            return none;
        }
        let last = self.length - 1;
        let at = try try_cast<i64>(last) else {
            return none;
        };
        let value = self.ptr.raw_offset(at).raw_read();
        self.length = last;
        return value;
    }

    trusted function remove(write self, index: usize): T? {
        if (index >= self.length) { return none; }
        let slot = array_slot<T>(self.ptr, index);
        let value = slot.raw_read();
        self.length = self.length - 1;
        if (index < self.length) {
            T.move_range(slot.address(), slot.raw_offset(1).address(), self.length - index);
        }
        return value;
    }

    trusted function swap_remove(write self, index: usize): T? {
        if (index >= self.length) { return none; }
        let slot = array_slot<T>(self.ptr, index);
        let value = slot.raw_read();
        self.length = self.length - 1;
        if (index < self.length) {
            T.move_range(slot.address(), array_slot<T>(self.ptr, self.length).address(), 1);
        }
        return value;
    }

    trusted function swap(write self, a: usize, b: usize): bool {
        if (a >= self.length || b >= self.length) { return false; }
        if (a != b) {
            let left = array_slot<T>(self.ptr, a);
            let right = array_slot<T>(self.ptr, b);
            // Keep the live prefix valid while one of its slots is moved
            // out. Updating the owner also makes this a visible mutation
            // for callers with a live slice, even though the stores are raw.
            let len = self.length;
            self.length = a;
            if (b < a) { self.length = b; }
            let tmp = left.raw_read();
            T.move_range(left.address(), right.address(), 1);
            right.raw_write(tmp);
            self.length = len;
        }
        return true;
    }

    trusted function truncate(write self, new_len: usize): void {
        if (new_len < self.length) {
            let count = self.length - new_len;
            self.length = new_len;
            T.drop_range(array_slot<T>(self.ptr, new_len).address(), count);
        }
    }

    function reverse(write self): void {
        let i: usize = 0;
        while (i < self.length / 2) {
            self.swap(i, self.length - 1 - i);
            i = i + 1;
        }
    }

    trusted function clear(write self): void {
        if (self.length != 0) {
            T.drop_range(self.ptr.address(), self.length);
        }
        self.length = 0;
    }

    // §5.5/§5.7: drop every live element exactly once (Phase 37 glue), then
    // release the block through the capability that allocated it, with the exact
    // layout `Layout.array` produced (§5.1 provenance invariants 1-2).
    trusted function drop(read self): void {
        if (self.length != 0) {
            T.drop_range(self.ptr.address(), self.length);
        }
        let parts = self.alloc;
        let write alloc = allocator.Allocator.raw_read(address_of(parts));
        alloc.deallocate(
            NonNull<u8>.from_ptr(Ptr<u8>.from_ptr(self.ptr)),
            allocator.Layout(self.capacity * T.size_of(), T.align_of()),
        );
    }
}

extension<T> Array<T> {
    // §5.5/§5.1: capacity-0 construction. `Layout.array<T>(0)` is the zero-size
    // layout (§5.1 invariant 5: a valid, non-null, well-aligned pointer that
    // must not be dereferenced), so an empty array still owns a real allocation
    // and `deallocate` receives the same layout back.
    trusted function try_with_allocator(write a: allocator.Allocator): Result<Array<T>, allocator.AllocError> {
        let handle = allocator.erase_allocator(a);
        match (allocator.Layout.array<T>(0)) {
            Ok(layout) => {
                match (a.allocate(layout)) {
                    Ok(p) => {
                        return Ok(Array<T>(NonNull<T>.from_ptr(p), 0, 0, handle));
                    },
                    Err(e) => {
                        return Err(e);
                    },
                }
            },
            Err(e) => {
                return Err(e);
            },
        }
    }

    trusted function with_allocator(write a: allocator.Allocator): Array<T> {
        let handle = allocator.erase_allocator(a);
        let layout = try allocator.Layout.array<T>(0) else {
            allocator.abort_fatal();
            allocator.Layout(0, 1)
        };
        let p = allocator.allocate_or_abort(write a, layout);
        return Array<T>(NonNull<T>.from_ptr(p), 0, 0, handle);
    }

    // §5.1.8/§5.5: `with_capacity(n)` binds `DefaultAllocator` and reserves `n`
    // element slots without writing them (`length` stays 0); `try_with_capacity`
    // is the fallible form. A count whose layout overflows is `SizeOverflow`
    // (§9.1). The type-receiver path selects these without extension activation.
    trusted function try_with_capacity(n: usize): Result<Array<T>, allocator.AllocError> {
        let write a = allocator.DefaultAllocator();
        let handle = allocator.erase_allocator(a);
        match (allocator.Layout.array<T>(n)) {
            Ok(layout) => {
                match (allocator.allocate_array<T>(write a, layout)) {
                    Ok(p) => {
                        return Ok(Array<T>(NonNull<T>.from_ptr(p), 0, n, handle));
                    },
                    Err(e) => {
                        return Err(e);
                    },
                }
            },
            Err(e) => {
                return Err(e);
            },
        }
    }

    trusted function with_capacity(n: usize): Array<T> {
        let write a = allocator.DefaultAllocator();
        return with_allocator_capacity<T>(write a, n);
    }

    trusted function try_new(): Result<Array<T>, allocator.AllocError> {
        let write a = allocator.DefaultAllocator();
        return Array<T>.try_with_allocator(write a);
    }

    trusted function new(): Array<T> {
        let write a = allocator.DefaultAllocator();
        return Array<T>.with_allocator(write a);
    }
}

// Only called for a slot in the allocated extent, after checking the
// index against the live length (or reserving a new slot for insertion).
internal trusted function array_slot<T>(base: NonNull<T>, index: usize): NonNull<T> {
    let offset = try try_cast<i64>(index) else {
        allocator.abort_fatal();
        0
    };
    return base.raw_offset(offset);
}

// Instantiate recovery only at an insertion site. ArrayAccess is also
// instantiated for borrowed view types that cannot be returned by move.
export extension<T> ArrayInsert for Array<T> {
    // Phase 37 move_range handles overlap in either direction, including
    // owning elements. Reserve before taking any addresses into the block.
    trusted function insert(write self, index: usize, move value: T): Result<void, T> {
        if (index > self.length) {
            return Err(value);
        }
        self.reserve(1);
        let slot = array_slot<T>(self.ptr, index);
        if (index < self.length) {
            T.move_range(slot.raw_offset(1).address(), slot.address(), self.length - index);
        }
        slot.raw_write(value);
        self.length = self.length + 1;
        return Ok(());
    }
}

// Sift within [0, end). Checking the parent before doubling also keeps
// child arithmetic in range. No borrowed element survives a swap.
function sift_down<T: cmp.Comparable>(write items: Array<T>, root: usize, end: usize): void {
    let parent = root;
    while (parent < end / 2) {
        let child = parent * 2 + 1;
        let view = items.slice();
        if (child + 1 < end) {
            match (view[child].compare(view[child + 1])) {
                .Less => { child = child + 1; },
                _ => {},
            }
        }
        match (view[parent].compare(view[child])) {
            .Less => {},
            _ => { return; },
        }
        items.swap(parent, child);
        parent = child;
    }
}

export extension<T: cmp.Comparable> ArrayOrder for Array<T> {
    function stable_sort(write self): void {
        self.stable_sort_by((read a: T, read b: T) => a.compare(b));
    }

    // In-place heapsort, O(n log n) worst case, constant extra storage.
    function sort(write self): void {
        let end = self.len();
        let parent = end / 2;
        while (parent > 0) {
            parent = parent - 1;
            sift_down<T>(write self, parent, end);
        }
        while (end > 1) {
            end = end - 1;
            self.swap(0, end);
            sift_down<T>(write self, 0, end);
        }
    }

    function binary_search(read self, read key: T): Result<usize, usize> {
        let view = self.slice();
        let lo: usize = 0;
        let hi = self.len();
        let found = false;
        while (lo < hi) {
            let mid = lo + (hi - lo) / 2;
            match (view[mid].compare(key)) {
                .Less => { lo = mid + 1; },
                .Equal => { hi = mid; found = true; },
                .Greater => { hi = mid; },
            }
        }
        if (found) { return Ok(lo); }
        return Err(lo);
    }
}

// Keep the natural-order path above statically dispatched. Constructing a
// comparator closure for each sort/search allocates even without captures.
function sift_down_by<T>(
    write items: Array<T>, root: usize, end: usize,
    read order: function(read T, read T) -> cmp.Ordering,
): void {
    let parent = root;
    while (parent < end / 2) {
        let child = parent * 2 + 1;
        if (child + 1 < end) {
            match (order(items.slice()[child], items.slice()[child + 1])) {
                .Less => { child = child + 1; },
                _ => {},
            }
        }
        match (order(items.slice()[parent], items.slice()[child])) {
            .Less => {},
            _ => { return; },
        }
        items.swap(parent, child);
        parent = child;
    }
}

// Sort indices instead of relocating non-Copyable elements during comparisons.
// Each pass reads one half of the workspace and writes into the other.
function merge_indices<T>(read items: Slice<T>, write index: Slice<usize>,
    read order: function(read T, read T) -> cmp.Ordering): usize {
    let n = items.len();
    let src: usize = 0;
    let width: usize = 1;
    while (width < n) {
        let dst = n - src;
        let lo: usize = 0;
        while (lo < n) {
            let mid = lo + width;
            if (mid > n) { mid = n; }
            let end = mid + width;
            if (end > n) { end = n; }
            let left = lo;
            let right = mid;
            for k of lo..end {
                let take_right = left == mid;
                if (!take_right && right < end) {
                    let a = index[src + left];
                    let b = index[src + right];
                    take_right = order(items[b], items[a]) is .Less;
                }
                if (take_right) {
                    index[dst + k] = index[src + right];
                    right += 1;
                } else {
                    index[dst + k] = index[src + left];
                    left += 1;
                }
            }
            lo = end;
        }
        src = dst;
        width = width * 2;
    }
    return src;
}

function stable_permutation<T>(write items: Array<T>,
    read order: function(read T, read T) -> cmp.Ordering): bool {
    let n = items.len();
    // The workspace has two index runs. Never overflow its length.
    if (n > 0 && n > wrapping_cast<usize>(-1) / 2) { return false; }
    let scratch = try Array<usize>.try_with_capacity(n * 2) else { return false; };
    for i of 0..n { scratch.push(i); }
    for i of 0..n { scratch.push(0); }
    let write index = scratch.slice_mut();
    let base = merge_indices<T>(items.slice(), write index, order);
    // Each destination points to its source. Mark completed cycles in place.
    for start of 0..n {
        let pos = start;
        while (index[base + pos] != start) {
            let next = index[base + pos];
            items.swap(pos, next);
            index[base + pos] = pos;
            pos = next;
        }
        index[base + pos] = pos;
    }
    return true;
}

export extension<T> ArrayOrderBy for Array<T> {
    // Upper-bound insertion preserves ties. Move the intervening range
    // once, using the array's existing storage even for non-Copyable T.
    function stable_sort_by(write self, read order: function(read T, read T) -> cmp.Ordering): void {
        let i: usize = 1;
        while (i < self.len()) {
            if (order(self.slice()[i], self.slice()[i - 1]) is .Less) { break; }
            i += 1;
        }
        if (i == self.len()) { return; }
        if (self.len() >= 256 && stable_permutation<T>(write self, order)) { return; }
        while (i < self.len()) {
            let lo: usize = 0;
            let hi = i;
            while (lo < hi) {
                let mid = lo + (hi - lo) / 2;
                match (order(self.slice()[i], self.slice()[mid])) {
                    .Less => { hi = mid; },
                    _ => { lo = mid + 1; },
                }
            }
            if (lo != i) {
                let item = try self.remove(i) else { return; };
                let _ = self.insert(lo, move item);
            }
            i += 1;
        }
    }

    // In-place heapsort, O(n log n) worst case, constant extra storage.
    function sort_by(write self, read order: function(read T, read T) -> cmp.Ordering): void {
        let end = self.len();
        let parent = end / 2;
        while (parent > 0) {
            parent = parent - 1;
            sift_down_by<T>(write self, parent, end, order);
        }
        while (end > 1) {
            end = end - 1;
            self.swap(0, end);
            sift_down_by<T>(write self, 0, end, order);
        }
    }

    function binary_search_by(
        read self, read key: T, read order: function(read T, read T) -> cmp.Ordering,
    ): Result<usize, usize> {
        let lo: usize = 0;
        let hi = self.len();
        let found = false;
        while (lo < hi) {
            let mid = lo + (hi - lo) / 2;
            match (order(self.slice()[mid], key)) {
                .Less => { lo = mid + 1; },
                .Equal => { hi = mid; found = true; },
                .Greater => { hi = mid; },
            }
        }
        if (found) { return Ok(lo); }
        return Err(lo);
    }
}

internal trusted function with_allocator_capacity<T>(write a: allocator.Allocator, n: usize): Array<T> {
    let handle = allocator.erase_allocator(a);
    let layout = try allocator.Layout.array<T>(n) else {
        allocator.abort_fatal();
        allocator.Layout(0, 1)
    };
    let p = allocator.allocate_array_or_abort<T>(write a, layout);
    return Array<T>(NonNull<T>.from_ptr(p), 0, n, handle);
}

";

/// `alloc.string` — owning UTF-8 `String` and the non-owning validated view
/// `StringSlice` (Phase 50 §5.6; Design §26).
///
/// The `StringSlice` half is allocation-free and lands as I4-C: a validated
/// UTF-8 view (`bytes` + byte `length`), the associated `from_utf8` validator
/// with `Utf8Error`, and the byte access surface `len`/`is_empty`/`as_bytes`.
/// Those accessors are declared through the `StringSliceAccess` interface via
/// `implements` rather than a stdlib `extension`, because a standard-library
/// extension cannot be activated in a user module (§2.5/**E5004**) until
/// named-extension import from a reserved stdlib module lands (I1 residual);
/// the source spelling stays `s.len()`.
///
/// The **owning** `String` half lands with the §5.1 allocation model
/// (**P50-07-R1/R2**): a byte buffer whose stored, erased capability allocated
/// it, the four §5.6 constructors, growth through the byte-preserving
/// `Allocator.reallocate`, and the destructor that releases the buffer through
/// the originating capability. The surface is declared through the nominal
/// `StringAccess` interface for the same E5004 activation reason as
/// `StringSliceAccess`.
///
/// A `String` stores `base` and `end` pointers beside its `usize` byte length:
/// the language has no implicit numeric conversion (Phase 03 §5), so a byte
/// count reaches `raw_offset`/`from_raw_parts` (which take `i64`) only as an
/// address difference. The validated view returned by `as_slice` needs no
/// re-validation because only validated views reach the buffer.
pub const ALLOC_STRING: &str = concat!("\
import alloc.allocator;
import core.cmp;
import core.hash;
import core.ops;

// The owning UTF-8 string (§5.6; Design §26). Its storage is byte storage, so
// growth is the §5.5 byte-preserving `Allocator.reallocate` route rather than
// the typed allocate+relocate+deallocate route. `base` is the buffer start and
// `end` the first free byte; both are kept because the language has no numeric
// conversion (Phase 03 §5, 'no implicit numeric conversion'), so a byte count
// reaches a pointer/count parameter (`raw_offset`, `from_raw_parts`) only as an
// *address difference*. `length` is the §5.6 byte length (`len -> usize`).
@trusted_access
export struct String {
    base: NonNull<u8>,
    end: Ptr<u8>,
    length: usize,
    cap: usize,
    alloc: allocator.AllocatorHandle,
}

// The owning string's v1 surface (§5.6): byte length, capacity, the whole
// string as a validated view, and appending a validated view. Declared through
// a nominal interface for the same activation reason as `StringSliceAccess`
// (a standard-library `extension` cannot be activated in a user module;
// §2.5/E5004, the recorded I1 named-extension-import gap).
export interface StringAccess {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function len(read self): usize;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function is_empty(read self): bool;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function capacity(read self): usize;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function as_slice(read self): StringSlice;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function push_str(write self, text: StringSlice): void;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function try_push_str(write self, text: StringSlice): Result<usize, allocator.AllocError>;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function clear(write self): void;
}

String implements StringAccess, ops.Drop, cmp.Equatable, hash.Hashable {
    trusted function len(read self): usize {
        return self.length;
    }

    trusted function is_empty(read self): bool {
        return self.length == 0;
    }

    trusted function capacity(read self): usize {
        return self.cap;
    }

    // §5.6: `String -> StringSlice` borrows the whole string. Only a validated
    // view reaches the bytes (`push_str`) and `clear` only shortens, so the
    // buffer holds valid UTF-8 by construction and no re-validation is needed;
    // the view length is the byte length.
    trusted function as_slice(read self): StringSlice {
        return StringSlice(Ptr<u8>.from_ptr(self.base), self.length);
    }

    // §5.1/§5.6: the infallible form treats allocation failure as fatal (§6.1,
    // P50-08-R4) rather than silently losing the text.
    trusted function push_str(write self, text: StringSlice): void {
        match (self.try_push_str(text)) {
            Ok(want) => {
            },
            Err(e) => {
                allocator.abort_fatal();
            },
        }
    }

    // §5.1/§5.5: grow through the stored capability, then copy the view into
    // the disjoint range beginning at the end of the live bytes.
    trusted function try_push_str(write self, text: StringSlice): Result<usize, allocator.AllocError> {
        let n = text.length;
        if (n == 0) {
            return Ok(self.length);
        }
        let source = text.bytes;
        let want = self.length + n;
        let newcap = self.cap;
        if (newcap < 8) {
            newcap = 8;
        }
        while (newcap < want) {
            newcap = newcap * 2;
        }
        if (newcap != self.cap) {
            let base = self.base.address();
            let live = self.end.address() - base;
            // A view of this string still refers to the same live bytes after growth.
            let from_self = source.address() >= base && source.address() < self.end.address();
            let parts = self.alloc;
            let write alloc = allocator.Allocator.raw_read(address_of(parts));
            match (allocator.reallocate_atomic(write alloc, self.base, allocator.Layout(self.cap, 1), allocator.Layout(newcap, 1))) {
                Ok(fresh) => {
                    if (from_self) {
                        source = Ptr<u8>.from_address(fresh.address() + (source.address() - base));
                    }
                    self.base = fresh;
                    self.end = Ptr<u8>.from_address(fresh.address() + live);
                    self.cap = newcap;
                },
                Err(e) => {
                    return Err(e);
                },
            }
        }
        u8.raw_copy(self.end.address(), source.address(), n);
        self.end = self.end.raw_offset(wrapping_cast<i64>(n));
        self.length = want;
        return Ok(want);
    }

    trusted function clear(write self): void {
        self.length = 0;
        self.end = Ptr<u8>.from_ptr(self.base);
    }
    // §3.5: the owning string conforms through its validated view, so
    // `String` and its `StringSlice` agree on both `equals` and `hash`.
    trusted function equals(read self, read other: Self): bool {
        return view_bytes_equal(self.as_slice(), other.as_slice());
    }

    trusted function hash(read self, write hasher: hash.Hasher): void {
        hasher.write_bytes(self.as_slice().as_bytes());
    }

    // §5.6/§5.7: an owning `String` has no element drop glue (its storage is
    // bytes), so drop only releases the buffer through the capability that
    // allocated it, with the exact layout (§5.1 provenance invariants 1-2).
    trusted function drop(read self): void {
        let parts = self.alloc;
        let write alloc = allocator.Allocator.raw_read(address_of(parts));
        alloc.deallocate(self.base, allocator.Layout(self.cap, 1));
    }
}

extension String {
    // §5.6: the §5.1 allocation model. An empty string still holds a valid
    // zero-length allocation, so `base` is always a real pointer (a
    // statically-null `NonNull` is E4004) and `deallocate` with the zero-size
    // layout is the §5.1 invariant-5 no-op. `new`/`with_allocator` abort on
    // failure through the runtime entry point (§6.1); the `try_*` pair returns
    // the allocation failure.
    trusted function try_with_allocator(write a: allocator.Allocator): Result<String, allocator.AllocError> {
        let handle = allocator.erase_allocator(a);
        match (a.allocate_atomic(allocator.Layout(0, 1))) {
            Ok(p) => {
                let base = NonNull<u8>.from_ptr(p);
                return Ok(String(base, Ptr<u8>.from_ptr(base), 0, 0, handle));
            },
            Err(e) => {
                return Err(e);
            },
        }
    }

    trusted function with_allocator(write a: allocator.Allocator): String {
        let handle = allocator.erase_allocator(a);
        let base = NonNull<u8>.from_ptr(allocator.allocate_or_abort(write a, allocator.Layout(0, 1)));
        return String(base, Ptr<u8>.from_ptr(base), 0, 0, handle);
    }

    trusted function try_new(): Result<String, allocator.AllocError> {
        let write a = allocator.DefaultAllocator();
        return String.try_with_allocator(write a);
    }

    trusted function new(): String {
        let write a = allocator.DefaultAllocator();
        return String.with_allocator(write a);
    }

    // Phase 50 P50.5.6.5 (rev 111): the exact-capacity constructor. It binds `DefaultAllocator`
    // (and therefore a `@global_allocator`), allocates exactly `len` bytes and aborts through the
    // infallible path on failure, so the `string` conversion never doubles.
    trusted function with_capacity(len: usize): String {
        let write a = allocator.DefaultAllocator();
        return with_allocator_capacity(write a, len);
    }
}

// The `with_capacity` body for any capability: `len` exact bytes, an empty string.
internal trusted function with_allocator_capacity(write a: allocator.Allocator, len: usize): String {
    let handle = allocator.erase_allocator(a);
    let base = NonNull<u8>.from_ptr(allocator.allocate_or_abort(write a, allocator.Layout(len, 1)));
    return String(base, Ptr<u8>.from_ptr(base), 0, len, handle);
}

// Phase 50 P50.5.6.5: the only non-`Result` byte append, internal on purpose. The bytes are not
// validated (the source is text by construction, Phase 03 section 5.10); growth goes through the
// stored capability and aborts on allocation failure.
internal trusted function push_bytes_unchecked(write s: String, p: Ptr<u8>, n: usize): void {
    if (n == 0) { return; }
    if (s.length + n > s.cap) {
        // Growth: the ordinary infallible path (it aborts on allocation failure).
        s.push_str(StringSlice(p, n));
        return;
    }
    // The caller supplies initialized UTF-8 disjoint from the destination.
    u8.raw_copy(s.end.address(), p.address(), n);
    s.end = s.end.raw_offset(wrapping_cast<i64>(n));
    s.length = s.length + n;
}

@effect_ceiling(\"none\")
extern(native) function tn_format_f64(buffer: Ptr<u8>, value: f64): usize;

// The formatter writes at most 128 ASCII bytes, including the terminator.
// Keep one native declaration for consumers importing multiple formats.
internal trusted function decimal_f64(value: f64): String? {
    let buffer: [u8; 128] = [0; 128];
    let ptr = Ptr<u8>.from_address(address_of(buffer));
    let count = tn_format_f64(ptr, value);
    if (count == 0) { return none; }
    return copy_utf8(ptr, count);
}

// Canonical decimal text used for unsigned JSON numbers and wide TOML values.
internal trusted function decimal_u64(n: u64): String {
    let digits: [u8; 20] = [0; 20];
    let start: usize = 20;
    let magnitude = n;
    while (true) {
        start = start - 1;
        digits[start] = wrapping_cast<u8>(magnitude % 10) + 48;
        magnitude = magnitude / 10;
        if (magnitude == 0) { break; }
    }
    let first = Ptr<u8>.from_address(address_of(digits)).raw_offset(wrapping_cast<i64>(start));
    return copy_utf8(first, 20 - start);
}

internal function parse_decimal_u64(read text: StringSlice): u64? {
    let bytes = text.as_bytes();
    if (bytes.len() == 0 || bytes.len() > 20 || (bytes.len() > 1 && bytes[0] == 48)) { return none; }
    let n: u64 = 0;
    let i: usize = 0;
    while (i < bytes.len()) {
        let b = bytes[i];
        if (b < 48 || b > 57 || n > 1844674407370955161 || (n == 1844674407370955161 && b > 53)) { return none; }
        n = n * 10 + wrapping_cast<u64>(b - 48);
        i = i + 1;
    }
    return n;
}

// Copy a validated UTF-8 run into fresh, exactly sized storage.
internal trusted function copy_utf8(p: Ptr<u8>, n: usize): String {
    let write a = allocator.DefaultAllocator();
    return copy_utf8_with_allocator(p, n, write a);
}

internal trusted function copy_utf8_with_allocator(p: Ptr<u8>, n: usize, write a: allocator.Allocator): String {
    let layout = allocator.Layout(n, 1);
    let base = try a.allocate_atomic(layout) else {
        allocator.abort_fatal();
        return String.new();
    };
    if (n != 0) {
        u8.raw_copy(base.address(), p.address(), n);
    }
    let end = Ptr<u8>.from_ptr(base).raw_offset(wrapping_cast<i64>(n));
    return String(base, end, n, n, allocator.erase_allocator(a));
}

// Phase 03 section 5.11 item 6: the annotated `let s: String = <string>` conversion the compiler
// lowers to. Copy-first: exactly one copy, exact capacity, no validation. A `string` is two
// words (pointer, byte length); the source is a drop-free handle and stays usable.
internal trusted function string_view(read text: string): StringSlice {
    let words = Ptr<usize>.from_address(address_of(text));
    return StringSlice(Ptr<u8>.from_address(words.raw_read()), words.raw_offset(1).raw_read());
}

export trusted function string_to_owned(read text: string): String {
    let words = Ptr<usize>.from_address(address_of(text));
    let n = words.raw_offset(1).raw_read();
    let out = String.with_capacity(n);
    push_bytes_unchecked(write out, Ptr<u8>.from_address(words.raw_read()), n);
    return out;
}


// The `alloc.string` validation error: the byte offset of the first invalid or
// incomplete sequence (§5.6; exact fields are implementation-defined).
export enum Utf8Error {
    InvalidUtf8(usize),
}

// A non-owning view of initialized **valid UTF-8** bytes (§5.6). No drop
// obligation; its lifetime is bounded by its source. The representation is a
// raw base pointer plus a length (not a `Slice<u8>`) on purpose: under
// `TN_NO_GC` a `Slice` field would give the view a drop obligation, and the
// drop glue's `tn_dealloc` would free the source's buffer (a double free for a
// `String` source, a wild free for a stack array). Phase 54 rev 8/11 makes
// `Slice<T>` a non-owning view; this type keeps that rule without the pending
// owned/view type split.
@trusted_access
@borrowed_resource(\"shared\")
export struct StringSlice {
    bytes: Ptr<u8>,
    length: usize,
}

// The byte-oriented v1 access surface (§5.6). It is exposed through a nominal
// interface because `implements` methods are usable without extension
// activation, while a standard-library `extension` cannot be activated in a user
// module (Phase 50 §2.5/E5004; the named-extension import from a reserved
// stdlib module is a recorded I1 gap). The interface name is an implementation
// choice (§5.10).
export interface StringSliceAccess {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function len(read self): usize;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function is_empty(read self): bool;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function as_bytes(read self): Slice<u8>;
    // §5.6: the byte-bounded accessors. `get` is the bounds-checked byte read;
    // `slice` is a byte range that must lie on UTF-8 character boundaries, so
    // the view it yields keeps the valid-UTF-8 invariant.
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function get(read self, index: usize): u8?;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function slice(read self, start: usize, end: usize): read StringSlice?;
    // §5.6: the owning conversion. `to_string` is the §5.1 infallible form
    // (it binds the `DefaultAllocator` and aborts on allocation failure);
    // `try_to_string` binds an explicit capability and returns the failure.
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") trusted function to_string(read self): String;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") trusted function try_to_string(read self, write a: allocator.Allocator): Result<String, allocator.AllocError>;
}

StringSlice implements StringSliceAccess, cmp.Equatable, hash.Hashable {
    function len(read self): usize {
        return self.length;
    }

    function is_empty(read self): bool {
        return self.length == 0;
    }

    function as_bytes(read self): Slice<u8> {
        return view_bytes(self.bytes, self.length);
    }
    // §3.5: the string half of the v1 implementer set. Equality is
    // byte-wise over the validated view and the hash writes those same bytes,
    // so the law holds.
    trusted function equals(read self, read other: Self): bool {
        return view_bytes_equal(self, other);
    }

    trusted function hash(read self, write hasher: hash.Hasher): void {
        hasher.write_bytes(self.as_bytes());
    }

    // §5.6: the byte-bounded read. The bounds test is explicit so the built-in
    // bounds check (which aborts) can never fire.
    function get(read self, index: usize): u8? {
        if (index >= self.length) {
            return none;
        }
        let bytes = view_bytes(self.bytes, self.length);
        return bytes[index];
    }

    // §5.6: a byte range as a borrowing view. `none` unless the range is in
    // bounds *and* both ends lie on UTF-8 character boundaries: a range that
    // would split a sequence is rejected rather than returned unvalidated. The
    // interior pointer comes from `address_of` on an indexed place (the frozen
    // Phase 40 raw surface) because the language has no slice-to-pointer or
    // sub-slice operation and the view must not allocate.
    trusted function slice(read self, start: usize, end: usize): read StringSlice? {
        if (start > end || end > self.length) {
            return none;
        }
        let bytes = view_bytes(self.bytes, self.length);
        if (!slice_boundary(bytes, start, self.length)
            || !slice_boundary(bytes, end, self.length)) {
            return none;
        }
        if (self.length == 0) {
            // The empty view of an empty source: a new view over the same (empty) bytes, since a
            // borrowed `self` is copied field by field, not moved (E2510).
            return StringSlice(self.bytes, self.length);
        }
        if (start == self.length) {
            // An empty range at the end: anchor the view one past the last byte.
            let tail = Ptr<u8>.from_address(address_of(bytes[self.length - 1])).raw_offset(1);
            return StringSlice(tail, 0);
        }
        let count = end - start;
        let at = Ptr<u8>.from_address(address_of(bytes[start]));
        return StringSlice(at, count);
    }

    // §5.6: `StringSlice -> String` (`to_string`) allocates. The buffer is
    // byte storage, so the bytes are written one at a time at the end pointer
    // and the walked pointer is the new end (no numeric conversion exists to
    // add the byte length to the base; Phase 03 §5).
    trusted function try_to_string(read self, write a: allocator.Allocator): Result<String, allocator.AllocError> {
        let n = self.length;
        match (a.allocate_atomic(allocator.Layout(n, 1))) {
            Ok(p) => {
                let base = NonNull<u8>.from_ptr(p);
                let write dst = Ptr<u8>.from_ptr(base);
                let src = view_bytes(self.bytes, self.length);
                for b of src {
                    dst.raw_write(b);
                    dst = dst.raw_offset(1);
                }
                return Ok(String(base, dst, n, n, allocator.erase_allocator(a)));
            },
            Err(e) => {
                return Err(e);
            },
        }
    }

    trusted function to_string(read self): String {
        let write a = allocator.DefaultAllocator();
        // `try … else { … }` moves the success payload out of the temporary (Phase 03 §5.4,
        // Phase 46). A `match` binding is a borrow of that temporary and cannot be returned
        // (E2510), so the payload is extracted here instead.
        let s = try self.try_to_string(write a) else {
            allocator.abort_fatal();
            // Unreachable after the abort; this keeps the body total. The
            // fallback is the §5.1 invariant-5 empty allocation.
            let p = allocator.allocate_or_abort(write a, allocator.Layout(0, 1));
            let base = NonNull<u8>.from_ptr(p);
            String(base, Ptr<u8>.from_ptr(base), 0, 0, allocator.erase_allocator(a))
        };
        return s;
    }
}

// §5.6: a byte offset lies on a UTF-8 character boundary when it is at or past
// the end of the buffer, or when its byte is not a continuation byte.
// §3.5: byte-wise equality over two validated views. `String` and
// `StringSlice` implement `Equatable`/`Hashable` through their bytes, so equal
// strings write the same byte sequence into the `Hasher` and the law
// `a.equals(b) => hash(a) == hash(b)` holds for both.
internal trusted function view_bytes_equal(read a: StringSlice, read b: StringSlice): bool {
    if (a.len() != b.len()) {
        return false;
    }
    let i = 0;
    while (i < a.len()) {
        match (a.get(i)) {
            some(x) => {
                match (b.get(i)) {
                    some(y) => {
                        if (x != y) {
                            return false;
                        }
                    },
                    none => {
                        return false;
                    },
                }
            },
            none => {
                return false;
            },
        }
        i = i + 1;
    }
    return true;
}
internal trusted function slice_boundary(bytes: Slice<u8>, at: usize, len: usize): bool {
    if (at >= len) {
        return true;
    }
    let b = bytes[at];
    return (b & 0xC0) != 0x80;
}

// §5.6: the byte view of a `StringSlice`'s non-owning handle. A raw base plus
// a length is the representation precisely so the value owns no buffer and
// acquires no drop obligation; the view is rebuilt only where bytes are read.
// One UTF-8 scalar decoded from a byte view: its value and its encoded length.
internal struct Utf8Scalar {
    value: u32,
    length: usize,
}

// §5.6 and Phase 59 §2.3: decode the scalar whose encoding starts at `at`. The checks are the
// strict ones (lead-byte ranges, continuation bounds, overlong/surrogate/above-U+10FFFF
// rejections); every error reports `at`, the start of the offending sequence, so `from_utf8`,
// which walks the view with this function, reports the same offsets it always has.
internal function utf8_decode_at(read bytes: Slice<u8>, at: usize): Result<Utf8Scalar, Utf8Error> {
    let n = bytes.len();
    if (at >= n) {
        return Err(Utf8Error.InvalidUtf8(at));
    }
    let b = bytes[at];
    if (b < 0x80) {
        return Ok(Utf8Scalar(wrapping_cast<u32>(b), 1));
    }
    let write need_lo: u8 = 0x80;
    let write need_hi: u8 = 0xBF;
    let write length: usize = 0;
    let write value: u32 = 0;
    if (b >= 0xC2 && b <= 0xDF) {
        length = 2;
        value = wrapping_cast<u32>(b & 0x1F);
    } else if (b == 0xE0) {
        length = 3;
        need_lo = 0xA0;
        value = 0;
    } else if (b >= 0xE1 && b <= 0xEC) {
        length = 3;
        value = wrapping_cast<u32>(b & 0x0F);
    } else if (b == 0xED) {
        length = 3;
        need_hi = 0x9F;
        value = 0x0D;
    } else if (b >= 0xEE && b <= 0xEF) {
        length = 3;
        value = wrapping_cast<u32>(b & 0x0F);
    } else if (b == 0xF0) {
        length = 4;
        need_lo = 0x90;
        value = 0;
    } else if (b >= 0xF1 && b <= 0xF3) {
        length = 4;
        value = wrapping_cast<u32>(b & 0x07);
    } else if (b == 0xF4) {
        length = 4;
        need_hi = 0x8F;
        value = 4;
    } else {
        return Err(Utf8Error.InvalidUtf8(at));
    }
    let write k: usize = 1;
    while (k < length) {
        if (at + k >= n) {
            return Err(Utf8Error.InvalidUtf8(at));
        }
        let c = bytes[at + k];
        if (c < need_lo || c > need_hi) {
            return Err(Utf8Error.InvalidUtf8(at));
        }
        need_lo = 0x80;
        need_hi = 0xBF;
        value = (value << 6) | wrapping_cast<u32>(c & 0x3F);
        k = k + 1;
    }
    return Ok(Utf8Scalar(value, length));
}

internal trusted function view_bytes(p: Ptr<u8>, n: usize): read Slice<u8> {
    return from_raw_parts(p, n);
}

extension StringSlice {
    // §5.6: `Slice<u8> -> StringSlice` validates UTF-8 so an invalid byte
    // sequence never silently becomes a valid string. An ordinary incremental
    // check (lead-byte ranges, continuation bounds, overlong/surrogate/
    // above-U+10FFFF rejections), not a compiler primitive.
    trusted function from_utf8(bytes: Slice<u8>): Result<StringSlice, Utf8Error> {
        let write offset = 0;
        while (offset < bytes.len()) {
            let one = try utf8_decode_at(bytes, offset) else (let e) { return Err(e); };
            offset = offset + one.length;
        }
        // §5.6: the view keeps a raw base pointer, not a `Slice`, so the value
        // owns no buffer. An empty source has no byte to anchor; a null base
        // with length 0 is never read (every accessor is length-bounded).
        if (offset == 0) {
            return Ok(StringSlice(Ptr<u8>.from_address(0), 0));
        }
        return Ok(StringSlice(Ptr<u8>.from_address(address_of(bytes[0])), offset));
    }

}
", "\n", include_str!("alloc_string_utf8_prefix.tn"));
/// `alloc.collections` — the v1 collection scope (Phase 50 §5.8; Design §27).
/// The P50-08-R8 reconciliation replaced the I1 `Deque<T>` placeholder with the
/// fixed v1 set `Map`/`Set`; the other deferred collections are unknown names (as
/// §9.2 requires). `Deque<T>` itself landed at rev 113, as a real ring buffer.
///
/// `Map<K, V>` and `Set<T>` keep their live entries **contiguous at the front** of
/// one block of slots allocated through the stored capability (§5.1), so growth
/// relocates them with the Phase 37 move glue and the destructor drops them with
/// one `drop_range` — the `Array<T>` shape with a hashed index. Each surface is a
/// nominal interface because a standard-library `extension` cannot be activated in a
/// user module yet (E5004, the I1 named-extension-import residual), the
/// `K: Hashable` / `T: Hashable` requirement is a bound on the type's own
/// parameter (which is what the implementation bodies read it from), and the
/// constructors are associated functions in an `extension` block, the spelling the
/// type-receiver path selects without extension activation.
///
/// ## Lookup
///
/// Lookup probes an **open-addressing index** (A50-owning-storage-07) kept beside
/// the entry block: a table of `usize` slots (0 empty, 1 tombstone, otherwise the
/// entry position plus 2) probed linearly from `hash % index_cap` at a load of at
/// most 1/2, comparing the stored per-entry hash first and `equals` second. The
/// entry block keeps its contiguous, insertion-ordered shape (removal moves the
/// last entry into the gap and repoints its slot); the table is allocated through
/// the same stored capability and rebuilt, dropping tombstones, when it fills.
/// §5.8 fixes the surface and the uniqueness/determinism invariants, not the probe
/// strategy. The probe is only as good as `DefaultHasher`, which therefore mixes
/// every integer width in full.
pub const ALLOC_COLLECTIONS: &str = concat!("\
import alloc.array;
import alloc.allocator;
import core.cmp;
import core.hash;
import core.iter;
import core.ops;

// §3.5: a container hashes an element through the v1 `DefaultHasher`,
// which is the hasher §5.8 fixes for v1 containers.
internal trusted function hash_key_of<K: hash.Hashable>(read key: K): u64 {
    let write h = hash.DefaultHasher(0);
    key.hash(write h);
    return h.finish();
}

// ---------------------------------------------------------------------------
// Map<K, V>
// ---------------------------------------------------------------------------

// One live entry: its key, its value, and the key's hash (an implementation
// field — §5.8 fixes the surface, not the slot layout).
export struct MapEntry<K, V> {
    hash: u64,
    key: K,
    value: V,
}

// §5.8: `Map<K, V>` requires `K: Hashable` (which implies `K: Equatable`).
// The bound is on the parameter, so every implementation body and every
// instantiation is checked against it.
export struct Map<K: hash.Hashable, V> {
    ptr: NonNull<MapEntry<K, V>>,
    length: usize,
    capacity: usize,
    alloc: allocator.AllocatorHandle,
    index: NonNull<usize>,
    index_cap: usize,
    tombs: usize,
}

// The borrowed cursors. Each yields **views**, so a loop binding owns nothing
// and the container keeps every entry's drop obligation.
@trusted_access
@borrowed_resource(\"cursor\")
export struct MapIter<K, V> {
    base: NonNull<MapEntry<K, V>>,
    length: usize,
    at: usize,
}

@trusted_access
@borrowed_resource(\"cursor\")
export struct MapKeyIter<K, V> {
    base: NonNull<MapEntry<K, V>>,
    length: usize,
    at: usize,
}

@trusted_access
@borrowed_resource(\"cursor\")
export struct MapValueIter<K, V> {
    base: NonNull<MapEntry<K, V>>,
    length: usize,
    at: usize,
}

MapIter<K, V> implements iter.Iterator<MapEntry<K, V>> {
    trusted function next(write self): read MapEntry<K, V>? {
        if (self.at >= self.length) {
            return none;
        }
        let i = try try_cast<i64>(self.at) else {
            return none;
        };
        let value = self.base.raw_offset(i).raw_read();
        self.at = self.at + 1;
        return value;
    }
}

MapKeyIter<K, V> implements iter.Iterator<K> {
    trusted function next(write self): read K? {
        if (self.at >= self.length) {
            return none;
        }
        let i = try try_cast<i64>(self.at) else {
            return none;
        };
        let entry = self.base.raw_offset(i).raw_read();
        self.at = self.at + 1;
        return entry.key;
    }
}

MapValueIter<K, V> implements iter.Iterator<V> {
    trusted function next(write self): read V? {
        if (self.at >= self.length) {
            return none;
        }
        let i = try try_cast<i64>(self.at) else {
            return none;
        };
        let entry = self.base.raw_offset(i).raw_read();
        self.at = self.at + 1;
        return entry.value;
    }
}

// A nonzero destination is one uninitialized MapEntry slot owned by the caller.
internal trusted function erase_entry<K: hash.Hashable, V>(
    write map: Map<K, V>, read key: K, h: u64, dest: usize,
): bool {
    let slot = map.find_slot(key, h);
    if (slot < 0) {
        return false;
    }
    let slot_at = try try_cast<usize>(slot) else {
        return false;
    };
    let index = map.index_slot(slot_at).raw_read() - 2;
    // The table forgets the entry first; its slot becomes a tombstone.
    map.index_slot(slot_at).raw_write(1);
    map.tombs = map.tombs + 1;
    let src = map.slot(index).address();
    if (dest == 0) {
        MapEntry<K, V>.drop_range(src, 1);
    } else {
        MapEntry<K, V>.move_range(dest, src, 1);
    }
    // Close the gap and repair the index for the relocated entry.
    let last = map.length - 1;
    if (index < last) {
        let last_hash: u64 = 0;
        match (map.entry(last)) {
            some(e) => {
                last_hash = e.hash;
            },
            none => {
            },
        }
        MapEntry<K, V>.move_range(
            map.slot(index).address(),
            map.slot(last).address(),
            1,
        );
        map.repoint_index(last_hash, last, index);
    }
    map.length = last;
    return true;
}

internal trusted function inspect_entry<K: hash.Hashable, V>(
    read map: Map<K, V>, read key: K, h: u64, read visit: function(read V) -> void,
): bool {
    let at = map.find(key, h);
    if (at < 0) { return false; }
    let entries = from_raw_parts(map.ptr, map.length);
    visit(entries[at].value);
    return true;
}

// Bind the actual field as a place before taking its address. The caller
// holds the partition lock throughout the synchronous visit.
trusted function visit_slot<V>(write value: V, read visit: function(read Slice<V>) -> void): void {
    let ptr = Ptr<V>.from_address(address_of(value));
    visit(from_raw_parts(ptr, 1));
}

internal trusted function inspect_entry_view<K: hash.Hashable, V>(
    write map: Map<K, V>, read key: K, h: u64, read visit: function(read Slice<V>) -> void,
): bool {
    let at = map.find(key, h);
    if (at < 0) { return false; }
    let write entries = from_raw_parts(map.ptr, map.length);
    visit_slot<V>(write entries[at].value, visit);
    return true;
}

internal trusted function update_entry<K: hash.Hashable, V>(
    write map: Map<K, V>, read key: K, h: u64, read apply: function(write V) -> void,
): bool {
    let at = map.find(key, h);
    if (at < 0) { return false; }
    let write entries = from_raw_parts(map.ptr, map.length);
    apply(write entries[at].value);
    return true;
}

export interface MapAccess<K, V> {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function len(read self): usize;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function is_empty(read self): bool;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function capacity(read self): usize;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function contains_key(read self, read key: K): bool;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function get(read self, read key: K): read V?;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function insert(write self, move key: K, move value: V): void;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function remove(write self, read key: K): bool;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function clear(write self): void;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function iter(read self): read MapIter<K, V>;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function keys(read self): read MapKeyIter<K, V>;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function values(read self): read MapValueIter<K, V>;
}

// §5.1: the raw constructor shared by the four public spellings. It binds
// the caller's capability, allocates `n` slots, and stores the erased handle.
trusted function map_alloc<K: hash.Hashable, V>(write a: allocator.Allocator, n: usize): Result<Map<K, V>, allocator.AllocError> {
    let handle = allocator.erase_allocator(a);
    match (allocator.Layout.array<MapEntry<K, V>>(n)) {
        Ok(layout) => {
            match (allocator.allocate_array<MapEntry<K, V>>(write a, layout)) {
                Ok(p) => {
                    return Ok(Map<K, V>(NonNull<MapEntry<K, V>>.from_ptr(p), 0, n, handle, NonNull<usize>.from_ptr(p), 0, 0));
                },
                Err(e) => {
                    return Err(e);
                },
            }
        },
        Err(e) => {
            return Err(e);
        },
    }
}

Map<K, V> implements MapAccess<K, V>, ops.Drop {
    trusted function slot(read self, index: usize): NonNull<MapEntry<K, V>> {
        let i = try try_cast<i64>(index) else {
            allocator.abort_fatal();
            0
        };
        return self.ptr.raw_offset(i);
    }

    // A borrowed slot view: a scanning read owns nothing.
    trusted function entry(read self, index: usize): read MapEntry<K, V>? {
        if (index >= self.length) {
            return none;
        }
        return self.slot(index).raw_read();
    }

    trusted function len(read self): usize {
        return self.length;
    }

    trusted function is_empty(read self): bool {
        return self.length == 0;
    }

    trusted function capacity(read self): usize {
        return self.capacity;
    }

    // The index (A50-owning-storage-07): an open-addressing table of entry
    // positions kept beside the entry block, so a lookup probes from
    // `hash % index_cap` instead of scanning every entry. A slot holds 0 (empty),
    // 1 (tombstone) or `entry position + 2`. The entry block keeps the
    // contiguous, insertion-ordered shape of the spec; only the table is new.
    trusted function index_slot(read self, at: usize): NonNull<usize> {
        let i = try try_cast<i64>(at) else {
            allocator.abort_fatal();
            0
        };
        return self.index.raw_offset(i);
    }

    // Rebuilds the table for `length + 1` entries at a load of at most 1/2,
    // dropping every tombstone.
    trusted function rebuild_index(write self): void {
        let want = (self.length + 1) * 2;
        let cap: usize = 8;
        while (cap < want) {
            cap = cap * 2;
        }
        let layout = try allocator.Layout.array<usize>(cap) else {
            allocator.abort_fatal();
            return;
        };
        let parts = self.alloc;
        let write alloc = allocator.Allocator.raw_read(address_of(parts));
        match (alloc.allocate_atomic(layout)) {
            Ok(fresh) => {
                if (self.index_cap != 0) {
                    alloc.deallocate(
                        NonNull<u8>.from_ptr(Ptr<u8>.from_ptr(self.index)),
                        allocator.Layout(self.index_cap * size_of<usize>(), align_of<usize>()),
                    );
                }
                self.index = NonNull<usize>.from_ptr(fresh);
                self.index_cap = cap;
                self.tombs = 0;
                self.clear_index();
                let at: usize = 0;
                while (at < self.length) {
                    match (self.entry(at)) {
                        some(e) => {
                            self.place_index(e.hash, at + 2);
                        },
                        none => {
                        },
                    }
                    at = at + 1;
                }
                return;
            },
            Err(e) => {
                allocator.abort_fatal();
            },
        }
    }

    trusted function clear_index(write self): void {
        let at: usize = 0;
        while (at < self.index_cap) {
            self.index_slot(at).raw_write(0);
            at = at + 1;
        }
    }

    // Stores `value` in the first empty slot of `hash_value`'s probe sequence.
    trusted function place_index(write self, hash_value: u64, value: usize): void {
        let i = hash_value % self.index_cap;
        while (self.index_slot(i).raw_read() != 0) {
            i = (i + 1) % self.index_cap;
        }
        self.index_slot(i).raw_write(value);
    }

    // Grows the table before a new entry would push the load past 1/2.
    trusted function reserve_index(write self): void {
        if ((self.length + self.tombs + 1) * 2 > self.index_cap) {
            self.rebuild_index();
        }
    }

    // The table slot holding the entry equal to the probe, or -1.
    trusted function find_slot(read self, read key: K, hash_value: u64): i64 {
        if (self.index_cap == 0) {
            return -1;
        }
        let i = hash_value % self.index_cap;
        while (true) {
            let v = self.index_slot(i).raw_read();
            if (v == 0) {
                return -1;
            }
            if (v >= 2) {
                match (self.entry(v - 2)) {
                    some(e) => {
                        if (e.hash == hash_value && e.key.equals(key)) {
                            return try try_cast<i64>(i) else {
                                return -1;
                            };
                        }
                    },
                    none => {
                    },
                }
            }
            i = (i + 1) % self.index_cap;
        }
    }

    // The entry position of the equal entry, or -1.
    trusted function find(read self, read key: K, hash_value: u64): i64 {
        let slot = self.find_slot(key, hash_value);
        if (slot < 0) {
            return -1;
        }
        let s = try try_cast<usize>(slot) else {
            return -1;
        };
        let v = self.index_slot(s).raw_read();
        return try try_cast<i64>(v - 2) else {
            return -1;
        };
    }

    // Repoints the table slot of the entry at `from` to `to` (the entry moved
    // there when a removal closed the gap).
    trusted function repoint_index(write self, hash_value: u64, from: usize, to: usize): void {
        let i = hash_value % self.index_cap;
        while (self.index_slot(i).raw_read() != from + 2) {
            i = (i + 1) % self.index_cap;
        }
        self.index_slot(i).raw_write(to + 2);
    }

    trusted function contains_key(read self, read key: K): bool {
        let h = hash_key_of<K>(key);
        return self.find(key, h) >= 0;
    }

    // `get` returns a `read` borrow from the container, so the binding owns
    // nothing and the map keeps the value's drop obligation (§5.8).
    trusted function get(read self, read key: K): read V? {
        let h = hash_key_of<K>(key);
        let at = self.find(key, h);
        if (at < 0) {
            return none;
        }
        let index = try try_cast<usize>(at) else {
            return none;
        };
        match (self.entry(index)) {
            some(e) => {
                return e.value;
            },
            none => {
                return none;
            },
        }
    }

    // §5.1: growth allocates the new extent through the stored capability,
    // relocates the live entries with the Phase 37 move glue, and releases the
    // old block with the layout it was allocated with.
    trusted function reserve_one(write self): void {
        if (self.length < self.capacity) {
            return;
        }
        let old_cap = self.capacity;
        let newcap = old_cap * 2;
        if (newcap < 4) {
            newcap = 4;
        }
        let layout = try allocator.Layout.array<MapEntry<K, V>>(newcap) else {
            allocator.abort_fatal();
            return;
        };
        let parts = self.alloc;
        let write alloc = allocator.Allocator.raw_read(address_of(parts));
        match (allocator.allocate_array<MapEntry<K, V>>(write alloc, layout)) {
            Ok(fresh) => {
                if (self.length != 0) {
                    MapEntry<K, V>.move_range(fresh.address(), self.ptr.address(), self.length);
                }
                alloc.deallocate(
                    NonNull<u8>.from_ptr(Ptr<u8>.from_ptr(self.ptr)),
                    allocator.Layout(old_cap * size_of<MapEntry<K, V>>(), align_of<MapEntry<K, V>>()),
                );
                self.ptr = NonNull<MapEntry<K, V>>.from_ptr(fresh);
                self.capacity = newcap;
                return;
            },
            Err(e) => {
                allocator.abort_fatal();
            },
        }
    }

    // `insert` replaces the value of an equal key (the old entry is dropped)
    // and appends otherwise; keys are never mutated through the container.
    trusted function insert(write self, move key: K, move value: V): void {
        let h = hash_key_of<K>(key);
        let at = self.find(key, h);
        if (at >= 0) {
            let index = try try_cast<usize>(at) else {
                allocator.abort_fatal();
                return;
            };
            // Drop the entry being replaced explicitly: a raw read yields a
            // non-owning view, so the slot's key and value would otherwise leak.
            MapEntry<K, V>.drop_range(self.slot(index).address(), 1);
            self.slot(index).raw_write(MapEntry<K, V>(h, move key, move value));
            return;
        }
        self.reserve_one();
        self.reserve_index();
        let end = self.length;
        let dst = try try_cast<i64>(end) else {
            allocator.abort_fatal();
            return;
        };
        self.ptr.raw_offset(dst).raw_write(MapEntry<K, V>(h, move key, move value));
        self.length = end + 1;
        self.place_index(h, end + 2);
    }

    // `remove` drops the entry and closes the gap with the last live entry, so
    // the live slots stay contiguous.
    trusted function remove(write self, read key: K): bool {
        let h = hash_key_of<K>(key);
        return erase_entry<K, V>(write self, key, h, 0);
    }

    trusted function clear(write self): void {
        if (self.length != 0) {
            MapEntry<K, V>.drop_range(self.ptr.address(), self.length);
        }
        self.length = 0;
        self.clear_index();
        self.tombs = 0;
    }

    trusted function iter(read self): read MapIter<K, V> {
        return MapIter<K, V>(self.ptr, self.length, 0);
    }

    trusted function keys(read self): read MapKeyIter<K, V> {
        return MapKeyIter<K, V>(self.ptr, self.length, 0);
    }

    trusted function values(read self): read MapValueIter<K, V> {
        return MapValueIter<K, V>(self.ptr, self.length, 0);
    }

    // §5.8/§5.7: drop every live entry exactly once, then release the
    // block through the capability that allocated it.
    trusted function drop(read self): void {
        if (self.length != 0) {
            MapEntry<K, V>.drop_range(self.ptr.address(), self.length);
        }
        let parts = self.alloc;
        let write alloc = allocator.Allocator.raw_read(address_of(parts));
        alloc.deallocate(
            NonNull<u8>.from_ptr(Ptr<u8>.from_ptr(self.ptr)),
            allocator.Layout(self.capacity * size_of<MapEntry<K, V>>(), align_of<MapEntry<K, V>>()),
        );
        if (self.index_cap != 0) {
            alloc.deallocate(
                NonNull<u8>.from_ptr(Ptr<u8>.from_ptr(self.index)),
                allocator.Layout(self.index_cap * size_of<usize>(), align_of<usize>()),
            );
        }
    }
}

// §5.8/§5.1: the v1 constructor spellings. `new`/`with_capacity` bind
// `DefaultAllocator`; `with_allocator`/`try_with_allocator` take an explicit
// capability and `try_new`/`try_with_capacity` the fallible forms. The
// type-receiver path selects these without extension activation.
extension<K: hash.Hashable, V> Map<K, V> {
    trusted function try_with_allocator(write a: allocator.Allocator): Result<Map<K, V>, allocator.AllocError> {
        return map_alloc<K, V>(write a, 0);
    }

    trusted function with_allocator(write a: allocator.Allocator): Map<K, V> {
        let handle = allocator.erase_allocator(a);
        let layout = try allocator.Layout.array<MapEntry<K, V>>(0) else {
            allocator.abort_fatal();
            allocator.Layout(0, 1)
        };
        let p = allocator.allocate_or_abort(write a, layout);
        return Map<K, V>(NonNull<MapEntry<K, V>>.from_ptr(p), 0, 0, handle, NonNull<usize>.from_ptr(p), 0, 0);
    }

    trusted function try_with_capacity(n: usize): Result<Map<K, V>, allocator.AllocError> {
        let write a = allocator.DefaultAllocator();
        return map_alloc<K, V>(write a, n);
    }

    trusted function with_capacity(n: usize): Map<K, V> {
        let write a = allocator.DefaultAllocator();
        let handle = allocator.erase_allocator(a);
        let layout = try allocator.Layout.array<MapEntry<K, V>>(n) else {
            allocator.abort_fatal();
            allocator.Layout(0, 1)
        };
        let p = allocator.allocate_array_or_abort<MapEntry<K, V>>(write a, layout);
        return Map<K, V>(NonNull<MapEntry<K, V>>.from_ptr(p), 0, n, handle, NonNull<usize>.from_ptr(p), 0, 0);
    }

    trusted function try_new(): Result<Map<K, V>, allocator.AllocError> {
        let write a = allocator.DefaultAllocator();
        return map_alloc<K, V>(write a, 0);
    }

    trusted function new(): Map<K, V> {
        let write a = allocator.DefaultAllocator();
        return Map<K, V>.with_capacity(0);
    }
}

// ---------------------------------------------------------------------------
// Set<T>
// ---------------------------------------------------------------------------

// One live element: its hash and its value.
export struct SetEntry<T> {
    hash: u64,
    value: T,
}

// §5.8: `Set<T>` requires `T: Hashable`.
export struct Set<T: hash.Hashable> {
    ptr: NonNull<SetEntry<T>>,
    length: usize,
    capacity: usize,
    alloc: allocator.AllocatorHandle,
    index: NonNull<usize>,
    index_cap: usize,
    tombs: usize,
}

@trusted_access
@borrowed_resource(\"cursor\")
export struct SetIter<T> {
    base: NonNull<SetEntry<T>>,
    length: usize,
    at: usize,
}

SetIter<T> implements iter.Iterator<T> {
    trusted function next(write self): read T? {
        if (self.at >= self.length) {
            return none;
        }
        let i = try try_cast<i64>(self.at) else {
            return none;
        };
        let entry = self.base.raw_offset(i).raw_read();
        self.at = self.at + 1;
        return entry.value;
    }
}

export interface SetAccess<T> {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function len(read self): usize;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function is_empty(read self): bool;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function capacity(read self): usize;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function contains(read self, read value: T): bool;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function insert(write self, move value: T): bool;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function remove(write self, read value: T): bool;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function clear(write self): void;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function iter(read self): read SetIter<T>;
}

// §5.1: the raw constructor shared by the four public spellings.
trusted function set_alloc<T: hash.Hashable>(write a: allocator.Allocator, n: usize): Result<Set<T>, allocator.AllocError> {
    let handle = allocator.erase_allocator(a);
    match (allocator.Layout.array<SetEntry<T>>(n)) {
        Ok(layout) => {
            match (allocator.allocate_array<SetEntry<T>>(write a, layout)) {
                Ok(p) => {
                    return Ok(Set<T>(NonNull<SetEntry<T>>.from_ptr(p), 0, n, handle, NonNull<usize>.from_ptr(p), 0, 0));
                },
                Err(e) => {
                    return Err(e);
                },
            }
        },
        Err(e) => {
            return Err(e);
        },
    }
}

Set<T> implements SetAccess<T>, ops.Drop {
    trusted function slot(read self, index: usize): NonNull<SetEntry<T>> {
        let i = try try_cast<i64>(index) else {
            allocator.abort_fatal();
            0
        };
        return self.ptr.raw_offset(i);
    }

    trusted function entry(read self, index: usize): read SetEntry<T>? {
        if (index >= self.length) {
            return none;
        }
        return self.slot(index).raw_read();
    }

    trusted function len(read self): usize {
        return self.length;
    }

    trusted function is_empty(read self): bool {
        return self.length == 0;
    }

    trusted function capacity(read self): usize {
        return self.capacity;
    }

    // The index (A50-owning-storage-07): an open-addressing table of entry
    // positions kept beside the entry block, so a lookup probes from
    // `hash % index_cap` instead of scanning every entry. A slot holds 0 (empty),
    // 1 (tombstone) or `entry position + 2`. The entry block keeps the
    // contiguous, insertion-ordered shape of the spec; only the table is new.
    trusted function index_slot(read self, at: usize): NonNull<usize> {
        let i = try try_cast<i64>(at) else {
            allocator.abort_fatal();
            0
        };
        return self.index.raw_offset(i);
    }

    // Rebuilds the table for `length + 1` entries at a load of at most 1/2,
    // dropping every tombstone.
    trusted function rebuild_index(write self): void {
        let want = (self.length + 1) * 2;
        let cap: usize = 8;
        while (cap < want) {
            cap = cap * 2;
        }
        let layout = try allocator.Layout.array<usize>(cap) else {
            allocator.abort_fatal();
            return;
        };
        let parts = self.alloc;
        let write alloc = allocator.Allocator.raw_read(address_of(parts));
        match (alloc.allocate_atomic(layout)) {
            Ok(fresh) => {
                if (self.index_cap != 0) {
                    alloc.deallocate(
                        NonNull<u8>.from_ptr(Ptr<u8>.from_ptr(self.index)),
                        allocator.Layout(self.index_cap * size_of<usize>(), align_of<usize>()),
                    );
                }
                self.index = NonNull<usize>.from_ptr(fresh);
                self.index_cap = cap;
                self.tombs = 0;
                self.clear_index();
                let at: usize = 0;
                while (at < self.length) {
                    match (self.entry(at)) {
                        some(e) => {
                            self.place_index(e.hash, at + 2);
                        },
                        none => {
                        },
                    }
                    at = at + 1;
                }
                return;
            },
            Err(e) => {
                allocator.abort_fatal();
            },
        }
    }

    trusted function clear_index(write self): void {
        let at: usize = 0;
        while (at < self.index_cap) {
            self.index_slot(at).raw_write(0);
            at = at + 1;
        }
    }

    // Stores `value` in the first empty slot of `hash_value`'s probe sequence.
    trusted function place_index(write self, hash_value: u64, value: usize): void {
        let i = hash_value % self.index_cap;
        while (self.index_slot(i).raw_read() != 0) {
            i = (i + 1) % self.index_cap;
        }
        self.index_slot(i).raw_write(value);
    }

    // Grows the table before a new entry would push the load past 1/2.
    trusted function reserve_index(write self): void {
        if ((self.length + self.tombs + 1) * 2 > self.index_cap) {
            self.rebuild_index();
        }
    }

    // The table slot holding the entry equal to the probe, or -1.
    trusted function find_slot(read self, read value: T, hash_value: u64): i64 {
        if (self.index_cap == 0) {
            return -1;
        }
        let i = hash_value % self.index_cap;
        while (true) {
            let v = self.index_slot(i).raw_read();
            if (v == 0) {
                return -1;
            }
            if (v >= 2) {
                match (self.entry(v - 2)) {
                    some(e) => {
                        if (e.hash == hash_value && e.value.equals(value)) {
                            return try try_cast<i64>(i) else {
                                return -1;
                            };
                        }
                    },
                    none => {
                    },
                }
            }
            i = (i + 1) % self.index_cap;
        }
    }

    // The entry position of the equal entry, or -1.
    trusted function find(read self, read value: T, hash_value: u64): i64 {
        let slot = self.find_slot(value, hash_value);
        if (slot < 0) {
            return -1;
        }
        let s = try try_cast<usize>(slot) else {
            return -1;
        };
        let v = self.index_slot(s).raw_read();
        return try try_cast<i64>(v - 2) else {
            return -1;
        };
    }

    // Repoints the table slot of the entry at `from` to `to` (the entry moved
    // there when a removal closed the gap).
    trusted function repoint_index(write self, hash_value: u64, from: usize, to: usize): void {
        let i = hash_value % self.index_cap;
        while (self.index_slot(i).raw_read() != from + 2) {
            i = (i + 1) % self.index_cap;
        }
        self.index_slot(i).raw_write(to + 2);
    }

    trusted function contains(read self, read value: T): bool {
        let h = hash_key_of<T>(value);
        return self.find(value, h) >= 0;
    }

    // `insert` adds an element that is not present (a duplicate keeps the
    // stored element and drops the incoming one at scope end) and grows when
    // the live slots fill the capacity.
    trusted function insert(write self, move value: T): bool {
        let h = hash_key_of<T>(value);
        if (self.find(value, h) >= 0) {
            return false;
        }
        self.reserve_one();
        self.reserve_index();
        let end = self.length;
        let dst = try try_cast<i64>(end) else {
            allocator.abort_fatal();
            return false;
        };
        self.ptr.raw_offset(dst).raw_write(SetEntry<T>(h, move value));
        self.length = end + 1;
        self.place_index(h, end + 2);
        return true;
    }

    trusted function reserve_one(write self): void {
        if (self.length < self.capacity) {
            return;
        }
        let old_cap = self.capacity;
        let newcap = old_cap * 2;
        if (newcap < 4) {
            newcap = 4;
        }
        let layout = try allocator.Layout.array<SetEntry<T>>(newcap) else {
            allocator.abort_fatal();
            return;
        };
        let parts = self.alloc;
        let write alloc = allocator.Allocator.raw_read(address_of(parts));
        match (allocator.allocate_array<SetEntry<T>>(write alloc, layout)) {
            Ok(fresh) => {
                if (self.length != 0) {
                    SetEntry<T>.move_range(fresh.address(), self.ptr.address(), self.length);
                }
                alloc.deallocate(
                    NonNull<u8>.from_ptr(Ptr<u8>.from_ptr(self.ptr)),
                    allocator.Layout(old_cap * size_of<SetEntry<T>>(), align_of<SetEntry<T>>()),
                );
                self.ptr = NonNull<SetEntry<T>>.from_ptr(fresh);
                self.capacity = newcap;
                return;
            },
            Err(e) => {
                allocator.abort_fatal();
            },
        }
    }

    trusted function remove(write self, read value: T): bool {
        let h = hash_key_of<T>(value);
        let slot = self.find_slot(value, h);
        if (slot < 0) {
            return false;
        }
        let slot_at = try try_cast<usize>(slot) else {
            return false;
        };
        let index = self.index_slot(slot_at).raw_read() - 2;
        // The table forgets the entry first; its slot becomes a tombstone.
        self.index_slot(slot_at).raw_write(1);
        self.tombs = self.tombs + 1;
        // Drop the removed entry explicitly (a raw read owns nothing), then
        // close the gap with the last live entry and repoint its table slot.
        SetEntry<T>.drop_range(self.slot(index).address(), 1);
        let last = self.length - 1;
        if (index < last) {
            let last_hash: u64 = 0;
            match (self.entry(last)) {
                some(e) => {
                    last_hash = e.hash;
                },
                none => {
                },
            }
            SetEntry<T>.move_range(
                self.slot(index).address(),
                self.slot(last).address(),
                1,
            );
            self.repoint_index(last_hash, last, index);
        }
        self.length = last;
        return true;
    }

    trusted function clear(write self): void {
        if (self.length != 0) {
            SetEntry<T>.drop_range(self.ptr.address(), self.length);
        }
        self.length = 0;
        self.clear_index();
        self.tombs = 0;
    }

    trusted function iter(read self): read SetIter<T> {
        return SetIter<T>(self.ptr, self.length, 0);
    }

    trusted function drop(read self): void {
        if (self.length != 0) {
            SetEntry<T>.drop_range(self.ptr.address(), self.length);
        }
        let parts = self.alloc;
        let write alloc = allocator.Allocator.raw_read(address_of(parts));
        alloc.deallocate(
            NonNull<u8>.from_ptr(Ptr<u8>.from_ptr(self.ptr)),
            allocator.Layout(self.capacity * size_of<SetEntry<T>>(), align_of<SetEntry<T>>()),
        );
        if (self.index_cap != 0) {
            alloc.deallocate(
                NonNull<u8>.from_ptr(Ptr<u8>.from_ptr(self.index)),
                allocator.Layout(self.index_cap * size_of<usize>(), align_of<usize>()),
            );
        }
    }
}

extension<T: hash.Hashable> Set<T> {
    trusted function try_with_allocator(write a: allocator.Allocator): Result<Set<T>, allocator.AllocError> {
        return set_alloc<T>(write a, 0);
    }

    trusted function with_allocator(write a: allocator.Allocator): Set<T> {
        let handle = allocator.erase_allocator(a);
        let layout = try allocator.Layout.array<SetEntry<T>>(0) else {
            allocator.abort_fatal();
            allocator.Layout(0, 1)
        };
        let p = allocator.allocate_or_abort(write a, layout);
        return Set<T>(NonNull<SetEntry<T>>.from_ptr(p), 0, 0, handle, NonNull<usize>.from_ptr(p), 0, 0);
    }

    trusted function try_with_capacity(n: usize): Result<Set<T>, allocator.AllocError> {
        let write a = allocator.DefaultAllocator();
        return set_alloc<T>(write a, n);
    }

    trusted function with_capacity(n: usize): Set<T> {
        let write a = allocator.DefaultAllocator();
        let handle = allocator.erase_allocator(a);
        let layout = try allocator.Layout.array<SetEntry<T>>(n) else {
            allocator.abort_fatal();
            allocator.Layout(0, 1)
        };
        let p = allocator.allocate_array_or_abort<SetEntry<T>>(write a, layout);
        return Set<T>(NonNull<SetEntry<T>>.from_ptr(p), 0, n, handle, NonNull<usize>.from_ptr(p), 0, 0);
    }

    trusted function try_new(): Result<Set<T>, allocator.AllocError> {
        let write a = allocator.DefaultAllocator();
        return set_alloc<T>(write a, 0);
    }

    trusted function new(): Set<T> {
        let write a = allocator.DefaultAllocator();
        return Set<T>.with_capacity(0);
    }
}

// ---------------------------------------------------------------------------
// Deque<T> (Phase 50 rev 113)
// ---------------------------------------------------------------------------

// A ring buffer over typed element storage. `head` is the physical slot of the
// first element; the live elements are the `length` slots from `head`, wrapping
// at `capacity`. Growth doubles the capacity (4 at least) and relocates the live
// elements in logical order, so the head is 0 again afterwards.
export struct Deque<T> {
    ptr: NonNull<T>,
    head: usize,
    length: usize,
    capacity: usize,
    alloc: allocator.AllocatorHandle,
}

// The borrowed cursor `iter()` yields, front to back. Like `ArrayIter`, it views
// the deque's storage, which must outlive it.
export struct DequeIter<T> {
    base: NonNull<T>,
    head: usize,
    capacity: usize,
    length: usize,
    at: usize,
}

DequeIter<T> implements iter.Iterator<T> {
    trusted function next(write self): read T? {
        if (self.at >= self.length) {
            return none;
        }
        let p = self.head + self.at;
        if (p >= self.capacity) {
            p = p - self.capacity;
        }
        let i = try try_cast<i64>(p) else {
            return none;
        };
        let value = self.base.raw_offset(i).raw_read();
        self.at = self.at + 1;
        return value;
    }
}

export interface DequeAccess<T> {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function len(read self): usize;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function is_empty(read self): bool;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function capacity(read self): usize;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function get(read self, index: usize): read T?;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function front(read self): read T?;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function back(read self): read T?;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function iter(read self): read DequeIter<T>;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function push_back(write self, move value: T): void;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function push_front(write self, move value: T): void;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function pop_back(write self): T?;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function pop_front(write self): T?;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function clear(write self): void;
}

Deque<T> implements DequeAccess<T>, ops.Drop {
    trusted function len(read self): usize {
        return self.length;
    }

    trusted function is_empty(read self): bool {
        return self.length == 0;
    }

    trusted function capacity(read self): usize {
        return self.capacity;
    }

    // The physical slot of the element `offset` places after the head.
    trusted function slot(read self, offset: usize): NonNull<T> {
        let p = self.head + offset;
        if (p >= self.capacity) {
            p = p - self.capacity;
        }
        let i = try try_cast<i64>(p) else {
            allocator.abort_fatal();
            return self.ptr;
        };
        return self.ptr.raw_offset(i);
    }

    trusted function get(read self, index: usize): read T? {
        if (index >= self.length) {
            return none;
        }
        return self.slot(index).raw_read();
    }

    trusted function front(read self): read T? {
        return self.get(0);
    }

    trusted function back(read self): read T? {
        if (self.length == 0) {
            return none;
        }
        return self.get(self.length - 1);
    }

    trusted function iter(read self): read DequeIter<T> {
        return DequeIter<T>(self.ptr, self.head, self.capacity, self.length, 0);
    }

    // Doubles the capacity (4 at least), moving the live elements to the start
    // of the new block in logical order. The live range is one or two physical
    // ranges, so the move is one or two `move_range` calls.
    trusted function grow(write self): void {
        let newcap = self.capacity * 2;
        if (newcap < 4) {
            newcap = 4;
        }
        let layout = try allocator.Layout.array<T>(newcap) else {
            allocator.abort_fatal();
            allocator.Layout(0, 1)
        };
        let parts = self.alloc;
        let write alloc = allocator.Allocator.raw_read(address_of(parts));
        let fresh = allocator.allocate_array_or_abort<T>(write alloc, layout);
        if (self.length != 0) {
            let first = self.capacity - self.head;
            if (first > self.length) {
                first = self.length;
            }
            T.move_range(fresh.address(), self.slot(0).address(), first);
            let rest = self.length - first;
            if (rest != 0) {
                T.move_range(fresh.address() + first * T.size_of(), self.ptr.address(), rest);
            }
        }
        alloc.deallocate(
            NonNull<u8>.from_ptr(Ptr<u8>.from_ptr(self.ptr)),
            allocator.Layout(self.capacity * T.size_of(), T.align_of()),
        );
        self.ptr = NonNull<T>.from_ptr(fresh);
        self.head = 0;
        self.capacity = newcap;
    }

    trusted function push_back(write self, move value: T): void {
        if (self.length == self.capacity) {
            self.grow();
        }
        self.slot(self.length).raw_write(value);
        self.length = self.length + 1;
    }

    trusted function push_front(write self, move value: T): void {
        if (self.length == self.capacity) {
            self.grow();
        }
        if (self.head == 0) {
            self.head = self.capacity - 1;
        } else {
            self.head = self.head - 1;
        }
        self.slot(0).raw_write(value);
        self.length = self.length + 1;
    }

    trusted function pop_front(write self): T? {
        if (self.length == 0) {
            return none;
        }
        let value = self.slot(0).raw_read();
        self.head = self.head + 1;
        if (self.head == self.capacity) {
            self.head = 0;
        }
        self.length = self.length - 1;
        return value;
    }

    trusted function pop_back(write self): T? {
        if (self.length == 0) {
            return none;
        }
        let value = self.slot(self.length - 1).raw_read();
        self.length = self.length - 1;
        return value;
    }

    // Drops each live element once: the head range, then the wrapped range.
    trusted function drop_live(read self): void {
        let first = self.capacity - self.head;
        if (first > self.length) {
            first = self.length;
        }
        if (first != 0) {
            T.drop_range(self.slot(0).address(), first);
        }
        let rest = self.length - first;
        if (rest != 0) {
            T.drop_range(self.ptr.address(), rest);
        }
    }

    trusted function clear(write self): void {
        self.drop_live();
        self.head = 0;
        self.length = 0;
    }

    trusted function drop(read self): void {
        self.drop_live();
        let parts = self.alloc;
        let write alloc = allocator.Allocator.raw_read(address_of(parts));
        alloc.deallocate(
            NonNull<u8>.from_ptr(Ptr<u8>.from_ptr(self.ptr)),
            allocator.Layout(self.capacity * T.size_of(), T.align_of()),
        );
    }
}

extension<T> Deque<T> {
    trusted function with_capacity(n: usize): Deque<T> {
        let write a = allocator.DefaultAllocator();
        let handle = allocator.erase_allocator(a);
        let layout = try allocator.Layout.array<T>(n) else {
            allocator.abort_fatal();
            allocator.Layout(0, 1)
        };
        let p = allocator.allocate_array_or_abort<T>(write a, layout);
        return Deque<T>(NonNull<T>.from_ptr(p), 0, 0, n, handle);
    }

    trusted function new(): Deque<T> {
        return Deque<T>.with_capacity(0);
    }
}

", include_str!("alloc_ordered.tn"));

/// `alloc.io` — the owning byte buffers and the owned-buffer completion pack
/// (Phase 50 §6.3.1). `core.io` keeps the allocation-free borrowed protocols;
/// the buffers that name an `alloc`-owned backing storage live here (50-R1:
/// `IoWriteRegion::commit` advances an `alloc`-owned initialized length).
pub const ALLOC_IO: &str = "\
import alloc.array;
import alloc.allocator;
import alloc.string as strings;
import core.io;

// §6.3.1: a `Slice<u8>` in an I/O surface always means **initialized** bytes.
// Uninitialized spare capacity is the opaque `IoWriteRegion` token, usable only
// inside a `trusted` provider boundary (Design §6.3, invariant 38).
//
// The buffer contracts are nominal interfaces for the same E5004 activation
// reason as `ArrayAccess`/`StringSliceAccess`: an interface's implementer
// methods are activatable from another module, which a stdlib `extension`'s
// *instance* methods are not (the I1 named-extension-import residual, §2.5).

// Design §6.3: the read-side buffer contract. `bytes` is the initialized prefix
// only; the remaining capacity is not addressable as a slice.
export interface IoBuffer {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function len(read self): usize;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function capacity(read self): usize;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function bytes(read self): read Slice<u8>;
}

// Design §6.3: the write-side contract. `spare_capacity` is the write-only
// token over the region a provider may initialize before committing it.
export interface IoBufferMut extends IoBuffer {
    @trusted_access
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function spare_capacity(write self): IoWriteRegion;
}

// Design §6.3: uninitialized spare capacity. `as_raw_parts` hands the region's
// address and length to a provider; `commit(written)` blesses exactly `written`
// initialized bytes by advancing the owner's initialized length. Both are
// trusted, so application code can neither read the bytes nor claim they are
// initialized.
@trusted_access
export struct IoWriteRegion {
    base: Ptr<u8>,
    spare: usize,
    // The owning buffer's initialized-length field.
    len_slot: Ptr<usize>,
}

export interface IoWriteRegionAccess {
    @trusted_access
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function as_raw_parts(read self): (Ptr<u8>, usize);
    @trusted_access
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function commit(move self, written: usize): void;
}

IoWriteRegion implements IoWriteRegionAccess {
    @trusted_access
    trusted function as_raw_parts(read self): (Ptr<u8>, usize) {
        return (self.base, self.spare);
    }

    // v1: a `written` that exceeds the region is clamped to the region's own
    // length rather than aborting. The hook is a provider proof obligation, and
    // clamping is the direction that can never bless bytes the region does not
    // hold.
    @trusted_access
    trusted function commit(move self, written: usize): void {
        let n = written;
        if (n > self.spare) {
            n = self.spare;
        }
        let current = self.len_slot.raw_read();
        self.len_slot.raw_write(current + n);
    }
}

// Design §6.3: the completion/progress values. `count` is what the operation
// reports and the buffer always comes back, so a partial operation never
// discards owned storage.
export struct ReadBuffer<B> {
    count: usize,
    buffer: B,
}

export struct WriteBuffer<B> {
    count: usize,
    buffer: B,
}

export struct ReadBufferError<E, B> {
    error: E,
    count: usize,
    buffer: B,
}

export struct WriteBufferError<E, B> {
    error: E,
    count: usize,
    buffer: B,
}

// §6.3.1: the concrete owning byte buffer. It is `Array<u8>`-backed, so growth
// reuses the §5.5 relocation-safe route through the stored capability, and its
// capacity is *not* zero-filled: `spare_capacity` below is genuinely
// uninitialized until a provider commits it.
export struct IoByteBuffer {
    data: array.Array<u8>,
}

IoByteBuffer implements IoBuffer {
    function len(read self): usize {
        return self.data.len();
    }

    function capacity(read self): usize {
        return self.data.capacity();
    }

    function bytes(read self): Slice<u8> {
        return self.data.slice();
    }
}

IoByteBuffer implements IoBufferMut {
    // The region is [len, capacity) of the backing array: its base is the
    // allocation start advanced by the initialized length, and its commit
    // advances the array's own initialized-length field.
    @trusted_access
    trusted function spare_capacity(write self): IoWriteRegion {
        let len = self.data.length;
        let slot = Ptr<usize>.from_address(address_of(self.data.length));
        let base = Ptr<u8>.from_address(self.data.ptr.address());
        let spare = self.data.capacity - len;
        let offset = try try_cast<i64>(len) else {
            return IoWriteRegion(base, 0, slot);
        };
        return IoWriteRegion(base.raw_offset(offset), spare, slot);
    }
}

extension IoByteBuffer {
    // Associated constructors. `with_capacity` reserves without writing, so the
    // reserved bytes stay uninitialized.
    function new(): IoByteBuffer {
        return IoByteBuffer(array.Array<u8>.new());
    }

    function with_capacity(capacity: usize): Result<IoByteBuffer, allocator.AllocError> {
        // An owned fresh value: returned by move below, so it is not a `write` borrow.
        let buffer = IoByteBuffer(array.Array<u8>.new());
        match (buffer.data.try_reserve(capacity)) {
            Ok(v) => {
                return Ok(buffer);
            },
            Err(e) => {
                return Err(e);
            },
        }
    }
}

// §6.3.1: the owned-buffer completion pack. `write_buf` writes the buffer's
// *initialized* bytes through the shared `Writer` protocol and hands the buffer
// back, so a failed operation never discards owned storage. v1 reports
// `count = 0` on failure because `write_all` reports completion rather than
// progress; a progress-reporting form needs a `Slice` sub-view, which is the
// recorded view-surface gap.
export function write_buf<W: io.Writer<E>, E, B: IoBuffer>(
    write writer: W,
    move buffer: B,
): Result<WriteBuffer<B>, WriteBufferError<io.WriteAllError<E>, B>> {
    let count = buffer.len();
    match (io.write_all<W, E>(write writer, buffer.bytes())) {
        Ok(v) => {
            return Ok(WriteBuffer(count, buffer));
        },
        Err(e) => {
            return Err(WriteBufferError(e, 0, buffer));
        },
    }
}

// §6.3.1: `read_buf`, the read half of the owned-buffer completion pack
// (`write_buf` is the write half). One read fills the buffer's spare capacity
// and the committed length grows by exactly the count the read reported.
//
// The region handoff is `trusted` because the spare bytes are not addressable
// as a `Slice<u8>` until a provider has initialized them (§6.3.1, invariant 38).
// A raw-capable provider (Phase 51's `File`) fills the region from its own source
// and commits the provider-proven count with no zero-fill; this generic fallback
// runs over the borrowed `Reader` protocol, which accepts only initialized
// buffers (§6.3.2), so it initializes the region first and still commits only
// the bytes the read actually reported. A failed read commits nothing and hands
// the buffer back, so freed-storage protection holds on both arms.
export trusted function read_buf<R: io.Reader<E>, E, B: IoBufferMut>(
    write reader: R,
    move buffer: B,
): Result<ReadBuffer<B>, ReadBufferError<E, B>> {
    let slot = buffer.spare_capacity();
    let (raw, spare) = slot.as_raw_parts();
    if (spare == 0) {
        slot.commit(0);
        return Ok(ReadBuffer(0, buffer));
    }
    let write view = from_raw_parts(raw, spare);
    let write i = 0;
    while (i < spare) {
        view[i] = 0;
        i = i + 1;
    }
    match (reader.read_bytes(write view)) {
        Ok(n) => {
            slot.commit(n);
            return Ok(ReadBuffer(n, buffer));
        },
        Err(e) => {
            slot.commit(0);
            return Err(ReadBufferError(e, 0, buffer));
        },
    }
}

// §6.3.1: the positional form. Same handoff as `read_buf`, driven through
// `ReadAt.read_at(offset, …)`, which leaves the logical cursor untouched
// (§6.3.2).
export trusted function read_at_buf<A: io.ReadAt<E>, E, B: IoBufferMut>(
    read source: A,
    offset: u64,
    move buffer: B,
): Result<ReadBuffer<B>, ReadBufferError<E, B>> {
    let slot = buffer.spare_capacity();
    let (raw, spare) = slot.as_raw_parts();
    if (spare == 0) {
        slot.commit(0);
        return Ok(ReadBuffer(0, buffer));
    }
    let write view = from_raw_parts(raw, spare);
    let write i = 0;
    while (i < spare) {
        view[i] = 0;
        i = i + 1;
    }
    match (source.read_at(offset, write view)) {
        Ok(n) => {
            slot.commit(n);
            return Ok(ReadBuffer(n, buffer));
        },
        Err(e) => {
            slot.commit(0);
            return Err(ReadBufferError(e, 0, buffer));
        },
    }
}

// §6.3.1: `write_at_buf`, `write_buf`'s positional counterpart. The buffer's
// initialized bytes go out at the absolute offset through `write_at_all`, and
// the buffer comes back on either arm.
export function write_at_buf<A: io.WriteAt<E>, E, B: IoBuffer>(
    read sink: A,
    offset: u64,
    move buffer: B,
): Result<WriteBuffer<B>, WriteBufferError<io.WriteAtAllError<E>, B>> {
    let count = buffer.len();
    match (io.write_at_all<A, E>(write sink, offset, buffer.bytes())) {
        Ok(v) => {
            return Ok(WriteBuffer(count, buffer));
        },
        Err(e) => {
            return Err(WriteBufferError(e, 0, buffer));
        },
    }
}

// §6.3.1: `copy_to`, the allocating transfer helper; the allocation-free
// primitive is `core.io.copy_into`. Phase 51 owns the provider-native fast path,
// and this generic fallback owns a fixed 8 KiB scratch buffer and drives the
// transfer through `write_all`. `limit` bounds the transfer exactly: a
// `.Limited(n)` transfer stops after `n` bytes and reports the count it moved,
// and a cap beyond the address space can never be reached, so it is equivalent
// to `.Unlimited`. The two provider domains and the scratch's `AllocError` stay
// distinct so a caller composes domains explicitly with `Result.map_error`.
export enum CopyToError<RE, WE> {
    Read(RE),
    Write(io.WriteAllError<WE>),
    Alloc(allocator.AllocError),
}

export function copy_to<R: io.Reader<RE>, W: io.Writer<WE>, RE, WE>(
    write source: R,
    write target: W,
    limit: io.ByteLimit,
): Result<usize, CopyToError<RE, WE>> {
    let write scratch = array.Array<u8>.new();
    match (scratch.try_reserve(8192)) {
        Ok(_) => { },
        Err(e) => {
            return Err(CopyToError.Alloc(e));
        },
    }
    scratch.resize(8192, 0);
    let write capped = false;
    let write cap = 0;
    match (limit) {
        .Limited(n) => {
            match (try_cast<usize>(n)) {
                some(exact) => {
                    cap = exact;
                    capped = true;
                },
                none => { },
            }
        },
        .Unlimited => { },
    }
    let write total = 0;
    while (true) {
        // The writable view lives only for the read call; the read-back uses a fresh
        // read view, so the two spends do not overlap across the loop.
        let write want = scratch.len();
        if (capped) {
            let left = cap - total;
            if (left == 0) {
                return Ok(total);
            }
            if (want > left) {
                want = left;
            }
        }
        match (source.read_bytes(write scratch.slice_mut()[0..want])) {
            Ok(n) => {
                if (n == 0) {
                    return Ok(total);
                }
                match (io.write_all<W, WE>(write target, scratch.slice()[0..n])) {
                    Ok(_) => { },
                    Err(e) => {
                        return Err(CopyToError.Write(e));
                    },
                }
                total = total + n;
            },
            Err(e) => {
                return Err(CopyToError.Read(e));
            },
        }
    }
}


// §6.3.3 (P50-09-R2, the read half of the 51C owned-completion surface): read a
// reader to end into an owned buffer, bounded by `limit`. The `Limited` form refuses
// to grow past its cap rather than truncating silently, and the three failures
// stay distinct variants — the limit, the allocation, and the source's own
// domain — so a caller composes domains explicitly with `Result.map_error`.
export enum ReadToEndError<E> {
    LimitExceeded,
    Alloc(allocator.AllocError),
    Source(E),
}

// Appends the first `n` bytes of `src` to `out` with one reservation and one copy. The
// array's own fields are the storage, so this is `trusted`; `try_reserve` has already
// made room for `n` more elements, and the copy source never overlaps the array's block.
trusted function append_bytes(write out: array.Array<u8>, read src: array.Array<u8>, n: usize): Result<usize, allocator.AllocError> {
    match (out.try_reserve(n)) {
        Ok(_) => { },
        Err(e) => {
            return Err(e);
        },
    }
    let at = try try_cast<i64>(out.length) else {
        allocator.abort_fatal();
        return Ok(0);
    };
    u8.move_range(out.ptr.raw_offset(at).address(), src.ptr.address(), n);
    out.length = out.length + n;
    return Ok(out.length);
}

export function read_to_end<R: io.Reader<E>, E>(
    write reader: R,
    limit: io.ByteLimit,
): Result<array.Array<u8>, ReadToEndError<E>> {
    // A cap that cannot be represented as a length is a refusal too: it is far
    // larger than any real buffer, so it can never be satisfied.
    let write capped = false;
    let write cap: usize = 0;
    match (limit) {
        .Limited(n) => {
            let exact = try try_cast<usize>(n) else {
                return Err(ReadToEndError.LimitExceeded);
            };
            cap = exact;
            capped = true;
        },
        .Unlimited => { },
    }
    let out = array.Array<u8>.new(); // an owned fresh buffer, moved into the result
    // 4 KiB of scratch, zero-filled because a `Reader<E>` accepts only an
    // initialized `write Slice<u8>` (§6.3.2).
    let write scratch = array.Array<u8>.new();
    match (scratch.try_reserve(4096)) {
        Ok(_) => { },
        Err(e) => { return Err(ReadToEndError.Alloc(e)); },
    }
    scratch.resize(4096, 0);
    let write done = false;
    while (!done) {
        // The view is per iteration: its loan on `scratch` ends at the read, so the
        // bulk append below can read the array header without aliasing the view.
        let write view = scratch.slice_mut();
        match (reader.read_bytes(write view)) {
            Ok(n) => {
                if (n == 0) {
                    done = true;
                } else if (capped && out.len() + n > cap) {
                    return Err(ReadToEndError.LimitExceeded);
                } else {
                    // One bulk append per chunk (A50-hosted-io-06): the per-byte `try_push`
                    // it replaces cost a call and a `Result` for every byte read.
                    let appended = append_bytes(write out, scratch, n);
                    match (appended) {
                        Ok(_) => { },
                        Err(e) => {
                            return Err(ReadToEndError.Alloc(e));
                        },
                    }
                }
            },
            Err(e) => {
                return Err(ReadToEndError.Source(e));
            },
        }
    }
    return Ok(out);
}

// §6.3.1: the allocating read side. `read_all` is `read_to_end`'s text sibling:
// it validates the drained bytes as UTF-8 and owns the result as a `String`, so
// an invalid sequence is its own failure instead of a silently accepted string
// (§5.6). `read_to_end`'s three failures are carried through unchanged, so the
// limit, the allocation, and the source's own domain stay distinct.
export enum ReadAllError<E> {
    LimitExceeded,
    Alloc(allocator.AllocError),
    Source(E),
    InvalidUtf8(strings.Utf8Error),
}

export function read_all<R: io.Reader<E>, E>(
    write reader: R,
    limit: io.ByteLimit,
): Result<strings.String, ReadAllError<E>> {
    match (read_to_end<R, E>(write reader, limit)) {
        Ok(words) => {
            let view = words.slice();
            match (strings.StringSlice.from_utf8(view)) {
                Ok(text) => {
                    return Ok(text.to_string());
                },
                Err(e) => {
                    return Err(ReadAllError.InvalidUtf8(e));
                },
            }
        },
        Err(e) => {
            match (e) {
                .LimitExceeded => {
                    return Err(ReadAllError.LimitExceeded);
                },
                .Alloc(a) => {
                    return Err(ReadAllError.Alloc(a));
                },
                .Source(s) => {
                    return Err(ReadAllError.Source(s));
                },
            }
        },
    }
}


// §6.3.1: the buffered adapters. `BufReader<R>` fills an owned buffer from an
// inner reader and serves requests from it; `BufWriter<W>` coalesces small writes
// and pushes them out on `flush`.
//
// Two recorded v1 assumptions. The reader's storage is *zero-filled* at
// construction, because a `Reader<E>` can only accept an initialized
// `write Slice<u8>` and uninitialized capacity is the provider-only
// `IoWriteRegion` (invariant 38). And neither adapter flushes on drop: a
// destructor cannot report a failed write, so the error policy for a drop-flush
// belongs with the Phase 51 lifecycle and callers flush explicitly.
export struct BufReader<R: io.Reader<E>, E> {
    inner: R,
    storage: array.Array<u8>,
    // How many bytes the last refill produced, and the cursor into them.
    filled: usize,
    pos: usize,
}

BufReader<R, E> implements io.Reader<E> {
    function read_bytes(write self, write buffer: Slice<u8>): Result<usize, E> {
        let want = buffer.len();
        if (want == 0) {
            return Ok(0);
        }
        if (self.pos >= self.filled) {
            let write view = self.storage.slice_mut();
            match (self.inner.read_bytes(write view)) {
                Ok(n) => {
                    if (n == 0) {
                        // `0` for a nonempty request is EOF (§6.3.2).
                        return Ok(0);
                    }
                    self.filled = n;
                    self.pos = 0;
                },
                Err(e) => {
                    return Err(e);
                },
            }
        }
        let src = self.storage.slice();
        let write n = 0;
        while (n < want && self.pos < self.filled) {
            buffer[n] = src[self.pos];
            self.pos = self.pos + 1;
            n = n + 1;
        }
        return Ok(n);
    }

    function read_vectored(write self, write buffers: Slice<Slice<u8>>): Result<usize, E> {
        // §6.3.2's default semantics: keep taking buffers until one is short or
        // the list ends.
        let write total = 0;
        for part of buffers {
            match (self.read_bytes(write part)) {
                Ok(n) => {
                    total = total + n;
                    if (n < part.len()) {
                        return Ok(total);
                    }
                },
                Err(e) => {
                    if (total == 0) {
                        return Err(e);
                    }
                    return Ok(total);
                },
            }
        }
        return Ok(total);
    }
}

extension<R: io.Reader<E>, E> BufReader<R, E> {
    function new(move inner: R, capacity: usize): Result<BufReader<R, E>, allocator.AllocError> {
        let storage = array.Array<u8>.new(); // an owned fresh buffer, moved into the result
        match (storage.try_resize(capacity, 0)) {
            Ok(v) => {
                return Ok(BufReader<R, E>(inner, storage, 0, 0));
            },
            Err(e) => {
                return Err(e);
            },
        }
    }
}

export struct BufWriter<W: io.Writer<E>, E> {
    inner: W,
    // Coalesced bytes: only the initialized prefix is ever handed to the inner
    // writer, so this buffer is reserved without zero-filling.
    storage: array.Array<u8>,
    capacity: usize,
}

// The wrapper's domain carries the algorithm-level write failures on top of the
// inner domain, exactly as the design's `ReadToEndError<E>` family does.
BufWriter<W, E> implements io.Writer<io.WriteAllError<E>> {
    function write_bytes(write self, read data: Slice<u8>): Result<usize, io.WriteAllError<E>> {
        let n = data.len();
        if (n == 0) {
            return Ok(0);
        }
        if (n >= self.capacity) {
            // A payload at least as large as the buffer goes straight out.
            match (self.flush()) {
                Ok(v) => {
                },
                Err(e) => {
                    return Err(e);
                },
            }
            match (io.write_all<W, E>(write self.inner, data)) {
                Ok(v) => {
                    return Ok(n);
                },
                Err(e) => {
                    return Err(e);
                },
            }
        }
        if (self.storage.len() + n > self.capacity) {
            match (self.flush()) {
                Ok(v) => {
                },
                Err(e) => {
                    return Err(e);
                },
            }
        }
        for b of data {
            self.storage.push(b);
        }
        return Ok(n);
    }

    function write_vectored(
        write self,
        read buffers: Slice<Slice<u8>>,
    ): Result<usize, io.WriteAllError<E>> {
        let write total = 0;
        for part of buffers {
            let len = part.len();
            match (self.write_bytes(part)) {
                Ok(v) => {
                    total = total + len;
                },
                Err(e) => {
                    if (total == 0) {
                        return Err(e);
                    }
                    return Ok(total);
                },
            }
        }
        return Ok(total);
    }
}

BufWriter<W, E> implements io.Flush<io.WriteAllError<E>> {
    function flush(write self): Result<void, io.WriteAllError<E>> {
        if (self.storage.len() == 0) {
            return Ok(());
        }
        match (io.write_all<W, E>(write self.inner, self.storage.slice())) {
            Ok(v) => {
                self.storage.clear();
                return Ok(());
            },
            Err(e) => {
                return Err(e);
            },
        }
    }
}

extension<W: io.Writer<E>, E> BufWriter<W, E> {
    function new(move inner: W, capacity: usize): Result<BufWriter<W, E>, allocator.AllocError> {
        let storage = array.Array<u8>.new(); // an owned fresh buffer, moved into the result
        match (storage.try_reserve(capacity)) {
            Ok(v) => {
                return Ok(BufWriter<W, E>(inner, storage, capacity));
            },
            Err(e) => {
                return Err(e);
            },
        }
    }
}
";

/// `alloc.encoding` — the owning codec adapters (Phase 50 §6.3.1; §6.3.4 layer
/// placement). The module belongs to `alloc` (50-R1), so a `std` provider and an
/// application share one adapter surface while `core.encoding` stays
/// allocation-free.
///
/// **Owning surface (2026-09-30).** `Decoder<R, C>` and `Encoder<W, C>` own the
/// codec state machine the Phase 51 Design keeps out of application code (§17.4):
/// the decoder owns the *input* side (an owned, zero-filled window refilled from an
/// inner `io.Reader<E>` and compacted on demand, so a step that spans more bytes
/// than the tail holds is served rather than stalled) and the encoder the *output* side (an owned window flushed
/// through an inner `io.Writer<E>`), each driving one `core.encoding` codec and
/// reporting the engine's `DecodeStep`/`EncodeStep`. The transport and the codec
/// share the single error domain `E` the parameterization already carries, so no new
/// error enum is introduced. Still 51C residuals (**P50-09-R2**/**P51-11-R1..R3**):
/// the built-in `.decode(.codec)`/`.encode(.codec)` fluent spelling that names the
/// shipped codec inventory (`Utf8Decoder`/`Utf8Encoder`), the `read_line`/`read_all`
/// text surface, the lending-buffer reuse, and further codecs (base64, locale).
pub const ALLOC_ENCODING: &str = concat!("\
import alloc.array;
import alloc.allocator;
import alloc.string as strings;
import core.encoding;
import core.io;
import core.io.Reader;
import core.io.WriteAllError;
import core.io.Writer;
import core.result;
import core.encoding.Bytes;
import core.encoding.DecodeError;
import core.encoding.EncodeError;
import core.encoding.Utf8Text;

// §6.3.1: the owning codec adapters. The Design keeps application code out of the
// codec state machine — `Decoder`/`Encoder` own the step loop and any required
// buffering (Phase 51 Design §17.4) — so each adapter here drives one
// `core.encoding` codec from behind an owned window: the decoder owns the *input*
// side, the encoder the *output* side.
//
// The transport error and the codec error share the one domain `E`, exactly as
// `Decoder<R: io.Reader<E>, C: DecodeCodec<E, D>>` is parameterized, so the
// adapter introduces no error enum of its own.
export struct Decoder<R: io.Reader<E>, C: encoding.DecodeCodec<E, D>, E, D> {
    inner: R,
    codec: C,
    // The owned input window. Zero-filled, because a `Reader<E>` accepts only an
    // initialized `write Slice<u8>` (§6.3.2, the v1 zero-fill assumption).
    storage: array.Array<u8>,
    filled: usize,
    pos: usize,
    eof: bool,
}

export extension<R: io.Reader<E>, C: encoding.DecodeCodec<E, D>, E, D> DecoderMethods for Decoder<R, C, E, D> {
    function new(move inner: R, move codec: C, capacity: usize): Result<Decoder<R, C, E, D>, allocator.AllocError> {
        let storage = array.Array<u8>.new(); // an owned fresh buffer, moved into the result
        match (storage.try_resize(capacity, 0)) {
            Ok(_) => {
                return Ok(Decoder<R, C, E, D>(inner, codec, storage, 0, 0, false));
            },
            Err(e) => {
                return Err(e);
            },
        }
    }

    // Drive the codec over the buffered input into the caller's output region,
    // refilling from the inner reader while the window drains. A zero-length
    // refill for a nonempty request is EOF (§6.3.2), which is what makes the
    // codec's last call carry `final = true`; the report is the engine's
    // `DecodeStep`, so the caller decides whether a non-`Finished` status is an
    // error for its case (the `core.encoding.decode_into` contract).
    function decode(write self, write output: Slice<u8>): Result<encoding.DecodeStep, E> {
        let write consumed = 0;
        let write at_out = 0;
        // Set when the codec asked for input the window could not supply, so the
        // next pass makes room and reads more instead of re-offering the same bytes.
        let write more = false;
        while (true) {
            if (!self.eof && (more || self.pos >= self.filled)) {
                more = false;
                match (self.refill()) {
                    Ok(_) => { },
                    Err(e) => {
                        return Err(e);
                    },
                }
            }
            // `final` is the *stream's* end (a zero-length read), not merely an empty
            // window: the buffered tail is then the stream's tail, so a codec can drain it
            // and still report an unterminated final sequence in its own domain.
            let final = self.eof;
            // Only the *valid* prefix is the codec's input window: beyond `filled`
            // the zero-filled capacity is not part of the stream.
            let input = self.storage.slice()[0..self.filled].tail(self.pos);
            let write out_view = output.tail(at_out);
            match (self.codec.decode(input, write out_view, final)) {
                Ok(step) => {
                    self.pos = self.pos + step.consumed;
                    consumed = consumed + step.consumed;
                    at_out = at_out + step.produced;
                    if (step.consumed == 0 && step.produced == 0) {
                        // No progress. A codec that wants more input than the window
                        // holds gets room made for it; any other status is the report.
                        // The status is *matched*, never compared: a fieldless enum has
                        // no `==` (the checker accepts one and codegen emits invalid IR
                        // — recorded as a compiler gap, owner Phase 24/46).
                        let write stalled = true;
                        match (step.status) {
                            .NeedInput => {
                                if (!self.eof && (self.pos > 0 || self.filled < self.storage.len())) {
                                    more = true;
                                    stalled = false;
                                }
                            },
                            .Finished => { },
                            .Continue => { },
                            .NeedOutput => { },
                        }
                        if (stalled) {
                            return Ok(encoding.DecodeStep(consumed, at_out, step.status));
                        }
                    } else {
                        match (step.status) {
                            .Finished => {
                                return Ok(encoding.DecodeStep(consumed, at_out, encoding.DecodeStatus.Finished));
                            },
                            .Continue => { },
                            .NeedInput => {
                                if (final) {
                                    return Ok(encoding.DecodeStep(consumed, at_out, encoding.DecodeStatus.NeedInput));
                                }
                            },
                            .NeedOutput => { },
                        }
                        if (at_out >= output.len()) {
                            return Ok(encoding.DecodeStep(consumed, at_out, step.status));
                        }
                    }
                },
                Err(e) => {
                    return Err(e);
                },
            }
        }
    }

    // Compact the unread bytes to the window start and read more into the spare
    // tail, so a step that spans more bytes than remain is still served. A
    // zero-length read for a nonempty request is EOF (§6.3.2); a window already
    // full of unconsumed bytes reads nothing and sets no flag.
    function refill(write self): Result<void, E> {
        if (self.pos > 0) {
            let write view = self.storage.slice_mut();
            let write i = 0;
            while (self.pos + i < self.filled) {
                let b = view[self.pos + i];
                view[i] = b;
                i = i + 1;
            }
            self.filled = i;
            self.pos = 0;
        }
        if (self.filled >= self.storage.len()) {
            return Ok(());
        }
        let write room = self.storage.slice_mut().tail(self.filled);
        match (self.inner.read_bytes(write room)) {
            Ok(n) => {
                if (n == 0) {
                    self.eof = true;
                } else {
                    self.filled = self.filled + n;
                }
                return Ok(());
            },
            Err(e) => {
                return Err(e);
            },
        }
    }
    // §8.4: the owned text surface. `read_all` decodes the whole stream into an
    // owned `String`; `read_line` stops after the newline that ends the first line
    // (`none` at end of input). Both decode *one byte at a time*, so the codec can
    // never produce more than the caller consumes and a line needs no pushback
    // buffer; one codec call per output byte is the v1 ceiling (51C's lending
    // surface would hand the buffered bytes out instead).
    function read_all(write self, limit: io.ByteLimit): Result<strings.String, DecodeTextError<E>> {
        match (self.read_decoded(limit, false)) {
            Ok(bytes) => {
                return own_text<E>(bytes);
            },
            Err(e) => {
                return Err(e);
            },
        }
    }

    function read_line(write self, limit: io.ByteLimit): Result<strings.String?, DecodeTextError<E>> {
        match (self.read_decoded(limit, true)) {
            Ok(bytes) => {
                if (bytes.len() == 0) {
                    return Ok(none);
                }
                // The payload is taken by `try … else (let e)` (Phase 03 §5.4): it is moved out of
                // the temporary and owned here. A `match` binding would be a borrow, and it cannot
                // be moved into the optional (E2510).
                let text = try own_text<E>(bytes) else (let e) {
                    return Err(e);
                };
                // `Ok` does not coerce its payload to `T?`, so the optional is built through a
                // typed local.
                let found: strings.String? = text;
                return Ok(found);
            },
            Err(e) => {
                return Err(e);
            },
        }
    }

    // Decode into an owned byte buffer until the codec finishes, the `limit` is
    // reached, or (with `stop_at_newline`) a newline has been produced. The
    // region is one byte, so `decode` returns at most one decoded byte per call.
    function read_decoded(write self, limit: io.ByteLimit, stop_at_newline: bool): Result<array.Array<u8>, DecodeTextError<E>> {
        let write capped = false;
        let write cap: usize = 0;
        match (limit) {
            .Limited(n) => {
                // A cap that cannot be represented as a length can never be met.
                let exact = try try_cast<usize>(n) else {
                    return Err(DecodeTextError.LimitExceeded);
                };
                cap = exact;
                capped = true;
            },
            .Unlimited => { },
        }
        let out = array.Array<u8>.new(); // an owned fresh buffer, moved into the result
        let one_owner = [0]; let write one: Slice<u8> = one_owner;
        let write done = false;
        while (!done) {
            match (self.decode(write one)) {
                Ok(step) => {
                    if (step.produced > 0) {
                        if (capped && out.len() >= cap) {
                            return Err(DecodeTextError.LimitExceeded);
                        }
                        let b = one[0];
                        let pushed = try out.try_push(b) else (let e) {
                            return Err(DecodeTextError.Alloc(e));
                        };
                        if (stop_at_newline && b == 10) {
                            done = true;
                        }
                    }
                    if (!done) {
                        match (step.status) {
                            .Finished => {
                                done = true;
                            },
                            .Continue => { },
                            .NeedInput => {
                                // The adapter reports `NeedInput` only when no
                                // further progress is possible.
                                if (step.consumed == 0 && step.produced == 0) {
                                    done = true;
                                }
                            },
                            .NeedOutput => {
                                if (step.produced == 0) {
                                    // The codec will not produce into one byte, and
                                    // this surface cannot grow the region.
                                    return Err(DecodeTextError.OutputTooSmall);
                                }
                            },
                        }
                    }
                },
                Err(e) => {
                    return Err(DecodeTextError.Source(e));
                },
            }
        }
        return Ok(out);
    }
}

export struct Encoder<W: io.Writer<E>, C: encoding.EncodeCodec<E, D>, E, D> {
    inner: W,
    codec: C,
    // The owned output window, zero-filled for the same reason as the decoder's.
    storage: array.Array<u8>,
}

export extension<W: io.Writer<E>, C: encoding.EncodeCodec<E, D>, E, D> EncoderMethods for Encoder<W, C, E, D> {
    function new(move inner: W, move codec: C, capacity: usize): Result<Encoder<W, C, E, D>, allocator.AllocError> {
        let storage = array.Array<u8>.new(); // an owned fresh buffer, moved into the result
        match (storage.try_resize(capacity, 0)) {
            Ok(_) => {
                return Ok(Encoder<W, C, E, D>(inner, codec, storage));
            },
            Err(e) => {
                return Err(e);
            },
        }
    }

    // Drive the codec over `input`, flushing each produced chunk through the inner
    // writer. `final` closes the encoding (Design §8.5): the codec's final call
    // produces any trailing state and a failed flush is reported here, so an
    // encoder is never silently unfinalized.
    function encode(write self, read input: Slice<u8>, final: bool): Result<encoding.EncodeStep, io.WriteAllError<E>> {
        let write at_in = 0;
        let write at_out = 0;
        while (true) {
            let in_view = input.tail(at_in);
            let write out_view = self.storage.slice_mut();
            match (self.codec.encode(in_view, write out_view, final)) {
                Ok(step) => {
                    at_in = at_in + step.consumed;
                    at_out = at_out + step.produced;
                    if (step.produced > 0) {
                        let produced = self.storage.slice()[0..step.produced];
                        match (io.write_all<W, E>(write self.inner, produced)) {
                            Ok(_) => { },
                            Err(e) => {
                                return Err(e);
                            },
                        }
                    }
                    if (step.consumed == 0 && step.produced == 0) {
                        return Ok(encoding.EncodeStep(at_in, at_out, step.status));
                    }
                    match (step.status) {
                        .Finished => {
                            return Ok(encoding.EncodeStep(at_in, at_out, encoding.EncodeStatus.Finished));
                        },
                        .Continue => { },
                        .NeedInput => {
                            if (at_in >= input.len()) {
                                return Ok(encoding.EncodeStep(at_in, at_out, encoding.EncodeStatus.NeedInput));
                            }
                        },
                        .NeedOutput => { },
                    }
                },
                Err(e) => {
                    return Err(io.WriteAllError.Source(e));
                },
            }
        }
    }

    // §8.5: finalize. An empty input with `final = true` writes the codec's
    // trailing encoding state and reports a failed flush.
    function finish(write self): Result<encoding.EncodeStep, io.WriteAllError<E>> {
        let empty = self.storage.slice().tail(self.storage.len());
        return self.encode(empty, true);
    }
}

// §6.3.3: the built-in text codec pair. `Utf8Decoder` accepts the `Bytes` domain
// and yields `Utf8Text` — the marker is the *contract* that the bytes are valid
// UTF-8 — rejecting a malformed sequence as `InvalidInput` and an unterminated
// final one as `IncompleteInput`. It needs the whole 1-4 byte sequence in the
// window and asks for more while it is short, which the adapter serves by
// compacting and refilling. `Utf8Encoder` is the byte-identical counterpart on the
// same contract: the marker records which side owns validation, so the encoder
// copies and the decoder validates.
export struct Utf8Decoder {
    pad: usize,
}

// The byte length of the UTF-8 sequence a lead byte starts, or `0` when it cannot
// start one (a continuation byte, an overlong lead, or above U+10FFFF).
function utf8_len(b: u8): usize {
    if (b < 128) {
        return 1;
    }
    if (b < 194) {
        return 0;
    }
    if (b < 224) {
        return 2;
    }
    if (b < 240) {
        return 3;
    }
    if (b < 245) {
        return 4;
    }
    return 0;
}

// Whether the `n`-byte sequence at the front of `input` is well formed: every
// continuation byte in range, no overlong form, no surrogate, nothing above
// U+10FFFF (§5.6's rules, one sequence at a time). `input.len() >= n` is the
// caller's obligation.
function utf8_ok(read input: Slice<u8>, n: usize): bool {
    let b0 = input[0];
    if (n == 1) {
        return true;
    }
    let b1 = input[1];
    if (b1 < 128 || b1 > 191) {
        return false;
    }
    if (n == 2) {
        return true;
    }
    if (b0 == 224 && b1 < 160) {
        return false;
    }
    if (b0 == 237 && b1 > 159) {
        return false;
    }
    let b2 = input[2];
    if (b2 < 128 || b2 > 191) {
        return false;
    }
    if (n == 3) {
        return true;
    }
    if (b0 == 240 && b1 < 144) {
        return false;
    }
    if (b0 == 244 && b1 > 143) {
        return false;
    }
    let b3 = input[3];
    if (b3 < 128 || b3 > 191) {
        return false;
    }
    return true;
}

Utf8Decoder implements encoding.DecodeCodec<encoding.DecodeError, encoding.Utf8Text> {
    function decode(write self, read input: Slice<u8>, write output: Slice<u8>, final: bool): Result<encoding.DecodeStep, encoding.DecodeError> {
        if (input.len() == 0) {
            if (final) {
                return Ok(encoding.DecodeStep(0, 0, encoding.DecodeStatus.Finished));
            }
            return Ok(encoding.DecodeStep(0, 0, encoding.DecodeStatus.NeedInput));
        }
        let n = utf8_len(input[0]);
        if (n == 0) {
            return Err(encoding.DecodeError.InvalidInput);
        }
        if (input.len() < n) {
            if (final) {
                return Err(encoding.DecodeError.IncompleteInput);
            }
            return Ok(encoding.DecodeStep(0, 0, encoding.DecodeStatus.NeedInput));
        }
        if (!utf8_ok(input, n)) {
            return Err(encoding.DecodeError.InvalidInput);
        }
        if (output.len() < n) {
            return Ok(encoding.DecodeStep(0, 0, encoding.DecodeStatus.NeedOutput));
        }
        let write i = 0;
        while (i < n) {
            output[i] = input[i];
            i = i + 1;
        }
        return Ok(encoding.DecodeStep(n, n, encoding.DecodeStatus.Continue));
    }
}

export struct Utf8Encoder {
    pad: usize,
}

Utf8Encoder implements encoding.EncodeCodec<encoding.EncodeError, encoding.Utf8Text> {
    function encode(write self, read input: Slice<u8>, write output: Slice<u8>, final: bool): Result<encoding.EncodeStep, encoding.EncodeError> {
        if (input.len() == 0) {
            if (final) {
                return Ok(encoding.EncodeStep(0, 0, encoding.EncodeStatus.Finished));
            }
            return Ok(encoding.EncodeStep(0, 0, encoding.EncodeStatus.NeedInput));
        }
        if (output.len() == 0) {
            return Ok(encoding.EncodeStep(0, 0, encoding.EncodeStatus.NeedOutput));
        }
        output[0] = input[0];
        return Ok(encoding.EncodeStep(1, 1, encoding.EncodeStatus.Continue));
    }
}

// §8.4: the owned text surface's failures, the decoder-side analogue of
// `alloc.io`'s `ReadAllError<E>`: the cap, a codec that needs more than one output
// byte, the allocation, the transport/codec domain, and the UTF-8 validation stay
// distinct, so a caller composes domains explicitly (§6.3.3).
export enum DecodeTextError<E> {
    LimitExceeded,
    OutputTooSmall,
    Alloc(allocator.AllocError),
    Source(E),
    InvalidUtf8(strings.Utf8Error),
}

// Validate the decoded bytes as UTF-8 and own them. The infallible `to_string`
// binds `DefaultAllocator` and aborts on allocation failure (§5.1), so this path's
// `Alloc` arm carries only the buffer pushes; the fallible conversion is a
// recorded 51C refinement.
function own_text<E>(read bytes: array.Array<u8>): Result<strings.String, DecodeTextError<E>> {
    let view = bytes.slice();
    match (strings.StringSlice.from_utf8(view)) {
        Ok(text) => {
            return Ok(text.to_string());
        },
        Err(e) => {
            return Err(DecodeTextError.InvalidUtf8(e));
        },
    }
}

// §8.2 (Phase 51 51C): the built-in base64 codec pair, the first entry of the codec
// inventory. The decoder is incremental — it holds the quantum in flight, so a chunk
// boundary may fall inside one — and strict: a byte outside the standard alphabet, a
// `=` before the final quantum, a single trailing character, a padded quantum that is
// not the end of the stream, and non-zero trailing bits are all `InvalidInput`, while a
// stream that ends mid-quantum is `IncompleteInput`. The encoder holds up to two
// leftover bytes and emits the padded tail from `final`, which is the §8.5
// finalization obligation `Encoder.finish` exists to carry.
//
// Recorded policies (the Design fixes the contract, not the strictness): the standard
// alphabet only (no URL-safe variant), whitespace is *not* skipped, and decoding is
// canonical (a non-zero trailing bit is rejected rather than ignored).
export struct Base64Decoder {
    a: u8,
    b: u8,
    c: u8,
    d: u8,
    // How many of the four values are held, how many of them are padding, and
    // whether the padded quantum has closed the stream.
    have: usize,
    pad: usize,
    tail: bool,
}

// The 6-bit value of a standard-alphabet byte, or `255` when the byte is not one.
function b64_value(read ch: u8): u8 {
    if (ch >= 65 && ch <= 90) {
        return ch - 65;
    }
    if (ch >= 97 && ch <= 122) {
        return ch - 97 + 26;
    }
    if (ch >= 48 && ch <= 57) {
        return ch - 48 + 52;
    }
    if (ch == 43) {
        return 62;
    }
    if (ch == 47) {
        return 63;
    }
    return 255;
}

// The alphabet byte of a 6-bit value (`0..63`).
function b64_char(read v: u8): u8 {
    if (v < 26) {
        return v + 65;
    }
    if (v < 52) {
        return v - 26 + 97;
    }
    if (v < 62) {
        return v - 52 + 48;
    }
    if (v == 62) {
        return 43;
    }
    return 47;
}

Base64Decoder implements encoding.DecodeCodec<encoding.DecodeError, encoding.Bytes> {
    function decode(write self, read input: Slice<u8>, write output: Slice<u8>, final: bool): Result<encoding.DecodeStep, encoding.DecodeError> {
        let write at_in = 0;
        let write at_out = 0;
        while (true) {
            // Fill the quantum, taking `=` as padding. A stream that is already
            // closed admits nothing further.
            while (at_in < input.len() && self.have < 4) {
                if (self.tail) {
                    return Err(encoding.DecodeError.InvalidInput);
                }
                let ch = input[at_in];
                let write v: u8 = 0;
                if (ch == 61) {
                    // `=` may only pad a quantum of two or three values.
                    if (self.have < 2) {
                        return Err(encoding.DecodeError.InvalidInput);
                    }
                    self.pad = self.pad + 1;
                    if (self.pad > 2) {
                        return Err(encoding.DecodeError.InvalidInput);
                    }
                } else {
                    v = b64_value(ch);
                    if (v == 255) {
                        return Err(encoding.DecodeError.InvalidInput);
                    }
                    if (self.pad > 0) {
                        // A value after padding is not a valid tail.
                        return Err(encoding.DecodeError.InvalidInput);
                    }
                }
                match (self.have) {
                    0 => {
                        self.a = v;
                    },
                    1 => {
                        self.b = v;
                    },
                    2 => {
                        self.c = v;
                    },
                    _ => {
                        self.d = v;
                    },
                }
                self.have = self.have + 1;
                at_in = at_in + 1;
            }
            // A complete quantum decodes to one, two or three bytes.
            if (self.have == 4) {
                let n = 3 - self.pad;
                if (at_out + n > output.len()) {
                    return Ok(encoding.DecodeStep(at_in, at_out, encoding.DecodeStatus.NeedOutput));
                }
                if (self.pad == 2 && self.b & 15 != 0) {
                    return Err(encoding.DecodeError.InvalidInput);
                }
                if (self.pad == 1 && self.c & 3 != 0) {
                    return Err(encoding.DecodeError.InvalidInput);
                }
                output[at_out] = (self.a << 2) | (self.b >> 4);
                at_out = at_out + 1;
                if (n > 1) {
                    output[at_out] = ((self.b & 15) << 4) | (self.c >> 2);
                    at_out = at_out + 1;
                }
                if (n > 2) {
                    output[at_out] = ((self.c & 3) << 6) | self.d;
                    at_out = at_out + 1;
                }
                self.have = 0;
                if (self.pad > 0) {
                    self.tail = true;
                }
            }
            // Nothing more to take and nothing held: the stream is done or waiting.
            if (at_in >= input.len() && self.have == 0) {
                if (self.have == 0 && final) {
                    return Ok(encoding.DecodeStep(at_in, at_out, encoding.DecodeStatus.Finished));
                }
                return Ok(encoding.DecodeStep(at_in, at_out, encoding.DecodeStatus.NeedInput));
            }
            if (at_in >= input.len() && self.have > 0 && final) {
                // A quantum the stream ended inside.
                return Err(encoding.DecodeError.IncompleteInput);
            }
            if (at_in >= input.len() && self.have > 0) {
                return Ok(encoding.DecodeStep(at_in, at_out, encoding.DecodeStatus.NeedInput));
            }
            if (at_out >= output.len()) {
                return Ok(encoding.DecodeStep(at_in, at_out, encoding.DecodeStatus.NeedOutput));
            }
        }
    }
}

export struct Base64Encoder {
    p0: u8,
    p1: u8,
    p2: u8,
    have: usize,
}

Base64Encoder implements encoding.EncodeCodec<encoding.EncodeError, encoding.Bytes> {
    function encode(write self, read input: Slice<u8>, write output: Slice<u8>, final: bool): Result<encoding.EncodeStep, encoding.EncodeError> {
        let write at_in = 0;
        let write at_out = 0;
        while (true) {
            while (at_in < input.len() && self.have < 3) {
                match (self.have) {
                    0 => {
                        self.p0 = input[at_in];
                    },
                    1 => {
                        self.p1 = input[at_in];
                    },
                    _ => {
                        self.p2 = input[at_in];
                    },
                }
                self.have = self.have + 1;
                at_in = at_in + 1;
            }
            if (self.have == 3 || (final && self.have > 0)) {
                if (at_out + 4 > output.len()) {
                    return Ok(encoding.EncodeStep(at_in, at_out, encoding.EncodeStatus.NeedOutput));
                }
                let b1 = self.p1;
                let b2 = self.p2;
                output[at_out] = b64_char(self.p0 >> 2);
                if (self.have == 1) {
                    output[at_out + 1] = b64_char((self.p0 & 3) << 4);
                    output[at_out + 2] = 61;
                    output[at_out + 3] = 61;
                } else {
                    output[at_out + 1] = b64_char(((self.p0 & 3) << 4) | (b1 >> 4));
                    if (self.have == 2) {
                        output[at_out + 2] = b64_char((b1 & 15) << 2);
                        output[at_out + 3] = 61;
                    } else {
                        output[at_out + 2] = b64_char(((b1 & 15) << 2) | (b2 >> 6));
                        output[at_out + 3] = b64_char(b2 & 63);
                    }
                }
                at_out = at_out + 4;
                self.have = 0;
                if (final && at_in >= input.len()) {
                    return Ok(encoding.EncodeStep(at_in, at_out, encoding.EncodeStatus.Finished));
                }
            }
            if (at_in >= input.len() && self.have == 0) {
                if (final) {
                    return Ok(encoding.EncodeStep(at_in, at_out, encoding.EncodeStatus.Finished));
                }
                return Ok(encoding.EncodeStep(at_in, at_out, encoding.EncodeStatus.NeedInput));
            }
            if (at_in >= input.len() && self.have > 0) {
                return Ok(encoding.EncodeStep(at_in, at_out, encoding.EncodeStatus.NeedInput));
            }
            if (at_out >= output.len()) {
                return Ok(encoding.EncodeStep(at_in, at_out, encoding.EncodeStatus.NeedOutput));
            }
        }
    }
}
// §8.2 (Phase 51 51C): the hex inventory entry — lowercase hexadecimal, two
// characters per byte, and byte-clean throughout: no value ever leaves u8, so it
// needs none of the integer width conversions the language does not have yet (7.2).
// Decoding is strict (an odd character count at the end is IncompleteInput, and any
// character outside the alphabet is InvalidInput); encoding emits lowercase.
export struct HexDecoder {
    // A held high nibble awaiting its low one.
    high: u8,
    have: bool,
}

// The value of a hexadecimal digit, or 255 when the character is not one.
function hex_value(read ch: u8): u8 {
    if (ch >= 48 && ch <= 57) {
        return ch - 48;
    }
    if (ch >= 97 && ch <= 102) {
        return ch - 97 + 10;
    }
    if (ch >= 65 && ch <= 70) {
        return ch - 65 + 10;
    }
    return 255;
}

// The lowercase digit of a nibble (0..15).
function hex_char(read v: u8): u8 {
    if (v < 10) {
        return v + 48;
    }
    return v - 10 + 97;
}

HexDecoder implements encoding.DecodeCodec<encoding.DecodeError, encoding.Bytes> {
    function decode(write self, read input: Slice<u8>, write output: Slice<u8>, final: bool): Result<encoding.DecodeStep, encoding.DecodeError> {
        let write at_in = 0;
        let write at_out = 0;
        while (true) {
            if (at_in >= input.len()) {
                if (self.have) {
                    if (final) {
                        return Err(encoding.DecodeError.IncompleteInput);
                    }
                    return Ok(encoding.DecodeStep(at_in, at_out, encoding.DecodeStatus.NeedInput));
                }
                if (final) {
                    return Ok(encoding.DecodeStep(at_in, at_out, encoding.DecodeStatus.Finished));
                }
                return Ok(encoding.DecodeStep(at_in, at_out, encoding.DecodeStatus.NeedInput));
            }
            if (at_out >= output.len()) {
                return Ok(encoding.DecodeStep(at_in, at_out, encoding.DecodeStatus.NeedOutput));
            }
            let v = hex_value(input[at_in]);
            if (v == 255) {
                return Err(encoding.DecodeError.InvalidInput);
            }
            at_in = at_in + 1;
            if (!self.have) {
                self.high = v;
                self.have = true;
            } else {
                output[at_out] = (self.high << 4) | v;
                at_out = at_out + 1;
                self.have = false;
            }
        }
    }
}

// The hex encoder: one byte in, two lowercase characters out. It holds nothing, so a
// step consumes as much input as the output region has room for.
export struct HexEncoder {
    pad: usize,
}

HexEncoder implements encoding.EncodeCodec<encoding.EncodeError, encoding.Bytes> {
    function encode(write self, read input: Slice<u8>, write output: Slice<u8>, final: bool): Result<encoding.EncodeStep, encoding.EncodeError> {
        let write at_in = 0;
        let write at_out = 0;
        while (at_in < input.len()) {
            if (at_out + 2 > output.len()) {
                return Ok(encoding.EncodeStep(at_in, at_out, encoding.EncodeStatus.NeedOutput));
            }
            let b = input[at_in];
            at_in = at_in + 1;
            output[at_out] = hex_char(b >> 4);
            output[at_out + 1] = hex_char(b & 15);
            at_out = at_out + 2;
        }
        if (final) {
            return Ok(encoding.EncodeStep(at_in, at_out, encoding.EncodeStatus.Finished));
        }
        return Ok(encoding.EncodeStep(at_in, at_out, encoding.EncodeStatus.NeedInput));
    }
}


// §8.2 (Phase 51 51C): the UTF-16LE inventory entry, and the first whose unit is
// wider than a byte — it is the entry the Phase 52 52B widening slice unblocked
// (§7.2): a `u8` widens to `u16` exactly, so the two bytes a stream supplies can be
// assembled into the 16-bit unit the surrogate tests need. Decoding validates the
// unit structure (a lead surrogate must be followed by a trail one; an unpaired or
// out-of-order surrogate is InvalidInput) and emits UTF-8; encoding is the
// direction back over the `Utf8Text` marker, whose validity contract the `utf8`
// entry records (the encoder converts, the decoder validates).
//
// Recorded policies: little-endian only, and no BOM handling — a leading U+FEFF is
// a code point like any other, so it decodes and re-encodes as one. An odd trailing
// byte, or a pair the stream ends inside, is IncompleteInput. Both directions are
// incremental: each holds the unit (or the partial UTF-8 sequence) in flight, so a
// chunk boundary may fall inside one, as the base64 entry records.
//
// The bytes written are computed from the unit's own two bytes rather than from the
// wide value: a *narrowing* conversion (`u16 -> u8`) is 52B-R2's and does not exist
// yet, so the bit arithmetic below keeps every intermediate inside `u8` instead.
export struct Utf16LeDecoder {
    // A held low byte whose high byte has not arrived.
    low: u8,
    have_low: bool,
    // The unit in flight, and its trail while a surrogate pair is being emitted.
    u1_lo: u8,
    u1_hi: u8,
    have_u1: bool,
    u2_lo: u8,
    u2_hi: u8,
    have_u2: bool,
}

// A little-endian code unit from its two bytes. A `u8` widens to `u16` exactly
// (52B), so both `none` arms are unreachable.
function utf16_unit(read lo: u8, read hi: u8): u16 {
    let write low: u16 = 0;
    match (try_cast<u16>(lo)) {
        some(v) => {
            low = v;
        },
        none => {
            low = 0;
        },
    }
    let write high: u16 = 0;
    match (try_cast<u16>(hi)) {
        some(v) => {
            high = v;
        },
        none => {
            high = 0;
        },
    }
    return low | (high << 8);
}

// Whether the bytes are a lead surrogate (0xD800..0xDBFF).
function utf16_lead(read lo: u8, read hi: u8): bool {
    let unit = utf16_unit(lo, hi);
    return unit >= 55296 && unit <= 56319;
}

// Whether the bytes are a trail surrogate (0xDC00..0xDFFF).
function utf16_trail(read lo: u8, read hi: u8): bool {
    let unit = utf16_unit(lo, hi);
    return unit >= 56320 && unit <= 57343;
}

// The UTF-8 byte length of a code unit below the surrogate range (1, 2 or 3).
function utf8_of_unit(read lo: u8, read hi: u8): usize {
    let unit = utf16_unit(lo, hi);
    if (unit < 128) {
        return 1;
    }
    if (unit < 2048) {
        return 2;
    }
    return 3;
}

// Writes a below-surrogate unit as UTF-8, from the unit's own bytes: `hi` is the
// high byte and `lo` the low one, so every shift stays inside `u8`.
function utf8_write_unit(write output: Slice<u8>, read at: usize, read lo: u8, read hi: u8, read n: usize): void {
    if (n == 1) {
        output[at] = lo;
        return;
    }
    if (n == 2) {
        output[at] = 192 | ((hi << 2) | (lo >> 6));
        output[at + 1] = 128 | (lo & 63);
        return;
    }
    output[at] = 224 | (hi >> 4);
    output[at + 1] = 128 | (((hi & 15) << 2) | (lo >> 6));
    output[at + 2] = 128 | (lo & 63);
}

// Writes a surrogate pair as UTF-8. The code point is
// `0x10000 + ((lead - 0xD800) << 10) + (trail - 0xDC00)`; the terms below are that
// value taken apart into the bytes of the two units, where the carry out of bit 16
// (the `+ 0x10000`) is the `+ 1` on the two high terms.
function utf8_write_pair(write output: Slice<u8>, read at: usize, read h_lo: u8, read h_hi: u8, read t_lo: u8, read t_hi: u8): void {
    let lead = ((h_hi - 216) << 2) | (h_lo >> 6);
    output[at] = 240 | ((lead + 1) >> 2);
    output[at + 1] = 128 | (((h_lo >> 2) & 15) | (((lead + 1) & 3) << 4));
    let tail = ((t_hi - 220) << 2) | (t_lo >> 6);
    output[at + 2] = 128 | (((h_lo & 3) << 4) | tail);
    output[at + 3] = 128 | (t_lo & 63);
}

Utf16LeDecoder implements encoding.DecodeCodec<encoding.DecodeError, encoding.Utf8Text> {
    function decode(write self, read input: Slice<u8>, write output: Slice<u8>, final: bool): Result<encoding.DecodeStep, encoding.DecodeError> {
        let write at_in = 0;
        let write at_out = 0;
        while (true) {
            // A whole non-surrogate unit is a code point of its own.
            if (self.have_u1 && !self.have_u2 && !utf16_lead(self.u1_lo, self.u1_hi)) {
                let n = utf8_of_unit(self.u1_lo, self.u1_hi);
                if (at_out + n > output.len()) {
                    return Ok(encoding.DecodeStep(at_in, at_out, encoding.DecodeStatus.NeedOutput));
                }
                utf8_write_unit(write output, at_out, self.u1_lo, self.u1_hi, n);
                at_out = at_out + n;
                self.have_u1 = false;
                continue;
            }
            // A lead and its trail are one code point.
            if (self.have_u2) {
                if (at_out + 4 > output.len()) {
                    return Ok(encoding.DecodeStep(at_in, at_out, encoding.DecodeStatus.NeedOutput));
                }
                utf8_write_pair(write output, at_out, self.u1_lo, self.u1_hi, self.u2_lo, self.u2_hi);
                at_out = at_out + 4;
                self.have_u1 = false;
                self.have_u2 = false;
                continue;
            }
            // Take one more unit: two bytes, or a held byte plus one.
            let write lo: u8 = 0;
            let write hi: u8 = 0;
            let write have_unit = false;
            if (self.have_low && at_in < input.len()) {
                lo = self.low;
                hi = input[at_in];
                at_in = at_in + 1;
                self.have_low = false;
                have_unit = true;
            } else if (!self.have_low && at_in + 1 < input.len()) {
                lo = input[at_in];
                hi = input[at_in + 1];
                at_in = at_in + 2;
                have_unit = true;
            } else if (!self.have_low && at_in < input.len()) {
                self.low = input[at_in];
                self.have_low = true;
                at_in = at_in + 1;
            }
            if (!have_unit) {
                // Nothing to combine: an unfinished unit or pair is an unfinished
                // stream, never a code point.
                if (self.have_u1 || self.have_low) {
                    if (final) {
                        return Err(encoding.DecodeError.IncompleteInput);
                    }
                    return Ok(encoding.DecodeStep(at_in, at_out, encoding.DecodeStatus.NeedInput));
                }
                if (final) {
                    return Ok(encoding.DecodeStep(at_in, at_out, encoding.DecodeStatus.Finished));
                }
                return Ok(encoding.DecodeStep(at_in, at_out, encoding.DecodeStatus.NeedInput));
            }
            if (self.have_u1) {
                // The held lead surrogate needs a trail unit.
                if (!utf16_trail(lo, hi)) {
                    return Err(encoding.DecodeError.InvalidInput);
                }
                self.u2_lo = lo;
                self.u2_hi = hi;
                self.have_u2 = true;
                continue;
            }
            if (utf16_trail(lo, hi)) {
                // A trail unit with no lead is not a code point.
                return Err(encoding.DecodeError.InvalidInput);
            }
            self.u1_lo = lo;
            self.u1_hi = hi;
            self.have_u1 = true;
        }
    }
}

// The UTF-16LE encoder: UTF-8 in, little-endian units out. It holds the sequence in
// flight across chunk boundaries. The shared
// classifier enforces the UTF-8 input marker before emitting a UTF-16 unit.
export struct Utf16LeEncoder {
    b0: u8,
    b1: u8,
    b2: u8,
    b3: u8,
    have: usize,
}

Utf16LeEncoder implements encoding.EncodeCodec<encoding.EncodeError, encoding.Utf8Text> {
    function encode(write self, read input: Slice<u8>, write output: Slice<u8>, final: bool): Result<encoding.EncodeStep, encoding.EncodeError> {
        let write at_in = 0;
        let write at_out = 0;
        while (true) {
            if (self.have == 0) {
                if (at_in >= input.len()) {
                    if (final) {
                        return Ok(encoding.EncodeStep(at_in, at_out, encoding.EncodeStatus.Finished));
                    }
                    return Ok(encoding.EncodeStep(at_in, at_out, encoding.EncodeStatus.NeedInput));
                }
                self.b0 = input[at_in];
                at_in = at_in + 1;
                self.have = 1;
                continue;
            }
            let n = utf8_len(self.b0);
            if (n == 0) {
                return Err(encoding.EncodeError.InvalidInput);
            }
            if (self.have < n) {
                if (at_in >= input.len()) {
                    if (final) {
                        return Err(encoding.EncodeError.InvalidInput);
                    }
                    return Ok(encoding.EncodeStep(at_in, at_out, encoding.EncodeStatus.NeedInput));
                }
                match (self.have) {
                    1 => {
                        self.b1 = input[at_in];
                    },
                    2 => {
                        self.b2 = input[at_in];
                    },
                    _ => {
                        self.b3 = input[at_in];
                    },
                }
                at_in = at_in + 1;
                self.have = self.have + 1;
                continue;
            }
            let sequence: [u8; 4] = [self.b0, self.b1, self.b2, self.b3];
            match (strings.classify_utf8(sequence, 0, n)) {
                .Scalar(_, _) => {},
                _ => { return Err(encoding.EncodeError.InvalidInput); },
            }
            // The whole sequence is held: one unit, or a surrogate pair for a
            // supplementary code point.
            let write need: usize = 2;
            if (n == 4) {
                need = 4;
            }
            if (at_out + need > output.len()) {
                return Ok(encoding.EncodeStep(at_in, at_out, encoding.EncodeStatus.NeedOutput));
            }
            if (n == 1) {
                output[at_out] = self.b0;
                output[at_out + 1] = 0;
            } else if (n == 2) {
                output[at_out] = ((self.b0 & 3) << 6) | (self.b1 & 63);
                output[at_out + 1] = (self.b0 >> 2) & 7;
            } else if (n == 3) {
                output[at_out] = ((self.b1 & 3) << 6) | (self.b2 & 63);
                output[at_out + 1] = ((self.b0 & 15) << 4) | ((self.b1 >> 2) & 15);
            } else {
                // The lead unit is `0xD800 + ((cp >> 10) - 0x40)`: the `- 0x40`
                // takes back the supplementary plane's `0x10000`, and the borrow
                // that may need is the high byte's `- 1`.
                let y = ((self.b1 & 63) << 2) | ((self.b2 >> 4) & 3);
                if (y >= 64) {
                    output[at_out] = y - 64;
                    output[at_out + 1] = 216 + (self.b0 & 7);
                } else {
                    output[at_out] = y + 192;
                    output[at_out + 1] = 215 + (self.b0 & 7);
                }
                output[at_out + 2] = ((self.b2 & 3) << 6) | (self.b3 & 63);
                output[at_out + 3] = 220 + ((self.b2 >> 2) & 3);
            }
            at_out = at_out + need;
            self.have = 0;
        }
    }
}

// Design 8.2: the built-in codec inventory. Each shipped codec has a default
// constructor, so a caller names it without spelling its private state
// (`Base64Decoder.new()` instead of `Base64Decoder(0, 0, 0, 0, 0, 0, false)`).
// An associated function selects its declaration directly (Phase 48 rev 9), so
// no extension activation gates these.
//
// What is deliberately *not* here yet: a selector that takes a `Codec` value and
// returns the erased `DecodeCodec<DecodeError, Bytes>`. Returning such an
// interface value is refused by the interface-value escape rule (**E0301** - the
// value's `data` would point at frame storage that dies with the call), and the
// sound routes are a trusted constructor over storage that outlives the call
// (the `erase_allocator` precedent of Phase 50 P50-07-R1) or per-codec typed use.
extension Utf8Decoder {
    function new(): Utf8Decoder {
        return Utf8Decoder(0);
    }
}

extension Utf8Encoder {
    function new(): Utf8Encoder {
        return Utf8Encoder(0);
    }
}

extension Base64Decoder {
    function new(): Base64Decoder {
        return Base64Decoder(0, 0, 0, 0, 0, 0, false);
    }
}

extension Base64Encoder {
    function new(): Base64Encoder {
        return Base64Encoder(0, 0, 0, 0);
    }
}

extension HexDecoder {
    function new(): HexDecoder {
        return HexDecoder(0, false);
    }
}

extension HexEncoder {
    function new(): HexEncoder {
        return HexEncoder(0);
    }
}

extension Utf16LeDecoder {
    function new(): Utf16LeDecoder {
        return Utf16LeDecoder(0, false, 0, 0, false, 0, 0, false);
    }
}

extension Utf16LeEncoder {
    function new(): Utf16LeEncoder {
        return Utf16LeEncoder(0, 0, 0, 0, 0);
    }
}

// Design 8.2's inventory, in the spelling this build can make sound: the fluent
// entry takes the codec *value* (so the contextual value `.base64` names it) and
// runs a one-shot decode with the codec kept in this call's frame.
//
// The *streaming* shape (`decode(.codec)` returning an owning `Decoder`) is not
// expressible yet: the adapter's codec must live in the adapter's own storage,
// and a codec returned as an *erased* interface value is refused by **E0301**
// (an interface value backed by struct frame data would dangle) because its
// `data` would point at frame storage that dies with the call. Streaming
// therefore stays on the typed generic constructor
// (`Decoder<R, Base64Decoder, E, Bytes>.new(reader, Base64Decoder.new(), n)`).
// Open inventory: callers matching Codec should keep a fallback arm.
export enum Codec {
    utf8,
    utf16_le,
    hex,
    base64,
    utf16_be,
    utf32_le,
    utf32_be,
    ascii,
    latin1,
    windows_1252,
    base64_url,
    latin9,
}

// A one-shot decode's error: the adapter's allocation, or the codec's own domain.
export enum DecodeAllError<E> {
    Alloc(allocator.AllocError),
    Source(E),
}

// Drives one concrete codec over `reader` into `out` once. The adapter lives in
// this call's frame, so the codec value it holds never outlives it.
function drive_byte_decoder<C: encoding.DecodeCodec<DecodeError, Bytes>>(
    read source: Reader<DecodeError>,
    write codec: C,
    capacity: usize,
    write output: Slice<u8>,
): Result<usize, DecodeAllError<DecodeError>> {
    match (Decoder<Reader<DecodeError>, C, DecodeError, Bytes>.new(source, codec, capacity)) {
        Ok(ready) => {
            let write d = ready;
            match (d.decode(write output)) {
                Ok(step) => {
                    return Ok(step.produced);
                },
                Err(e) => {
                    return Err(DecodeAllError.Source(e));
                },
            }
        },
        Err(e) => {
            return Err(DecodeAllError.Alloc(e));
        },
    }
}

function drive_text_decoder<C: encoding.DecodeCodec<DecodeError, Utf8Text>>(
    read source: Reader<DecodeError>,
    write codec: C,
    capacity: usize,
    write output: Slice<u8>,
): Result<usize, DecodeAllError<DecodeError>> {
    match (Decoder<Reader<DecodeError>, C, DecodeError, Utf8Text>.new(source, codec, capacity)) {
        Ok(ready) => {
            let write d = ready;
            match (d.decode(write output)) {
                Ok(step) => {
                    return Ok(step.produced);
                },
                Err(e) => {
                    return Err(DecodeAllError.Source(e));
                },
            }
        },
        Err(e) => {
            return Err(DecodeAllError.Alloc(e));
        },
    }
}

export extension ReaderDecoding for Reader<DecodeError> {
    function decode_all(read self, codec: Codec, capacity: usize, write output: Slice<u8>): Result<usize, DecodeAllError<DecodeError>> {
        match (codec) {
            .utf8 => {
                let write c = Utf8Decoder.new();
                return drive_text_decoder<Utf8Decoder>(self, write c, capacity, write output);
            },
            .utf16_le => {
                let write c = Utf16LeDecoder.new();
                return drive_text_decoder<Utf16LeDecoder>(self, write c, capacity, write output);
            },
            .hex => {
                let write c = HexDecoder.new();
                return drive_byte_decoder<HexDecoder>(self, write c, capacity, write output);
            },
            .base64 => {
                let write c = Base64Decoder.new();
                return drive_byte_decoder<Base64Decoder>(self, write c, capacity, write output);
            },
            .utf16_be => {
                let write c = Utf16Decoder.be();
                return drive_text_decoder<Utf16Decoder>(self, write c, capacity, write output);
            },
            .utf32_le => {
                let write c = Utf32Decoder.le();
                return drive_text_decoder<Utf32Decoder>(self, write c, capacity, write output);
            },
            .utf32_be => {
                let write c = Utf32Decoder.be();
                return drive_text_decoder<Utf32Decoder>(self, write c, capacity, write output);
            },
            .ascii => {
                let write c = AsciiDecoder.new();
                return drive_text_decoder<AsciiDecoder>(self, write c, capacity, write output);
            },
            .latin1 => {
                let write c = Latin1Decoder.new();
                return drive_text_decoder<Latin1Decoder>(self, write c, capacity, write output);
            },
            .latin9 => {
                let write c = Latin9Decoder.new();
                return drive_text_decoder<Latin9Decoder>(self, write c, capacity, write output);
            },
            .windows_1252 => {
                let write c = Windows1252Decoder.new();
                return drive_text_decoder<Windows1252Decoder>(self, write c, capacity, write output);
            },
            .base64_url => {
                let write c = Base64UrlDecoder.new();
                return drive_byte_decoder<Base64UrlDecoder>(self, write c, capacity, write output);
            },
        }
    }
}

// The write side of the inventory, the same one-shot shape as `decode_all`: the
// contextual value names the codec, and the codec stays in this call's frame.
export enum EncodeAllError<E> {
    Alloc(allocator.AllocError),
    Source(WriteAllError<E>),
}

function drive_byte_encoder<C: encoding.EncodeCodec<EncodeError, Bytes>>(
    read target: Writer<EncodeError>,
    write codec: C,
    capacity: usize,
    read input: Slice<u8>,
): Result<usize, EncodeAllError<EncodeError>> {
    match (Encoder<Writer<EncodeError>, C, EncodeError, Bytes>.new(target, codec, capacity)) {
        Ok(ready) => {
            let write enc = ready;
            match (enc.encode(input, true)) {
                Ok(step) => {
                    return Ok(step.produced);
                },
                Err(e) => {
                    return Err(EncodeAllError.Source(e));
                },
            }
        },
        Err(e) => {
            return Err(EncodeAllError.Alloc(e));
        },
    }
}

function drive_text_encoder<C: encoding.EncodeCodec<EncodeError, Utf8Text>>(
    read target: Writer<EncodeError>,
    write codec: C,
    capacity: usize,
    read input: Slice<u8>,
): Result<usize, EncodeAllError<EncodeError>> {
    match (Encoder<Writer<EncodeError>, C, EncodeError, Utf8Text>.new(target, codec, capacity)) {
        Ok(ready) => {
            let write enc = ready;
            match (enc.encode(input, true)) {
                Ok(step) => {
                    return Ok(step.produced);
                },
                Err(e) => {
                    return Err(EncodeAllError.Source(e));
                },
            }
        },
        Err(e) => {
            return Err(EncodeAllError.Alloc(e));
        },
    }
}

export extension WriterEncoding for Writer<EncodeError> {
    function encode_all(read self, codec: Codec, capacity: usize, read input: Slice<u8>): Result<usize, EncodeAllError<EncodeError>> {
        match (codec) {
            .utf8 => {
                let write c = Utf8Encoder.new();
                return drive_text_encoder<Utf8Encoder>(self, write c, capacity, input);
            },
            .utf16_le => {
                let write c = Utf16LeEncoder.new();
                return drive_text_encoder<Utf16LeEncoder>(self, write c, capacity, input);
            },
            .hex => {
                let write c = HexEncoder.new();
                return drive_byte_encoder<HexEncoder>(self, write c, capacity, input);
            },
            .base64 => {
                let write c = Base64Encoder.new();
                return drive_byte_encoder<Base64Encoder>(self, write c, capacity, input);
            },
            .utf16_be => {
                let write c = Utf16Encoder.be();
                return drive_text_encoder<Utf16Encoder>(self, write c, capacity, input);
            },
            .utf32_le => {
                let write c = Utf32Encoder.le();
                return drive_text_encoder<Utf32Encoder>(self, write c, capacity, input);
            },
            .utf32_be => {
                let write c = Utf32Encoder.be();
                return drive_text_encoder<Utf32Encoder>(self, write c, capacity, input);
            },
            .ascii => {
                let write c = AsciiEncoder.new();
                return drive_text_encoder<AsciiEncoder>(self, write c, capacity, input);
            },
            .latin1 => {
                let write c = Latin1Encoder.new();
                return drive_text_encoder<Latin1Encoder>(self, write c, capacity, input);
            },
            .latin9 => {
                let write c = Latin9Encoder.new();
                return drive_text_encoder<Latin9Encoder>(self, write c, capacity, input);
            },
            .windows_1252 => {
                let write c = Windows1252Encoder.new();
                return drive_text_encoder<Windows1252Encoder>(self, write c, capacity, input);
            },
            .base64_url => {
                let write c = Base64UrlEncoder.new();
                return drive_byte_encoder<Base64UrlEncoder>(self, write c, capacity, input);
            },
        }
    }
}

", "\n", include_str!("alloc_encoding_codecs.tn"));

/// `std.io` — hosted byte I/O boundary (Phase 51). It imports `core` and
/// `alloc`, which is the allowed downward direction.
///
/// Phase 50 §6.3.5 (P50.6.3.14): `std` providers implement the `core.io` /
/// `alloc.io` protocols and must **not fork** them. This module used to declare
/// its own `IoError { code: i64 }` struct under the same name as the canonical
/// `core.io.IoError` enum (a pre-P50-09 residue); the canonical error domain is
/// `core.io.IoError`, and re-export is not a v1 spelling (`export import` is
/// **E4306**), so the forked type is removed rather than shadowing the protocol.
/// The hosted surface itself is a Phase 51 deliverable; this module stays the
/// layer boundary the availability rule (`E5005`) and the layering tests use.
pub const STD_IO: &str = "\
import core.result;
import alloc.string as strings;
";

/// `std.fs` — filesystem (Phase 51).
pub const STD_FS: &str = "\
import std.io;
import core.io as cio;
import core.ops;
import alloc.array as array;
import alloc.io as aio;
import alloc.string as text;
import std.path as paths;
import std.env as env;
import std.time as time;
import core.cancellation as cancel;

// Phase 51 rev 22 (section 2.12): the error domain of every provider resource - files,
// directories, the standard streams, pipes and child streams. The arms are closed;
// `Other` carries the raw operating-system code of a failure that fits no named arm.
// `InvalidOptions` is produced by the portable open-option rules below; `InvalidMode`
// is the arm for a positioned write on an append-mode resource (Design 6.5, P51-22).
// The provider arms are returned by the file resources of the next slice.
export enum OsError {
    InvalidOptions,
    InvalidMode,
    InvalidPath,
    NotFound,
    PermissionDenied,
    AlreadyExists,
    NotADirectory,
    IsADirectory,
    DirectoryNotEmpty,
    NoSpace,
    EscapesRoot,
    Unsupported,
    // A write to a pipe whose reader is gone (`EPIPE`, `ERROR_BROKEN_PIPE`); rev 46, section 2.31 item 6.
    BrokenPipe,
    Other(i32),
}

// Phase 51 rev 52 (section 2.37): the intent of an open. `Read` opens an existing file; `Write` and `Update`
// (read and write) name where writes go, what happens to a file that exists and what happens when none does.
export enum Writes {
    AtCursor,
    // Append mode: every write goes to the end, a new file included.
    AtEnd,
}

export enum Existing {
    Keep,
    Truncate,
    // The file must not exist.
    Fail,
}

export enum Absent {
    Fail,
    Create,
}

export enum Mode {
    Read,
    Write { writes: Writes, existing: Existing, absent: Absent },
    Update { writes: Writes, existing: Existing, absent: Absent },
}

// What `Dir.remove` removes; the kind is explicit, not detected.
export enum Removal {
    FileOnly,
    EmptyDirOnly,
}

// The runtime flags of a write policy. `existing: Fail` with `absent: Fail` can open nothing.
function write_flags(writes: Writes, existing: Existing, absent: Absent): Result<usize, OsError> {
    let write flags: usize = FLAG_WRITE;
    if (writes is .AtEnd) {
        flags = flags | FLAG_APPEND;
    }
    if (existing is .Truncate) {
        flags = flags | FLAG_TRUNCATE;
    }
    if (existing is .Fail) {
        if (absent is .Fail) {
            return Err(OsError.InvalidOptions);
        }
        return Ok(flags | FLAG_CREATE_NEW);
    }
    if (absent is .Create) {
        flags = flags | FLAG_CREATE;
    }
    return Ok(flags);
}

function mode_flags(read mode: Mode): Result<usize, OsError> {
    match (mode) {
        .Read => {
            return Ok(FLAG_READ);
        },
        .Write { writes, existing, absent } => {
            return write_flags(writes, existing, absent);
        },
        .Update { writes, existing, absent } => {
            let flags = try write_flags(writes, existing, absent) else (let e) {
                return Err(e);
            };
            return Ok(flags | FLAG_READ);
        },
    }
}

// Phase 51 51A (§3.2): the filesystem authority. An opaque handle today: a
// resource created from it inherits the provider the authority was created
// with, so no call can rediscover a backend through a global. 51B adds the
// `FsScope`/`FsRoot`/`Dir`/`File` operations over it.
@trusted_access
export struct FileSystemAuthority {
    // Opens the host directory `host` as the root of a confined scope (Phase 51 rev 24). Every
    // later path resolves from handles below it. A target whose confinement has not passed its
    // conformance suite answers `Unsupported`; today Windows and Linux have (OS-D11).
    trusted function open_root<P: paths.AsPath>(read self, read host_arg: P): Result<Dir, OsError> {
        let read host = host_arg.as_path();
        if (target.os == \"windows\" || target.os == \"linux\") {
            let bytes = host.as_bytes();
            if (bytes.len() == 0) {
                return Err(OsError.InvalidPath);
            }
            let h = tn_os_open_host_dir(address_of(bytes[0]), bytes.len());
            if (h < 0) {
                return Err(error_of(h));
            }
            return Ok(Dir(h));
        }
        return Err(OsError.Unsupported);
    }

    // Opens the scope `project`: the package root (Phase 51 rev 34, section 2.21).
    trusted function open_project_root(read self): Result<Dir, OsError> {
        return self.open_scope(\"project\");
    }

    // Opens the scope the program's target declares as `name` with `scope_path` (Phase 44
    // section 26). A name the table does not hold, or a program without a resource base, is
    // `NotFound`.
    trusted function open_scope(read self, read name: string): Result<Dir, OsError> {
        let key = paths.Path.from_str(name);
        return open_scope_bytes(self, key.as_slice().as_bytes());
    }
}

@effect_ceiling(\"none\")
extern(native) function tn_scope_table_ptr(): usize;
@effect_ceiling(\"none\")
extern(native) function tn_scope_table_len(): usize;

// The package-relative path of the scope `name`, read from the table the compiler emitted into
// the program: entries of a NUL-terminated name and a NUL-terminated path, `project` first.
trusted function scope_relative(read name: Slice<u8>): Result<array.Array<u8>, OsError> {
    let base = tn_scope_table_ptr();
    let total = tn_scope_table_len();
    if (base == 0 || total == 0) {
        return Err(OsError.NotFound);
    }
    let table = from_raw_parts(Ptr<u8>.from_address(base), total);
    let write at: usize = 0;
    while (at < total) {
        let name_start = at;
        while (at < total && table[at] != 0) {
            at = at + 1;
        }
        let name_len = at - name_start;
        at = at + 1;
        let path_start = at;
        while (at < total && table[at] != 0) {
            at = at + 1;
        }
        let path_end = at;
        at = at + 1;
        if (name_len == name.len()) {
            let write same = true;
            let write k: usize = 0;
            while (k < name_len) {
                if (table[name_start + k] != name[k]) {
                    same = false;
                }
                k = k + 1;
            }
            if (same) {
                let out = array.Array<u8>.new();
                let write j = path_start;
                while (j < path_end) {
                    out.push(table[j]);
                    j = j + 1;
                }
                return Ok(out);
            }
        }
    }
    return Err(OsError.NotFound);
}

// The host path of a scope: the resource base, the target's separator, then the scope's
// relative path with its `/` turned into that separator.
trusted function open_scope_bytes(read authority: FileSystemAuthority, read name: Slice<u8>): Result<Dir, OsError> {
    let relative = try scope_relative(name) else (let error) {
        return Err(error);
    };
    let write host = array.Array<u8>.new();
    match (env.scope_base()) {
        some(base) => {
            for b of base.as_slice().as_bytes() {
                host.push(b);
            }
        },
        none => {
            return Err(OsError.NotFound);
        },
    }
    if (host.len() == 0) {
        return Err(OsError.NotFound);
    }
    let write windows = false;
    if (target.os == \"windows\") {
        windows = true;
    }
    let here = relative.len() == 1 && relative.slice()[0] == 46;
    if (!here) {
        if (windows) {
            host.push(92);
        } else {
            host.push(47);
        }
        for b of relative.slice() {
            if (windows && b == 47) {
                host.push(92);
            } else {
                host.push(b);
            }
        }
    }
    let path = paths.Path.from_bytes(host.slice());
    return authority.open_root(path.as_slice());
}

// Phase 51 rev 24 (section 2.14): the file resources. They sit on the runtime's OS file layer
// (`tn_os_*`), which resolves one name component against a directory handle; every path is split
// here and walked component by component from a handle, never joined into text.
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_open_host_dir(read path: usize, read len: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_open(read dir: i64, read name: usize, read len: usize, read flags: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_read_at(read handle: i64, read offset: usize, read dest: usize, read cap: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_write_at(read handle: i64, read offset: usize, read src: usize, read len: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_append(read handle: i64, read src: usize, read len: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_close(read handle: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_reopen(read handle: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_stat(read handle: i64, read out: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_set_len(read handle: i64, read len: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_sync(read handle: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_sync_data(read handle: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_lock(read handle: i64, read kind: usize, read wait: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_sync_dir(read handle: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_rename_replace(read from_dir: i64, read from_name: usize, read from_len: usize, read to_dir: i64, read to_name: usize, read to_len: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_hard_link(read from_dir: i64, read from_name: usize, read from_len: usize, read to_dir: i64, read to_name: usize, read to_len: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_open_mode(read dir: i64, read name: usize, read len: usize, read flags: usize, read perm: usize): i64;
@effect_ceiling(\"none\")
extern(native) function tn_os_temp_seed(): u64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_create_dir(read dir: i64, read name: usize, read len: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_remove_file(read dir: i64, read name: usize, read len: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_remove_dir(read dir: i64, read name: usize, read len: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_rename(read from_dir: i64, read from_name: usize, read from_len: usize, read to_dir: i64, read to_name: usize, read to_len: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_stat_at(read dir: i64, read name: usize, read len: usize, read out: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_list_dir(read dir: i64, read dest: usize, read cap: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_stat_at_x(read dir: i64, read name: usize, read len: usize, read out: usize, read follow: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_stat_x(read handle: i64, read out: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_list_dir_kinds(read dir: i64, read dest: usize, read cap: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_set_permissions(read dir: i64, read name: usize, read len: usize, read mode: usize, read flags: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_set_times(read dir: i64, read name: usize, read len: usize, read accessed_ns: i64, read modified_ns: i64, read mask: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_set_permissions_h(read handle: i64, read mode: usize, read flags: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_symlink(read dir: i64, read name: usize, read len: usize, read target: usize, read target_len: usize, read flavor: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_read_link(read dir: i64, read name: usize, read len: usize, read dest: usize, read cap: usize): i64;
@effect_ceiling(\"none\")
extern(native) function tn_os_last_code(): i32;

// The open flags of the runtime layer.
const FLAG_READ: usize = 1;
const FLAG_WRITE: usize = 2;
const FLAG_APPEND: usize = 4;
const FLAG_CREATE: usize = 8;
const FLAG_CREATE_NEW: usize = 16;
const FLAG_TRUNCATE: usize = 32;
const FLAG_DIRECTORY: usize = 64;

// The raw operating-system code the last failed provider call recorded on this thread.
export trusted function last_code(): i32 {
    return tn_os_last_code();
}

// A failed call returns `-(kind)`; the kind names an arm of `OsError`, and `Other` carries the
// raw code the runtime recorded.
export function error_of(read result: i64): OsError {
    let kind = 0 - result;
    if (kind == 1) {
        return OsError.InvalidPath;
    }
    if (kind == 2) {
        return OsError.NotFound;
    }
    if (kind == 3) {
        return OsError.PermissionDenied;
    }
    if (kind == 4) {
        return OsError.AlreadyExists;
    }
    if (kind == 5) {
        return OsError.NotADirectory;
    }
    if (kind == 6) {
        return OsError.IsADirectory;
    }
    if (kind == 7) {
        return OsError.DirectoryNotEmpty;
    }
    if (kind == 8) {
        return OsError.NoSpace;
    }
    if (kind == 9) {
        return OsError.EscapesRoot;
    }
    if (kind == 10) {
        return OsError.Unsupported;
    }
    if (kind == 11) {
        return OsError.InvalidMode;
    }
    if (kind == 13) {
        return OsError.BrokenPipe;
    }
    return OsError.Other(tn_os_last_code());
}

// A non-negative count the runtime returned.
function count_of(read n: i64): usize {
    match (try_cast<usize>(n)) {
        some(v) => {
            return v;
        },
        none => {
            return 0;
        },
    }
}

// The directory handles opened while walking a path. Index 0 is the handle the walk started
// from, which the caller owns; every other handle is closed when the walk is dropped.
struct Walk {
    handles: array.Array<i64>,

    function start(base: i64): Walk {
        let list = array.Array<i64>.new();
        list.push(base);
        return Walk(list);
    }

    function top(read self): i64 {
        return self.handles.slice()[self.handles.len() - 1];
    }

    function push(write self, handle: i64): void {
        self.handles.push(handle);
    }

    // Goes up one level and closes the directory left. Fails at the starting handle: the walk
    // may not leave the directory it began in.
    trusted function ascend(write self): bool {
        if (self.handles.len() <= 1) {
            return false;
        }
        match (self.handles.pop()) {
            some(h) => {
                tn_os_close(h);
            },
            none => {
            },
        }
        return true;
    }
}

Walk implements ops.Drop {
    trusted function drop(read self): void {
        let write i: usize = 1;
        while (i < self.handles.len()) {
            let h = self.handles.slice()[i];
            tn_os_close(h);
            i = i + 1;
        }
    }
}

// Splits `bytes` at `/` into the ranges of its components, leaving out empty components and `.`.
function split_components(read bytes: Slice<u8>, write starts: array.Array<usize>, write ends: array.Array<usize>): void {
    let write at: usize = 0;
    let n = bytes.len();
    while (at <= n) {
        let stop = at;
        while (stop < n && bytes[stop] != 47) {
            stop = stop + 1;
        }
        let size = stop - at;
        let dot = size == 1 && bytes[at] == 46;
        if (size > 0 && !dot) {
            starts.push(at);
            ends.push(stop);
        }
        at = stop + 1;
    }
}

function is_parent_dir(read bytes: Slice<u8>, from: usize, to: usize): bool {
    return to - from == 2 && bytes[from] == 46 && bytes[from + 1] == 46;
}

// Walks every component but the last from the walk's top handle: a name opens a directory, `..`
// goes back up, and going up past the start is `EscapesRoot`.
trusted function walk_parents(write walk: Walk, read bytes: Slice<u8>, read starts: array.Array<usize>, read ends: array.Array<usize>): Result<void, OsError> {
    let n = starts.len();
    let write k: usize = 0;
    while (k + 1 < n) {
        let from = starts.slice()[k];
        let to = ends.slice()[k];
        if (is_parent_dir(bytes, from, to)) {
            if (!walk.ascend()) {
                return Err(OsError.EscapesRoot);
            }
        } else {
            let h = tn_os_open(walk.top(), address_of(bytes[from]), to - from, FLAG_DIRECTORY);
            if (h < 0) {
                return Err(error_of(h));
            }
            walk.push(h);
        }
        k = k + 1;
    }
    return Ok(());
}

// Splits `path` and walks every component but the last from `base`. The last component's byte
// range is written to `from`/`to`, and `walk.top()` is its parent directory.
trusted function resolve_parent(base: i64, read path: paths.PathSlice, write starts: array.Array<usize>, write ends: array.Array<usize>, write walk: Walk, write from: usize, write to: usize): Result<void, OsError> {
    let bytes = path.as_bytes();
    if (bytes.len() == 0 || bytes[0] == 47) {
        return Err(OsError.InvalidPath);
    }
    split_components(bytes, write starts, write ends);
    let n = starts.len();
    if (n == 0) {
        return Err(OsError.InvalidPath);
    }
    from = starts.slice()[n - 1];
    to = ends.slice()[n - 1];
    if (is_parent_dir(bytes, from, to)) {
        return Err(OsError.InvalidPath);
    }
    return walk_parents(write walk, bytes, starts, ends);
}

// Opens the last component of `path` with `flags`, after walking its parents from `base`. The
// handle returned is the caller's to close.
trusted function open_path(base: i64, read path: paths.PathSlice, flags: usize): Result<i64, OsError> {
    return open_path_with(base, path, flags, none);
}

// `permissions` is the POSIX creation mode of section 2.48; `none` is the default creation mode.
trusted function open_path_with(base: i64, read path: paths.PathSlice, flags: usize, permissions: u32?): Result<i64, OsError> {
    let bytes = path.as_bytes();
    let starts = array.Array<usize>.new();
    let ends = array.Array<usize>.new();
    let write walk = Walk.start(base);
    let write from: usize = 0;
    let write to: usize = 0;
    match (resolve_parent(base, path, write starts, write ends, write walk, write from, write to)) {
        Err(e) => {
            return Err(e);
        },
        Ok(_) => {
        },
    }
    let write h: i64 = 0;
    match (permissions) {
        some(p) => {
            h = tn_os_open_mode(walk.top(), address_of(bytes[from]), to - from, flags, wrapping_cast<usize>(p));
        },
        none => {
            h = tn_os_open(walk.top(), address_of(bytes[from]), to - from, flags);
        },
    }
    if (h < 0) {
        return Err(error_of(h));
    }
    return Ok(h);
}

// Section 2.48: the opening `std.os.unix` offers, with the permission set a created file starts with
// (before the umask). An existing file keeps its permissions. Only POSIX targets have a permission set;
// Windows answers `Unsupported` before resolving the path, and bits outside `0o7777` are `InvalidOptions`.
internal trusted function open_with_permissions(read dir: Dir, read path: paths.PathSlice, read mode: Mode, permissions: u32): Result<File, OsError> {
    if (target.os == \"windows\") {
        return Err(OsError.Unsupported);
    }
    if (permissions > 4095) {
        return Err(OsError.InvalidOptions);
    }
    let flags = try mode_flags(mode) else (let e) {
        return Err(e);
    };
    let append = (flags & FLAG_APPEND) != 0;
    let writes = (flags & (FLAG_WRITE | FLAG_APPEND)) != 0;
    let chosen: u32? = permissions;
    let h = try open_path_with(dir.handle, path, flags, chosen) else (let e) {
        return Err(e);
    };
    return Ok(File(h, append, 0, writes));
}

// Extended handle metadata uses the same six words as stat_at_x_into.
trusted function stat_handle_into(handle: i64, write out: Slice<usize>): i64 {
    return tn_os_stat_x(handle, address_of(out[0]));
}

// `tn_os_stat` into four words: size, kind, modification time, flags.
trusted function stat_into(handle: i64, write out: Slice<usize>): i64 {
    return tn_os_stat(handle, address_of(out[0]));
}

// The same, for one named entry under `dir`.
trusted function stat_at_into(dir: i64, read name: usize, read len: usize, write out: Slice<usize>): i64 {
    return tn_os_stat_at(dir, name, len, address_of(out[0]));
}

// The extended stat of one named entry: six words (size, kind with 4 for a link, time, flags with bit 1
// meaning the mode word is real, mode, reserved); `follow` 0 reports a link instead of refusing it.
trusted function stat_at_x_into(dir: i64, read name: usize, read len: usize, follow: usize, write out: Slice<usize>): i64 {
    return tn_os_stat_at_x(dir, name, len, address_of(out[0]), follow);
}

// `tn_os_list_dir_kinds` into `out`: each entry is `u32` length, the name bytes and one kind byte.
trusted function list_kinds_into(dir: i64, write out: Slice<u8>): i64 {
    return tn_os_list_dir_kinds(dir, address_of(out[0]), out.len());
}

trusted function read_link_into(dir: i64, read name: usize, read len: usize, write out: Slice<u8>): i64 {
    return tn_os_read_link(dir, name, len, address_of(out[0]), out.len());
}

// Phase 51 rev 26 (section 2.16): the entry metadata `Dir.metadata` reports. The variant names
// are distinct from the `File` struct and from `OsError.Other`: a variant is a value in the
// module's namespace.
export enum EntryKind {
    FileEntry,
    DirectoryEntry,
    // A symbolic link, or on Windows a junction (a mount point); rev 46, section 2.31.
    LinkEntry,
    OtherEntry,
}

export struct Metadata {
    len: usize,
    kind: EntryKind,
    // Nanoseconds since the Unix epoch; a time before 1970 is negative.
    modified_ns: i64,
    read_only: bool,
    // The low twelve permission bits, present only on POSIX targets (section 2.31 item 2).
    mode: u32?,
    // The last access time, in the same unit (section 2.44 item 1). File systems may update it lazily or
    // not at all (`relatime`, `noatime`, NTFS's default delay), so it is a hint.
    accessed_ns: i64,

    // What `Dir.set_permissions` takes, so a caller can read, change and write back.
    function permissions(read self): Permissions {
        return Permissions(self.read_only, self.mode);
    }
}

// Section 2.45: the kind of a whole-file advisory lock. The names avoid the `Shared` of `std.sync`.
export enum LockKind {
    SharedLock,
    ExclusiveLock,
}

// Section 2.44 item 2: the times `Dir.set_times` sets, in nanoseconds since the Unix epoch; `none` leaves
// that time unchanged.
export struct FileTimes {
    accessed_ns: i64?,
    modified_ns: i64?,
}

// One Unix permission triplet. Each setter replaces just that class.
export enum Access {
    NoAccess, Execute, Write, WriteExecute, Read, ReadExecute, ReadWrite, All,
}

function access_bits(read rights: Access): u32 {
    match (rights) {
        .NoAccess => { return 0; },
        .Execute => { return 1; },
        .Write => { return 2; },
        .WriteExecute => { return 3; },
        .Read => { return 4; },
        .ReadExecute => { return 5; },
        .ReadWrite => { return 6; },
        .All => { return 7; },
    }
}

export struct UnixPermissions {
    bits: u32,

    // Keep masks in octal notation: 0077, 0707 and 0770 respectively.
    function owner(move self, read rights: Access): UnixPermissions {
        self.bits = (self.bits & 63) | (access_bits(rights) * 64);
        return move self;
    }

    function group(move self, read rights: Access): UnixPermissions {
        self.bits = (self.bits & 455) | (access_bits(rights) * 8);
        return move self;
    }

    function others(move self, read rights: Access): UnixPermissions {
        self.bits = (self.bits & 504) | access_bits(rights);
        return move self;
    }

    function build(read self): Permissions {
        return Permissions.from_mode(self.bits);
    }
}

// The read-only fact and, on POSIX, the permission mode. `mode` is `none` where the target has none; when
// it is `some`, `read_only` must equal `(mode & 0o222) == 0` or the call is `InvalidOptions`.
export struct Permissions {
    read_only: bool,
    mode: u32?,

    function unix(): UnixPermissions {
        return UnixPermissions(0);
    }

    function try_from_mode(mode: u32): Result<Permissions, OsError> {
        if (mode > 4095) { return Err(OsError.InvalidOptions); }
        return Ok(Permissions.from_mode(mode));
    }

    // Preserve special and execute bits. Clear 0222 or restore 0200.
    function with_readonly(read self, flag: bool): Permissions {
        if (let some(bits) = self.mode) {
            if (flag) { return Permissions.from_mode(bits & 3949); }
            return Permissions.from_mode(bits | 128);
        }
        return Permissions.readonly(flag);
    }

    function readonly(flag: bool): Permissions {
        return Permissions(flag, none);
    }

    function from_mode(mode: u32): Permissions {
        let bits = mode & 4095;
        return Permissions((bits & 146) == 0, bits);
    }
}

// One listed entry: its name and its kind (a link is not followed).
export struct DirEntry {
    name: paths.Path,
    kind: EntryKind,
}

// How `Dir.symlink` makes the link. The variants are named so as not to collide with the `File`
// struct; `AutoLink` chooses from the target (a missing target is a file link).
export enum LinkKind {
    FileLink,
    DirectoryLink,
    AutoLink,
}

// The one-shot helpers use the `alloc.io` completion errors inside their transfer arm, so an
// exhausted `ByteLimit`, an allocation failure and an I/O failure stay distinct (P51-11-R1).
export enum ReadFileError {
    Open(OsError),
    Read(aio.ReadToEndError<OsError>),
}

export enum WriteFileError {
    Open(OsError),
    Write(cio.WriteAllError<OsError>),
}

// The runtime writes the modification time as the unsigned word of the signed nanosecond count.
trusted function signed_ns(read bits: usize): i64 {
    return Ptr<i64>.from_address(address_of(bits)).raw_read();
}

function entry_kind(read code: usize): EntryKind {
    if (code == 1) {
        return EntryKind.FileEntry;
    }
    if (code == 2) {
        return EntryKind.DirectoryEntry;
    }
    if (code == 4) {
        return EntryKind.LinkEntry;
    }
    return EntryKind.OtherEntry;
}

// The one-component entry operations, selected by `entry_op`.
const ENTRY_CREATE_DIR: usize = 1;
const ENTRY_REMOVE_FILE: usize = 2;
const ENTRY_REMOVE_DIR: usize = 3;

trusted function entry_op(base: i64, read path: paths.PathSlice, op: usize): Result<void, OsError> {
    let bytes = path.as_bytes();
    let starts = array.Array<usize>.new();
    let ends = array.Array<usize>.new();
    let write walk = Walk.start(base);
    let write from: usize = 0;
    let write to: usize = 0;
    match (resolve_parent(base, path, write starts, write ends, write walk, write from, write to)) {
        Err(e) => {
            return Err(e);
        },
        Ok(_) => {
        },
    }
    let at = address_of(bytes[from]);
    let n = to - from;
    let write r: i64 = 0;
    if (op == ENTRY_CREATE_DIR) {
        r = tn_os_create_dir(walk.top(), at, n);
    } else if (op == ENTRY_REMOVE_FILE) {
        r = tn_os_remove_file(walk.top(), at, n);
    } else {
        r = tn_os_remove_dir(walk.top(), at, n);
    }
    if (r < 0) {
        return Err(error_of(r));
    }
    return Ok(());
}

function metadata_from_words(read words: Slice<usize>): Metadata {
    let write mode: u32? = none;
    if ((words[3] & 2) != 0) {
        let m = try try_cast<u32>(words[4]) else 0;
        mode = m;
    }
    return Metadata(words[0], entry_kind(words[1]), signed_ns(words[2]), (words[3] & 1) != 0, mode, signed_ns(words[5]));
}

// `follow` true refuses a link (`EscapesRoot`); false reports it as `LinkEntry` without following it.
trusted function metadata_path_with(base: i64, read path: paths.PathSlice, follow: bool): Result<Metadata, OsError> {
    let bytes = path.as_bytes();
    let starts = array.Array<usize>.new();
    let ends = array.Array<usize>.new();
    let write walk = Walk.start(base);
    let write from: usize = 0;
    let write to: usize = 0;
    match (resolve_parent(base, path, write starts, write ends, write walk, write from, write to)) {
        Err(e) => {
            return Err(e);
        },
        Ok(_) => {
        },
    }
    let info = array.Array<usize>.new();
    info.resize(6, 0);
    let write follow_word: usize = 0;
    if (follow) {
        follow_word = 1;
    }
    let r = stat_at_x_into(walk.top(), address_of(bytes[from]), to - from, follow_word, write info.slice_mut());
    if (r < 0) {
        return Err(error_of(r));
    }
    return Ok(metadata_from_words(info.slice()));
}

// The runtime's flags for a change of permissions: bit 0 is the read-only fact and bit 1 says a mode is
// meant. A mode that disagrees with `read_only` is `InvalidOptions` (section 2.31 item 2).
function permission_flags(read p: Permissions): Result<usize, OsError> {
    match (p.mode) {
        some(m) => {
            let derived = (m & 146) == 0;
            if (derived != p.read_only) {
                return Err(OsError.InvalidOptions);
            }
            if (p.read_only) {
                return Ok(3);
            }
            return Ok(2);
        },
        none => {
            if (p.read_only) {
                return Ok(1);
            }
            return Ok(0);
        },
    }
}

function permission_mode(read p: Permissions): usize {
    match (p.mode) {
        some(m) => {
            let wide = try try_cast<usize>(m) else 0;
            return wide;
        },
        none => {
            return 0;
        },
    }
}

// Section 2.44 item 2: the times are set on the verified entry, never through a link.
trusted function times_path(base: i64, read path: paths.PathSlice, read times: FileTimes): Result<void, OsError> {
    let write mask: usize = 0;
    let write accessed: i64 = 0;
    let write modified: i64 = 0;
    match (times.accessed_ns) {
        some(ns) => {
            mask = mask | 1;
            accessed = ns;
        },
        none => {
        },
    }
    match (times.modified_ns) {
        some(ns) => {
            mask = mask | 2;
            modified = ns;
        },
        none => {
        },
    }
    if (mask == 0) {
        return Ok(());
    }
    let bytes = path.as_bytes();
    let starts = array.Array<usize>.new();
    let ends = array.Array<usize>.new();
    let write walk = Walk.start(base);
    let write from: usize = 0;
    let write to: usize = 0;
    match (resolve_parent(base, path, write starts, write ends, write walk, write from, write to)) {
        Err(e) => {
            return Err(e);
        },
        Ok(_) => {
        },
    }
    let r = tn_os_set_times(walk.top(), address_of(bytes[from]), to - from, accessed, modified, mask);
    if (r < 0) {
        return Err(error_of(r));
    }
    return Ok(());
}

trusted function permissions_path(base: i64, read path: paths.PathSlice, read p: Permissions): Result<void, OsError> {
    let flags = try permission_flags(p) else (let e) {
        return Err(e);
    };
    let bytes = path.as_bytes();
    let starts = array.Array<usize>.new();
    let ends = array.Array<usize>.new();
    let write walk = Walk.start(base);
    let write from: usize = 0;
    let write to: usize = 0;
    match (resolve_parent(base, path, write starts, write ends, write walk, write from, write to)) {
        Err(e) => {
            return Err(e);
        },
        Ok(_) => {
        },
    }
    let r = tn_os_set_permissions(walk.top(), address_of(bytes[from]), to - from, permission_mode(p), flags);
    if (r < 0) {
        return Err(error_of(r));
    }
    return Ok(());
}

// Section 2.31 item 4: the link is made under its verified parent; the target text is checked by the
// runtime (relative, never above the link's directory).
trusted function symlink_path(base: i64, read target: paths.PathSlice, read link: paths.PathSlice, kind: LinkKind): Result<void, OsError> {
    let target_bytes = target.as_bytes();
    if (target_bytes.len() == 0) {
        return Err(OsError.EscapesRoot);
    }
    let bytes = link.as_bytes();
    let starts = array.Array<usize>.new();
    let ends = array.Array<usize>.new();
    let write walk = Walk.start(base);
    let write from: usize = 0;
    let write to: usize = 0;
    match (resolve_parent(base, link, write starts, write ends, write walk, write from, write to)) {
        Err(e) => {
            return Err(e);
        },
        Ok(_) => {
        },
    }
    let write flavor: usize = 0;
    match (kind) {
        .FileLink => {
        },
        .DirectoryLink => {
            flavor = 1;
        },
        .AutoLink => {
            match (metadata_path_with(walk.top(), target, false)) {
                Ok(found) => {
                    match (found.kind) {
                        .DirectoryEntry => {
                            flavor = 1;
                        },
                        .FileEntry => {
                        },
                        .LinkEntry => {
                        },
                        .OtherEntry => {
                        },
                    }
                },
                Err(_) => {
                },
            }
        },
    }
    let r = tn_os_symlink(walk.top(), address_of(bytes[from]), to - from, address_of(target_bytes[0]), target_bytes.len(), flavor);
    if (r < 0) {
        return Err(error_of(r));
    }
    return Ok(());
}

trusted function read_link_path(base: i64, read path: paths.PathSlice): Result<paths.Path, OsError> {
    let bytes = path.as_bytes();
    let starts = array.Array<usize>.new();
    let ends = array.Array<usize>.new();
    let write walk = Walk.start(base);
    let write from: usize = 0;
    let write to: usize = 0;
    match (resolve_parent(base, path, write starts, write ends, write walk, write from, write to)) {
        Err(e) => {
            return Err(e);
        },
        Ok(_) => {
        },
    }
    let buffer = array.Array<u8>.new();
    buffer.resize(1024, 0);
    let write need: usize = 0;
    let write done = false;
    while (!done) {
        let r = read_link_into(walk.top(), address_of(bytes[from]), to - from, write buffer.slice_mut());
        if (r < 0) {
            return Err(error_of(r));
        }
        need = count_of(r);
        if (need > buffer.len()) {
            buffer.resize(need, 0);
        } else {
            done = true;
        }
    }
    let text = array.Array<u8>.new();
    let view = buffer.slice();
    let write k: usize = 0;
    while (k < need) {
        text.push(view[k]);
        k = k + 1;
    }
    return Ok(paths.Path.from_bytes(text.slice()));
}

// The operations `rename_path` performs on two resolved entries.
const PAIR_RENAME: usize = 0;
const PAIR_REPLACE: usize = 1;
const PAIR_HARD_LINK: usize = 2;

trusted function rename_path(base: i64, read from: paths.PathSlice, read to: paths.PathSlice, op: usize): Result<void, OsError> {
    let from_bytes = from.as_bytes();
    let from_starts = array.Array<usize>.new();
    let from_ends = array.Array<usize>.new();
    let write from_walk = Walk.start(base);
    let write from_at: usize = 0;
    let write from_stop: usize = 0;
    match (resolve_parent(base, from, write from_starts, write from_ends, write from_walk, write from_at, write from_stop)) {
        Err(e) => {
            return Err(e);
        },
        Ok(_) => {
        },
    }
    let to_bytes = to.as_bytes();
    let to_starts = array.Array<usize>.new();
    let to_ends = array.Array<usize>.new();
    let write to_walk = Walk.start(base);
    let write to_at: usize = 0;
    let write to_stop: usize = 0;
    match (resolve_parent(base, to, write to_starts, write to_ends, write to_walk, write to_at, write to_stop)) {
        Err(e) => {
            return Err(e);
        },
        Ok(_) => {
        },
    }
    let write r: i64 = 0;
    if (op == PAIR_REPLACE) {
        r = tn_os_rename_replace(from_walk.top(), address_of(from_bytes[from_at]), from_stop - from_at,
                                 to_walk.top(), address_of(to_bytes[to_at]), to_stop - to_at);
    } else if (op == PAIR_HARD_LINK) {
        r = tn_os_hard_link(from_walk.top(), address_of(from_bytes[from_at]), from_stop - from_at,
                            to_walk.top(), address_of(to_bytes[to_at]), to_stop - to_at);
    } else {
        r = tn_os_rename(from_walk.top(), address_of(from_bytes[from_at]), from_stop - from_at,
                         to_walk.top(), address_of(to_bytes[to_at]), to_stop - to_at);
    }
    if (r < 0) {
        return Err(error_of(r));
    }
    return Ok(());
}

// Lists the directory `handle` names, appending each entry with its kind to `out`. Nothing is appended
// when the listing itself fails.
trusted function list_entries_into(handle: i64, write out: array.Array<DirEntry>): Result<void, OsError> {
    let buffer = array.Array<u8>.new();
    buffer.resize(4096, 0);
    let write used: usize = 0;
    let write done = false;
    while (!done) {
        let r = list_kinds_into(handle, write buffer.slice_mut());
        if (r < 0) {
            return Err(error_of(r));
        }
        let need = count_of(r);
        if (need > buffer.len()) {
            buffer.resize(need, 0);
        } else {
            used = need;
            done = true;
        }
    }
    // Each entry is a little-endian `u32` length, that many name bytes and one kind byte.
    let words = buffer.slice();
    let write at: usize = 0;
    while (at < used) {
        let b0 = try try_cast<usize>(words[at]) else 0;
        let b1 = try try_cast<usize>(words[at + 1]) else 0;
        let b2 = try try_cast<usize>(words[at + 2]) else 0;
        let b3 = try try_cast<usize>(words[at + 3]) else 0;
        let size = b0 | (b1 << 8) | (b2 << 16) | (b3 << 24);
        let name = array.Array<u8>.new();
        let write k = at + 4;
        let stop = at + 4 + size;
        while (k < stop) {
            name.push(words[k]);
            k = k + 1;
        }
        let code = try try_cast<usize>(words[stop]) else 0;
        out.push(DirEntry(paths.Path.from_bytes(name.slice()), entry_kind(code)));
        at = stop + 1;
    }
    return Ok(());
}

// What a walk does when a directory cannot be listed or opened (section 2.33 item 5).
export enum WalkErrors {
    Stop,
    Skip,
}

export struct WalkOptions {
    max_depth: usize?,
    directories: bool,
    on_error: WalkErrors,

    function default(): WalkOptions {
        return WalkOptions(none, true, WalkErrors.Stop);
    }
}

// One yielded entry: `path` is relative to the start directory, components joined by `/`; `depth` is
// 1 for a direct child.
export struct WalkEntry {
    path: paths.Path,
    kind: EntryKind,
    depth: usize,
}

// A failure of the directory `path` names (relative to the start; the empty path is the start itself).
export struct WalkError {
    path: paths.Path,
    error: OsError,
}

export enum WalkStep {
    Entry(WalkEntry),
    Failed(WalkError),
}

function entry_is_directory(read kind: EntryKind): bool {
    match (kind) {
        .DirectoryEntry => {
            return true;
        },
        .FileEntry => {
            return false;
        },
        .OtherEntry => {
            return false;
        },
        .LinkEntry => {
            return false;
        },
    }
}

// A depth-first, name-sorted walk over a directory tree. It owns every directory handle it uses (the
// start handle is its own, never the caller's) and lists only through them; a link is yielded and
// never descended. Level `k` holds the entries of depth `k + 1`: the listing of the directory is
// appended to `pool`, `order` holds the indices of its entries sorted by name bytes, and `cursors` and
// `ends` give the remaining range of each level in `order`.
export struct Walker {
    handles: array.Array<i64>,
    cursors: array.Array<usize>,
    ends: array.Array<usize>,
    pool_bases: array.Array<usize>,
    prefix_lens: array.Array<usize>,
    prefix: array.Array<u8>,
    pool: array.Array<DirEntry>,
    order: array.Array<usize>,
    has_max: bool,
    max_depth: usize,
    directories: bool,
    skip_errors: bool,
    started: bool,
    finished: bool,
    pending: bool,
    pending_index: usize,

    // Skips the contents of the directory most recently yielded; false when the last step was not one.
    function skip_directory(write self): bool {
        if (self.pending) {
            self.pending = false;
            return true;
        }
        return false;
    }

    function name_less(read self, a: usize, b: usize): bool {
        let pv = self.pool.slice();
        let x = pv[a].name.as_slice().as_bytes();
        let y = pv[b].name.as_slice().as_bytes();
        let write k: usize = 0;
        while (k < x.len() && k < y.len()) {
            if (x[k] != y[k]) {
                return x[k] < y[k];
            }
            k = k + 1;
        }
        return x.len() < y.len();
    }

    // Sorts `order[lo..hi]` by name bytes (a bottom-up merge sort over indices).
    function sort_range(write self, lo: usize, hi: usize): void {
        let n = hi - lo;
        let tmp = array.Array<usize>.new();
        tmp.resize(n, 0);
        let write width: usize = 1;
        while (width < n) {
            let write i: usize = 0;
            while (i < n) {
                let write mid = i + width;
                if (mid > n) {
                    mid = n;
                }
                let write stop = i + width * 2;
                if (stop > n) {
                    stop = n;
                }
                let l = i;
                let r = mid;
                let k = i;
                while (l < mid && r < stop) {
                    let a = self.order.slice()[lo + l];
                    let b = self.order.slice()[lo + r];
                    let write out = tmp.slice_mut();
                    if (self.name_less(b, a)) {
                        out[k] = b;
                        r = r + 1;
                    } else {
                        out[k] = a;
                        l = l + 1;
                    }
                    k = k + 1;
                }
                while (l < mid) {
                    let write out = tmp.slice_mut();
                    out[k] = self.order.slice()[lo + l];
                    l = l + 1;
                    k = k + 1;
                }
                while (r < stop) {
                    let write out = tmp.slice_mut();
                    out[k] = self.order.slice()[lo + r];
                    r = r + 1;
                    k = k + 1;
                }
                i = i + width * 2;
            }
            let write back = self.order.slice_mut();
            let write c: usize = 0;
            while (c < n) {
                back[lo + c] = tmp.slice()[c];
                c = c + 1;
            }
            width = width * 2;
        }
    }

    // Lists the directory of the top handle and opens a level for it.
    trusted function load_level(write self): Result<void, OsError> {
        let top = self.handles.slice()[self.handles.len() - 1];
        let base = self.pool.len();
        match (list_entries_into(top, write self.pool)) {
            Err(e) => {
                return Err(e);
            },
            Ok(_) => {
            },
        }
        let start = self.order.len();
        let count = self.pool.len() - base;
        let write i: usize = 0;
        while (i < count) {
            self.order.push(base + i);
            i = i + 1;
        }
        self.sort_range(start, start + count);
        self.pool_bases.push(base);
        self.cursors.push(start);
        self.ends.push(start + count);
        return Ok(());
    }

    // Closes the top level and forgets its listing and its prefix.
    trusted function pop_level(write self): void {
        match (self.handles.pop()) {
            some(h) => {
                tn_os_close(h);
            },
            none => {
            },
        }
        let _ = self.cursors.pop();
        let _ = self.ends.pop();
        let write base: usize = 0;
        match (self.pool_bases.pop()) {
            some(b) => {
                base = b;
            },
            none => {
            },
        }
        while (self.pool.len() > base) {
            let _ = self.pool.pop();
        }
        let write keep: usize = 0;
        if (self.ends.len() > 0) {
            keep = self.ends.slice()[self.ends.len() - 1];
        }
        while (self.order.len() > keep) {
            let _ = self.order.pop();
        }
        let write plen: usize = 0;
        match (self.prefix_lens.pop()) {
            some(p) => {
                plen = p;
            },
            none => {
            },
        }
        while (self.prefix.len() > plen) {
            let _ = self.prefix.pop();
        }
    }

    function entry_path(read self, idx: usize): paths.Path {
        let bytes = array.Array<u8>.new();
        let write k: usize = 0;
        while (k < self.prefix.len()) {
            bytes.push(self.prefix.slice()[k]);
            k = k + 1;
        }
        if (self.prefix.len() > 0) {
            bytes.push(47);
        }
        let pv = self.pool.slice();
        let name = pv[idx].name.as_slice().as_bytes();
        let write j: usize = 0;
        while (j < name.len()) {
            bytes.push(name[j]);
            j = j + 1;
        }
        return paths.Path.from_bytes(bytes.slice());
    }

    // Opens the directory entry `idx` (of depth `depth`) and lists it, unless the depth limit forbids it.
    trusted function descend(write self, idx: usize, depth: usize): Result<void, WalkError> {
        if (self.has_max && depth >= self.max_depth) {
            return Ok(());
        }
        let name = array.Array<u8>.new();
        let pv = self.pool.slice();
        let source = pv[idx].name.as_slice().as_bytes();
        let write j: usize = 0;
        while (j < source.len()) {
            name.push(source[j]);
            j = j + 1;
        }
        let before = self.prefix.len();
        if (before > 0) {
            self.prefix.push(47);
        }
        let write k: usize = 0;
        while (k < name.len()) {
            self.prefix.push(name.slice()[k]);
            k = k + 1;
        }
        let top = self.handles.slice()[self.handles.len() - 1];
        let nv = name.slice();
        let h = tn_os_open(top, address_of(nv[0]), name.len(), FLAG_READ | FLAG_DIRECTORY);
        if (h < 0) {
            let failed = WalkError(paths.Path.from_bytes(self.prefix.slice()), error_of(h));
            while (self.prefix.len() > before) {
                let _ = self.prefix.pop();
            }
            return Err(failed);
        }
        self.handles.push(h);
        self.prefix_lens.push(before);
        match (self.load_level()) {
            Ok(_) => {
                return Ok(());
            },
            Err(e) => {
                let failed = WalkError(paths.Path.from_bytes(self.prefix.slice()), e);
                // The level never opened: close the handle and restore the prefix by hand.
                let _ = self.handles.pop();
                tn_os_close(h);
                let _ = self.prefix_lens.pop();
                while (self.prefix.len() > before) {
                    let _ = self.prefix.pop();
                }
                return Err(failed);
            },
        }
    }

    // The next step, or `none` when the walk is over.
    trusted function next(write self): WalkStep? {
        if (self.finished) {
            return none;
        }
        if (!self.started) {
            self.started = true;
            if (self.has_max && self.max_depth == 0) {
                self.finished = true;
                return none;
            }
            match (self.load_level()) {
                Ok(_) => {
                },
                Err(e) => {
                    self.finished = true;
                    return WalkStep.Failed(WalkError(paths.Path.from_bytes(self.prefix.slice()), e));
                },
            }
        }
        while (true) {
            if (self.pending) {
                self.pending = false;
                let pending_at = self.pending_index;
                let pending_depth = self.handles.len();
                let entered = try self.descend(pending_at, pending_depth) else (let failure) {
                    if (!self.skip_errors) {
                        self.finished = true;
                    }
                    return WalkStep.Failed(failure);
                };
            }
            if (self.cursors.len() == 0) {
                self.finished = true;
                return none;
            }
            let level = self.cursors.len() - 1;
            let c = self.cursors.slice()[level];
            if (c >= self.ends.slice()[level]) {
                self.pop_level();
                if (self.handles.len() == 0) {
                    self.finished = true;
                    return none;
                }
            } else {
                let write cursors = self.cursors.slice_mut();
                cursors[level] = c + 1;
                let idx = self.order.slice()[c];
                let kind = self.pool.slice()[idx].kind;
                let depth = level + 1;
                if (entry_is_directory(kind)) {
                    if (self.directories) {
                        self.pending = true;
                        self.pending_index = idx;
                        return WalkStep.Entry(WalkEntry(self.entry_path(idx), kind, depth));
                    }
                    let entered = try self.descend(idx, depth) else (let failure) {
                        if (!self.skip_errors) {
                            self.finished = true;
                        }
                        return WalkStep.Failed(failure);
                    };
                } else {
                    return WalkStep.Entry(WalkEntry(self.entry_path(idx), kind, depth));
                }
            }
        }
    }
}

Walker implements ops.Drop {
    trusted function drop(read self): void {
        let write i: usize = 0;
        while (i < self.handles.len()) {
            tn_os_close(self.handles.slice()[i]);
            i = i + 1;
        }
    }
}

// A directory: a handle to which every path is relative. Closing happens when it is dropped.
@trusted_access
// The runtime word of a lock kind: 1 shared, 2 exclusive (0 releases).
function lock_word(kind: LockKind): usize {
    match (kind) {
        .SharedLock => {
            return 1;
        },
        .ExclusiveLock => {
            return 2;
        },
    }
}

// A path holding the first `n` bytes of `bytes`.
function byte_path(read bytes: Slice<u8>, n: usize): paths.Path {
    let out = array.Array<u8>.new();
    let write i: usize = 0;
    while (i < n) {
        out.push(bytes[i]);
        i = i + 1;
    }
    return paths.Path.from_bytes(out.slice());
}

// Whether the last component of `bytes` names an entry: an empty one, `.` and `..` do not.
function names_entry(read bytes: Slice<u8>): bool {
    let end = bytes.len();
    while (end > 0 && bytes[end - 1] == 47) {
        end = end - 1;
    }
    let start = end;
    while (start > 0 && bytes[start - 1] != 47) {
        start = start - 1;
    }
    let len = end - start;
    if (len == 0) {
        return false;
    }
    if (len == 1 && bytes[start] == 46) {
        return false;
    }
    if (len == 2 && bytes[start] == 46 && bytes[start + 1] == 46) {
        return false;
    }
    return true;
}

// A write that made no progress on a file is a full device.
function write_failure(read e: cio.WriteAllError<OsError>): OsError {
    match (e) {
        .WriteZero => {
            return OsError.NoSpace;
        },
        .Source(inner) => {
            return inner;
        },
    }
}

// `Dir.remove_all` below `dir`: the entry is examined without following it, a directory is opened through
// `dir`'s verified handle, emptied and closed, then removed.
function remove_tree(read dir: Dir, read path: paths.PathSlice): Result<void, OsError> {
    let info = try dir.metadata(path) else (let e) {
        return Err(e);
    };
    if (!(info.kind is .DirectoryEntry)) {
        return dir.remove(path, Removal.FileOnly);
    }
    let sub = try dir.open_dir(path) else (let e) {
        return Err(e);
    };
    let entries = try sub.read_dir() else (let e) {
        return Err(e);
    };
    for entry of entries {
        match (remove_tree(sub, entry.name.as_slice())) {
            Ok(_) => {
            },
            Err(e) => {
                return Err(e);
            },
        }
    }
    match (sub.close()) {
        Ok(_) => {
        },
        Err(e) => {
            return Err(e);
        },
    }
    return dir.remove(path, Removal.EmptyDirOnly);
}

// A file `Dir.create_temp` created, open for reading and writing, and its path relative to that
// directory (section 2.43 item 3). Nothing removes the file when the value is dropped: the caller
// replaces, renames or removes it.
export struct TempFile {
    file: File,
    path: paths.Path,
}

// Creates a new file named `prefix` followed by sixteen hexadecimal digits under `dir`, exclusively,
// retrying with another name when one exists. The name is written to `name`.
trusted function create_temp_into(read dir: Dir, read prefix: paths.PathSlice, write name: array.Array<u8>): Result<File, OsError> {
    // An owned copy: no view of the caller's path stays live across the runtime calls below.
    let base = array.Array<u8>.new();
    for b of prefix.as_bytes() {
        base.push(b);
    }
    let write attempt: usize = 0;
    while (attempt < 64) {
        name.clear();
        for b of base {
            name.push(b);
        }
        let seed = tn_os_temp_seed();
        let write i: usize = 0;
        while (i < 16) {
            let digit = wrapping_cast<u8>((seed >> wrapping_cast<u64>(60 - 4 * i)) & 15);
            if (digit < 10) {
                name.push(48 + digit);
            } else {
                name.push(87 + digit);
            }
            i = i + 1;
        }
        let candidate = paths.Path.from_bytes(name.slice());
        attempt = attempt + 1;
        let file = try dir.open(candidate.as_slice(), Mode.Update { writes: .AtCursor, existing: .Fail, absent: .Create }) else (let e) {
            if (!(e is .AlreadyExists)) {
                return Err(e);
            }
            continue;
        };
        return Ok(file);
    }
    return Err(OsError.AlreadyExists);
}

export struct Dir {
    handle: i64,

    // Another handle to this same directory with its own enumeration state (Phase 51 section 2.33
    // item 6): a reopen, not a duplicate, so two listings never share a position, and the new handle
    // is not inherited by a child process. Closing either one leaves the other open.
    trusted function try_clone(read self): Result<Dir, OsError> {
        let r = tn_os_reopen(self.handle);
        if (r < 0) {
            return Err(error_of(r));
        }
        return Ok(Dir(r));
    }

    // Starts a walk of the directory `path` names (section 2.33). The single component `.` as the whole
    // path names this directory itself. Nothing is listed until the first `next`.
    trusted function walk<P: paths.AsPath>(read self, read path_arg: P, read options: WalkOptions): Result<Walker, OsError> {
        let read path = path_arg.as_path();
        let bytes = path.as_bytes();
        let write handle: i64 = 0 - 1;
        if (bytes.len() == 1 && bytes[0] == 46) {
            let r = tn_os_reopen(self.handle);
            if (r < 0) {
                return Err(error_of(r));
            }
            handle = r;
        } else {
            match (open_path(self.handle, path, FLAG_READ | FLAG_DIRECTORY)) {
                Ok(h) => {
                    handle = h;
                },
                Err(e) => {
                    return Err(e);
                },
            }
        }
        let write has_max = false;
        let write max_depth: usize = 0;
        match (options.max_depth) {
            some(n) => {
                has_max = true;
                max_depth = n;
            },
            none => {
            },
        }
        let handles = array.Array<i64>.new();
        handles.push(handle);
        let prefix_lens = array.Array<usize>.new();
        prefix_lens.push(0);
        let skip_errors = match (options.on_error) {
            .Stop => false,
            .Skip => true,
        };
        return Ok(Walker(handles, array.Array<usize>.new(), array.Array<usize>.new(), array.Array<usize>.new(), prefix_lens, array.Array<u8>.new(), array.Array<DirEntry>.new(), array.Array<usize>.new(), has_max, max_depth, options.directories, skip_errors, false, false, false, 0));
    }

    // Opens the directory `path` names, relative to this one.
    trusted function open_dir<P: paths.AsPath>(read self, read path_arg: P): Result<Dir, OsError> {
        let read path = path_arg.as_path();
        match (open_path(self.handle, path, FLAG_READ | FLAG_DIRECTORY)) {
            Ok(h) => {
                return Ok(Dir(h));
            },
            Err(e) => {
                return Err(e);
            },
        }
    }

    // Opens the file `path` names with `options`, relative to this directory.
    trusted function open<P: paths.AsPath>(read self, read path_arg: P, read mode: Mode): Result<File, OsError> {
        let read path = path_arg.as_path();
        let flags = try mode_flags(mode) else (let e) {
            return Err(e);
        };
        let append = (flags & FLAG_APPEND) != 0;
        let writes = (flags & (FLAG_WRITE | FLAG_APPEND)) != 0;
        match (open_path(self.handle, path, flags)) {
            Ok(h) => {
                return Ok(File(h, append, 0, writes));
            },
            Err(e) => {
                return Err(e);
            },
        }
    }

    // An existing file for reading.
    function open_read<P: paths.AsPath>(read self, read path_arg: P): Result<File, OsError> {
        let read path = path_arg.as_path();
        return self.open(path, Mode.Read);
    }

    // One directory; an existing name is `AlreadyExists` and a missing parent is `NotFound`.
    function create_dir<P: paths.AsPath>(read self, read path_arg: P): Result<void, OsError> {
        let read path = path_arg.as_path();
        return entry_op(self.handle, path, ENTRY_CREATE_DIR);
    }

    // Removes a file (`FileOnly`; a directory is `IsADirectory`) or an empty directory (`EmptyDirOnly`; a
    // non-empty one is `DirectoryNotEmpty`, a file `NotADirectory`).
    function remove<P: paths.AsPath>(read self, read path_arg: P, how: Removal): Result<void, OsError> {
        let read path = path_arg.as_path();
        match (how) {
            .FileOnly => {
                return entry_op(self.handle, path, ENTRY_REMOVE_FILE);
            },
            .EmptyDirOnly => {
                return entry_op(self.handle, path, ENTRY_REMOVE_DIR);
            },
        }
    }

    // Moves one entry inside this directory. The destination must not exist.
    function rename<P: paths.AsPath, Q: paths.AsPath>(read self, read from_arg: P, read to_arg: Q): Result<void, OsError> {
        let read from = from_arg.as_path();
        let read to = to_arg.as_path();
        return rename_path(self.handle, from, to, PAIR_RENAME);
    }

    // Size, kind, modification time and permissions of one entry. A final link is reported as `LinkEntry` and
    // never followed; a link in an earlier component is `EscapesRoot`.
    function metadata<P: paths.AsPath>(read self, read path_arg: P): Result<Metadata, OsError> {
        let read path = path_arg.as_path();
        return metadata_path_with(self.handle, path, false);
    }

    // Refuse even a final link, just as set_permissions does.
    function permissions<P: paths.AsPath>(read self, read path_arg: P): Result<Permissions, OsError> {
        let read path = path_arg.as_path();
        let info = try metadata_path_with(self.handle, path, true) else (let e) { return Err(e); };
        return Ok(info.permissions());
    }

    // Changes the read-only fact or, on POSIX, the permission mode, on the verified entry (section 2.31 item 2).
    function set_permissions<P: paths.AsPath>(read self, read path_arg: P, read permissions: Permissions): Result<void, OsError> {
        let read path = path_arg.as_path();
        return permissions_path(self.handle, path, permissions);
    }

    // Sets the access and modification times of the entry `path` names (section 2.44 item 2); a time that is
    // `none` is left unchanged. A link is `EscapesRoot`. Windows keeps 100-nanosecond resolution.
    function set_times<P: paths.AsPath>(read self, read path_arg: P, read times: FileTimes): Result<void, OsError> {
        let read path = path_arg.as_path();
        return times_path(self.handle, path, times);
    }

    // Gives the file `existing` a second name `new_path` (section 2.46): both names reach the same file, and
    // removing one leaves the other. `existing` must be a regular file (`IsADirectory` for a directory, a link
    // is `EscapesRoot`), `new_path` must not exist (`AlreadyExists`), and both stay inside this root.
    function hard_link<P: paths.AsPath, Q: paths.AsPath>(read self, read existing_arg: P, read new_arg: Q): Result<void, OsError> {
        let read existing = existing_arg.as_path();
        let read new_path = new_arg.as_path();
        let source = try self.metadata(existing) else (let e) {
            return Err(e);
        };
        if (source.kind is .DirectoryEntry) {
            return Err(OsError.IsADirectory);
        }
        if (source.kind is .LinkEntry) {
            return Err(OsError.EscapesRoot);
        }
        return rename_path(self.handle, existing, new_path, PAIR_HARD_LINK);
    }

    // Makes `link` a symbolic link whose stored text is `target` (section 2.31 item 4). Nothing follows it.
    function symlink<P: paths.AsPath, Q: paths.AsPath>(read self, read target_arg: P, read link_arg: Q, kind: LinkKind): Result<void, OsError> {
        let read target = target_arg.as_path();
        let read link = link_arg.as_path();
        return symlink_path(self.handle, target, link, kind);
    }

    // The stored text of a link, exactly as it was written (Windows separators are reported as `/`).
    function read_link<P: paths.AsPath>(read self, read path_arg: P): Result<paths.Path, OsError> {
        let read path = path_arg.as_path();
        return read_link_path(self.handle, path);
    }

    // The entries of this directory with their kinds, without `.` and `..`, in an unspecified order. It does not
    // recurse; a link is listed as `LinkEntry` under its own name and is not opened.
    trusted function read_dir(read self): Result<array.Array<DirEntry>, OsError> {
        let out = array.Array<DirEntry>.new();
        match (list_entries_into(self.handle, write out)) {
            Err(e) => {
                return Err(e);
            },
            Ok(_) => {
            },
        }
        return Ok(out);
    }

    // Opens, reads to the end of the file or the cap, and closes.
    function read_file<P: paths.AsPath>(read self, read path_arg: P, limit: cio.ByteLimit): Result<array.Array<u8>, ReadFileError> {
        let read path = path_arg.as_path();
        let file = try self.open_read(path) else (let error) {
            return Err(ReadFileError.Open(error));
        };
        let bytes = try aio.read_to_end(write file, limit) else (let error) {
            return Err(ReadFileError.Read(error));
        };
        return Ok(bytes);
    }

    // Creates or truncates the file, writes every byte, and closes it in every case (section 2.39
    // item 1): a failed close after a successful write is the error; when both fail the write
    // error wins. A successful close is not a durability promise (item 4).
    function write_file<P: paths.AsPath>(read self, read path_arg: P, read data: Slice<u8>): Result<void, WriteFileError> {
        let read path = path_arg.as_path();
        let file = try self.open(path, Mode.Write { writes: .AtCursor, existing: .Truncate, absent: .Create }) else (let error) {
            return Err(WriteFileError.Open(error));
        };
        let written = cio.write_all(write file, data);
        let closed = file.close();
        match (written) {
            Err(e) => {
                return Err(WriteFileError.Write(e));
            },
            Ok(_) => {
            },
        }
        match (closed) {
            Err(e) => {
                return Err(WriteFileError.Write(cio.WriteAllError.Source(e)));
            },
            Ok(_) => {
                return Ok(());
            },
        }
    }

    // Creates the directory `path` names and every missing directory before it (section 2.42 item 1). An
    // existing directory is not an error; an existing entry of another kind is `AlreadyExists` at the end
    // of the path and `NotADirectory` before it, and a link is `EscapesRoot`.
    trusted function create_dir_all<P: paths.AsPath>(read self, read path_arg: P): Result<void, OsError> {
        let read path = path_arg.as_path();
        let bytes = path.as_bytes();
        let n = bytes.len();
        if (n == 0 || bytes[0] == 47) {
            return Err(OsError.InvalidPath);
        }
        let write start: usize = 0;
        let write i: usize = 0;
        while (i <= n) {
            if (i == n || bytes[i] == 47) {
                let len = i - start;
                let dot = len == 1 && bytes[start] == 46;
                let dotdot = len == 2 && bytes[start] == 46 && bytes[start + 1] == 46;
                if (len > 0 && !dot && !dotdot) {
                    let prefix = byte_path(bytes, i);
                    match (self.create_dir(prefix.as_slice())) {
                        Ok(_) => {
                        },
                        Err(e) => {
                            if (!(e is .AlreadyExists)) {
                                return Err(e);
                            }
                            let info = try self.metadata(prefix.as_slice()) else (let failure) {
                                return Err(failure);
                            };
                            match (info.kind) {
                                .DirectoryEntry => {
                                },
                                .LinkEntry => {
                                    return Err(OsError.EscapesRoot);
                                },
                                _ => {
                                    if (i == n) {
                                        return Err(OsError.AlreadyExists);
                                    }
                                    return Err(OsError.NotADirectory);
                                },
                            }
                        },
                    }
                }
                start = i + 1;
            }
            i = i + 1;
        }
        return Ok(());
    }

    // Removes the entry `path` names and, for a directory, everything beneath it, depth first
    // (section 2.42 item 2). A link is removed itself and never followed; a directory replaced by a link
    // during the walk is `EscapesRoot`, because each level is opened through the verified handle of the
    // level above. An empty last component, `.` or `..` is `InvalidPath` before anything is removed.
    trusted function remove_all<P: paths.AsPath>(read self, read path_arg: P): Result<void, OsError> {
        let read path = path_arg.as_path();
        if (!names_entry(path.as_bytes())) {
            return Err(OsError.InvalidPath);
        }
        return remove_tree(self, path);
    }

    // Copies the bytes of the file `from` names into `to`, creating `to` or overwriting it, then gives `to`
    // the permissions of `from` (section 2.42 item 3). Returns the number of bytes copied. The destination is
    // opened without truncation and cut to the copied length at the end, so copying a file onto itself
    // leaves it unchanged. A directory source is `IsADirectory`.
    function copy_file<P: paths.AsPath, Q: paths.AsPath>(read self, read from_arg: P, read to_arg: Q): Result<usize, OsError> {
        let read from = from_arg.as_path();
        let read to = to_arg.as_path();
        let source = try self.open_read(from) else (let e) {
            return Err(e);
        };
        let info = try self.metadata(from) else (let e) {
            return Err(e);
        };
        let target = try self.open(to, Mode.Write { writes: .AtCursor, existing: .Keep, absent: .Create }) else (let e) {
            return Err(e);
        };
        let scratch = array.Array<u8>.new();
        scratch.resize(65536, 0);
        let write total: usize = 0;
        while (true) {
            let n = try source.read_bytes(write scratch.slice_mut()) else (let e) {
                return Err(e);
            };
            if (n == 0) {
                break;
            }
            match (cio.write_all(write target, scratch.slice()[0..n])) {
                Ok(_) => {
                },
                Err(e) => {
                    return Err(write_failure(e));
                },
            }
            total = total + n;
        }
        match (target.set_len(total)) {
            Ok(_) => {
            },
            Err(e) => {
                return Err(e);
            },
        }
        match (target.close()) {
            Ok(_) => {
            },
            Err(e) => {
                return Err(e);
            },
        }
        match (self.set_permissions(to, info.permissions())) {
            Ok(_) => {
            },
            Err(e) => {
                return Err(e);
            },
        }
        return Ok(total);
    }

    // Moves `from` onto `to`, replacing an existing `to` in one step, so a reader sees the old entry or the new
    // one and never neither (section 2.43 item 1). `from` must not be a directory and an existing `to` must not
    // be one (`IsADirectory`); a missing `to` is simply created. Links are not followed.
    function replace<P: paths.AsPath, Q: paths.AsPath>(read self, read from_arg: P, read to_arg: Q): Result<void, OsError> {
        let read from = from_arg.as_path();
        let read to = to_arg.as_path();
        let source = try self.metadata(from) else (let e) {
            return Err(e);
        };
        if (source.kind is .DirectoryEntry) {
            return Err(OsError.IsADirectory);
        }
        match (self.metadata(to)) {
            Ok(target) => {
                if (target.kind is .DirectoryEntry) {
                    return Err(OsError.IsADirectory);
                }
            },
            Err(e) => {
                if (!(e is .NotFound)) {
                    return Err(e);
                }
            },
        }
        return rename_path(self.handle, from, to, PAIR_REPLACE);
    }

    // Makes the creations, removals and renames inside this directory durable (`fsync` on the directory
    // handle on POSIX; on Windows the file system journals them and the call does nothing). Section 2.43
    // item 2.
    trusted function sync(read self): Result<void, OsError> {
        let r = tn_os_sync_dir(self.handle);
        if (r < 0) {
            return Err(error_of(r));
        }
        return Ok(());
    }

    // Creates a new file whose name is `prefix` followed by sixteen hexadecimal digits, exclusively, open for
    // reading and writing (section 2.43 item 3). `prefix` may name a directory below this one.
    function create_temp<P: paths.AsPath>(read self, read prefix_arg: P): Result<TempFile, OsError> {
        let read prefix = prefix_arg.as_path();
        let name = array.Array<u8>.new();
        let file = try create_temp_into(self, prefix, write name) else (let e) {
            return Err(e);
        };
        return Ok(TempFile(file, paths.Path.from_bytes(name.slice())));
    }

    // Replaces the file `path` names with `data` so that a reader, or a crash, sees the old content or the new
    // one and never a part (section 2.43 item 4): the data goes to a new temporary file beside it, which is
    // synced, closed and moved onto `path` with `replace`, then the directory is synced. On a failure the
    // temporary file is removed and `path` is untouched.
    trusted function write_file_atomic<P: paths.AsPath>(read self, read path_arg: P, read data: Slice<u8>): Result<void, OsError> {
        let read path = path_arg.as_path();
        let bytes = path.as_bytes();
        let n = bytes.len();
        if (n == 0 || bytes[n - 1] == 47 || !names_entry(bytes)) {
            return Err(OsError.InvalidPath);
        }
        let start = n;
        while (start > 0 && bytes[start - 1] != 47) {
            start = start - 1;
        }
        let prefix = array.Array<u8>.new();
        let write i: usize = 0;
        while (i < start) {
            prefix.push(bytes[i]);
            i = i + 1;
        }
        prefix.push(46);
        while (i < n) {
            prefix.push(bytes[i]);
            i = i + 1;
        }
        prefix.push(46);
        prefix.push(116);
        prefix.push(109);
        prefix.push(112);
        prefix.push(45);
        let prefix_path = paths.Path.from_bytes(prefix.slice());
        let name = array.Array<u8>.new();
        let file = try create_temp_into(self, prefix_path.as_slice(), write name) else (let e) {
            return Err(e);
        };
        let temp = paths.Path.from_bytes(name.slice());
        let written = cio.write_all(write file, data);
        let synced = file.sync_all();
        let closed = file.close();
        match (written) {
            Err(e) => {
                let _ = self.remove(temp.as_slice(), Removal.FileOnly);
                return Err(write_failure(e));
            },
            Ok(_) => {
            },
        }
        match (synced) {
            Err(e) => {
                let _ = self.remove(temp.as_slice(), Removal.FileOnly);
                return Err(e);
            },
            Ok(_) => {
            },
        }
        match (closed) {
            Err(e) => {
                let _ = self.remove(temp.as_slice(), Removal.FileOnly);
                return Err(e);
            },
            Ok(_) => {
            },
        }
        match (self.replace(temp.as_slice(), path)) {
            Err(e) => {
                let _ = self.remove(temp.as_slice(), Removal.FileOnly);
                return Err(e);
            },
            Ok(_) => {
            },
        }
        if (start == 0) {
            return self.sync();
        }
        let parent = byte_path(bytes, start - 1);
        let dir = try self.open_dir(parent.as_slice()) else (let e) {
            return Err(e);
        };
        let synced_dir = dir.sync();
        let closed_dir = dir.close();
        match (synced_dir) {
            Err(e) => {
                return Err(e);
            },
            Ok(_) => {
            },
        }
        return closed_dir;
    }

    // Watches the directory `path` names beneath this one (section 2.36 item 1). The watcher owns a handle of its
    // own, so this `Dir` may be closed while it lives.
    trusted function watch<P: paths.AsPath>(read self, read path_arg: P, read options: WatchOptions): Result<Watcher, OsError> {
        let read path = path_arg.as_path();
        let bytes = path.as_bytes();
        let starts = array.Array<usize>.new();
        let ends = array.Array<usize>.new();
        let write walk = Walk.start(self.handle);
        let write from: usize = 0;
        let write to: usize = 0;
        match (resolve_parent(self.handle, path, write starts, write ends, write walk, write from, write to)) {
            Err(e) => {
                return Err(e);
            },
            Ok(_) => {
            },
        }
        let write recursive: i64 = 0;
        if (options.recursive) {
            recursive = 1;
        }
        let h = tn_os_watch_open(walk.top(), address_of(bytes[from]), to - from, recursive);
        if (h < 0) {
            return Err(error_of(h));
        }
        return Ok(Watcher(h));
    }

    // Closes the directory, reporting the error the close itself may produce.
    trusted function close(move self): Result<void, OsError> {
        let h = self.handle;
        self.handle = 0 - 1;
        if (h < 0) {
            return Ok(());
        }
        let r = tn_os_close(h);
        if (r < 0) {
            return Err(error_of(r));
        }
        return Ok(());
    }
}

Dir implements ops.Drop {
    trusted function drop(read self): void {
        if (self.handle >= 0) {
            tn_os_close(self.handle);
        }
    }
}

// An open file. The cursor belongs to the file, not to the operating system: `read_bytes` and
// `write_bytes` use and advance it, while the positional operations leave it alone. A file
// opened for append writes at the end whatever the cursor says.
@trusted_access
export struct File {
    handle: i64,
    append: bool,
    cursor: usize,
    // Opened with a write or append intent. A file that cannot write has nothing to make
    // durable, so `sync_all` and `sync_data` succeed on it without calling the system.
    writes: bool,

    // The length in bytes.
    trusted function len(read self): Result<usize, OsError> {
        let info = array.Array<usize>.new();
        info.resize(4, 0);
        let r = stat_into(self.handle, write info.slice_mut());
        if (r < 0) {
            return Err(error_of(r));
        }
        return Ok(info.slice()[0]);
    }

    trusted function metadata(read self): Result<Metadata, OsError> {
        let words = array.Array<usize>.new();
        words.resize(6, 0);
        let r = stat_handle_into(self.handle, write words.slice_mut());
        if (r < 0) { return Err(error_of(r)); }
        return Ok(metadata_from_words(words.slice()));
    }

    function permissions(read self): Result<Permissions, OsError> {
        let info = try self.metadata() else (let e) { return Err(e); };
        return Ok(info.permissions());
    }

    // Changes the read-only fact or, on POSIX, the mode of this open file (section 2.31 item 2).
    trusted function set_permissions(read self, read permissions: Permissions): Result<void, OsError> {
        let flags = try permission_flags(permissions) else (let e) {
            return Err(e);
        };
        let r = tn_os_set_permissions_h(self.handle, permission_mode(permissions), flags);
        if (r < 0) {
            return Err(error_of(r));
        }
        return Ok(());
    }

    // Sets the length: shorter truncates, longer extends with zeros. The file must be open for
    // writing; the cursor does not move.
    trusted function set_len(read self, size: usize): Result<void, OsError> {
        let r = tn_os_set_len(self.handle, size);
        if (r < 0) {
            return Err(error_of(r));
        }
        return Ok(());
    }

    // Asks the system to write the file's data and metadata to the storage device and waits
    // for it (`fsync`, `FlushFileBuffers`). This is the durability call: `flush` and `close`
    // promise none.
    trusted function sync_all(read self): Result<void, OsError> {
        if (!self.writes) {
            return Ok(());
        }
        let r = tn_os_sync(self.handle);
        if (r < 0) {
            return Err(error_of(r));
        }
        return Ok(());
    }

    // Waits until this handle holds a whole-file lock of `kind` (section 2.45): many shared locks or one
    // exclusive lock at a time, across handles and processes. A handle holds one lock: locking a handle that
    // already holds one is not portable (POSIX changes the kind, Windows takes a second lock), so `unlock`
    // first. The lock is released by `unlock` or when the file is closed.
    trusted function lock(read self, kind: LockKind): Result<void, OsError> {
        let r = tn_os_lock(self.handle, lock_word(kind), 1);
        if (r < 0) {
            return Err(error_of(r));
        }
        return Ok(());
    }

    // As `lock`, without waiting: `false` when another handle holds a conflicting lock.
    trusted function try_lock(read self, kind: LockKind): Result<bool, OsError> {
        let r = tn_os_lock(self.handle, lock_word(kind), 0);
        if (r < 0) {
            return Err(error_of(r));
        }
        return Ok(r == 0);
    }

    // Releases the lock this handle holds; releasing when none is held is not an error.
    trusted function unlock(read self): Result<void, OsError> {
        let r = tn_os_lock(self.handle, 0, 1);
        if (r < 0) {
            return Err(error_of(r));
        }
        return Ok(());
    }

    // As `sync_all`, but the system may skip metadata that is not needed to read the data
    // back (`fdatasync` on Linux). On Windows it is `sync_all`.
    trusted function sync_data(read self): Result<void, OsError> {
        if (!self.writes) {
            return Ok(());
        }
        let r = tn_os_sync_data(self.handle);
        if (r < 0) {
            return Err(error_of(r));
        }
        return Ok(());
    }

    function position(read self): usize {
        return self.cursor;
    }

    function set_position(write self, at: usize): void {
        self.cursor = at;
    }

    // Closes the file, reporting the error the close itself may produce.
    trusted function close(move self): Result<void, OsError> {
        let h = self.handle;
        self.handle = 0 - 1;
        if (h < 0) {
            return Ok(());
        }
        let r = tn_os_close(h);
        if (r < 0) {
            return Err(error_of(r));
        }
        return Ok(());
    }
}

File implements ops.Drop, cio.Reader<OsError>, cio.Writer<OsError>, cio.Flush<OsError>, cio.ReadAt<OsError>, cio.WriteAt<OsError> {
    trusted function drop(read self): void {
        if (self.handle >= 0) {
            tn_os_close(self.handle);
        }
    }

    trusted function read_bytes(write self, write buffer: Slice<u8>): Result<usize, OsError> {
        let n = buffer.len();
        if (n == 0) {
            return Ok(0);
        }
        let r = tn_os_read_at(self.handle, self.cursor, address_of(buffer[0]), n);
        if (r < 0) {
            return Err(error_of(r));
        }
        let got = count_of(r);
        self.cursor = self.cursor + got;
        return Ok(got);
    }

    function read_vectored(write self, write buffers: Slice<Slice<u8>>): Result<usize, OsError> {
        let write total: usize = 0;
        for part of buffers {
            match (self.read_bytes(write part)) {
                Ok(n) => {
                    total = total + n;
                    if (n < part.len()) {
                        return Ok(total);
                    }
                },
                Err(e) => {
                    if (total == 0) {
                        return Err(e);
                    }
                    return Ok(total);
                },
            }
        }
        return Ok(total);
    }

    trusted function write_bytes(write self, read data: Slice<u8>): Result<usize, OsError> {
        let n = data.len();
        if (n == 0) {
            return Ok(0);
        }
        let r = if (self.append) {
            tn_os_append(self.handle, address_of(data[0]), n)
        } else {
            tn_os_write_at(self.handle, self.cursor, address_of(data[0]), n)
        };
        if (r < 0) {
            return Err(error_of(r));
        }
        let put = count_of(r);
        if (!self.append) {
            self.cursor = self.cursor + put;
        }
        return Ok(put);
    }

    function write_vectored(write self, read buffers: Slice<Slice<u8>>): Result<usize, OsError> {
        let write total: usize = 0;
        for part of buffers {
            match (self.write_bytes(part)) {
                Ok(n) => {
                    total = total + n;
                },
                Err(e) => {
                    if (total == 0) {
                        return Err(e);
                    }
                    return Ok(total);
                },
            }
        }
        return Ok(total);
    }

    // A `File` keeps no user-space buffer, so there is nothing to flush. Durability is
    // `sync_all` / `sync_data`.
    function flush(write self): Result<void, OsError> {
        return Ok(());
    }

    trusted function read_at(read self, offset: u64, write buffer: Slice<u8>): Result<usize, OsError> {
        let n = buffer.len();
        if (n == 0) {
            return Ok(0);
        }
        let r = tn_os_read_at(self.handle, offset, address_of(buffer[0]), n);
        if (r < 0) {
            return Err(error_of(r));
        }
        return Ok(count_of(r));
    }

    function read_at_vectored(read self, offset: u64, write buffers: Slice<Slice<u8>>): Result<usize, OsError> {
        let write total: usize = 0;
        for part of buffers {
            match (self.read_at(offset + total, write part)) {
                Ok(n) => {
                    total = total + n;
                    if (n < part.len()) {
                        return Ok(total);
                    }
                },
                Err(e) => {
                    if (total == 0) {
                        return Err(e);
                    }
                    return Ok(total);
                },
            }
        }
        return Ok(total);
    }

    // An append-mode file has no position to write at: a positioned write is `InvalidMode`.
    trusted function write_at(read self, offset: u64, read data: Slice<u8>): Result<usize, OsError> {
        if (self.append) {
            return Err(OsError.InvalidMode);
        }
        let n = data.len();
        if (n == 0) {
            return Ok(0);
        }
        let r = tn_os_write_at(self.handle, offset, address_of(data[0]), n);
        if (r < 0) {
            return Err(error_of(r));
        }
        return Ok(count_of(r));
    }

    function write_at_vectored(read self, offset: u64, read buffers: Slice<Slice<u8>>): Result<usize, OsError> {
        let write total: usize = 0;
        for part of buffers {
            match (self.write_at(offset + total, part)) {
                Ok(n) => {
                    total = total + n;
                },
                Err(e) => {
                    if (total == 0) {
                        return Err(e);
                    }
                    return Ok(total);
                },
            }
        }
        return Ok(total);
    }
}

// Directory watching (Phase 51 section 2.36).
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_watch_open(read parent: i64, read name: usize, read len: usize, read recursive: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_watch_next(read handle: i64, read timeout_ms: i64, read token: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_watch_name_len(read handle: i64, read which: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_watch_name_copy(read handle: i64, read which: i64, read dest: usize, read cap: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_watch_close(read handle: i64): i64;

export enum WatchScope { Direct, Recursive }

export struct WatchOptions {
    recursive: bool,

    function default(): WatchOptions { return WatchOptions(false); }

    function scope(mode: WatchScope): WatchOptions {
        match (mode) {
            .Direct => { return WatchOptions(false); },
            .Recursive => { return WatchOptions(true); },
        }
    }
}

// A change below the watched directory; paths are relative to it, with `/` separators. Events are hints
// (section 2.36 item 2): `Overflow` means some were lost and the caller should rescan.
export enum WatchEvent {
    Created(paths.Path),
    Removed(paths.Path),
    Modified(paths.Path),
    Renamed(paths.Path, paths.Path),
    Overflow,
}

export enum WatchError {
    Os(OsError),
    TimedOut,
    Cancelled,
    // The watched directory is gone (or was replaced); the watcher reports nothing more.
    InvalidState,
}

function watch_error(read code: i64): WatchError {
    if (code == 0 - 100) {
        return WatchError.TimedOut;
    }
    if (code == 0 - 101) {
        return WatchError.Cancelled;
    }
    if (code == 0 - 102) {
        return WatchError.InvalidState;
    }
    return WatchError.Os(error_of(code));
}

// The span a deadline has left in whole milliseconds, rounded up and clamped.
function watch_millis(deadline: time.Deadline): i64 {
    let nanos = deadline.remaining().as_nanos();
    let ms = nanos / 1000000;
    if (nanos % 1000000 != 0) {
        ms = ms + 1;
    }
    let cap: u64 = 2147483646;
    if (ms > cap) {
        ms = cap;
    }
    let value = try try_cast<i64>(ms) else {
        return 2147483646;
    };
    return value;
}

trusted function watch_name_into(handle: i64, which: i64, write out: Slice<u8>): i64 {
    return tn_os_watch_name_copy(handle, which, address_of(out[0]), out.len());
}

function watch_name(handle: i64, which: i64): paths.Path {
    let n = tn_os_watch_name_len(handle, which);
    let size = try try_cast<usize>(n) else {
        return paths.Path.from_str(\"\");
    };
    if (size == 0) {
        return paths.Path.from_str(\"\");
    }
    let write bytes = array.Array<u8>.new();
    bytes.resize(size, 0);
    watch_name_into(handle, which, write bytes.slice_mut());
    return paths.Path.from_bytes(bytes.slice());
}

trusted function watch_next(handle: i64, timeout: i64, token: i64): Result<WatchEvent, WatchError> {
    let r = tn_os_watch_next(handle, timeout, token);
    if (r < 0) {
        return Err(watch_error(r));
    }
    if (r == 1) {
        return Ok(WatchEvent.Created(watch_name(handle, 0)));
    }
    if (r == 2) {
        return Ok(WatchEvent.Removed(watch_name(handle, 0)));
    }
    if (r == 3) {
        return Ok(WatchEvent.Modified(watch_name(handle, 0)));
    }
    if (r == 4) {
        return Ok(WatchEvent.Renamed(watch_name(handle, 0), watch_name(handle, 1)));
    }
    return Ok(WatchEvent.Overflow);
}

@trusted_access
export struct Watcher {
    handle: i64,

    trusted function next(write self): Result<WatchEvent, WatchError> {
        return watch_next(self.handle, -1, 0);
    }

    trusted function next_until(write self, deadline: time.Deadline): Result<WatchEvent, WatchError> {
        return watch_next(self.handle, watch_millis(deadline), 0);
    }

    trusted function next_cancellable(write self, read token: cancel.CancelToken, deadline: time.Deadline): Result<WatchEvent, WatchError> {
        return watch_next(self.handle, watch_millis(deadline), token.handle);
    }

    // Ends the watcher, releasing every resource also after a failure, and reports the first real
    // teardown failure (section 2.39 item 2). The handle is given up first, so the drop of the
    // consumed watcher does nothing.
    trusted function close(move self): Result<void, OsError> {
        let h = self.handle;
        self.handle = -1;
        if (h < 0) {
            return Ok(());
        }
        let r = tn_os_watch_close(h);
        if (r < 0) {
            return Err(error_of(r));
        }
        return Ok(());
    }
}

Watcher implements ops.Drop {
    trusted function drop(read self): void {
        if (self.handle >= 0) {
            tn_os_watch_close(self.handle);
        }
    }
}

";

/// `std.path` - paths as bytes with explicit text encodings (Phase 51 section 2.13).
/// `std.cli` (Phase 50 section 5.14, rev 117): the command-line parser.
pub const STD_CLI: &str = "\
import alloc.array as array;
import alloc.string as text;
import core.parse as parse;
import std.env as env;
import std.path as paths;

// The bytes as a `string` view, for `FromText`. Callers check that the bytes are UTF-8 first; the
// view lives no longer than the bytes it points at.
// The two words of a `string`.
struct StringWords {
    base: usize,
    length: usize,
}

trusted function parse_text<T: parse.FromText>(read bytes: Slice<u8>): Result<T, parse.ParseError> {
    if (bytes.len() == 0) {
        return T.from_text(\"\");
    }
    let words = StringWords(address_of(bytes[0]), bytes.len());
    let view = Ptr<string>.from_address(address_of(words)).raw_read();
    return T.from_text(view);
}

function is_utf8(read bytes: Slice<u8>): bool {
    match (text.StringSlice.from_utf8(bytes)) {
        Ok(_) => { return true; },
        Err(_) => { return false; },
    }
}

// Phase 50 section 5.14 (rev 117): a command-line parser. `Parser` is the declaration (built by
// chaining), `Matches` the result of one parse. Arguments are read in the exact form (`args_os`), so a
// positional or a value that is not UTF-8 is kept as an exact `Path`; only the typed getters need text.
export enum CliError {
    // A declaration the builder could not accept (an empty or repeated name, a long name that starts
    // with `-` or holds `=`, a short name that is not one ASCII letter or digit); names it.
    BadDeclaration(paths.Path),
    UnknownOption(paths.Path),
    // An option at the end of the arguments, with no value after it.
    MissingValue(paths.Path),
    // `--flag=value` for a flag, which takes no value.
    UnexpectedValue(paths.Path),
    MissingPositional(paths.Path),
    ExtraPositional(paths.Path),
}

// Why a typed getter has no value.
export enum ValueError {
    // The name was never declared.
    Undeclared,
    // Declared, but not given.
    Absent,
    NotText,
    Parse(parse.ParseError),
}

export struct Spec {
    long: paths.Path,
    // The short letter as a byte, or 0 for none.
    short: u8,
    takes_value: bool,
}

// One option seen on the command line: which spec, and its value (empty for a flag).
export struct Hit {
    spec: usize,
    value: paths.Path,
}

export struct Parser {
    program: paths.Path,
    specs: array.Array<Spec>,
    positionals: array.Array<paths.Path>,
    bad: array.Array<paths.Path>,

    function new(program: string): Parser {
        return Parser(paths.Path.from_str(program), array.Array<Spec>.new(), array.Array<paths.Path>.new(),
                      array.Array<paths.Path>.new());
    }

    // `--long`, and `-s` when `short` is one letter or digit (`\"\"` for none). Takes no value.
    function flag = overload { long_flag, named_flag };

    function long_flag(move self, long: string): Parser {
        return self.declare(long, \"\", false);
    }

    function named_flag(move self, long: string, short: string): Parser {
        return self.declare(long, short, false);
    }

    // `--long value`, `--long=value`, `-s value` or `-svalue`.
    function option = overload { long_option, named_option };

    function long_option(move self, long: string): Parser {
        return self.declare(long, \"\", true);
    }

    function named_option(move self, long: string, short: string): Parser {
        return self.declare(long, short, true);
    }

    // A required positional, filled in declaration order.
    function positional(move self, name: string): Parser {
        let p = self;
        let key = paths.Path.from_str(name);
        if (key.is_empty() || p.has_name(key.as_slice())) {
            p.bad.push(key);
        } else {
            p.positionals.push(key);
        }
        return p;
    }

    function declare(move self, long: string, short: string, takes_value: bool): Parser {
        let p = self;
        let key = paths.Path.from_str(long);
        let letter = paths.Path.from_str(short);
        let lb = key.as_slice().as_bytes();
        let sb = letter.as_slice().as_bytes();
        let ok = lb.len() > 0 && lb[0] != 45 && !contains(lb, 61) && !p.has_name(key.as_slice());
        let code: u8 = 0;
        if (sb.len() == 1 && is_alnum(sb[0]) && p.find_short(sb[0]) == p.specs.len()) {
            code = sb[0];
        } else {
            if (sb.len() != 0) {
                ok = false;
            }
        }
        if (ok) {
            p.specs.push(Spec(key, code, takes_value));
        } else {
            p.bad.push(key);
        }
        return p;
    }

    function has_name(read self, read name: paths.PathSlice): bool {
        if (self.find_long(name) != self.specs.len()) {
            return true;
        }
        for p of self.positionals.slice() {
            if (p.as_slice().equals(name)) {
                return true;
            }
        }
        return false;
    }

    // The spec index of `--name`, or `specs.len()`.
    function find_long(read self, read name: paths.PathSlice): usize {
        let i: usize = 0;
        let specs = self.specs.slice();
        while (i < specs.len()) {
            if (specs[i].long.as_slice().equals(name)) {
                return i;
            }
            i = i + 1;
        }
        return i;
    }

    function find_short(read self, letter: u8): usize {
        let i: usize = 0;
        let specs = self.specs.slice();
        while (i < specs.len()) {
            if (specs[i].short == letter) {
                return i;
            }
            i = i + 1;
        }
        return i;
    }

    // Parses the process arguments (`args_os`); the first, the program name, is skipped.
    function parse(read self, read environment: env.EnvironmentView): Result<Matches, CliError> {
        let args = environment.args_os();
        return self.parse_from(args);
    }

    // Parses `args`, whose first element is the program name and is skipped.
    function parse_from(read self, read args: array.Array<paths.Path>): Result<Matches, CliError> {
        if (!self.bad.is_empty()) {
            return Err(CliError.BadDeclaration(self.bad.slice()[0].as_slice().to_path()));
        }
        let hits = array.Array<Hit>.new();
        let given = array.Array<paths.Path>.new();
        let all = args.slice();
        let n = all.len();
        let nspecs = self.specs.len();
        let only_positional = false;
        let i: usize = 1;
        while (i < n) {
            let arg = all[i].as_slice();
            let b = arg.as_bytes();
            if (only_positional || b.len() < 2 || b[0] != 45) {
                given.push(arg.to_path());
                i = i + 1;
                continue;
            }
            if (b.len() == 2 && b[1] == 45) {
                only_positional = true;
                i = i + 1;
                continue;
            }
            if (b[1] == 45) {
                let eq = index_of(b, 61, 2);
                let name = sub(b, 2, eq);
                let k = self.find_long(name.as_slice());
                if (k == nspecs) {
                    return Err(CliError.UnknownOption(arg.to_path()));
                }
                if (self.specs.slice()[k].takes_value) {
                    if (eq < b.len()) {
                        hits.push(Hit(k, sub(b, eq + 1, b.len())));
                    } else {
                        if (i + 1 >= n) {
                            return Err(CliError.MissingValue(arg.to_path()));
                        }
                        i = i + 1;
                        hits.push(Hit(k, all[i].as_slice().to_path()));
                    }
                } else {
                    if (eq < b.len()) {
                        return Err(CliError.UnexpectedValue(name));
                    }
                    hits.push(Hit(k, paths.Path.new()));
                }
                i = i + 1;
                continue;
            }
            // A group of short names: flags, and at most one option that takes the rest of the group,
            // or the next argument, as its value.
            let j: usize = 1;
            while (j < b.len()) {
                let k = self.find_short(b[j]);
                if (k == nspecs) {
                    return Err(CliError.UnknownOption(sub(b, j, j + 1)));
                }
                if (self.specs.slice()[k].takes_value) {
                    if (j + 1 < b.len()) {
                        hits.push(Hit(k, sub(b, j + 1, b.len())));
                    } else {
                        if (i + 1 >= n) {
                            return Err(CliError.MissingValue(sub(b, j, j + 1)));
                        }
                        i = i + 1;
                        hits.push(Hit(k, all[i].as_slice().to_path()));
                    }
                    j = b.len();
                } else {
                    hits.push(Hit(k, paths.Path.new()));
                    j = j + 1;
                }
            }
            i = i + 1;
        }
        let wanted = self.positionals.len();
        if (given.len() < wanted) {
            return Err(CliError.MissingPositional(self.positionals.slice()[given.len()].as_slice().to_path()));
        }
        if (given.len() > wanted) {
            return Err(CliError.ExtraPositional(given.slice()[wanted].as_slice().to_path()));
        }
        let names = array.Array<paths.Path>.new();
        for s of self.specs.slice() {
            names.push(s.long.as_slice().to_path());
        }
        let pnames = array.Array<paths.Path>.new();
        for p of self.positionals.slice() {
            pnames.push(p.as_slice().to_path());
        }
        return Ok(Matches(names, hits, pnames, given));
    }

    // One plain line: `usage: tool [-v|--verbose] [-j|--jobs <jobs>] <input>`.
    function usage(read self): text.String {
        let out = text.String.new();
        push_text(write out, \"usage: \");
        push_path(write out, self.program.as_slice());
        for s of self.specs.slice() {
            push_text(write out, \" [\");
            if (s.short != 0) {
                push_text(write out, \"-\");
                push_path(write out, paths.PathSlice.of(letter_bytes(s.short).slice()));
                push_text(write out, \"|\");
            }
            push_text(write out, \"--\");
            push_path(write out, s.long.as_slice());
            if (s.takes_value) {
                push_text(write out, \" <\");
                push_path(write out, s.long.as_slice());
                push_text(write out, \">\");
            }
            push_text(write out, \"]\");
        }
        for p of self.positionals.slice() {
            push_text(write out, \" <\");
            push_path(write out, p.as_slice());
            push_text(write out, \">\");
        }
        return out;
    }
}

export struct Matches {
    names: array.Array<paths.Path>,
    hits: array.Array<Hit>,
    positional_names: array.Array<paths.Path>,
    positionals: array.Array<paths.Path>,

    // Whether the flag or option `name` was given at least once (`false` for an undeclared name).
    function flag(read self, name: string): bool {
        let k = self.spec_of(name);
        for h of self.hits.slice() {
            if (h.spec == k) {
                return true;
            }
        }
        return false;
    }

    // The value of the option `name` in the exact form; the last one wins when it was repeated.
    function value_os(read self, name: string): paths.Path? {
        let k = self.spec_of(name);
        let found: paths.Path? = none;
        for h of self.hits.slice() {
            if (h.spec == k) {
                found = h.value.as_slice().to_path();
            }
        }
        return found;
    }

    // The positional `name` in the exact form.
    function positional_os(read self, name: string): paths.Path? {
        let key = paths.Path.from_str(name);
        let i: usize = 0;
        let names = self.positional_names.slice();
        while (i < names.len()) {
            if (names[i].as_slice().equals(key.as_slice())) {
                return self.positionals.slice()[i].as_slice().to_path();
            }
            i = i + 1;
        }
        return none;
    }

    function spec_of(read self, name: string): usize {
        let key = paths.Path.from_str(name);
        let i: usize = 0;
        let names = self.names.slice();
        while (i < names.len()) {
            if (names[i].as_slice().equals(key.as_slice())) {
                return i;
            }
            i = i + 1;
        }
        return i;
    }
}

// The typed getters are free functions, because a method takes no explicit type arguments in v1:
// `cli.value_as<i64>(m, \"jobs\")`.
export function value_as<T: parse.FromText>(read m: Matches, name: string): Result<T, ValueError> {
    if (m.spec_of(name) == m.names.len()) {
        return Err(ValueError.Undeclared);
    }
    let found = m.value_os(name);
    if (found is paths.Path) {
        return typed<T>(found.as_slice());
    }
    return Err(ValueError.Absent);
}

export function positional_as<T: parse.FromText>(read m: Matches, name: string): Result<T, ValueError> {
    let found = m.positional_os(name);
    if (found is paths.Path) {
        return typed<T>(found.as_slice());
    }
    return Err(ValueError.Undeclared);
}

function typed<T: parse.FromText>(read value: paths.PathSlice): Result<T, ValueError> {
    let bytes = value.as_bytes();
    if (!is_utf8(bytes)) {
        return Err(ValueError.NotText);
    }
    match (parse_text<T>(bytes)) {
        Ok(v) => { return Ok(v); },
        Err(e) => { return Err(ValueError.Parse(e)); },
    }
}

function is_alnum(b: u8): bool {
    return (b >= 48 && b <= 57) || (b >= 65 && b <= 90) || (b >= 97 && b <= 122);
}

function contains(read bytes: Slice<u8>, b: u8): bool {
    return index_of(bytes, b, 0) < bytes.len();
}

function index_of(read bytes: Slice<u8>, b: u8, from: usize): usize {
    let i = from;
    while (i < bytes.len()) {
        if (bytes[i] == b) {
            return i;
        }
        i = i + 1;
    }
    return bytes.len();
}

// An owned copy of `bytes[from..to]`.
function sub(read bytes: Slice<u8>, from: usize, to: usize): paths.Path {
    let out = array.Array<u8>.new();
    let i = from;
    while (i < to) {
        out.push(bytes[i]);
        i = i + 1;
    }
    return paths.Path.from_bytes(out.slice());
}

function letter_bytes(b: u8): array.Array<u8> {
    let out = array.Array<u8>.new();
    out.push(b);
    return out;
}

function push_text(write out: text.String, value: string): void {
    let t: text.String = value;
    out.push_str(t.as_slice());
}

function push_path(write out: text.String, read value: paths.PathSlice): void {
    let t = value.to_text_lossy();
    out.push_str(t.as_slice());
}
";

pub const STD_PATH: &str = "\nimport alloc.array as array;
import alloc.string as text;
import core.encoding as encoding;

// Phase 51 rev 23 (section 2.13): a path is bytes in the platform's native text form - raw bytes
// on POSIX, WTF-8 on Windows (UTF-8 that also carries unpaired surrogates, so every Windows name
// round-trips). Valid UTF-8 text is always a valid path on both. Text encodings are explicit
// conversions through the `core.encoding` codec contracts, so a codec the application supplies
// works the same as the ones the library ships.
export enum PathEncodingError {
    // The path is not valid UTF-8 (a raw POSIX byte string, or a WTF-8 name with an unpaired
    // surrogate), so it has no text form to encode from.
    NotText,
    // The codec rejected its input, or the input ended inside a sequence.
    InvalidInput,
    // The codec needed more output than four bytes per input byte plus eight.
    OutputTooLarge,
}

// An owned path.
export struct Path {
    bytes: array.Array<u8>,

    function new(): Path {
        return Path(array.Array<u8>.new());
    }

    // Valid UTF-8 text is a path on every target; this conversion cannot fail.
    function from_text(source: text.StringSlice): Path {
        return Path.from_bytes(source.as_bytes());
    }

    // The same, from a built-in `string` (a pointer and a length, both read in trusted code).
    trusted function from_str(source: string): Path {
        let words = Ptr<usize>.from_address(address_of(source));
        let base = Ptr<u8>.from_address(words.raw_read());
        return Path.from_bytes(from_raw_parts(base, words.raw_offset(1).raw_read()));
    }

    // The bytes as they are (no validation): the form of a name read from the operating system.
    function from_bytes(read source: Slice<u8>): Path {
        let out = array.Array<u8>.new();
        for b of source {
            out.push(b);
        }
        return Path(out);
    }

    // The owned bytes, consuming the path.
    function take_bytes(move self): array.Array<u8> {
        return self.bytes;
    }

    function len(read self): usize {
        return self.bytes.len();
    }

    function is_empty(read self): bool {
        return self.bytes.is_empty();
    }

    function as_slice(read self): PathSlice {
        return PathSlice.of(self.bytes.slice());
    }

    // A new path: `self`, a `/` separator when `self` does not already end in one, then `part`.
    // Joining is textual and only builds a name; resolving it is the file system's job.
    function join(read self, read part: PathSlice): Path {
        let out = Path.from_bytes(self.bytes.slice());
        let n = out.bytes.len();
        if (n > 0 && out.bytes.slice()[n - 1] != 47) {
            out.bytes.push(47);
        }
        for b of part.as_bytes() {
            out.bytes.push(b);
        }
        return out;
    }
}

// A borrowed path: a base pointer and a length, with no drop obligation (the representation
// `StringSlice` uses, for the same reason).
@trusted_access
export struct PathSlice {
    base: Ptr<u8>,
    length: usize,

    trusted function of(read bytes: Slice<u8>): PathSlice {
        if (bytes.len() == 0) {
            return PathSlice(Ptr<u8>.from_address(0), 0);
        }
        return PathSlice(Ptr<u8>.from_address(address_of(bytes[0])), bytes.len());
    }

    function len(read self): usize {
        return self.length;
    }

    function is_empty(read self): bool {
        return self.length == 0;
    }

    trusted function as_bytes(read self): Slice<u8> {
        return view_of(self.base, self.length);
    }

    // The owned copy.
    function to_path(read self): Path {
        return Path.from_bytes(self.as_bytes());
    }

    function equals(read self, read other: PathSlice): bool {
        if (self.length != other.length) {
            return false;
        }
        let a = self.as_bytes();
        let b = other.as_bytes();
        let write i: usize = 0;
        while (i < self.length) {
            if (a[i] != b[i]) {
                return false;
            }
            i = i + 1;
        }
        return true;
    }

    // The text form of a path that is valid UTF-8; anything else is `NotText`.
    function to_text(read self): Result<text.String, PathEncodingError> {
        match (text.StringSlice.from_utf8(self.as_bytes())) {
            Ok(view) => {
                return Ok(view.to_string());
            },
            Err(_) => {
                return Err(PathEncodingError.NotText);
            },
        }
    }

    // The text form, with every byte sequence that is not valid UTF-8 replaced by U+FFFD.
    function to_text_lossy(read self): text.String {
        let bytes = self.as_bytes();
        let out = array.Array<u8>.new();
        let write i: usize = 0;
        while (i < bytes.len()) {
            let n = valid_sequence(bytes, i);
            if (n == 0) {
                out.push(0xEF);
                out.push(0xBF);
                out.push(0xBD);
                i = i + 1;
            } else {
                let write k: usize = 0;
                while (k < n) {
                    out.push(bytes[i + k]);
                    k = k + 1;
                }
                i = i + n;
            }
        }
        match (text.StringSlice.from_utf8(out.slice())) {
            Ok(view) => {
                return view.to_string();
            },
            Err(_) => {
                return text.String.new();
            },
        }
    }
}

// A new path holding the first `n` bytes of `view`.
function copy_prefix(read view: Slice<u8>, n: usize): Path {
    let out = array.Array<u8>.new();
    let write i: usize = 0;
    while (i < n) {
        out.push(view[i]);
        i = i + 1;
    }
    return Path(out);
}

// Decodes `source` with `codec` (any `core.encoding` decoder whose output is UTF-8: the
// built-in UTF-16LE, or a codec the application supplies) into a path. The codec is driven
// directly so that it sees `final` once the input is spent: a decoder that holds half a sequence
// then reports it instead of being left waiting. Like `decode_into`, the function takes the
// codec's type arguments explicitly: `path_from_encoded<Utf16LeDecoder, DecodeError,
// Utf8Text>(bytes, write codec)`.
export function path_from_encoded<C: encoding.DecodeCodec<E, D>, E, D>(read source: Slice<u8>, write codec: C): Result<Path, PathEncodingError> {
    let room = array.Array<u8>.new();
    room.resize(source.len() * 4 + 8, 0);
    let write at_in: usize = 0;
    let write at_out: usize = 0;
    while (true) {
        let final = at_in >= source.len();
        match (codec.decode(source.tail(at_in), write room.slice_mut().tail(at_out), final)) {
            Err(_) => {
                return Err(PathEncodingError.InvalidInput);
            },
            Ok(step) => {
                at_in = at_in + step.consumed;
                at_out = at_out + step.produced;
                match (step.status) {
                    .Finished => {
                        if (at_in < source.len()) {
                            return Err(PathEncodingError.InvalidInput);
                        }
                        return Ok(copy_prefix(room.slice(), at_out));
                    },
                    .NeedOutput => {
                        if (step.produced == 0) {
                            return Err(PathEncodingError.OutputTooLarge);
                        }
                    },
                    _ => {
                        if (step.consumed == 0 && step.produced == 0) {
                            return Err(PathEncodingError.InvalidInput);
                        }
                    },
                }
            },
        }
    }
}

// Encodes the text form of `source` with `codec` (a `core.encoding` encoder whose input is
// UTF-8). The result is the encoded bytes. Like `path_from_encoded`, it takes the codec's type
// arguments explicitly: `path_encode<Utf16LeEncoder, EncodeError, Utf8Text>(path, write codec)`.
export function path_encode<C: encoding.EncodeCodec<E, D>, E, D>(read source: PathSlice, write codec: C): Result<array.Array<u8>, PathEncodingError> {
    let bytes = source.as_bytes();
    match (text.StringSlice.from_utf8(bytes)) {
        Err(_) => {
            return Err(PathEncodingError.NotText);
        },
        Ok(_) => {
        },
    }
    let room = array.Array<u8>.new();
    room.resize(bytes.len() * 4 + 8, 0);
    let write at_in: usize = 0;
    let write at_out: usize = 0;
    while (true) {
        let final = at_in >= bytes.len();
        match (codec.encode(bytes.tail(at_in), write room.slice_mut().tail(at_out), final)) {
            Err(_) => {
                return Err(PathEncodingError.InvalidInput);
            },
            Ok(step) => {
                at_in = at_in + step.consumed;
                at_out = at_out + step.produced;
                match (step.status) {
                    .Finished => {
                        if (at_in < bytes.len()) {
                            return Err(PathEncodingError.InvalidInput);
                        }
                        // Return the owned output buffer without moving a field out of a temporary Path.
                        room.resize(at_out, 0);
                        return Ok(room);
                    },
                    .NeedOutput => {
                        if (step.produced == 0) {
                            return Err(PathEncodingError.OutputTooLarge);
                        }
                    },
                    _ => {
                        if (step.consumed == 0 && step.produced == 0) {
                            return Err(PathEncodingError.InvalidInput);
                        }
                    },
                }
            },
        }
    }
}

// The bytes `[base, base + length)` as a slice, without copying.
trusted function view_of(base: Ptr<u8>, length: usize): read Slice<u8> {
    return from_raw_parts(base, length);
}

// The length of the well-formed UTF-8 sequence starting at `bytes[at]`, or `0` when none does
// (a continuation byte, an overlong or surrogate form, a value above U+10FFFF, or a sequence the
// slice ends inside).
function valid_sequence(read bytes: Slice<u8>, at: usize): usize {
    let lead = bytes[at];
    let write count: usize = 0;
    let write low: u8 = 0x80;
    let write high: u8 = 0xBF;
    if (lead < 0x80) {
        return 1;
    } else if (lead >= 0xC2 && lead <= 0xDF) {
        count = 2;
    } else if (lead == 0xE0) {
        count = 3;
        low = 0xA0;
    } else if (lead >= 0xE1 && lead <= 0xEC) {
        count = 3;
    } else if (lead == 0xED) {
        count = 3;
        high = 0x9F;
    } else if (lead >= 0xEE && lead <= 0xEF) {
        count = 3;
    } else if (lead == 0xF0) {
        count = 4;
        low = 0x90;
    } else if (lead >= 0xF1 && lead <= 0xF3) {
        count = 4;
    } else if (lead == 0xF4) {
        count = 4;
        high = 0x8F;
    } else {
        return 0;
    }
    if (at + count > bytes.len()) {
        return 0;
    }
    let second = bytes[at + 1];
    if (second < low || second > high) {
        return 0;
    }
    let write k: usize = 2;
    while (k < count) {
        let b = bytes[at + k];
        if (b < 0x80 || b > 0xBF) {
            return 0;
        }
        k = k + 1;
    }
    return count;
}

// Phase 51 rev 53 (section 2.38): anything a path parameter accepts. The result borrows the
// receiver; nothing is copied or validated. Used as a generic bound (`<P: AsPath>`): a primitive
// does not convert to an interface value.
export interface AsPath {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function as_path(read self): read PathSlice;
}

PathSlice implements AsPath {
    function as_path(read self): read PathSlice {
        return self;
    }
}

Path implements AsPath {
    function as_path(read self): read PathSlice {
        return self.as_slice();
    }
}

// A built-in `string` as a path: its bytes as they are (a pointer and a length, read in trusted code).
string implements AsPath {
    trusted function as_path(read self): read PathSlice {
        let words = Ptr<usize>.from_address(address_of(self));
        let base = Ptr<u8>.from_address(words.raw_read());
        return PathSlice.of(from_raw_parts(base, words.raw_offset(1).raw_read()));
    }
}
";

/// `std.env` — environment (Phase 51).
pub const STD_ENV: &str = "\
import alloc.array;
import alloc.string as text;
import core.parse as parse;
import std.path as paths;

// Phase 44 section 26 item 6: the resource base the scopes resolve against. In development
// `tn run` and `tn test` pass the package root in `TN_PACKAGE_ROOT`; a program started without it
// uses the directory of its executable. Used by `std.fs` to open a scope.
export trusted function scope_base(): paths.Path? {
    let view = EnvironmentView();
    let key = paths.Path.from_str(\"TN_PACKAGE_ROOT\");
    let found = view.var_os(key.as_slice());
    if (found is paths.Path) {
        if (found.as_slice().as_bytes().len() > 0) {
            return found;
        }
    }
    // Phase 44 section 26 item 6 (rev 36): an installed program finds its scopes beside it.
    let len = tn_exe_dir_fetch_raw();
    if (len == 0) {
        return none;
    }
    return owned_path(tn_exe_dir_raw_ptr(), len);
}

// Phase 51 rev 20 (section 2.10): the arguments and the environment view handed to the
// application entry point. The runtime captured them once at process start, as UTF-8
// (lossy: text the OS holds in another form is converted and anything invalid becomes
// U+FFFD); the strings below are owned copies, so the program may keep them.
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_process_arg_count(): usize;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_process_arg_ptr(read i: usize): usize;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_process_arg_len(read i: usize): usize;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_env_count(): usize;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_env_name_ptr(read i: usize): usize;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_env_name_len(read i: usize): usize;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_env_value_ptr(read i: usize): usize;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_env_value_len(read i: usize): usize;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_env_find(read name: usize, read len: usize): usize;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_cwd_fetch(): usize;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_cwd_ptr(): usize;
// The exact form (section 2.18): raw bytes on POSIX, WTF-8 on Windows.
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_process_arg_raw_ptr(read i: usize): usize;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_process_arg_raw_len(read i: usize): usize;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_env_name_raw_ptr(read i: usize): usize;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_env_name_raw_len(read i: usize): usize;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_env_value_raw_ptr(read i: usize): usize;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_env_value_raw_len(read i: usize): usize;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_env_find_raw(read name: usize, read len: usize): usize;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_cwd_fetch_raw(): usize;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_cwd_raw_ptr(): usize;
// The directory of the running executable (Phase 44 section 26 item 6).
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_exe_dir_fetch_raw(): usize;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_exe_dir_raw_ptr(): usize;

// One environment variable: its name and its value.
export struct EnvVar {
    name: text.String,
    value: text.String,
}

// One environment variable in its exact form: its name and its value as paths.
export struct OsVar {
    name: paths.Path,
    value: paths.Path,
}

// An owned copy of `len` bytes of runtime-owned memory at `ptr`, as a path.
trusted function owned_path(ptr: usize, len: usize): paths.Path {
    if (len == 0) {
        return paths.Path.new();
    }
    return paths.Path.from_bytes(from_raw_parts(Ptr<u8>.from_address(ptr), len));
}

// An owned copy of `len` bytes of runtime-owned UTF-8 text at `ptr`.
trusted function owned_text(ptr: usize, len: usize): text.String {
    let out = text.String.new();
    out.push_str(text.StringSlice(Ptr<u8>.from_address(ptr), len));
    return out;
}

@trusted_access
export struct EnvironmentView {
    // The program name first, then every argument, as the operating system delivered them.
    trusted function args(read self): array.Array<text.String> {
        let out = array.Array<text.String>.new();
        let n = tn_process_arg_count();
        let i: usize = 0;
        while (i < n) {
            out.push(owned_text(tn_process_arg_ptr(i), tn_process_arg_len(i)));
            i = i + 1;
        }
        return out;
    }

    // The value of the variable called `name`, or `none`. A name that is empty or contains
    // `=` or NUL is never a variable. Windows compares names case-insensitively.
    trusted function var(read self, name: string): text.String? {
        let words = Ptr<usize>.from_address(address_of(name));
        // `tn_env_find` answers the index plus one, so that zero means \"no such variable\".
        let found = tn_env_find(words.raw_read(), words.raw_offset(1).raw_read());
        if (found == 0) {
            return none;
        }
        let index = found - 1;
        return owned_text(tn_env_value_ptr(index), tn_env_value_len(index));
    }

    // Every variable, in the order the operating system lists them.
    trusted function vars(read self): array.Array<EnvVar> {
        let out = array.Array<EnvVar>.new();
        let n = tn_env_count();
        let i: usize = 0;
        while (i < n) {
            let name = owned_text(tn_env_name_ptr(i), tn_env_name_len(i));
            let value = owned_text(tn_env_value_ptr(i), tn_env_value_len(i));
            out.push(EnvVar(name, value));
            i = i + 1;
        }
        return out;
    }

    // The program name first, then every argument, in the exact form (section 2.18): raw bytes on
    // POSIX, WTF-8 on Windows. `args` is the lossy text of the same values.
    trusted function args_os(read self): array.Array<paths.Path> {
        let out = array.Array<paths.Path>.new();
        let n = tn_process_arg_count();
        let i: usize = 0;
        while (i < n) {
            out.push(owned_path(tn_process_arg_raw_ptr(i), tn_process_arg_raw_len(i)));
            i = i + 1;
        }
        return out;
    }

    // The value of the variable whose exact name is `name`, or `none`. A name that is empty or
    // contains `=` or NUL is never a variable; Windows compares names case-insensitively.
    trusted function var_os(read self, read name: paths.PathSlice): paths.Path? {
        let bytes = name.as_bytes();
        if (bytes.len() == 0) {
            return none;
        }
        let found = tn_env_find_raw(address_of(bytes[0]), bytes.len());
        if (found == 0) {
            return none;
        }
        let index = found - 1;
        return owned_path(tn_env_value_raw_ptr(index), tn_env_value_raw_len(index));
    }

    // Every variable in the exact form, in the order the operating system lists them.
    trusted function vars_os(read self): array.Array<OsVar> {
        let out = array.Array<OsVar>.new();
        let n = tn_env_count();
        let i: usize = 0;
        while (i < n) {
            let name = owned_path(tn_env_name_raw_ptr(i), tn_env_name_raw_len(i));
            let value = owned_path(tn_env_value_raw_ptr(i), tn_env_value_raw_len(i));
            out.push(OsVar(name, value));
            i = i + 1;
        }
        return out;
    }

    // The working directory at the call, in the exact form, or `none` when the OS cannot report it.
    trusted function current_dir_os(read self): paths.Path? {
        let len = tn_cwd_fetch_raw();
        if (len == 0) {
            return none;
        }
        return owned_path(tn_cwd_raw_ptr(), len);
    }

    // The working directory at the call, or `none` when the OS cannot report it.
    trusted function current_dir(read self): text.String? {
        let len = tn_cwd_fetch();
        if (len == 0) {
            return none;
        }
        return owned_text(tn_cwd_ptr(), len);
    }
}

// The bytes as a `string` view, for `FromText`. Callers check that the bytes are UTF-8 first; the
// view lives no longer than the bytes it points at.
// The two words of a `string`.
struct StringWords {
    base: usize,
    length: usize,
}

trusted function parse_text<T: parse.FromText>(read bytes: Slice<u8>): Result<T, parse.ParseError> {
    if (bytes.len() == 0) {
        return T.from_text(\"\");
    }
    let words = StringWords(address_of(bytes[0]), bytes.len());
    let view = Ptr<string>.from_address(address_of(words)).raw_read();
    return T.from_text(view);
}

function is_utf8(read bytes: Slice<u8>): bool {
    match (text.StringSlice.from_utf8(bytes)) {
        Ok(_) => { return true; },
        Err(_) => { return false; },
    }
}

// Phase 50 section 5.14 (rev 117): why a typed variable or argument could not be read.
export enum VarError {
    Missing,
    // The value is not UTF-8 (a raw POSIX byte string, or WTF-8 with an unpaired surrogate).
    NotText,
    Parse(parse.ParseError),
}

// The value of `name`, read in the exact form and converted with `FromText`. A value that is not
// UTF-8 is `NotText`; it is never replaced by U+FFFD and parsed. A free function, because a method
// takes no explicit type arguments in v1: `env.var_as<i64>(ctx.environment, \"JOBS\")`.
export function var_as<T: parse.FromText>(read view: EnvironmentView, name: string): Result<T, VarError> {
    let key = paths.Path.from_str(name);
    let found = view.var_os(key.as_slice());
    if (found is paths.Path) {
        return typed_input<T>(found.as_slice().as_bytes());
    }
    return Err(VarError.Missing);
}

function typed_input<T: parse.FromText>(read bytes: Slice<u8>): Result<T, VarError> {
    if (!is_utf8(bytes)) { return Err(VarError.NotText); }
    let value = try parse_text<T>(bytes) else (let e) { return Err(VarError.Parse(e)); };
    return Ok(move value);
}

// Index zero is the program. Only the requested argument is accessed.
// The exact argv snapshot stays alive for the duration of the process.
export trusted function arg_as<T: parse.FromText>(read view: EnvironmentView, index: usize): Result<T, VarError> {
    if (index >= tn_process_arg_count()) { return Err(VarError.Missing); }
    let n = tn_process_arg_raw_len(index);
    if (n == 0) {
        let empty = paths.Path.new();
        return typed_input<T>(empty.as_slice().as_bytes());
    }
    let base = Ptr<u8>.from_address(tn_process_arg_raw_ptr(index));
    return typed_input<T>(from_raw_parts(base, n));
}

// Defaults apply only to absence. Empty strings and invalid inputs go
// through the same strict parser as required values.
export function var_or<T: parse.FromText>(read view: EnvironmentView, name: string, move fallback: T): Result<T, VarError> {
    match (var_as<T>(view, name)) {
        Ok(value) => { return Ok(move value); },
        Err(.Missing) => { return Ok(move fallback); },
        Err(e) => { return Err(e); },
    }
}

export function arg_or<T: parse.FromText>(read view: EnvironmentView, index: usize, move fallback: T): Result<T, VarError> {
    match (arg_as<T>(view, index)) {
        Ok(value) => { return Ok(move value); },
        Err(.Missing) => { return Ok(move fallback); },
        Err(e) => { return Err(e); },
    }
}

";

/// `std.process` — process APIs (Phase 51 sections 2.2 and 2.17).
pub const STD_PROCESS: &str = concat!("\
import core.io;
import core.ops;
import alloc.array as array;
import std.fs;
import std.path as paths;
import std.time as time;
import core.cancellation as cancel;

// Phase 51 rev 28 (section 2.17): starting a process. The runtime owns the child (an opaque
// handle); a failure is reported as `-(kind)` and mapped to `OsError`.
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_process_spawn(read prog: usize, read prog_len: usize, read args: usize, read args_len: usize, read env: usize, read env_len: usize, read cwd: usize, read cwd_len: usize, read flags: usize, read file_in: i64, read file_out: i64, read file_err: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_child_id(read child: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_pipe_create(read dest: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_pipe_close(read h: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_pipe_read(read h: i64, read dest: usize, read cap: usize, read timeout_ms: i64, read token: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_pipe_write(read h: i64, read src: usize, read len: usize, read timeout_ms: i64, read token: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_child_read(read child: i64, read which: usize, read dest: usize, read cap: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_child_write(read child: i64, read src: usize, read len: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_child_close_stdin(read child: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_child_wait(read child: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_child_kill(read child: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_child_detach(read child: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_child_terminate(read child: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_child_request_stop(read child: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_child_collect(read child: i64, read out_limit: usize, read err_limit: usize, read unlimited: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_child_poll(read child: i64, read timeout_ms: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_child_poll_c(read child: i64, read timeout_ms: i64, read token: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_child_collect_c(read child: i64, read out_limit: usize, read err_limit: usize, read unlimited: usize, read timeout_ms: i64, read token: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_child_collect_until(read child: i64, read out_limit: usize, read err_limit: usize, read unlimited: usize, read timeout_ms: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_child_captured_len(read child: i64, read which: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_child_captured_copy(read child: i64, read which: usize, read dest: usize, read cap: usize): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_child_leaked(): void;

// Phase 51 51A (section 3.2/13.1): the process-spawn authority. Starting a process requires it
// explicitly; it is obtained from the entry's `ProcessContext`.
@trusted_access
export struct ProcessAuthority {
}

// How a child's standard stream is connected (section 2.17 item 2).
export enum Stdio {
    Inherit,
    Pipe,
    Discard,
    // The child gets no handle for the stream.
    Close,
}

function stdio_bits(read mode: Stdio): usize {
    match (mode) {
        .Inherit => { return 0; },
        .Pipe => { return 1; },
        .Discard => { return 2; },
        .Close => { return 3; },
    }
}

// How a child ended: its exit code, or on POSIX the signal that ended it.
export struct ExitStatus {
    raw: i64,

    function success(read self): bool {
        return self.raw == 0;
    }

    // The exit code, absent when a signal ended the child.
    function code(read self): i32? {
        if (self.raw >= 4294967296) {
            return none;
        }
        let write value: i64 = self.raw;
        if (value >= 2147483648) {
            value = value - 4294967296;
        }
        return try_cast<i32>(value);
    }

    // The signal number that ended the child (POSIX only).
    function signal(read self): i32? {
        if (self.raw < 4294967296) {
            return none;
        }
        return try_cast<i32>(self.raw - 4294967296);
    }
}

export struct ProcessOutput {
    status: ExitStatus,
    stdout: array.Array<u8>,
    stderr: array.Array<u8>,
}

export enum ProcessError {
    Os(fs.OsError),
    // A captured stream passed its limit: the child was stopped and reaped, and what was captured
    // up to the limit is kept.
    OutputLimitExceeded(ProcessOutput),
    // The deadline of `output_until` passed with the child still running: it was stopped and
    // reaped, and what was captured up to then is kept (section 2.22 item 3).
    TimedOut(ProcessOutput),
    // The token of `output_cancellable` was set with the child still running: it was stopped and
    // reaped, and what was captured up to then is kept (section 2.23 item 4).
    Cancelled(ProcessOutput),
}

// The result of `ChildProcess.wait_until` when the child did not end by the deadline (section 2.22
// item 2): `TimedOut` leaves the child running and still owed to `wait`, `force_stop` or `detach`.
export enum WaitError {
    Os(fs.OsError),
    TimedOut,
    // The token of `wait_cancellable` was set with the child still running (section 2.23 item 3).
    Cancelled,
}

// The span a deadline has left in whole milliseconds, rounded up and clamped to what the runtime
// waits on in one call.
function deadline_millis(deadline: time.Deadline): i64 {
    let nanos = deadline.remaining().as_nanos();
    let ms = nanos / 1000000;
    if (nanos % 1000000 != 0) {
        ms = ms + 1;
    }
    let cap: u64 = 2147483646;
    if (ms > cap) {
        ms = cap;
    }
    let value = try try_cast<i64>(ms) else {
        return 2147483646;
    };
    return value;
}

function low_byte(v: usize): u8 {
    match (try_cast<u8>(v % 256)) {
        some(b) => {
            return b;
        },
        none => {
            return 0;
        },
    }
}

// Appends [u32 little-endian byte count][bytes], the form the runtime reads.
function pack_bytes(write out: array.Array<u8>, read bytes: Slice<u8>): void {
    let n = bytes.len();
    out.push(low_byte(n));
    out.push(low_byte(n / 256));
    out.push(low_byte(n / 65536));
    out.push(low_byte(n / 16777216));
    let write i: usize = 0;
    while (i < n) {
        out.push(bytes[i]);
        i = i + 1;
    }
}

// The same, for a whole path: the view is taken here, from a parameter, so no view of the caller's
// local stays alive next to the write access to the buffer.
function pack_path(write out: array.Array<u8>, read value: paths.Path): void {
    pack_bytes(write out, value.as_slice().as_bytes());
}

trusted function address_or_zero(read bytes: Slice<u8>): usize {
    if (bytes.len() == 0) {
        return 0;
    }
    return address_of(bytes[0]);
}

function count_of(read n: i64): usize {
    match (try_cast<usize>(n)) {
        some(v) => {
            return v;
        },
        none => {
            return 0;
        },
    }
}

function limit_value(read limit: io.ByteLimit): usize {
    match (limit) {
        .Limited(n) => {
            return count_of(try_cast<i64>(n) ?? 0);
        },
        .Unlimited => {
            return 0;
        },
    }
}

function limit_is_unlimited(read limit: io.ByteLimit): bool {
    match (limit) {
        .Limited(_) => {
            return false;
        },
        .Unlimited => {
            return true;
        },
    }
}

// What ending a child ends (section 2.17 item 9): the direct child only, or every process still in
// an OS-managed group (a Job Object on Windows, a process group on POSIX). Not a sandbox.
export enum ProcessLifetimePolicy {
    IsolatedChild,
    ManagedGroup,
}

// A description of a process to start (section 2.17 item 1). Building one grants nothing.
export struct Command {
    program: paths.Path,
    args: array.Array<u8>,
    env: array.Array<u8>,
    cwd: paths.Path,
    stdin_mode: usize,
    stdout_mode: usize,
    stderr_mode: usize,
    env_cleared: bool,
    managed_group: bool,
    in_files: array.Array<fs.File>,
    out_files: array.Array<fs.File>,
    err_files: array.Array<fs.File>,

    function builder(program: string): CommandBuilder {
        return Command.builder_path(paths.Path.from_str(program).as_slice());
    }

    function builder_path(read program: paths.PathSlice): CommandBuilder {
        let cmd = Command.from_path(program);
        cmd.lifetime(ProcessLifetimePolicy.ManagedGroup);
        return CommandBuilder(move cmd, CaptureOptions.defaults());
    }

    function new(read program: string): Command {
        return Command(paths.Path.from_str(program), array.Array<u8>.new(), array.Array<u8>.new(), paths.Path.new(), 0, 0, 0, false, false, array.Array<fs.File>.new(), array.Array<fs.File>.new(), array.Array<fs.File>.new());
    }

    // The program named by a path (bytes, not necessarily text).
    function from_path(read program: paths.PathSlice): Command {
        return Command(program.to_path(), array.Array<u8>.new(), array.Array<u8>.new(), paths.Path.new(), 0, 0, 0, false, false, array.Array<fs.File>.new(), array.Array<fs.File>.new(), array.Array<fs.File>.new());
    }

    function arg(write self, read value: string): void {
        let text = paths.Path.from_str(value);
        pack_path(write self.args, text);
    }

    function arg_path(write self, read value: paths.PathSlice): void {
        pack_bytes(write self.args, value.as_bytes());
    }

    function cwd(write self, read directory: paths.PathSlice): void {
        self.cwd = directory.to_path();
    }

    // Sets `name` on top of the inherited environment (or of the empty one after `env_clear`).
    function env(write self, read name: string, read value: string): void {
        let key = paths.Path.from_str(name);
        let val = paths.Path.from_str(value);
        pack_path(write self.env, key);
        pack_path(write self.env, val);
    }

    // Removes `name` from the child's environment (applied in call order with `env`).
    function env_remove(write self, read name: string): void {
        let key = paths.Path.from_str(name);
        pack_path(write self.env, key);
        // A value count of 0xFFFFFFFF marks the removal.
        self.env.push(255);
        self.env.push(255);
        self.env.push(255);
        self.env.push(255);
    }

    function env_clear(write self): void {
        self.env_cleared = true;
    }

    function stdin(write self, read mode: Stdio): void {
        self.stdin_mode = stdio_bits(mode);
        self.in_files = array.Array<fs.File>.new();
    }

    // The child reads its input from `file` (section 2.19). The command keeps the file; the child
    // gets its own duplicate of the handle, so the file's offset is shared with the child.
    function stdin_file(write self, move file: fs.File): void {
        let held = array.Array<fs.File>.new();
        held.push(file);
        self.in_files = held;
    }

    // The child writes its output to `file` (section 2.19).
    function stdout_file(write self, move file: fs.File): void {
        let held = array.Array<fs.File>.new();
        held.push(file);
        self.out_files = held;
    }

    // The child writes its error output to `file` (section 2.19).
    function stderr_file(write self, move file: fs.File): void {
        let held = array.Array<fs.File>.new();
        held.push(file);
        self.err_files = held;
    }

    // `ManagedGroup` puts the child in an OS-managed group that `force_stop`, `stop`, a limit and
    // `wait`/`run`/`output` tear down as a whole (section 2.17 item 9).
    function lifetime(write self, read policy: ProcessLifetimePolicy): void {
        match (policy) {
            .IsolatedChild => { self.managed_group = false; },
            .ManagedGroup => { self.managed_group = true; },
        }
    }

    function stdout(write self, read mode: Stdio): void {
        self.stdout_mode = stdio_bits(mode);
        self.out_files = array.Array<fs.File>.new();
    }

    function stderr(write self, read mode: Stdio): void {
        self.stderr_mode = stdio_bits(mode);
        self.err_files = array.Array<fs.File>.new();
    }

    // The runtime call: a child handle, or `-(kind)`. The views are handed straight to the helper
    // that calls the runtime, so none stays alive across the call.
    function start(read self, in_mode: usize, out_mode: usize, err_mode: usize, use_files: bool): i64 {
        return self.start_ends(in_mode, out_mode, err_mode, use_files, -1, -1, -1);
    }

    // The same with pipe ends (section 2.34 item 4): an end of `-1` leaves the stream as configured, any other
    // value is the handle the child gets its own duplicate of.
    function start_ends(read self, in_mode: usize, out_mode: usize, err_mode: usize, use_files: bool, pipe_in: i64, pipe_out: i64, pipe_err: i64): i64 {
        let spec = launch_options(self, in_mode, out_mode, err_mode, use_files, pipe_in, pipe_out, pipe_err);
        return spawn_raw(self.program.as_slice().as_bytes(), self.args.slice(), self.env.slice(), self.cwd.as_slice().as_bytes(), spec.flags, spec.input, spec.output, spec.errors);
    }

    // Starts the process (section 2.17 item 3).
    function spawn(read self, read authority: ProcessAuthority): Result<ChildProcess, fs.OsError> {
        let h = self.start(self.stdin_mode, self.stdout_mode, self.stderr_mode, true);
        if (h < 0) {
            return Err(fs.error_of(h));
        }
        return Ok(ChildProcess(h, false));
    }

    // Starts the process with pipe ends as its standard streams (section 2.34 item 4). The ends are moved in:
    // the child gets its own duplicates, and the parent's copies close when the call returns, on success and on
    // failure, so the reading side sees the end of the stream once the child is gone.
    function spawn_piped(read self, read authority: ProcessAuthority, move stdin: PipeReader?, move stdout: PipeWriter?, move stderr: PipeWriter?): Result<ChildProcess, fs.OsError> {
        let h = self.start_ends(self.stdin_mode, self.stdout_mode, self.stderr_mode, true, reader_handle(stdin), writer_handle(stdout), writer_handle(stderr));
        if (h < 0) {
            return Err(fs.error_of(h));
        }
        return Ok(ChildProcess(h, false));
    }

    function run_piped(read self, read authority: ProcessAuthority, move pipes: PipeBindings): Result<ExitStatus, WaitError> {
        let token = pipes.token.clone();
        let until = pipes.until;
        if (let some(span) = pipes.span) {
            let local = time.Deadline.after(span);
            if (local.nanos < until.nanos) { until = local; }
        }
        if (token.is_cancelled()) { return Err(WaitError.Cancelled); }
        if (until.expired()) { return Err(WaitError.TimedOut); }
        let child = try bind_process(self, authority, move pipes) else (let e) { return Err(WaitError.Os(e)); };
        child.close_stdin();
        let status = try child.wait_cancellable(token, until) else (let e) {
            if (!child.finished) {
                let stopped = try child.force_stop() else (let err) { return Err(WaitError.Os(err)); };
            }
            return Err(e);
        };
        return Ok(status);
    }

    // The structured form (section 2.17 item 8): `body` runs with the child, and when it returns the
    // child's input is closed and the child is waited for and reaped, so it cannot be leaked.
    function run(read self, read authority: ProcessAuthority, read body: function(write RunningChild) -> void): Result<ExitStatus, fs.OsError> {
        let h = self.start(self.stdin_mode, self.stdout_mode, self.stderr_mode, true);
        if (h < 0) {
            return Err(fs.error_of(h));
        }
        let write view = RunningChild(child_pointer(h));
        body(write view);
        return finish_run(h);
    }

    // Runs to completion and captures stdout and stderr, drained concurrently into buffers bounded
    // by the limits (section 2.17 item 6). The child's input is the null device.
    trusted function output(read self, read authority: ProcessAuthority, read stdout_limit: io.ByteLimit, read stderr_limit: io.ByteLimit): Result<ProcessOutput, ProcessError> {
        return self.capture(stdout_limit, stderr_limit, 0 - 1, 0);
    }

    // `output` with a deadline for the whole call (section 2.22 item 3): a child still running when
    // it passes is stopped and reaped, and the call is `ProcessError.TimedOut` with what was captured.
    trusted function output_until(read self, read authority: ProcessAuthority, read stdout_limit: io.ByteLimit, read stderr_limit: io.ByteLimit, deadline: time.Deadline): Result<ProcessOutput, ProcessError> {
        return self.capture(stdout_limit, stderr_limit, deadline_millis(deadline), 0);
    }

    // `output_until` that also ends when `token` is set (section 2.23 item 4): the child is stopped and
    // reaped and the call is `ProcessError.Cancelled` with what was captured.
    trusted function output_cancellable(read self, read authority: ProcessAuthority, read stdout_limit: io.ByteLimit, read stderr_limit: io.ByteLimit, read token: cancel.CancelToken, deadline: time.Deadline): Result<ProcessOutput, ProcessError> {
        return self.capture(stdout_limit, stderr_limit, deadline_millis(deadline), token.handle);
    }

    // The shared body of `output` and `output_until`; `timeout_ms` is negative for no deadline.
    trusted function capture(read self, read stdout_limit: io.ByteLimit, read stderr_limit: io.ByteLimit, timeout_ms: i64, token: i64): Result<ProcessOutput, ProcessError> {
        let h = self.start(2, 1, 1, false);
        if (h < 0) {
            return Err(ProcessError.Os(fs.error_of(h)));
        }
        let write unlimited: usize = 0;
        if (limit_is_unlimited(stdout_limit)) {
            unlimited = unlimited + 1;
        }
        if (limit_is_unlimited(stderr_limit)) {
            unlimited = unlimited + 2;
        }
        let mask = tn_os_child_collect_c(h, limit_value(stdout_limit), limit_value(stderr_limit), unlimited, timeout_ms, token);
        if (mask < 0) {
            tn_os_child_kill(h);
            return Err(ProcessError.Os(fs.error_of(mask)));
        }
        let out = array.Array<u8>.new();
        out.resize(count_of(tn_os_child_captured_len(h, 1)), 0);
        copy_captured(h, 1, write out.slice_mut());
        let err = array.Array<u8>.new();
        err.resize(count_of(tn_os_child_captured_len(h, 2)), 0);
        copy_captured(h, 2, write err.slice_mut());
        let raw = tn_os_child_wait(h);
        if (raw < 0) {
            return Err(ProcessError.Os(fs.error_of(raw)));
        }
        let captured = ProcessOutput(ExitStatus(raw), out, err);
        if (mask % 4 != 0) {
            return Err(ProcessError.OutputLimitExceeded(captured));
        }
        if (mask == 8) {
            return Err(ProcessError.Cancelled(captured));
        }
        if (mask >= 4) {
            return Err(ProcessError.TimedOut(captured));
        }
        return Ok(captured);
    }

    trusted async function spawn_async(read self, read authority: ProcessAuthority): Result<ChildProcess, fs.OsError> {
        let spec = launch_options(self, self.stdin_mode, self.stdout_mode, self.stderr_mode, true, -1, -1, -1);
        let h = await take_spawn(launch_task(self, spec));
        if (h < 0) { return Err(fs.error_of(h)); }
        return Ok(ChildProcess(h, false));
    }

    trusted async function run_piped_async(read self, read authority: ProcessAuthority, move pipes: PipeBindings): Result<ExitStatus, WaitError> {
        let token = pipes.token.clone();
        let until = pipes.until;
        if (let some(span) = pipes.span) {
            let local = time.Deadline.after(span);
            if (local.nanos < until.nanos) { until = local; }
        }
        if (token.is_cancelled()) { return Err(WaitError.Cancelled); }
        if (until.expired()) { return Err(WaitError.TimedOut); }
        let h = try await bind_async(self, move pipes) else (let e) { return Err(e); };
        let guard = own_child(h);
        let done = try await child_ready(h, until, token.handle) else (let e) { return Err(e); };
        return reap_owned(write guard, false);
    }
}

trusted function spawn_raw(read program: Slice<u8>, read args: Slice<u8>, read env: Slice<u8>, read cwd: Slice<u8>, flags: usize, file_in: i64, file_out: i64, file_err: i64): i64 {
    return tn_os_process_spawn(address_or_zero(program), program.len(), address_or_zero(args), args.len(), address_or_zero(env), env.len(), address_or_zero(cwd), cwd.len(), flags, file_in, file_out, file_err);
}

// The runtime handle of the one file held for a stream, or -1 when none is.
function file_handle(read held: Slice<fs.File>): i64 {
    if (held.len() == 0) {
        return -1;
    }
    return held[0].handle;
}

// Closes the child's input, waits for it and releases it.
trusted function finish_run(child: i64): Result<ExitStatus, fs.OsError> {
    let r = tn_os_child_wait(child);
    if (r < 0) {
        return Err(fs.error_of(r));
    }
    return Ok(ExitStatus(r));
}

trusted function copy_captured(child: i64, which: usize, write dest: Slice<u8>): void {
    if (dest.len() == 0) {
        return;
    }
    tn_os_child_captured_copy(child, which, address_of(dest[0]), dest.len());
}

// A running child. It must be consumed by `wait`, `force_stop` or `detach`: dropping one that was
// not ends this process (section 2.17 item 4).
@trusted_access
export struct ChildProcess {
    handle: i64,
    finished: bool,

    function id(read self): i64 {
        if (self.finished) { return -1; }
        return tn_os_child_id(self.handle);
    }

    // The child's piped input, output and error, as views valid until the child is consumed.
    trusted function stdin(read self): read ChildStdin {
        return ChildStdin(child_pointer(self.handle));
    }

    trusted function stdout(read self): read ChildStdout {
        return ChildStdout(child_pointer(self.handle));
    }

    trusted function stderr(read self): read ChildStderr {
        return ChildStderr(child_pointer(self.handle));
    }

    // The child sees end of input.
    function close_stdin(read self): void {
        if (!self.finished) { tn_os_child_close_stdin(self.handle); }
    }

    // Blocks until the child ends and returns how it ended.
    trusted function wait(move self): Result<ExitStatus, fs.OsError> {
        return self.reap_ready();
    }

    // A successful observation consumes the OS handle just like wait_until.
    // A running child remains owned by the caller.
    trusted function try_wait(write self): Result<ExitStatus?, fs.OsError> {
        if (self.finished) { return Err(fs.OsError.InvalidMode); }
        let ready = tn_os_child_poll(self.handle, 0);
        if (ready < 0) { return Err(fs.error_of(ready)); }
        if (ready == 0) { return Ok(none); }
        let status = try self.reap_ready() else (let e) { return Err(e); };
        return Ok(status);
    }

    trusted function reap_ready(write self): Result<ExitStatus, fs.OsError> {
        if (self.finished) { return Err(fs.OsError.InvalidMode); }
        let h = self.handle;
        self.handle = -1;
        self.finished = true;
        let r = tn_os_child_wait(h);
        if (r < 0) { return Err(fs.error_of(r)); }
        return Ok(ExitStatus(r));
    }

    // Waits for the child until `deadline` (section 2.22 item 2). If it ended, it is reaped and its
    // status returned. If the deadline passed first the child keeps running and is not consumed:
    // the caller still owes it `wait`, `wait_until`, `force_stop` or `detach`.
    trusted function wait_until(write self, deadline: time.Deadline): Result<ExitStatus, WaitError> {
        return self.wait_with(deadline, 0);
    }

    // `wait_until` that also returns when `token` is set (section 2.23 item 3). `Cancelled` leaves the
    // child running and owed, as `TimedOut` does.
    trusted function wait_cancellable(write self, read token: cancel.CancelToken, deadline: time.Deadline): Result<ExitStatus, WaitError> {
        return self.wait_with(deadline, token.handle);
    }

    // The shared body; `token` is 0 for none.
    trusted function wait_with(write self, deadline: time.Deadline, token: i64): Result<ExitStatus, WaitError> {
        if (self.handle < 0) {
            return Err(WaitError.Os(fs.OsError.InvalidMode));
        }
        let ready = tn_os_child_poll_c(self.handle, deadline_millis(deadline), token);
        if (ready < 0) {
            return Err(WaitError.Os(fs.error_of(ready)));
        }
        if (ready == 0) {
            return Err(WaitError.TimedOut);
        }
        if (ready == 2) {
            return Err(WaitError.Cancelled);
        }
        let status = try self.reap_ready() else (let err) { return Err(WaitError.Os(err)); };
        return Ok(status);
    }

    // Ends the child without its cooperation (`IsolatedChild`: the child only, not its
    // descendants), reaps it and returns how it ended.
    trusted function force_stop(move self): Result<ExitStatus, fs.OsError> {
        let h = self.handle;
        self.handle = 0 - 1;
        self.finished = true;
        if (h < 0) { return Err(fs.OsError.InvalidMode); }
        let r = tn_os_child_kill(h);
        if (r < 0) {
            return Err(fs.error_of(r));
        }
        return Ok(ExitStatus(r));
    }

    // Asks the child to end and returns at once (section 2.20): `SIGTERM` on POSIX (to the whole
    // group under `ManagedGroup`), `Unsupported` on Windows. The child may handle, delay or ignore
    // it; the caller waits and escalates to `force_stop`. The child is not consumed.
    trusted function request_stop(read self): Result<void, fs.OsError> {
        if (self.finished) { return Err(fs.OsError.InvalidMode); }
        let r = tn_os_child_request_stop(self.handle);
        if (r < 0) {
            return Err(fs.error_of(r));
        }
        return Ok(());
    }

    // Releases the child and leaves it running.
    trusted function detach(move self): void {
        let h = self.handle;
        self.handle = 0 - 1;
        self.finished = true;
        if (h >= 0) { tn_os_child_detach(h); }
    }

    trusted async function wait_async(write self): Result<ExitStatus, WaitError> {
        // Like tn_os_child_wait, send EOF before polling for exit.
        // Observational waits keep stdin open on timeout/cancellation.
        self.close_stdin();
        return await await_exit(write self, time.Deadline.never(), 0);
    }

    trusted async function wait_async_until(write self, deadline: time.Deadline): Result<ExitStatus, WaitError> {
        return await await_exit(write self, deadline, 0);
    }

    trusted async function wait_async_cancellable(write self, read token: cancel.CancelToken, deadline: time.Deadline): Result<ExitStatus, WaitError> {
        return await await_exit(write self, deadline, token.handle);
    }

    trusted function shutdown(write self, read options: Shutdown): Result<ExitStatus, WaitError> {
        let end = options.end_time();
        let guard = try begin_shutdown(write self) else (let e) { return Err(e); };
        let ready = tn_os_child_poll_c(handle_at(guard.handles, 0), deadline_millis(end), options.token.handle);
        return finish_shutdown(write guard, options, end, ready);
    }

    trusted async function shutdown_async(write self, read options: Shutdown): Result<ExitStatus, WaitError> {
        let end = options.end_time();
        let guard = try begin_shutdown(write self) else (let e) { return Err(e); };
        let ready: i64 = 1;
        match (await child_ready(handle_at(guard.handles, 0), end, options.token.handle)) {
            Ok(_) => {},
            Err(.TimedOut) => { ready = 0; },
            Err(e) => { return Err(e); },
        }
        return finish_shutdown(write guard, options, end, ready);
    }
}

// The child as `Command.run` hands it to its body: a borrowed view, never an owner.
@trusted_access
@borrowed_resource
export struct RunningChild {
    handle: Ptr<u8>,

    function id(read self): i64 {
        return tn_os_child_id(child_address(self.handle));
    }

    trusted function stdin(read self): read ChildStdin {
        return ChildStdin(self.handle);
    }

    trusted function stdout(read self): read ChildStdout {
        return ChildStdout(self.handle);
    }

    trusted function stderr(read self): read ChildStderr {
        return ChildStderr(self.handle);
    }

    function close_stdin(read self): void {
        tn_os_child_close_stdin(child_address(self.handle));
    }

    // Asks the child to end, as `ChildProcess.request_stop` does.
    function request_stop(read self): Result<void, fs.OsError> {
        let r = tn_os_child_request_stop(child_address(self.handle));
        if (r < 0) {
            return Err(fs.error_of(r));
        }
        return Ok(());
    }

    // Ends the child without its cooperation (the direct child only); `run` still waits for it.
    function stop(read self): void {
        tn_os_child_terminate(child_address(self.handle));
    }
}

ChildProcess implements ops.Drop {
    trusted function drop(read self): void {
        if (!self.finished) {
            tn_os_child_leaked();
        }
    }
}

trusted function pipe_write(handle: i64, read data: Slice<u8>): Result<usize, fs.OsError> {
    let n = data.len();
    if (n == 0) {
        return Ok(0);
    }
    if (handle < 0) { return Err(fs.OsError.InvalidMode); }
    let r = tn_os_child_write(handle, address_of(data[0]), n);
    if (r < 0) {
        return Err(fs.error_of(r));
    }
    return Ok(count_of(r));
}

trusted function pipe_read(handle: i64, which: usize, write buffer: Slice<u8>): Result<usize, fs.OsError> {
    let n = buffer.len();
    if (n == 0) {
        return Ok(0);
    }
    if (handle < 0) { return Err(fs.OsError.InvalidMode); }
    let r = tn_os_child_read(handle, which, address_of(buffer[0]), n);
    if (r < 0) {
        return Err(fs.error_of(r));
    }
    return Ok(count_of(r));
}

// Section 6.3.2's default: keep taking buffers until one is short or the list ends.
function pipe_read_many(handle: i64, which: usize, write buffers: Slice<Slice<u8>>): Result<usize, fs.OsError> {
    let write total: usize = 0;
    for part of buffers {
        match (pipe_read(handle, which, write part)) {
            Ok(n) => {
                total = total + n;
                if (n < part.len()) {
                    return Ok(total);
                }
            },
            Err(e) => {
                if (total == 0) {
                    return Err(e);
                }
                return Ok(total);
            },
        }
    }
    return Ok(total);
}

function pipe_write_many(handle: i64, read buffers: Slice<Slice<u8>>): Result<usize, fs.OsError> {
    let write total: usize = 0;
    for part of buffers {
        match (pipe_write(handle, part)) {
            Ok(n) => {
                total = total + n;
            },
            Err(e) => {
                if (total == 0) {
                    return Err(e);
                }
                return Ok(total);
            },
        }
    }
    return Ok(total);
}

// Pipes (Phase 51 section 2.34).
export enum PipeError {
    Os(fs.OsError),
    TimedOut,
    Cancelled,
    // The end was already taken from its pair.
    InvalidState,
}

// The runtime answers a timed outcome with a code outside the range of the error kinds.
function pipe_error(read code: i64): PipeError {
    if (code == 0 - 100) {
        return PipeError.TimedOut;
    }
    if (code == 0 - 101) {
        return PipeError.Cancelled;
    }
    return PipeError.Os(fs.error_of(code));
}

function handle_at(read ends: array.Array<i64>, index: usize): i64 {
    let held = ends.slice();
    return held[index];
}

trusted function pipe_create_into(write out: Slice<i64>): i64 {
    return tn_os_pipe_create(address_of(out[0]));
}

trusted function pipe_read_timed(handle: i64, write buffer: Slice<u8>, timeout: i64, token: i64): Result<usize, PipeError> {
    let n = buffer.len();
    if (n == 0) {
        return Ok(0);
    }
    let r = tn_os_pipe_read(handle, address_of(buffer[0]), n, timeout, token);
    if (r < 0) {
        return Err(pipe_error(r));
    }
    return Ok(count_of(r));
}

trusted function pipe_write_timed(handle: i64, read data: Slice<u8>, timeout: i64, token: i64): Result<usize, PipeError> {
    let n = data.len();
    if (n == 0) {
        return Ok(0);
    }
    let r = tn_os_pipe_write(handle, address_of(data[0]), n, timeout, token);
    if (r < 0) {
        return Err(pipe_error(r));
    }
    return Ok(count_of(r));
}

// A plain read or write has no limit and keeps the plain error type.
function plain_error(read e: PipeError): fs.OsError {
    match (e) {
        .Os(inner) => { return inner; },
        .TimedOut => { return fs.OsError.Other(0); },
        .Cancelled => { return fs.OsError.Other(0); },
        .InvalidState => { return fs.OsError.InvalidMode; },
    }
}

function reader_handle(read end: PipeReader?): i64 {
    match (end) {
        some(r) => {
            return r.handle;
        },
        none => {
            return -1;
        },
    }
}

function writer_handle(read end: PipeWriter?): i64 {
    match (end) {
        some(w) => {
            return w.handle;
        },
        none => {
            return -1;
        },
    }
}

// The two ends of a pipe, handed out once each (the tuple form waits for the consuming tuple unpack).
@trusted_access
export struct PipePair {
    reader: i64,
    writer: i64,
    reader_available: bool,
    writer_available: bool,

    trusted function take_reader(write self): Result<PipeReader, PipeError> {
        if (!self.reader_available) {
            return Err(PipeError.InvalidState);
        }
        self.reader_available = false;
        return Ok(PipeReader(self.reader));
    }

    trusted function take_writer(write self): Result<PipeWriter, PipeError> {
        if (!self.writer_available) {
            return Err(PipeError.InvalidState);
        }
        self.writer_available = false;
        return Ok(PipeWriter(self.writer));
    }
}

PipePair implements ops.Drop {
    trusted function drop(read self): void {
        if (self.reader_available) {
            tn_os_pipe_close(self.reader);
        }
        if (self.writer_available) {
            tn_os_pipe_close(self.writer);
        }
    }
}

export extension ProcessPipes for ProcessAuthority {
    // An unnamed one-way pipe (section 2.34 item 1).
    trusted function pipe(read self): Result<PipePair, fs.OsError> {
        let write ends = array.Array<i64>.new();
        ends.resize(2, 0);
        let r = pipe_create_into(write ends.slice_mut());
        if (r < 0) {
            return Err(fs.error_of(r));
        }
        return Ok(PipePair(handle_at(ends, 0), handle_at(ends, 1), true, true));
    }
}

@trusted_access
export struct PipeReader {
    handle: i64,

    // Closes the end (section 2.34 item 1).
    trusted function close(move self): Result<void, fs.OsError> {
        let h = self.handle;
        self.handle = -1;
        if (h >= 0) {
            let r = tn_os_pipe_close(h);
            if (r < 0) {
                return Err(fs.error_of(r));
            }
        }
        return Ok(());
    }

    trusted function read_until(write self, write buffer: Slice<u8>, deadline: time.Deadline): Result<usize, PipeError> {
        return pipe_read_timed(self.handle, write buffer, deadline_millis(deadline), 0);
    }

    trusted function read_cancellable(write self, write buffer: Slice<u8>, read token: cancel.CancelToken, deadline: time.Deadline): Result<usize, PipeError> {
        return pipe_read_timed(self.handle, write buffer, deadline_millis(deadline), token.handle);
    }

    trusted async function read_async(write self, write buffer: Slice<u8>): Result<usize, PipeError> {
        return await pipe_read_async(self.handle, write buffer, time.Deadline.never(), 0);
    }

    trusted async function read_async_until(write self, write buffer: Slice<u8>, deadline: time.Deadline): Result<usize, PipeError> {
        return await pipe_read_async(self.handle, write buffer, deadline, 0);
    }

    trusted async function read_async_cancellable(write self, write buffer: Slice<u8>, read token: cancel.CancelToken, deadline: time.Deadline): Result<usize, PipeError> {
        return await pipe_read_async(self.handle, write buffer, deadline, token.handle);
    }
}

PipeReader implements ops.Drop, io.Reader<fs.OsError> {
    trusted function drop(read self): void {
        if (self.handle >= 0) {
            tn_os_pipe_close(self.handle);
        }
    }

    trusted function read_bytes(write self, write buffer: Slice<u8>): Result<usize, fs.OsError> {
        match (pipe_read_timed(self.handle, write buffer, -1, 0)) {
            Ok(n) => {
                return Ok(n);
            },
            Err(e) => {
                return Err(plain_error(e));
            },
        }
    }

    function read_vectored(write self, write buffers: Slice<Slice<u8>>): Result<usize, fs.OsError> {
        let write total: usize = 0;
        for part of buffers {
            match (self.read_bytes(write part)) {
                Ok(n) => {
                    total = total + n;
                    if (n < part.len()) {
                        return Ok(total);
                    }
                },
                Err(e) => {
                    if (total == 0) {
                        return Err(e);
                    }
                    return Ok(total);
                },
            }
        }
        return Ok(total);
    }
}

@trusted_access
export struct PipeWriter {
    handle: i64,

    // Closes the end; the reading side sees the end of the stream once every write end is gone.
    trusted function close(move self): Result<void, fs.OsError> {
        let h = self.handle;
        self.handle = -1;
        if (h >= 0) {
            let r = tn_os_pipe_close(h);
            if (r < 0) {
                return Err(fs.error_of(r));
            }
        }
        return Ok(());
    }

    trusted function write_until(write self, read data: Slice<u8>, deadline: time.Deadline): Result<usize, PipeError> {
        return pipe_write_timed(self.handle, data, deadline_millis(deadline), 0);
    }

    trusted function write_cancellable(write self, read data: Slice<u8>, read token: cancel.CancelToken, deadline: time.Deadline): Result<usize, PipeError> {
        return pipe_write_timed(self.handle, data, deadline_millis(deadline), token.handle);
    }

    trusted async function write_async(write self, read data: Slice<u8>): Result<usize, PipeError> {
        return await pipe_write_async(self.handle, false, data, time.Deadline.never(), 0);
    }

    trusted async function write_async_until(write self, read data: Slice<u8>, deadline: time.Deadline): Result<usize, PipeError> {
        return await pipe_write_async(self.handle, false, data, deadline, 0);
    }

    trusted async function write_async_cancellable(write self, read data: Slice<u8>, read token: cancel.CancelToken, deadline: time.Deadline): Result<usize, PipeError> {
        return await pipe_write_async(self.handle, false, data, deadline, token.handle);
    }
}

PipeWriter implements ops.Drop, io.Writer<fs.OsError>, io.Flush<fs.OsError> {
    trusted function drop(read self): void {
        if (self.handle >= 0) {
            tn_os_pipe_close(self.handle);
        }
    }

    trusted function write_bytes(write self, read data: Slice<u8>): Result<usize, fs.OsError> {
        match (pipe_write_timed(self.handle, data, -1, 0)) {
            Ok(n) => {
                return Ok(n);
            },
            Err(e) => {
                return Err(plain_error(e));
            },
        }
    }

    function write_vectored(write self, read buffers: Slice<Slice<u8>>): Result<usize, fs.OsError> {
        let write total: usize = 0;
        for part of buffers {
            match (self.write_bytes(part)) {
                Ok(n) => {
                    total = total + n;
                },
                Err(e) => {
                    if (total == 0) {
                        return Err(e);
                    }
                    return Ok(total);
                },
            }
        }
        return Ok(total);
    }

    // A pipe has no user-space buffer, so there is nothing to flush.
    function flush(write self): Result<void, fs.OsError> {
        return Ok(());
    }
}

// The child's input: a view over the pipe, not an owner.
@trusted_access
@borrowed_resource
export struct ChildStdin {
    handle: Ptr<u8>,

    trusted async function write_async(write self, read data: Slice<u8>): Result<usize, PipeError> {
        return await pipe_write_async(child_address(self.handle), true, data, time.Deadline.never(), 0);
    }

    trusted async function write_async_until(write self, read data: Slice<u8>, deadline: time.Deadline): Result<usize, PipeError> {
        return await pipe_write_async(child_address(self.handle), true, data, deadline, 0);
    }

    trusted async function write_async_cancellable(write self, read data: Slice<u8>, read token: cancel.CancelToken, deadline: time.Deadline): Result<usize, PipeError> {
        return await pipe_write_async(child_address(self.handle), true, data, deadline, token.handle);
    }
}

@trusted_access
@borrowed_resource
export struct ChildStdout {
    handle: Ptr<u8>,

    trusted async function read_async(write self, write buffer: Slice<u8>): Result<usize, PipeError> {
        return await pipe_read_async(tn_os_stream_pipe(child_address(self.handle), 1), write buffer, time.Deadline.never(), 0);
    }

    trusted async function read_async_until(write self, write buffer: Slice<u8>, deadline: time.Deadline): Result<usize, PipeError> {
        return await pipe_read_async(tn_os_stream_pipe(child_address(self.handle), 1), write buffer, deadline, 0);
    }

    trusted async function read_async_cancellable(write self, write buffer: Slice<u8>, read token: cancel.CancelToken, deadline: time.Deadline): Result<usize, PipeError> {
        return await pipe_read_async(tn_os_stream_pipe(child_address(self.handle), 1), write buffer, deadline, token.handle);
    }
}

@trusted_access
@borrowed_resource
export struct ChildStderr {
    handle: Ptr<u8>,

    trusted async function read_async(write self, write buffer: Slice<u8>): Result<usize, PipeError> {
        return await pipe_read_async(tn_os_stream_pipe(child_address(self.handle), 2), write buffer, time.Deadline.never(), 0);
    }

    trusted async function read_async_until(write self, write buffer: Slice<u8>, deadline: time.Deadline): Result<usize, PipeError> {
        return await pipe_read_async(tn_os_stream_pipe(child_address(self.handle), 2), write buffer, deadline, 0);
    }

    trusted async function read_async_cancellable(write self, write buffer: Slice<u8>, read token: cancel.CancelToken, deadline: time.Deadline): Result<usize, PipeError> {
        return await pipe_read_async(tn_os_stream_pipe(child_address(self.handle), 2), write buffer, deadline, token.handle);
    }
}

ChildStdin implements io.Writer<fs.OsError> {
    trusted function write_bytes(write self, read data: Slice<u8>): Result<usize, fs.OsError> {
        return pipe_write(child_address(self.handle), data);
    }

    function write_vectored(write self, read buffers: Slice<Slice<u8>>): Result<usize, fs.OsError> {
        return pipe_write_many(child_address(self.handle), buffers);
    }
}

ChildStdout implements io.Reader<fs.OsError> {
    // At most `buffer.len()` bytes; `0` for a non-empty buffer is the end of the stream.
    trusted function read_bytes(write self, write buffer: Slice<u8>): Result<usize, fs.OsError> {
        return pipe_read(child_address(self.handle), 1, write buffer);
    }

    function read_vectored(write self, write buffers: Slice<Slice<u8>>): Result<usize, fs.OsError> {
        return pipe_read_many(child_address(self.handle), 1, write buffers);
    }
}

ChildStderr implements io.Reader<fs.OsError> {
    trusted function read_bytes(write self, write buffer: Slice<u8>): Result<usize, fs.OsError> {
        return pipe_read(child_address(self.handle), 2, write buffer);
    }

    function read_vectored(write self, write buffers: Slice<Slice<u8>>): Result<usize, fs.OsError> {
        return pipe_read_many(child_address(self.handle), 2, write buffers);
    }
}

// Signals (Phase 51 section 2.35).
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_signal_watch(read mask: usize, read take_over: i64, read token: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_signal_wait(read handle: i64, read timeout_ms: i64, read token: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_signal_close(read handle: i64): i64;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_os_child_send_signal(read child: i64, read kind: i64): i64;

// The signals a program can receive and send (section 2.35 item 1). `Hangup` exists on POSIX only.
export enum Signal {
    Interrupt,
    Terminate,
    Hangup,
}

function signal_kind(read signal: Signal): i64 {
    match (signal) {
        .Interrupt => { return 1; },
        .Terminate => { return 2; },
        .Hangup => { return 3; },
    }
}

function signal_bit(read signal: Signal): usize {
    match (signal) {
        .Interrupt => { return 2; },
        .Terminate => { return 4; },
        .Hangup => { return 8; },
    }
}

function signal_of(read kind: i64): Signal {
    if (kind == 1) {
        return Signal.Interrupt;
    }
    if (kind == 2) {
        return Signal.Terminate;
    }
    return Signal.Hangup;
}

// A set of kinds, and whether a disposition another party chose may be replaced (section 2.35 item 3).
export struct SignalSet {
    bits: usize,
    replace: bool,

    function of(read signal: Signal): SignalSet {
        return SignalSet(signal_bit(signal), false);
    }

    function with(read self, read signal: Signal): SignalSet {
        return SignalSet(self.bits | signal_bit(signal), self.replace);
    }

    function take_over(read self): SignalSet {
        return SignalSet(self.bits, true);
    }

    function contains(read self, read signal: Signal): bool {
        return (self.bits & signal_bit(signal)) != 0;
    }
}

export enum SignalError {
    Os(fs.OsError),
    TimedOut,
    Cancelled,
}

function signal_error(read code: i64): SignalError {
    if (code == 0 - 100) {
        return SignalError.TimedOut;
    }
    if (code == 0 - 101) {
        return SignalError.Cancelled;
    }
    return SignalError.Os(fs.error_of(code));
}

trusted function signal_register(read kinds: SignalSet, token: i64): i64 {
    let replace: i64 = 0;
    if (kinds.replace) {
        replace = 1;
    }
    return tn_os_signal_watch(kinds.bits, replace, token);
}

// The authority to receive process signals (section 2.35 item 1); obtained from `ProcessContext.signals`.
@trusted_access
export struct SignalAuthority {
    // A watcher of `kinds`: each one sees every signal of its kinds that arrives after it is created.
    trusted function watch(read self, read kinds: SignalSet): Result<SignalWatcher, fs.OsError> {
        if (kinds.bits == 0) {
            return Err(fs.OsError.InvalidOptions);
        }
        let h = signal_register(kinds, 0);
        if (h < 0) {
            return Err(fs.error_of(h));
        }
        return Ok(SignalWatcher(h));
    }

    // Sets `token` when a signal of `kinds` arrives, while the returned guard lives (section 2.35 item 5).
    trusted function cancel_on(read self, read kinds: SignalSet, read token: cancel.CancelToken): Result<SignalCancel, fs.OsError> {
        if (kinds.bits == 0) {
            return Err(fs.OsError.InvalidOptions);
        }
        let h = signal_register(kinds, token.handle);
        if (h < 0) {
            return Err(fs.error_of(h));
        }
        return Ok(SignalCancel(h));
    }
}

trusted function signal_wait(handle: i64, timeout: i64, token: i64): Result<Signal, SignalError> {
    let r = tn_os_signal_wait(handle, timeout, token);
    if (r < 0) {
        return Err(signal_error(r));
    }
    return Ok(signal_of(r));
}

@trusted_access
export struct SignalWatcher {
    handle: i64,

    // The next signal; kinds pending together are returned one per call, duplicates of a kind may coalesce.
    trusted function wait(write self): Result<Signal, SignalError> {
        return signal_wait(self.handle, -1, 0);
    }

    trusted function wait_until(write self, deadline: time.Deadline): Result<Signal, SignalError> {
        return signal_wait(self.handle, deadline_millis(deadline), 0);
    }

    trusted function wait_cancellable(write self, read token: cancel.CancelToken, deadline: time.Deadline): Result<Signal, SignalError> {
        return signal_wait(self.handle, deadline_millis(deadline), token.handle);
    }

    trusted function close(move self): void {
        let h = self.handle;
        self.handle = -1;
        if (h >= 0) {
            tn_os_signal_close(h);
        }
    }

    trusted async function wait_async(write self): Result<Signal, SignalError> {
        return await wait_signal_async(self.handle, time.Deadline.never(), 0);
    }

    trusted async function wait_async_until(write self, deadline: time.Deadline): Result<Signal, SignalError> {
        return await wait_signal_async(self.handle, deadline, 0);
    }

    trusted async function wait_async_cancellable(write self, read token: cancel.CancelToken, deadline: time.Deadline): Result<Signal, SignalError> {
        return await wait_signal_async(self.handle, deadline, token.handle);
    }
}

SignalWatcher implements ops.Drop {
    trusted function drop(read self): void {
        if (self.handle >= 0) {
            tn_os_signal_close(self.handle);
        }
    }
}

@trusted_access
export struct SignalCancel {
    handle: i64,

    trusted function close(move self): void {
        let h = self.handle;
        self.handle = -1;
        if (h >= 0) {
            tn_os_signal_close(h);
        }
    }
}

SignalCancel implements ops.Drop {
    trusted function drop(read self): void {
        if (self.handle >= 0) {
            tn_os_signal_close(self.handle);
        }
    }
}

export extension ChildSignals for ChildProcess {
    // Sends `signal` to the child, or to its group under `ManagedGroup` (section 2.35 item 6). POSIX only; Windows
    // answers `Unsupported`. The child is not consumed.
    trusted function send_signal(read self, read signal: Signal): Result<void, fs.OsError> {
        if (self.finished) { return Err(fs.OsError.InvalidMode); }
        let r = tn_os_child_send_signal(self.handle, signal_kind(signal));
        if (r < 0) {
            return Err(fs.error_of(r));
        }
        return Ok(());
    }
}
", include_str!("std_process_pipeline.tn"), "\n", include_str!("std_process_async.tn"));

/// `std.stdio` - the standard streams (Phase 51 section 2.11).
pub const STD_STDIO: &str = "\
import core.io;
import std.fs;

// Phase 51 rev 21: standard input, output and error as resources a program obtains from the
// `StdioAuthority` of its context. Output goes through the same C streams `print` uses, so the
// two keep their order; input is a byte stream. A failure is reported out of band by the runtime
// (`tn_os_failed`, `tn_os_last_code`), so a byte count never doubles as an error.
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_stdio_read(read fd: usize, read dest: usize, read cap: usize): usize;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_stdio_write(read fd: usize, read src: usize, read len: usize): usize;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_stdio_flush(read fd: usize): usize;
@effect_ceiling(\"none\")
extern(native) function tn_os_failed(): usize;

@trusted_access
export struct Stdin {
}

@trusted_access
export struct Stdout {
}

@trusted_access
export struct Stderr {
}

@trusted_access
export struct StdioAuthority {
    trusted function stdin(read self): Stdin {
        return Stdin();
    }

    trusted function stdout(read self): Stdout {
        return Stdout();
    }

    trusted function stderr(read self): Stderr {
        return Stderr();
    }
}

// Writes the whole slice to stream `fd` (1 output, 2 error).
trusted function put(fd: usize, read data: Slice<u8>): Result<usize, fs.OsError> {
    let n = data.len();
    if (n == 0) {
        return Ok(0);
    }
    let put = tn_stdio_write(fd, address_of(data[0]), n);
    if (tn_os_failed() != 0) {
        return Err(fs.OsError.Other(fs.last_code()));
    }
    return Ok(put);
}

// Writes the buffers in order; an error after some bytes went out reports those bytes.
trusted function put_all(fd: usize, read buffers: Slice<Slice<u8>>): Result<usize, fs.OsError> {
    let write total = 0;
    for part of buffers {
        match (put(fd, part)) {
            Ok(n) => {
                total = total + n;
            },
            Err(e) => {
                if (total == 0) {
                    return Err(e);
                }
                return Ok(total);
            },
        }
    }
    return Ok(total);
}

trusted function sync(fd: usize): Result<void, fs.OsError> {
    tn_stdio_flush(fd);
    if (tn_os_failed() != 0) {
        return Err(fs.OsError.Other(fs.last_code()));
    }
    return Ok(());
}

Stdin implements io.Reader<fs.OsError> {
    // At most `buffer.len()` bytes, blocking until at least one is available; `0` for a
    // non-empty buffer is the end of input, a closed pipe included.
    trusted function read_bytes(write self, write buffer: Slice<u8>): Result<usize, fs.OsError> {
        let n = buffer.len();
        if (n == 0) {
            return Ok(0);
        }
        let got = tn_stdio_read(0, address_of(buffer[0]), n);
        if (tn_os_failed() != 0) {
            return Err(fs.OsError.Other(fs.last_code()));
        }
        return Ok(got);
    }

    // Section 6.3.2's default: keep taking buffers until one is short or the list ends.
    function read_vectored(write self, write buffers: Slice<Slice<u8>>): Result<usize, fs.OsError> {
        let write total = 0;
        for part of buffers {
            match (self.read_bytes(write part)) {
                Ok(n) => {
                    total = total + n;
                    if (n < part.len()) {
                        return Ok(total);
                    }
                },
                Err(e) => {
                    if (total == 0) {
                        return Err(e);
                    }
                    return Ok(total);
                },
            }
        }
        return Ok(total);
    }
}

Stdout implements io.Writer<fs.OsError> {
    trusted function write_bytes(write self, read data: Slice<u8>): Result<usize, fs.OsError> {
        return put(1, data);
    }

    trusted function write_vectored(write self, read buffers: Slice<Slice<u8>>): Result<usize, fs.OsError> {
        return put_all(1, buffers);
    }
}

Stdout implements io.Flush<fs.OsError> {
    trusted function flush(write self): Result<void, fs.OsError> {
        return sync(1);
    }
}

Stderr implements io.Writer<fs.OsError> {
    trusted function write_bytes(write self, read data: Slice<u8>): Result<usize, fs.OsError> {
        return put(2, data);
    }

    trusted function write_vectored(write self, read buffers: Slice<Slice<u8>>): Result<usize, fs.OsError> {
        return put_all(2, buffers);
    }
}

Stderr implements io.Flush<fs.OsError> {
    trusted function flush(write self): Result<void, fs.OsError> {
        return sync(2);
    }
}
";

/// `std.context` — the bootstrap boundary (Phase 51 51A, Design §3.1). The
/// runtime provides a `ProcessContext` to the application entry point; reusable
/// APIs receive a *slice* of it, never the whole context and never an implicit
/// global.
pub const STD_CONTEXT: &str = "\
import std.fs;
import std.process;
import std.env;
import std.stdio;
import std.net;

// §3.1 (Phase 51): the bootstrap boundary. The runtime provides it to
// `function main(ctx: ProcessContext)`; a library takes the slice it needs
// (`fs.FileSystemAuthority`, …) instead of the context.
//
// 51A grants no capability: there is no OS provider in the MVP yet, so the
// runtime hands over zero-initialized handles and no operation is reachable
// through them. The lifetime rule (§2.2) is therefore satisfied trivially: the
// provider that will back these handles does not exist yet.
@trusted_access
export struct ProcessContext {
    filesystem: fs.FileSystemAuthority,
    processes: process.ProcessAuthority,
    environment: env.EnvironmentView,
    stdio: stdio.StdioAuthority,
    net: net.NetAuthority,
    signals: process.SignalAuthority,
}
";

/// `std.testing` - the environment a native test may receive (Phase 51 OS-D16, rev 25).
///
/// `TestEnv` carries the two confined roots the harness already exports to a test process:
/// `scratch` over `TN_NATIVE_TEST_DIR` (the per-test writable directory) and `package` over
/// `TN_TEST_PACKAGE_ROOT` (the package root, which tests treat as read-only by convention).
/// Both are opened through the context's `FileSystemAuthority`, so the same target gate as
/// `open_root` applies (Windows and Linux).
pub const STD_TESTING: &str = "\
import std.context;
import std.fs;
import std.path as paths;
import alloc.string as text;

@trusted_access
export struct TestEnv {
    scratch: fs.Dir,
    package: fs.Dir,

    // Builds the two confined roots from the variables the native-test runner sets.
    trusted function new(read context: context.ProcessContext): Result<TestEnv, fs.OsError> {
        let scratch_value = try context.environment.var(\"TN_NATIVE_TEST_DIR\") else {
            return Err(fs.OsError.NotFound);
        };
        let package_value = try context.environment.var(\"TN_TEST_PACKAGE_ROOT\") else {
            return Err(fs.OsError.NotFound);
        };
        let scratch_path = paths.Path.from_text(scratch_value.as_slice());
        let package_path = paths.Path.from_text(package_value.as_slice());
        let scratch = try context.filesystem.open_root(scratch_path.as_slice()) else (let error) {
            return Err(error);
        };
        let package = try context.filesystem.open_root(package_path.as_slice()) else (let error) {
            return Err(error);
        };
        return Ok(TestEnv { scratch: scratch, package: package });
    }
}
";

/// `std.os.unix` - operations that exist only on POSIX targets (Phase 51 section 2.48, OPEN-FSX-Q2).
///
/// `DirUnix.open_with_permissions` opens like `Dir.open` and gives a file it creates the
/// permission set `permissions` (before the umask) in the same system call, so a private file
/// never exists with the default mode. Windows answers `Unsupported`. The pack is opt-in: it
/// is reached only by importing it.
pub const STD_OS_UNIX: &str = "\
import std.fs;
import std.path as paths;

export extension DirUnix for fs.Dir {
    // Opens `path` as `Dir.open` does; a file this call creates starts with `permissions` (the low twelve
    // POSIX bits, before the umask) instead of the default `0o666`. An existing file keeps its own.
    function open_with_permissions<P: paths.AsPath>(read self, read path_arg: P, read mode: fs.Mode, permissions: u32): Result<fs.File, fs.OsError> {
        let read path = path_arg.as_path();
        return fs.open_with_permissions(self, path, mode, permissions);
    }
}
";

/// `std.time` - the monotonic clock (Phase 51 section 2.9).
///
/// `Instant` is a monotonic point in time of unspecified epoch (nanoseconds, `i64`) and
/// `Duration` a non-negative span (nanoseconds, `u64`). `Instant.now()` is infallible: the
/// runtime provider `tn_clock_monotonic_ns` aborts with a `typednative: clock ...` line on an
/// OS failure instead of returning a value. `Duration` arithmetic saturates; `elapsed` and
/// `since` never produce a negative span. The wall clock, `sleep` and formatting are
/// deferred (Phase 51 section 2.9 item 5).
/// `std.date` - dates and time zones (Phase 58).
pub const STD_DATE: &str = include_str!("std_date.tn");
pub const STD_TEXT: &str = concat!(
    include_str!("std_text.tn"),
    "\n",
    include_str!("std_text_normalization.tn"),
    "\n",
    include_str!("std_text_operations.tn")
);
pub const STD_JSON: &str = include_str!("std_json.tn");
pub const STD_HTTP: &str = concat!(
    include_str!("std_http.tn"),
    "\n",
    include_str!("std_http_types.tn"),
    "\n",
    include_str!("std_http_headers.tn"),
    "\n",
    include_str!("std_http_url.tn"),
    "\n",
    include_str!("std_http_client.tn"),
    "\n",
    include_str!("std_http_managed.tn"),
    "\n",
    include_str!("std_http_policy.tn"),
    "\n",
    include_str!("std_http_cookie.tn"),
    "\n",
    include_str!("std_http_upload.tn"),
    "\n",
    include_str!("std_http_redirect.tn"),
    "\n",
    include_str!("std_http_pool.tn"),
    "\n",
    include_str!("std_http_server.tn"),
    "\n",
    include_str!("std_http_proxy.tn"),
    "\n",
    include_str!("std_http_cache.tn"),
    "\n",
    include_str!("std_http_router.tn"),
    "\n",
    include_str!("std_http_service.tn"),
    "\n",
    include_str!("std_http_websocket.tn"),
    "\n",
    include_str!("std_http_websocket_server.tn")
);

pub const STD_REGEX: &str = include_str!("std_regex.tn");
pub const STD_YAML: &str = include_str!("std_yaml.tn");
pub const STD_LOCALE: &str = concat!(
    include_str!("std_locale.tn"),
    "\n",
    include_str!("std_locale_intl.tn"),
    "\n",
    include_str!("std_locale_data.tn")
);
mod math;
pub static STD_MATH: std::sync::LazyLock<String> = std::sync::LazyLock::new(math::source);
pub const STD_RAND: &str = include_str!("std_rand.tn");
pub const STD_TRACING: &str = include_str!("std_tracing.tn");
pub const STD_METRICS: &str = include_str!("std_metrics.tn");
pub const STD_LOG: &str = concat!(
    include_str!("std_log.tn"),
    "\n",
    include_str!("std_log_service.tn"),
    "\n",
    include_str!("std_log_queue.tn"),
    "\n",
    include_str!("std_log_rotation.tn"),
);
pub const STD_CSV: &str = include_str!("std_csv.tn");
pub const STD_TOML: &str = include_str!("std_toml.tn");

pub const STD_TIME: &str = "import alloc.array;
import core.mem;

export struct Instant {
    nanos: i64,
}

export struct Duration {
    nanos: u64,
}

// Phase51 section2.9 item3: a runtime clock observation is read-only CPU work.
@effect_ceiling(\"none\")
extern(native) function tn_clock_monotonic_ns(): i64;

export extension InstantMethods for Instant {
    trusted function now(): Instant {
        return Instant(tn_clock_monotonic_ns());
    }

    function since(read self, earlier: Instant): Duration {
        if (self.nanos <= earlier.nanos) {
            return Duration(0);
        }
        let span = try try_cast<u64>(self.nanos - earlier.nanos) else {
            return Duration(0);
        };
        return Duration(span);
    }

    function elapsed(read self): Duration {
        let current = Instant.now();
        return current.since(self);
    }
}

export extension DurationMethods for Duration {
    function zero(): Duration {
        return Duration(0);
    }

    function try_from_millis(value: u64): Duration? {
        if (value > 18446744073709) { return none; }
        return Duration(value * 1000000);
    }

    function try_from_secs(value: u64): Duration? {
        if (value > 18446744073) { return none; }
        return Duration(value * 1000000000);
    }

    // Saturate like saturating_add. Use try_from_* to reject overflow.
    function from_millis(value: u64): Duration {
        let span = try Duration.try_from_millis(value) else { return Duration(18446744073709551615); };
        return span;
    }

    function from_secs(value: u64): Duration {
        let span = try Duration.try_from_secs(value) else { return Duration(18446744073709551615); };
        return span;
    }

    function as_nanos(read self): u64 {
        return self.nanos;
    }

    function as_micros(read self): u64 {
        return self.nanos / 1000;
    }

    function as_millis(read self): u64 {
        return self.nanos / 1000000;
    }

    function as_secs(read self): u64 {
        return self.nanos / 1000000000;
    }

    function saturating_add(read self, other: Duration): Duration {
        let max: u64 = 18446744073709551615;
        if (other.nanos > max - self.nanos) {
            return Duration(max);
        }
        return Duration(self.nanos + other.nanos);
    }

    function saturating_sub(read self, other: Duration): Duration {
        if (other.nanos >= self.nanos) {
            return Duration(0);
        }
        return Duration(self.nanos - other.nanos);
    }
}

// Phase 51 section 2.22: a point on the monotonic clock by which something must be done. It is
// built on `Instant`, never on a wall clock, so it does not jump with a clock adjustment.
export struct Deadline {
    nanos: i64,
}

export extension DeadlineMethods for Deadline {
    // Now plus `span`, saturating at the largest representable instant.
    function after(span: Duration): Deadline {
        let now = Instant.now().nanos;
        let max: i64 = 9223372036854775807;
        let room = try try_cast<u64>(max - now) else {
            return Deadline(max);
        };
        if (span.nanos >= room) {
            return Deadline(max);
        }
        let add = try try_cast<i64>(span.nanos) else {
            return Deadline(max);
        };
        return Deadline(now + add);
    }

    function at(instant: Instant): Deadline {
        return Deadline(instant.nanos);
    }

    // A deadline that does not expire (the largest representable instant), for a wait bounded only
    // by a cancellation token.
    function never(): Deadline {
        return Deadline(9223372036854775807);
    }

    // The span left, zero once the deadline is reached.
    function remaining(read self): Duration {
        let target = Instant(self.nanos);
        return target.since(Instant.now());
    }

    function expired(read self): bool {
        return self.remaining().as_nanos() == 0;
    }
}

// Phase 51 section 2.9 item 4: the benchmark helper. Warm-up (at least one call and
// `iterations / 10`), then `samples` batches of `iterations` calls, each batch timed with one
// pair of readings; the result of every call goes through `black_box`. The allocation delta
// covers the measured batches only (the sample buffer is reserved before the first one).
export struct BenchResult {
    median_ns: u64,
    min_ns: u64,
    samples: u64,
    allocations_per_iter: u64,
}

export trusted function bench<T>(name: string, iterations: u64, samples: u64, f: function() -> T): BenchResult {
    let per_batch: u64 = iterations;
    if (per_batch == 0) {
        per_batch = 1;
    }
    let batches: u64 = samples;
    if (batches == 0) {
        batches = 1;
    }
    let warm: u64 = per_batch / 10;
    if (warm == 0) {
        warm = 1;
    }
    let w: u64 = 0;
    while (w < warm) {
        let _ = mem.black_box(f());
        w = w + 1;
    }
    let times = array.Array<u64>.with_capacity(batches);
    let allocated_before = mem.alloc_count();
    let s: u64 = 0;
    while (s < batches) {
        let started = Instant.now();
        let i: u64 = 0;
        while (i < per_batch) {
            let _ = mem.black_box(f());
            i = i + 1;
        }
        let batch = started.elapsed().as_nanos();
        times.push(batch / per_batch);
        s = s + 1;
    }
    let allocated = mem.alloc_count() - allocated_before;
    let write sorted = times.slice_mut();
    let a: u64 = 1;
    while (a < batches) {
        let key = sorted[a];
        let b: u64 = a;
        while (b > 0 && sorted[b - 1] > key) {
            sorted[b] = sorted[b - 1];
            b = b - 1;
        }
        sorted[b] = key;
        a = a + 1;
    }
    let result = BenchResult(sorted[batches / 2], sorted[0], batches, allocated / (per_batch * batches));
    print(name);
    print(`: median `);
    print(result.median_ns);
    print(` ns, min `);
    print(result.min_ns);
    print(` ns, samples `);
    print(result.samples);
    print(`, allocs/iter `);
    println(result.allocations_per_iter);
    return result;
}
";

/// `std.parallel` - the failure of a `parallel for` (Phase 47 increment H1, rev 64).
///
/// `Failures<E>` is the handle of one failing region: the compiler creates it before the loop
/// (`begin`), every failing iteration moves its error into a slot of the runtime's failure frame
/// (`record`), and the join (`finish`) reads the records in iteration order into the aggregate. The
/// lowest-indexed failure is `primary`; the others follow in index order. A failure of an
/// iteration above the lowest recorded one that had not started is skipped by the runtime (the
/// prefix rule), so `others` is a best-effort subset outside the one-worker equality.
pub const STD_PARALLEL: &str = "import alloc.array;

// CPU failure bookkeeping: allocation and GC safepoints do not suspend tasks.
@effect_ceiling(\"none\")
extern(native) function tn_pfail_begin(size: usize): Ptr<u8>;
@effect_ceiling(\"none\")
extern(native) function tn_pfail_slot(frame: Ptr<u8>): Ptr<u8>;
@effect_ceiling(\"none\")
extern(native) function tn_pfail_slot_at(frame: Ptr<u8>, index: usize): Ptr<u8>;
@effect_ceiling(\"none\")
extern(native) function tn_pfail_serial_step(index: i64): i64;
@effect_ceiling(\"none\")
extern(native) function tn_pfail_count(frame: Ptr<u8>): usize;
@effect_ceiling(\"none\")
extern(native) function tn_pfail_index(frame: Ptr<u8>, position: usize): usize;
@effect_ceiling(\"none\")
extern(native) function tn_pfail_ptr(frame: Ptr<u8>, position: usize): Ptr<u8>;
@effect_ceiling(\"none\")
extern(native) function tn_pfail_end(frame: Ptr<u8>): void;

// The logical position of an iteration in its loop (the zero-based index in iteration order).
export struct ParallelNodeId {
    value: usize,
}

export extension ParallelNodeIdMethods for ParallelNodeId {
    function ordinal(read self): usize {
        return self.value;
    }
}

export struct NodeFailure<E> {
    node: ParallelNodeId,
    error: E,
}

// The failed iterations of a region, in iteration order: `primary` is the lowest-indexed.
export struct ParallelFailure<E> {
    primary: NodeFailure<E>,
    others: alloc.array.Array<NodeFailure<E>>,
}

// The frame is synchronised by the runtime (a lock around the slot reservation, a slot per failure),
// so the handle is shared across the workers of its own loop (`@thread_safe`).
@thread_safe
export struct Failures<E> {
    frame: Ptr<u8>,
}

// The three functions the compiler calls for a failing `parallel for` (Phase 47 rev 64): the frame
// before the loop, one record per failing iteration, the aggregate after the join. They are free
// functions so the compiler finds them by owning module path; `record_failure` is the one call the
// loop's conflict analysis does not count as a write to the shared handle (every failing iteration
// reserves a slot of its own in the runtime).
export trusted function begin_failures<E>(): Failures<E> {
    return Failures<E>(tn_pfail_begin(size_of<E>()));
}

export trusted function record_failure<E>(read failures: Failures<E>, move error: E): void {
    let slot = Ptr<E>.from_address(tn_pfail_slot(failures.frame).address());
    slot.raw_write(error);
}

// The region form (Phase 47 rev 66): the failing node's canonical id is the record's index.
export trusted function record_node_failure<E>(read failures: Failures<E>, node: usize, move error: E): void {
    let slot = Ptr<E>.from_address(tn_pfail_slot_at(failures.frame, node).address());
    slot.raw_write(error);
}

// The serial schedule's per-iteration step (Phase 47 rev 69): publishes the iteration index and
// answers whether a lower iteration already failed, so this one and every later one is skipped.
export trusted function step_failures(index: i64): bool {
    return tn_pfail_serial_step(index) != 0;
}

export trusted function finish_failures<E>(read failures: Failures<E>): Result<void, ParallelFailure<E>> {
    return failures.finish();
}

// One failure of a nest of regions with the path that names it (Phase 47 rev 72): `path` holds
// the node ordinals from the outermost region inward (`[1, 0]` is node 0 of the region nested in
// node 1), the same numbers `--explain-parallel` spells `N1.N0`.
export struct FlatFailure<E> {
    path: alloc.array.Array<usize>,
    error: E,
}

// The failures of the regions nested one level deep in the nodes of a region, flattened in
// canonical order: the outer nodes in order (`primary` first), and inside each its inner region's
// `primary` then `others`. Only the leaf errors are copied (`E.Copyable`); the aggregate is
// borrowed and stays usable.
export function flatten_failures<E>(read failure: ParallelFailure<ParallelFailure<E>>): alloc.array.Array<FlatFailure<E>> where E.Copyable {
    let out = alloc.array.Array<FlatFailure<E>>.new();
    append_inner<E>(write out, failure.primary.node.ordinal(), failure.primary.error);
    let others = failure.others.slice();
    let position: usize = 0;
    while (position < others.len()) {
        append_inner<E>(write out, others[position].node.ordinal(), others[position].error);
        position += 1;
    }
    return out;
}

function append_inner<E>(write out: alloc.array.Array<FlatFailure<E>>, outer: usize, read inner: ParallelFailure<E>): void where E.Copyable {
    let first = alloc.array.Array<usize>.new();
    first.push(outer);
    first.push(inner.primary.node.ordinal());
    out.push(FlatFailure<E>(first, inner.primary.error));
    let others = inner.others.slice();
    let position: usize = 0;
    while (position < others.len()) {
        let path = alloc.array.Array<usize>.new();
        path.push(outer);
        path.push(others[position].node.ordinal());
        out.push(FlatFailure<E>(path, others[position].error));
        position += 1;
    }
}

export extension<E> FailuresMethods for Failures<E> {
    // Creates the frame the next pool call on this thread will run with.
    trusted function begin(): Failures<E> {
        return begin_failures<E>();
    }

    // Moves the error of the failing iteration into a fresh slot; callable from any worker.
    trusted function record(read self, move error: E): void {
        record_failure<E>(self, error);
    }

    trusted function fetch(read self, position: usize): NodeFailure<E> {
        let slot = Ptr<E>.from_address(tn_pfail_ptr(self.frame, position).address());
        return NodeFailure<E>(ParallelNodeId(tn_pfail_index(self.frame, position)), slot.raw_read());
    }

    // The join: `Ok` when no iteration failed, else the records in iteration order.
    trusted function finish(read self): Result<void, ParallelFailure<E>> {
        let count = tn_pfail_count(self.frame);
        tn_pfail_end(self.frame);
        if (count == 0) {
            return Ok(());
        }
        let primary = self.fetch(0);
        let others = alloc.array.Array<NodeFailure<E>>.new();
        let position: usize = 1;
        while (position < count) {
            others.push(self.fetch(position));
            position += 1;
        }
        return Err(ParallelFailure<E>(primary, others));
    }
}
";

/// `std.sync` — synchronization over `core` atomics (Phase 51).
///
/// ## Landed surface (Phase 47 increment F.2, design §19)
///
/// `Mutex` is the v1 locking **policy** and `Shared<T, Policy>` is the protected
/// value with its lock word. The operations take a closure whose parameter *is* the
/// protected reference and run it under the lock, which is what the region rules
/// recognize by owning module path (so an update inside a `parallel for` is the legal
/// path E4701's “Shared” remedy names, not a cross-iteration conflict). The lock
/// word is caller storage and the runtime owns the algorithm: the lock calls spin
/// to the collector safepoint, so a blocked mutator cannot stall a stop-the-world
/// rendezvous. The design spelling `Shared<Stats, Mutex>(Stats())` is realized as the
/// associated function `Shared<T, Policy>.new(value)` (Phase 48 rev 9). Two policies are
/// recognized: `Mutex`, whose lock word is taken exclusively for both `read` and `write`,
/// and `RwLock`, where bit 0 of the same word is the writer flag and the remaining bits
/// count readers, so `read` takes a shared slot and `write` the exclusive one. `E4715`,
/// the escape rule for the protected reference, landed at rev 23; `Channel` remains.
pub const STD_SYNC: &str = concat!("\
import alloc.arc;
import alloc.allocator;
import core.task;
import alloc.array;
import alloc.collections;
import core.hash;
import core.atomic;
import core.ops;
import core.cancellation as cancel;
import std.time;

export struct Mutex {
}

export struct RwLock {
}

export struct Shared<T, Policy> {
    lock: i32,
    value: T,
}

@effect_ceiling(\"none\")
extern(native) function tn_mutex_lock(read word: Ptr<i32>): void;
@effect_ceiling(\"none\")
extern(native) function tn_mutex_unlock(read word: Ptr<i32>): void;

@effect_ceiling(\"none\")
extern(native) function tn_rwlock_read_lock(read word: Ptr<i32>): void;
@effect_ceiling(\"none\")
extern(native) function tn_rwlock_read_unlock(read word: Ptr<i32>): void;
@effect_ceiling(\"none\")
extern(native) function tn_rwlock_write_lock(read word: Ptr<i32>): void;
@effect_ceiling(\"none\")
extern(native) function tn_rwlock_write_unlock(read word: Ptr<i32>): void;

export extension<T, Policy> SharedMethods for Shared<T, Policy> {
    function new(move value: T): Shared<T, Policy> {
        return Shared<T, Policy>(0, move value);
    }
}

// --- Phase 47 increment F (A47-08): the communication surface ---------------
//
// The runtime algorithms landed at rev 44 (`tn_channel_*`, `tn_barrier_wait`)
// and the semaphore with this increment; these declarations are the library
// wrapper the design §26/§19 calls for, so a use of `Channel`/`Barrier`/
// `Semaphore` resolves and runs instead of naming nothing.
//
// Recorded v1 limits (phase-47 status §14 item 1):
// - The blocking forms (`Channel.receive`, `Barrier.wait` with `count > 1`,
//   `Semaphore.acquire` with no permit) need concurrent participants; in a
//   serial region they can block forever. The non-blocking forms (`try_receive`,
//   `try_acquire`) and `Barrier.wait` with `count == 1` are usable today.
// - A call from inside a `parallel for` iteration is still E4701 unless the
//   operation is compiler-recognized (the `Shared` precedent); this surface is
//   a plain library call, so it is for serial/driver code until that lands.
//
// The control-block layout is fixed by the runtime: word 0 is the 4-byte lock,
// then `head`, `tail`, `capacity` as `int64_t`; the barrier block is two `int`s
// (arrivals, generation) and the semaphore is one `usize` permit count. Passing
// `address_of` the block is what the runtime's `void*` interface expects.

export enum ChannelError {
    Full,
    Closed,
    TimedOut,
    Cancelled,
    WaitUnavailable,
}

export struct SendError<T> {
    kind: ChannelError,
    value: T,
}

export extension<T> SendErrorMethods for SendError<T> {
    trusted function into_value(move self): T {
        // Consume the whole error before taking the only owning field.
        let slot: SendError<T> = undefined;
        SendError<T>.raw_write(address_of(slot), move self);
        return T.raw_read(address_of(slot.value));
    }
}

export struct Channel<T> {
    control: [i64; 4],
    // A traced pointer keeps the dynamic ring live even in a heap-resident channel.
    slots: Ptr<u8>,
    capacity: usize,
}

export struct Barrier {
    state: [i64; 2],
    count: usize,
}

export struct Semaphore {
    permits: [usize; 1],
}

@effect_ceiling(\"none\")
extern(native) function tn_channel_init(read ch: Ptr<u8>, read capacity: usize): void;
@effect_ceiling(\"none\")
extern(native) function tn_channel_send_status(
    read ch: Ptr<u8>, read slots: Ptr<u8>, read elem_size: usize, read value: Ptr<u8>,
    read wait: i64, read token: i64, read deadline: i64,
): i64;
@effect_ceiling(\"none\")
extern(native) function tn_channel_receive_status(
    read ch: Ptr<u8>, read slots: Ptr<u8>, read elem_size: usize, read out: Ptr<u8>,
    read token: i64, read deadline: i64,
): i64;
@effect_ceiling(\"none\")
extern(native) function tn_channel_send(
    read ch: Ptr<u8>,
    read slots: Ptr<u8>,
    read elem_size: usize,
    read value: Ptr<u8>,
): void;
@effect_ceiling(\"none\")
extern(native) function tn_channel_receive(
    read ch: Ptr<u8>,
    read slots: Ptr<u8>,
    read elem_size: usize,
    read out: Ptr<u8>,
): void;
@effect_ceiling(\"none\")
extern(native) function tn_channel_close(read ch: Ptr<u8>): void;
@effect_ceiling(\"none\")
extern(native) function tn_channel_is_closed(read ch: Ptr<u8>): i64;
@effect_ceiling(\"none\")
extern(native) function tn_channel_receive_or_closed(
    read ch: Ptr<u8>,
    read slots: Ptr<u8>,
    read elem_size: usize,
    read out: Ptr<u8>,
): i64;
@effect_ceiling(\"none\")
extern(native) function tn_channel_try_take(
    read ch: Ptr<u8>,
    read slots: Ptr<u8>,
    read elem_size: usize,
    read out: Ptr<u8>,
): i64;
@effect_ceiling(\"none\")
extern(native) function tn_channel_alloc(read count: usize, read stride: usize, read alignment: usize): Ptr<u8>;
@effect_ceiling(\"none\")
extern(native) function tn_channel_free(read slots: Ptr<u8>): void;

@effect_ceiling(\"none\")
extern(native) function tn_barrier_wait(read word: Ptr<u8>, read count: usize): void;

@effect_ceiling(\"none\")
extern(native) function tn_semaphore_acquire(read word: Ptr<u8>): void;
@effect_ceiling(\"none\")
extern(native) function tn_semaphore_try_acquire(read word: Ptr<u8>): i64;
@effect_ceiling(\"none\")
extern(native) function tn_semaphore_release(read word: Ptr<u8>): void;

function channel_error(status: i64): ChannelError {
    if (status == 1) { return ChannelError.Full; }
    if (status == 3) { return ChannelError.TimedOut; }
    if (status == 4) { return ChannelError.Cancelled; }
    return ChannelError.Closed;
}

trusted function send_checked<T>(
    write ch: Channel<T>, move value: T, wait: i64, token: i64, deadline: time.Deadline,
): Result<void, SendError<T>> {
    let slot: T = undefined;
    T.raw_write(address_of(slot), move value);
    let status = tn_channel_send_status(
        Ptr<u8>.from_address(address_of(ch.control)), ch.slots, T.size_of(),
        Ptr<u8>.from_address(address_of(slot)), wait, token, deadline.nanos,
    );
    if (status == 0) { return Ok(()); }
    return Err(SendError<T>(channel_error(status), T.raw_read(address_of(slot))));
}

export extension<T> ChannelMethods for Channel<T> {
    trusted function try_send(write self, move value: T): Result<void, SendError<T>> {
        return send_checked<T>(write self, move value, 0, 0, time.Deadline.never());
    }

    trusted function send_or_closed(write self, move value: T): Result<void, SendError<T>> {
        return send_checked<T>(write self, move value, 1, 0, time.Deadline.never());
    }

    trusted function send_cancellable(
        write self, move value: T, read token: cancel.CancelToken, deadline: time.Deadline,
    ): Result<void, SendError<T>> {
        return send_checked<T>(write self, move value, 1, token.handle, deadline);
    }

    trusted function receive_cancellable(
        write self, read token: cancel.CancelToken, deadline: time.Deadline,
    ): Result<T, ChannelError> {
        let slot: T = undefined;
        let status = tn_channel_receive_status(
            Ptr<u8>.from_address(address_of(self.control)), self.slots, T.size_of(),
            Ptr<u8>.from_address(address_of(slot)), token.handle, deadline.nanos,
        );
        if (status != 0) { return Err(channel_error(status)); }
        return Ok(T.raw_read(address_of(slot)));
    }

    // Design §26: the bounded channel (`Channel<T>.bounded(n)`).
    trusted function bounded(capacity: usize): Channel<T> {
        let slots = tn_channel_alloc(capacity, T.size_of(), T.align_of());
        let ch = Channel<T>([0, 0, 0, 0], slots, capacity);
        tn_channel_init(Ptr<u8>.from_address(address_of(ch.control)), capacity);
        return ch;
    }

    // `send(move value)` hands the element to the ring; the move is the byte
    // copy the runtime performs, and the parameter is not dropped here.
    trusted function send(write self, move value: T): void {
        // Raw writes into undefined storage transfer ownership without arming
        // a second drop. The runtime publishes these bytes under its lock.
        let slot: T = undefined;
        T.raw_write(address_of(slot), move value);
        tn_channel_send(
            Ptr<u8>.from_address(address_of(self.control)),
            self.slots,
            T.size_of(),
            Ptr<u8>.from_address(address_of(slot)),
        );
    }

    // The blocking form requires a producer or an already queued value.
    trusted function receive(write self): T {
        let out: T = undefined;
        tn_channel_receive(
            Ptr<u8>.from_address(address_of(self.control)),
            self.slots,
            T.size_of(),
            Ptr<u8>.from_address(address_of(out)),
        );
        return out;
    }

    // Phase 47 rev 62: `close` ends the channel. Queued elements stay receivable; a later
    // `send` aborts; `receive` on a closed, empty channel aborts. Closing twice is a no-op.
    trusted function close(write self): void {
        tn_channel_close(Ptr<u8>.from_address(address_of(self.control)));
    }

    trusted function is_closed(read self): bool {
        return tn_channel_is_closed(Ptr<u8>.from_address(address_of(self.control))) != 0;
    }

    // The blocking form that sees the end: `none` once the channel is closed and drained.
    trusted function receive_or_closed(write self): T? {
        let slot: T = undefined;
        let got = tn_channel_receive_or_closed(
            Ptr<u8>.from_address(address_of(self.control)),
            self.slots,
            T.size_of(),
            Ptr<u8>.from_address(address_of(slot)),
        );
        if (got == 0) {
            return none;
        }
        return T.raw_read(address_of(slot));
    }

    // The non-blocking form: `none` when the ring is empty.
    trusted function try_receive(write self): T? {
        let slot: T = undefined;
        let got = tn_channel_try_take(
            Ptr<u8>.from_address(address_of(self.control)),
            self.slots,
            T.size_of(),
            Ptr<u8>.from_address(address_of(slot)),
        );
        if (got == 0) {
            return none;
        }
        return T.raw_read(address_of(slot));
    }

    function capacity(read self): usize {
        return self.capacity;
    }
}

// Only live entries belong to the channel. Take before running user code so
// no destructor runs under the channel lock or sees a previously drained slot.
Channel<T> implements ops.Drop {
    trusted function drop(read self): void {
        let slot: T = undefined;
        let control = Ptr<u8>.from_address(address_of(self.control));
        let out = Ptr<u8>.from_address(address_of(slot));
        while (tn_channel_try_take(control, self.slots, T.size_of(), out) != 0) {
            T.drop_range(address_of(slot), 1);
        }
        tn_channel_free(self.slots);
    }
}

export extension BarrierMethods for Barrier {
    trusted function new(count: usize): Barrier {
        return Barrier([0, 0], count);
    }

    // `count == 1` returns immediately; `count > 1` needs concurrent
    // participants (phase-47 status §14 item 1). The receiver is `write self`
    // because the rendezvous updates the caller's arrival/generation words.
    trusted function wait(write self): void {
        tn_barrier_wait(Ptr<u8>.from_address(address_of(self.state)), self.count);
    }
}

export extension SemaphoreMethods for Semaphore {
    trusted function new(permits: usize): Semaphore {
        return Semaphore([permits]);
    }

    trusted function acquire(write self): void {
        tn_semaphore_acquire(Ptr<u8>.from_address(address_of(self.permits)));
    }

    trusted function try_acquire(write self): bool {
        return tn_semaphore_try_acquire(Ptr<u8>.from_address(address_of(self.permits))) != 0;
    }

    trusted function release(write self): void {
        tn_semaphore_release(Ptr<u8>.from_address(address_of(self.permits)));
    }
}
", include_str!("std_concurrent_map.tn"), "\n", include_str!("std_sync_wait.tn"), "\n", include_str!("std_channel.tn"));

/// `std.thread` — host threads (Phase 51).
pub const STD_THREAD: &str = "\
import std.sync;

export struct JoinHandle {
    id: u64,
}
";

/// `std.dynlib` - the low-level dynamic-library provider (Phase 53 section 2.22).
pub const STD_DYNLIB: &str =
    "// A loaded library stays resident until the process ends: there is no `unload`
// (Phase 53 section 2.2). `load` opens the library, finds the one descriptor
// `tn_public_descriptor_v1` and validates it before the library is handed back
// (section 2.4): version, family, major, target and, when `fingerprint` is not
// zero, the signature fingerprint of the canonical text (section 2.21).
// Paths and names are passed as an address and a byte length, so this is the
// lower-level surface the design reserves for an explicit request (design 36);
// the typed `DynamicLibrary.load<Api>` is a later increment.
export enum LoadError {
    NotFound,
    MissingDescriptor,
    UnsupportedDescriptorVersion,
    FamilyMismatch,
    MajorMismatch,
    TargetMismatch,
    SignatureMismatch,
    Corrupt,
}

export struct Library {
    handle: usize,
}

@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_dl_open(read path: usize, read len: usize): usize;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_dl_symbol(read handle: usize, read name: usize, read len: usize): usize;
@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_dl_check(
    read handle: usize,
    read family: usize,
    read family_len: usize,
    read major: u64,
    read fingerprint: u64,
): i64;

export extension LibraryMethods for Library {
    trusted function load(
        read path: usize,
        read path_len: usize,
        read family: usize,
        read family_len: usize,
        read major: u64,
        read fingerprint: u64,
    ): Result<Library, LoadError> {
        let handle = tn_dl_open(path, path_len);
        if (handle == 0) {
            return Err(LoadError.NotFound);
        }
        let code = tn_dl_check(handle, family, family_len, major, fingerprint);
        if (code == 0) {
            return Ok(Library(handle));
        }
        if (code == 1) {
            return Err(LoadError.MissingDescriptor);
        }
        if (code == 2) {
            return Err(LoadError.UnsupportedDescriptorVersion);
        }
        if (code == 3) {
            return Err(LoadError.FamilyMismatch);
        }
        if (code == 4) {
            return Err(LoadError.MajorMismatch);
        }
        if (code == 5) {
            return Err(LoadError.TargetMismatch);
        }
        if (code == 6) {
            return Err(LoadError.SignatureMismatch);
        }
        return Err(LoadError.Corrupt);
    }

    // The address of an exported symbol, or zero when the library has none.
    trusted function symbol(read self, read name: usize, read len: usize): usize {
        return tn_dl_symbol(self.handle, name, len);
    }
}

@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_dl_member(
    read handle: usize,
    read name: usize,
    read name_len: usize,
    read required: usize,
    read required_len: usize,
): i64;

@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_dl_load_api(
    read handle: usize,
    read spec: usize,
    read spec_len: usize,
): i64;

@effect_ceiling(\"may_suspend,opaque_io\")
extern(native) function tn_dl_api_free(read buf: usize): void;

// The address and the byte length of a string's bytes (a `string` is `{ ptr, len }`).
trusted function string_address(read s: string): usize {
    return Ptr<usize>.from_address(address_of(s)).raw_read();
}

trusted function string_length(read s: string): usize {
    return Ptr<usize>.from_address(address_of(s)).raw_offset(1).raw_read();
}

// The typed member lookup (section 2.26): `F` is an `extern(public)` function type; the
// library must carry the definitions `F` reaches and a `fn <name>` line equal to `F`'s
// signature, or the answer is `SignatureMismatch`.
export trusted function bind<F>(read lib: Library, read name: string): Result<F, LoadError> {
    let required = public_required<F>();
    let code = tn_dl_member(
        lib.handle,
        string_address(name),
        string_length(name),
        string_address(required),
        string_length(required),
    );
    if (code == -1) {
        return Err(LoadError.SignatureMismatch);
    }
    if (code == -2) {
        return Err(LoadError.MissingDescriptor);
    }
    if (code == 0) {
        return Err(LoadError.NotFound);
    }
    return Ok(function_at<F>(wrapping_cast<usize>(code)));
}

// The typed load (section 2.27): `Api` is a struct whose every field is an
// `extern(public)` function pointer. The library is opened and its family and major
// checked, then every field is bound by its own name against the signature `Api` spells.
export trusted function load<Api>(read path: string, read family: string, read major: u64): Result<Api, LoadError> {
    match (Library.open(path, family, major)) {
        Ok(lib) => {
            let spec = public_required<Api>();
            let code = tn_dl_load_api(lib.handle, string_address(spec), string_length(spec));
            if (code > 0) {
                let buffer = wrapping_cast<usize>(code);
                let api = Ptr<Api>.from_address(buffer).raw_read();
                tn_dl_api_free(buffer);
                return Ok(api);
            }
            if (code == -1) {
                return Err(LoadError.NotFound);
            }
            if (code == -2) {
                return Err(LoadError.SignatureMismatch);
            }
            return Err(LoadError.MissingDescriptor);
        },
        Err(e) => {
            return Err(e);
        },
    }
}

export extension LibraryOpen for Library {
    // Opens by path and validates family and major (the signature comes per member).
    trusted function open(read path: string, read family: string, read major: u64): Result<Library, LoadError> {
        return Library.load(
            string_address(path),
            string_length(path),
            string_address(family),
            string_length(family),
            major,
            0,
        );
    }
}
";

/// `std.net` — networking (Phase 51).
pub const STD_NET: &str = concat!(
    include_str!("std_net.tn"),
    "\n",
    include_str!("std_net_udp.tn"),
    "\n",
    include_str!("std_net_udp_connected.tn"),
    "\n",
    include_str!("std_net_udp_packet.tn"),
    "\n",
    include_str!("std_net_split.tn"),
    "\n",
    include_str!("std_net_dns.tn"),
    "\n",
    include_str!("std_net_idna.tn"),
    "\n",
    include_str!("std_net_dns_options.tn"),
    "\n",
    include_str!("std_net_happy.tn"),
    "\n",
    include_str!("std_net_fast_open.tn"),
    "\n",
    include_str!("std_net_unix.tn"),
    "\n",
    include_str!("std_net_raw.tn"),
    "\n",
    include_str!("std_net_authority.tn"),
    "\n",
    include_str!("std_net_async_core.tn"),
    "\n",
    include_str!("std_net_async.tn"),
    "\n",
    include_str!("std_net_dns_async.tn")
);

pub const STD_NET_TLS: &str = concat!(
    include_str!("std_net_tls.tn"),
    "\n",
    include_str!("std_net_tls_async.tn"),
    "\n",
    include_str!("std_net_tls_dns.tn"),
    "\n",
    include_str!("std_net_tls_doh.tn")
);

/// The embedded source of a standard-library module, or `None` when the path is
/// not part of this increment's skeleton. The caller only consults this for
/// paths under the reserved `core`/`alloc`/`std` roots.
/// `core.io` — the shared, allocation-free byte protocols (Phase 50 §6.3;
/// P50-09 resolved). It references only `Slice<u8>`, the integer types, `bool`,
/// and one another: the owning wrappers (`IoBuffer`/`IoBufferMut`/
/// `IoWriteRegion`, `BufReader`/`BufWriter`, `read_to_end`, `copy_to`) belong to
/// `alloc.io`, because `IoWriteRegion::commit` advances the initialized length of
/// an `alloc`-owned backing buffer and a `core` unit must not reference an
/// `alloc` type (50-R1). The base protocols are object-safe, so a
/// `Reader<E>`/`Writer<E>`/`ReadAt<E>`/`WriteAt<E>`/`Flush<E>` for a concrete `E`
/// is a usable dynamic interface value.
///
///
/// **V1 spelling: `Reader<E>`/`Writer<E>`.** §6.3.2 names their required
/// methods `read` and `write`, which are the reserved receiver-access qualifiers,
/// so the parser rejects them as method names. They are declared here as
/// `read_bytes`/`write_bytes`, following the codebase's own prefixed spelling
/// (`Hasher::write_bytes`); a raw-identifier lexer escape or a Phase 51 spelling
/// decision would let the spec's names be used, and the `*_vectored` members keep
/// the spec's names.
///
/// Recorded v1 deviation: the default vectored bodies
/// call the scalar operation once per buffer and stop early only on an error.
/// `Slice<T>.len()` landed at rev 49, so the short-read early-out is now
/// expressible; it is withheld only because a generic interface's *default body*
/// still fails codegen (the same **E0801** gap that makes these required
/// members).
pub const CORE_IO: &str = concat!("\
import core.result;
import core.encoding as encoding;

// §6.3.2: the byte limit an allocating helper composes with (the owning
// helpers live in `alloc.io`). `.Limited` exhaustion is distinct from an
// allocation failure.
export enum ByteLimit {
    Limited(u64),
    Unlimited,
}

// §6.3.3: the canonical provider error. An implementer chooses its own
// error domain through the interface type parameter (`MyReader implements
// Reader<MyError>`); this enum is the standard domain.
export enum IoError {
    Interrupted,     // transient; a retry is permitted
    Unsupported,     // this provider does not implement the operation
    Other,           // provider-specific detail lives in the provider's domain
}

// §6.3.2: the borrowed byte protocols. Their required methods are spelled
// `read_bytes`/`write_bytes` in v1: §6.3.2 names them `read`/`write`, which are
// the reserved receiver-access qualifiers, so the parser rejects them as method
// names. The prefix spelling follows the codebase's own precedent
// (`Hasher::write_bytes`) and is recorded as a Phase 51 spelling decision; the
// `*_vectored` names are the spec's, and §6.3.2's interface *defaults* are
// declared as required members (a generic interface's default body fails codegen,
// recorded at rev 40).
export interface Reader<E> {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function read_bytes(write self, write buffer: Slice<u8>): Result<usize, E>;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function read_vectored(write self, write buffers: Slice<Slice<u8>>): Result<usize, E>;
}

export interface Writer<E> {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function write_bytes(write self, read data: Slice<u8>): Result<usize, E>;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function write_vectored(write self, read buffers: Slice<Slice<u8>>): Result<usize, E>;
}
export interface Flush<E> {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function flush(write self): Result<void, E>;
}

// Positional operations take `read self`: they do not move the logical cursor
// (§6.3.2). §6.3.2 gives the `*_vectored` methods interface defaults; this
// increment declares them as required members, because a generic interface's
// default body currently fails codegen (**E0801** `cannot generate LLVM for type
// `T``, recorded in the CHANGELOG), and the default is a pure library body that
// can be added once that path handles a default method on a generic interface.
export interface ReadAt<E> {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function read_at(read self, offset: u64, write buffer: Slice<u8>): Result<usize, E>;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function read_at_vectored(read self, offset: u64, write buffers: Slice<Slice<u8>>): Result<usize, E>;
}

export interface WriteAt<E> {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function write_at(read self, offset: u64, read data: Slice<u8>): Result<usize, E>;
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function write_at_vectored(read self, offset: u64, read buffers: Slice<Slice<u8>>): Result<usize, E>;
}


// §6.3.3: the allocation-free completion algorithms. Each advances into the
// caller-supplied buffer through a bounded sub-view, so a provider that completes
// partially is driven to completion; a nonempty read/write that reports `0` is the
// `UnexpectedEof`/`WriteZero` failure, and a source error is preserved.
//
export function read_exact<R: Reader<E>, E>(write reader: R, write buffer: Slice<u8>): Result<void, ReadExactError<E>> {
    let want = buffer.len();
    let total = 0;
    while (total < want) {
        let rest = buffer.tail(total);
        match (reader.read_bytes(write rest)) {
            Ok(n) => {
                if (n == 0) {
                    return Err(ReadExactError.UnexpectedEof);
                }
                total = total + n;
            },
            Err(e) => {
                return Err(ReadExactError.Source(e));
            },
        }
    }
    return Ok(());
}

export function write_all<W: Writer<E>, E>(write writer: W, read data: Slice<u8>): Result<void, WriteAllError<E>> {
    let want = data.len();
    let total = 0;
    while (total < want) {
        let rest = data.tail(total);
        match (writer.write_bytes(rest)) {
            Ok(n) => {
                if (n == 0) {
                    return Err(WriteAllError.WriteZero);
                }
                total = total + n;
            },
            Err(e) => {
                return Err(WriteAllError.Source(e));
            },
        }
    }
    return Ok(());
}

export function read_at_exact<R: ReadAt<E>, E>(read reader: R, offset: u64, write buffer: Slice<u8>): Result<void, ReadAtExactError<E>> {
    let want = buffer.len();
    let total = 0;
    let at = offset;
    while (total < want) {
        let rest = buffer.tail(total);
        match (reader.read_at(at, write rest)) {
            Ok(n) => {
                if (n == 0) {
                    return Err(ReadAtExactError.UnexpectedEof);
                }
                let next = at + n;
                if (next < at) {
                    return Err(ReadAtExactError.OffsetOverflow);
                }
                at = next;
                total = total + n;
            },
            Err(e) => {
                return Err(ReadAtExactError.Source(e));
            },
        }
    }
    return Ok(());
}

export function write_at_all<W: WriteAt<E>, E>(write writer: W, offset: u64, read data: Slice<u8>): Result<void, WriteAtAllError<E>> {
    let want = data.len();
    let total = 0;
    let at = offset;
    while (total < want) {
        let rest = data.tail(total);
        match (writer.write_at(at, rest)) {
            Ok(n) => {
                if (n == 0) {
                    return Err(WriteAtAllError.WriteZero);
                }
                let next = at + n;
                if (next < at) {
                    return Err(WriteAtAllError.OffsetOverflow);
                }
                at = next;
                total = total + n;
            },
            Err(e) => {
                return Err(WriteAtAllError.Source(e));
            },
        }
    }
    return Ok(());
}

// §6.3.1/§6.3.3: `copy_into`, the allocation-free transfer primitive. It reads
// from `source` into the caller's buffer and drives each chunk into `target`
// through `write_all`, so it allocates nothing and owns no buffer; it stops at
// source EOF (`read_bytes` reporting `0` for a nonempty request, §6.3.2) and
// reports the byte count transferred. The two provider domains stay distinct,
// and a `write_all` failure is carried as that algorithm's own domain, so a
// caller composes domains explicitly with `Result.map_error`. A bounded transfer
// is `alloc.io.copy_to` with a `ByteLimit`.
export enum CopyIntoError<RE, WE> {
    Read(RE),
    Write(WriteAllError<WE>),
}

export function copy_into<R: Reader<RE>, W: Writer<WE>, RE, WE>(
    write source: R,
    write target: W,
    write buffer: Slice<u8>,
): Result<usize, CopyIntoError<RE, WE>> {
    let write total = 0;
    while (true) {
        match (source.read_bytes(write buffer)) {
            Ok(n) => {
                if (n == 0) {
                    return Ok(total);
                }
                let chunk = buffer[0..n];
                match (write_all<W, WE>(write target, chunk)) {
                    Ok(v) => { },
                    Err(e) => {
                        return Err(CopyIntoError.Write(e));
                    },
                }
                total = total + n;
            },
            Err(e) => {
                return Err(CopyIntoError.Read(e));
            },
        }
    }
}

// §6.3.3: the algorithm-level completion failures, each preserving the
// source error. The algorithms above drive a partially-completing provider
// through `io_subview` and report `UnexpectedEof`/`WriteZero` for zero progress.
export enum ReadExactError<E> {
    UnexpectedEof,
    Source(E),
}

export enum WriteAllError<E> {
    WriteZero,
    Source(E),
}

export enum ReadAtExactError<E> {
    UnexpectedEof,
    OffsetOverflow,
    Source(E),
}

export enum WriteAtAllError<E> {
    WriteZero,
    OffsetOverflow,
    Source(E),
}
", "\n", include_str!("core_binary_io.tn"));

/// `core.encoding` — the allocation-free codec protocols (Phase 50 §6.3;
/// P50-09 resolved). `D` is a static domain marker: the **output** domain of a
/// `DecodeCodec` and the **input** domain of an `EncodeCodec`. The owning
/// `Decoder`/`Encoder` adapters, the built-in codecs, and the fluent
/// `.decode`/`.encode` extensions are `alloc.encoding` (50-R1).
///
/// The allocation-free codec *engines* (`decode_into`/`encode_into`) drive a codec's
/// step loop over caller-supplied regions, advancing them with
/// `Slice<u8>.tail` so they need no `trusted` boundary and allocate nothing.
pub const CORE_ENCODING: &str = concat!("\
import core.result;

// §6.3.2: the domain markers. A constraint, not a runtime value.
export struct Bytes { }
export struct Utf8Text { }

// §6.3.3: the canonical codec errors.
export enum DecodeError {
    InvalidInput,
    IncompleteInput,
    OutputTooSmall,
    Unsupported,
}

export enum EncodeError {
    InvalidInput,
    OutputTooSmall,
    Unsupported,
}

export enum DecodeStatus {
    Continue,
    NeedInput,
    NeedOutput,
    Finished,
}

export enum EncodeStatus {
    Continue,
    NeedInput,
    NeedOutput,
    Finished,
}

// A codec step reports exactly how much input it consumed and output it produced.
export struct DecodeStep {
    consumed: usize,
    produced: usize,
    status: DecodeStatus,
}

export struct EncodeStep {
    consumed: usize,
    produced: usize,
    status: EncodeStatus,
}

export interface DecodeCodec<E, D> {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function decode(write self, read input: Slice<u8>, write output: Slice<u8>, final: bool): Result<DecodeStep, E>;
}

export interface EncodeCodec<E, D> {
    @effect_ceiling(\"may_suspend,opaque_io\", \"may_suspend,opaque_io\") function encode(write self, read input: Slice<u8>, write output: Slice<u8>, final: bool): Result<EncodeStep, E>;
}

// §6.3.2: the allocation-free step engines. Each drives one codec over a
// caller-supplied input region into a caller-supplied output region, stopping
// when the codec reports `Finished` or when no further progress is possible, and
// reporting the accumulated progress with the final status. `Slice<u8>.tail`
// advances the regions with no `trusted` boundary and no allocation; the caller
// decides whether a non-`Finished` status is an error for its case (§6.3.3: an
// incomplete final sequence is `DecodeError.IncompleteInput`, an unsatisfiable
// `NeedOutput` is `DecodeError.OutputTooSmall`).
export function decode_into<C: DecodeCodec<E, D>, E, D>(
    write codec: C,
    read input: Slice<u8>,
    write output: Slice<u8>,
): Result<DecodeStep, E> {
    let total_in = input.len();
    let total_out = output.len();
    let write at_in = 0;
    let write at_out = 0;
    let write status = DecodeStatus.NeedInput;
    while (true) {
        let final = at_in >= total_in;
        match (codec.decode(input.tail(at_in), write output.tail(at_out), final)) {
            Ok(step) => {
                at_in = at_in + step.consumed;
                at_out = at_out + step.produced;
                status = step.status;
                match (status) {
                    .Finished => {
                        return Ok(DecodeStep(at_in, at_out, DecodeStatus.Finished));
                    },
                    .Continue => {
                    },
                    .NeedInput => {
                        if (at_in >= total_in) {
                            if (!final) { continue; }
                            return Ok(DecodeStep(at_in, at_out, DecodeStatus.NeedInput));
                        }
                    },
                    .NeedOutput => {
                        if (at_out >= total_out) {
                            return Ok(DecodeStep(at_in, at_out, DecodeStatus.NeedOutput));
                        }
                    },
                }
                if (step.consumed == 0 && step.produced == 0) {
                    // No progress at all: the codec is waiting for input or
                    // output space this engine cannot supply.
                    return Ok(DecodeStep(at_in, at_out, status));
                }
            },
            Err(e) => {
                return Err(e);
            },
        }
    }
}

export function encode_into<C: EncodeCodec<E, D>, E, D>(
    write codec: C,
    read input: Slice<u8>,
    write output: Slice<u8>,
): Result<EncodeStep, E> {
    let total_in = input.len();
    let total_out = output.len();
    let write at_in = 0;
    let write at_out = 0;
    let write status = EncodeStatus.NeedInput;
    while (true) {
        let final = at_in >= total_in;
        match (codec.encode(input.tail(at_in), write output.tail(at_out), final)) {
            Ok(step) => {
                at_in = at_in + step.consumed;
                at_out = at_out + step.produced;
                status = step.status;
                match (status) {
                    .Finished => {
                        return Ok(EncodeStep(at_in, at_out, EncodeStatus.Finished));
                    },
                    .Continue => {
                    },
                    .NeedInput => {
                        if (at_in >= total_in) {
                            if (!final) { continue; }
                            return Ok(EncodeStep(at_in, at_out, EncodeStatus.NeedInput));
                        }
                    },
                    .NeedOutput => {
                        if (at_out >= total_out) {
                            return Ok(EncodeStep(at_in, at_out, EncodeStatus.NeedOutput));
                        }
                    },
                }
                if (step.consumed == 0 && step.produced == 0) {
                    return Ok(EncodeStep(at_in, at_out, status));
                }
            },
            Err(e) => {
                return Err(e);
            },
        }
    }
}
", "\n", include_str!("core_encoding_bom.tn"), "\n", include_str!("core_binary_encoding.tn"));

/// Owned cold task handle; the runtime owns its frame.
pub const CORE_TASK: &str = r#"
import core.ops;
@trusted_access
@thread_bound
export struct Task<T> { handle: Ptr<u8>, }
@effect_ceiling("may_suspend,opaque_io")
extern(native) function tn_async_release(handle: usize): void;
@effect_ceiling("none", "may_suspend")
extern(native) function tn_async_yield_task(): usize;
Task<T> implements ops.Drop {
    trusted function drop(read self): void {
        tn_async_release(self.handle.address());
    }
}
@effect_ceiling("none", "may_suspend")
export trusted function yield_now(): Task<void> {
    return Task<void>(Ptr<u8>.from_address(tn_async_yield_task()));
}
"#;

pub fn source(path: &ModulePath) -> Option<&'static str> {
    let mut key = String::new();
    for (index, segment) in path.segments().iter().enumerate() {
        if index > 0 {
            key.push('.');
        }
        key.push_str(segment.as_ref());
    }
    match key.as_str() {
        "core.task" => Some(CORE_TASK),
        "core.cmp" => Some(CORE_CMP),
        "core.result" => Some(CORE_RESULT),
        "core.iter" => Some(CORE_ITER),
        "core.iter_adapters" => Some(CORE_ITER_ADAPTERS),
        "core.range" => Some(CORE_RANGE),
        "core.hash" => Some(CORE_HASH),
        "core.io" => Some(CORE_IO),
        "core.encoding" => Some(CORE_ENCODING),
        "core.mem" => Some(CORE_MEM),
        "core.testing" => Some(CORE_TESTING),
        "core.ptr" => Some(CORE_PTR),
        "core.ops" => Some(CORE_OPS),
        "core.slice" => Some(CORE_SLICE),
        "core.atomic" => Some(CORE_ATOMIC),
        "core.cancellation" => Some(CORE_CANCELLATION),
        "core.numeric" => Some(CORE_NUMERIC),
        "core.default" => Some(CORE_DEFAULT),
        "core.parse" => Some(CORE_PARSE),
        "core.metadata" => Some(CORE_META),
        "alloc.allocator" => Some(ALLOC_ALLOCATOR),
        "alloc.scratch" => Some(include_str!("stdlib_scratch.tn")),
        "alloc.unique" => Some(ALLOC_UNIQUE),
        "alloc.rc" => Some(ALLOC_RC),
        "alloc.arc" => Some(ALLOC_ARC),
        "alloc.io" => Some(ALLOC_IO),
        "alloc.encoding" => Some(ALLOC_ENCODING),
        "alloc.array" => Some(ALLOC_ARRAY),
        "alloc.string" => Some(ALLOC_STRING),
        "alloc.collections" => Some(ALLOC_COLLECTIONS),
        "std.io" => Some(STD_IO),
        "std.fs" => Some(STD_FS),
        "std.path" => Some(STD_PATH),
        "std.env" => Some(STD_ENV),
        "std.cli" => Some(STD_CLI),
        "std.stdio" => Some(STD_STDIO),
        "std.process" => Some(STD_PROCESS),
        "std.context" => Some(STD_CONTEXT),
        "std.testing" => Some(STD_TESTING),
        "std.os.unix" => Some(STD_OS_UNIX),
        "std.time" => Some(STD_TIME),
        "std.date" => Some(STD_DATE),
        "std.text" => Some(STD_TEXT),
        "std.json" => Some(STD_JSON),
        "std.locale" => Some(STD_LOCALE),
        "std.math" => Some(&STD_MATH),
        "std.archive" => Some(concat!(
            include_str!("std_archive.tn"),
            "\n",
            include_str!("archive_zip.tn"),
            "\n",
            include_str!("archive_tar.tn"),
            "\n",
            include_str!("archive_columns.tn"),
            "\n",
            include_str!("archive_fsst.tn")
        )),
        "std.crypto" => Some(concat!(
            include_str!("std_crypto.tn"),
            "\n",
            include_str!("crypto_hash.tn"),
            "\n",
            include_str!("crypto_kdf.tn"),
            "\n",
            include_str!("crypto_password.tn"),
            "\n",
            include_str!("crypto_keys.tn"),
            "\n",
            include_str!("crypto_blake3.tn"),
            "\n",
            include_str!("crypto_pq.tn"),
            "\n",
            include_str!("crypto_stream.tn")
        )),
        "std.rand" => Some(STD_RAND),
        "std.log" => Some(STD_LOG),
        "std.tracing" => Some(STD_TRACING),
        "std.metrics" => Some(STD_METRICS),
        "std.csv" => Some(STD_CSV),
        "std.regex" => Some(STD_REGEX),
        "std.yaml" => Some(STD_YAML),
        "std.toml" => Some(STD_TOML),
        "std.sync" => Some(STD_SYNC),
        "std.parallel" => Some(STD_PARALLEL),
        "std.thread" => Some(STD_THREAD),
        "std.net" => Some(STD_NET),
        "std.http" | "std.net.http" => Some(STD_HTTP),
        "std.net.http.tls" => Some(concat!(
            include_str!("std_http_tls.tn"),
            "\n",
            include_str!("std_http_managed_tls.tn"),
            "\n",
            include_str!("std_http2.tn"),
            "\n",
            include_str!("std_http2_server.tn")
        )),
        "std.net.tls" => Some(STD_NET_TLS),
        "std.dynlib" => Some(STD_DYNLIB),
        _ => None,
    }
}

/// The Phase 50 target-availability condition **E5005**: a requested `std`
/// module or API is unavailable for the selected target (Phase 50 §2.6/§6.4).
pub const TARGET_FACILITY_UNAVAILABLE: &str = "E5005";

/// The host-environment facet of the selected target, relevant to `std`
/// availability (Phase 50 §2.6). Phase 51 owns the real hosted-API surface, so
/// this increment only distinguishes a hosted platform from a freestanding one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TargetEnv {
    /// A platform with an OS/host runtime (`std` facilities are available).
    Hosted,
    /// A freestanding/embedded target with no OS (`std` facilities are not).
    Freestanding,
}

impl TargetEnv {
    /// Classifies a `--target-triple` value. An absent/empty triple is the host
    /// default (hosted). Otherwise the triple's arch/vendor/os fields decide: a
    /// `none` field (bare-metal vendor or OS, `thumbv7em-none-eabi`,
    /// `x86_64-unknown-none`) or an `unknown` OS (`wasm32-unknown-unknown`) is
    /// freestanding; every named OS (`linux`, `windows`, `darwin`, `wasi`) is
    /// hosted.
    pub fn of_triple(triple: Option<&str>) -> TargetEnv {
        match triple {
            None | Some("") => TargetEnv::Hosted,
            Some(value) => {
                let fields: Vec<&str> = value.split('-').collect();
                let freestanding = fields.iter().take(3).any(|field| *field == "none")
                    || fields.get(2) == Some(&"unknown");
                if freestanding {
                    TargetEnv::Freestanding
                } else {
                    TargetEnv::Hosted
                }
            }
        }
    }
}

/// Whether a module is a hosted-only `std` facility: it is assigned the `std`
/// layer (package-aware, like E5001) and is not the build-time `std.build`.
/// Phase 51 owns the per-API availability table; this increment marks every
/// `std.*` module as hosted-only, so a new `std` module cannot be silently
/// available on a freestanding target.
fn is_hosted_std_module(path: &ModulePath, layer: Option<Layer>) -> bool {
    layer == Some(Layer::Std) && !crate::loader::is_std_build(path)
}

/// Rejects **E5005** for every requested `std` module unavailable on the
/// selected target (Phase 50 §2.6). `layers` is the package-aware layer
/// assignment (the same one E5001 consumes), so a package assigned the `std`
/// layer is checked as well. A `std` module enters the graph only when
/// imported or fully-qualified-referenced, so every `std` module present was
/// requested; the rejection is never a hidden `core` fallback.
pub fn check_target_availability(
    graph: &ModuleGraph,
    layers: &[Option<Layer>],
    target_triple: Option<&str>,
    handler: &diag::Handler,
) {
    if TargetEnv::of_triple(target_triple) == TargetEnv::Hosted {
        return;
    }
    let target = target_triple.unwrap_or("the selected target");
    for (index, module) in graph.modules.iter().enumerate() {
        let layer = layers.get(index).copied().flatten();
        if !is_hosted_std_module(&module.path, layer) {
            continue;
        }
        handler.emit(
            Diagnostic::error(
                TARGET_FACILITY_UNAVAILABLE,
                format!(
                    "`{path}` is a hosted `std` facility and is unavailable on `{target}`",
                    path = module.path
                ),
            )
            .with_primary(
                module_span(graph, module),
                "this standard-library module is not provided for the selected target",
            )
            .with_note(Diagnostic::note(
                "a requested `std` facility is rejected on an unsupported target; it is \
                 never silently satisfied by a hidden `core` dependency (Phase 50 §2.6)",
            )),
        );
    }
}

/// The span to blame for a `std` availability diagnostic. The module's own
/// source is synthetic (`<stdlib:std.io>`), so the first import/reference that
/// pulled it in is the user-meaningful site when one is recorded.
fn module_span(graph: &ModuleGraph, module: &crate::modules::ModuleData) -> span::Span {
    for other in &graph.modules {
        for binding in &other.imports {
            let imported = ModulePath::new(binding.path.iter().cloned());
            let parent_matches = imported
                .parent()
                .is_some_and(|parent| parent == module.path);
            if imported == module.path || parent_matches {
                return binding.span;
            }
        }
        for (path, span) in &other.qualified_refs {
            if path == &module.path {
                return *span;
            }
        }
    }
    span::Span::new(module.source, span::BytePos(0), span::BytePos(0))
}

/// The Phase 50 capability-closure condition **E5002**: a `core` or `alloc`
/// unit requires a libc/OS/platform facility outside its layer (Phase 50 §2.3).
pub const CAPABILITY_CLOSURE: &str = "E5002";

/// Rejects **E5002** for a `core`/`alloc` layer module that declares a platform
/// binding: an `extern(ABI)` function/import or an integrated C import. Such a
/// module requires libc or the OS outside its layer's capability closure, which
/// violates 50-R1 regardless of packaging (Phase 50 §2.3/§2.7).
///
/// Heap and allocation requirements are already caught as a prohibited layer
/// edge (**E5001**); this check covers the non-import capability surface. The
/// full capability model (host threads, filesystem, runtime bootstrap) remains
/// with its owners and is recorded in the delivery report.
pub fn check_capability_closure(
    graph: &ModuleGraph,
    asts: &[ast::Crate],
    layers: &[Option<Layer>],
    handler: &diag::Handler,
) {
    for (index, module) in graph.modules.iter().enumerate() {
        let Some(layer) = layers.get(index).copied().flatten() else {
            continue;
        };
        if layer == Layer::Std {
            continue;
        }
        let Some(krate) = asts.get(index) else {
            continue;
        };
        for (span, facility) in platform_requirements(&krate.items) {
            handler.emit(
                Diagnostic::error(
                    CAPABILITY_CLOSURE,
                    format!(
                        "module `{path}` (the `{layer}` layer) requires {facility}, outside \
                         its layer's capability closure",
                        path = module.path,
                        layer = layer.name()
                    ),
                )
                .with_primary(span, "platform dependency introduced in a lower layer")
                .with_note(Diagnostic::note(
                    "`core` and `alloc` must not require libc, the OS, host threads, the \
                     filesystem, or a heap/platform facility outside their layer; such \
                     facilities belong to `std` (Phase 50 §2.3)",
                )),
            );
        }
    }
}

/// The platform bindings a module declares, with the span that introduces each.
/// `export`/`internal` wrappers are transparent.
///
/// Only the C ABI is a platform dependency: `extern(native)` is TypedNative's own
/// binary ABI (Phase 49 §5), not libc/OS, so it is **not** an E5002 capability
/// violation (Phase 50 §2.3).
fn platform_requirements(items: &[ast::Item]) -> Vec<(span::Span, &'static str)> {
    let mut found = Vec::new();
    for item in items {
        match item {
            ast::Item::Export(decl) => found.extend(platform_requirements(std::slice::from_ref(
                decl.item.as_ref(),
            ))),
            ast::Item::Internal(decl) => found.extend(platform_requirements(std::slice::from_ref(
                decl.item.as_ref(),
            ))),
            ast::Item::Fn(decl) if decl.extern_abi == Some(ast::ExternAbi::C) => {
                found.push((decl.span, "an `extern(C)` platform binding"));
            }
            // Phase 50 §2.3: a foreign **global** is the same libc/OS
            // requirement as a foreign function — Phase 49 §2.7 declares both
            // through the `extern(C)` selector — so a `core`/`alloc` module that
            // reaches one (a libc global such as `errno`, or an opaque platform
            // handle) is outside its layer's capability closure.
            ast::Item::Global(decl) if decl.extern_abi == Some(ast::ExternAbi::C) => {
                found.push((decl.span, "an `extern(C)` platform global"));
            }
            ast::Item::CImport(decl) => {
                found.push((decl.span, "an integrated C import"));
            }
            _ => {}
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layers::Layer;
    use symbol::sym;

    fn path(segments: &[&str]) -> ModulePath {
        ModulePath::new(segments.iter().map(|s| sym(s)))
    }

    #[test]
    fn skeleton_covers_both_roots_of_each_layer() {
        assert!(source(&path(&["core", "cmp"])).is_some());
        assert!(source(&path(&["alloc", "unique"])).is_some());
        assert!(source(&path(&["std", "io"])).is_some());
    }

    #[test]
    fn unknown_module_has_no_source() {
        assert!(source(&path(&["std", "missing_module"])).is_none());
        assert!(source(&path(&["render", "camera"])).is_none());
    }

    #[test]
    fn every_skeleton_module_parses() {
        let mut sm = span::SourceMap::new();
        for name in [
            "core.task",
            "core.cmp",
            "core.result",
            "core.iter",
            "core.iter_adapters",
            "core.range",
            "core.hash",
            "core.io",
            "core.encoding",
            "core.mem",
            "core.testing",
            "core.ptr",
            "core.ops",
            "core.slice",
            "core.atomic",
            "core.numeric",
            "core.default",
            "core.parse",
            "core.metadata",
            "alloc.allocator",
            "alloc.unique",
            "alloc.rc",
            "alloc.arc",
            "alloc.io",
            "alloc.array",
            "alloc.string",
            "alloc.collections",
            "std.io",
            "std.fs",
            "std.path",
            "std.env",
            "std.cli",
            "std.stdio",
            "std.process",
            "std.context",
            "std.testing",
            "std.os.unix",
            "std.time",
            "std.date",
            "std.text",
            "std.json",
            "std.toml",
            "std.yaml",
            "std.regex",
            "std.locale",
            "std.math",
            "std.archive",
            "std.crypto",
            "std.rand",
            "std.log",
            "std.tracing",
            "std.metrics",
            "std.csv",
            "std.sync",
            "std.parallel",
            "std.thread",
            "std.net",
            "std.net.tls",
            "std.dynlib",
        ] {
            let module_path = path(&name.split('.').collect::<Vec<_>>());
            let text = source(&module_path).unwrap_or_else(|| panic!("missing {name}"));
            let src = sm.add(format!("<stdlib:{name}>"), text.to_string());
            let parsed = parser::parse(&sm, src);
            assert!(parsed.errors.is_empty(), "{name}: {:?}", parsed.errors);
        }
    }

    #[test]
    fn imports_stay_within_the_allowed_direction() {
        // Each skeleton module's imports must never cross upward; this is the
        // source-level statement of 50-R1 that E5001 enforces on the graph.
        let mut sm = span::SourceMap::new();
        for name in [
            "core.task",
            "core.cmp",
            "core.result",
            "core.iter",
            "core.iter_adapters",
            "core.range",
            "core.hash",
            "core.io",
            "core.encoding",
            "core.mem",
            "core.testing",
            "core.ptr",
            "core.ops",
            "core.slice",
            "core.atomic",
            "core.numeric",
            "core.default",
            "core.parse",
            "core.metadata",
            "alloc.allocator",
            "alloc.unique",
            "alloc.rc",
            "alloc.arc",
            "alloc.io",
            "alloc.array",
            "alloc.string",
            "alloc.collections",
            "std.io",
            "std.fs",
            "std.path",
            "std.env",
            "std.cli",
            "std.stdio",
            "std.process",
            "std.context",
            "std.testing",
            "std.os.unix",
            "std.time",
            "std.date",
            "std.text",
            "std.json",
            "std.toml",
            "std.yaml",
            "std.regex",
            "std.locale",
            "std.math",
            "std.archive",
            "std.crypto",
            "std.rand",
            "std.log",
            "std.tracing",
            "std.metrics",
            "std.csv",
            "std.sync",
            "std.parallel",
            "std.thread",
            "std.net",
            "std.net.tls",
            "std.dynlib",
        ] {
            let module_path = path(&name.split('.').collect::<Vec<_>>());
            let layer = Layer::of_path(&module_path).expect("skeleton module is layered");
            let text = source(&module_path).unwrap();
            let src = sm.add(format!("<stdlib:{name}>"), text.to_string());
            let parsed = parser::parse(&sm, src);
            for item in &parsed.ast.items {
                let ast::Item::Import(decl) = item else {
                    continue;
                };
                let imported = ModulePath::new(decl.path.iter().cloned());
                let target = Layer::of_path(&imported).expect("skeleton import is layered");
                assert!(
                    !layer.forbids(target),
                    "{name} ({}) imports `{imported}` ({})",
                    layer.name(),
                    target.name()
                );
            }
        }
    }

    fn graph_with(paths: &[&[&str]]) -> ModuleGraph {
        let mut graph = ModuleGraph::new();
        for segments in paths {
            graph.alloc_module(path(segments), span::SourceId(0));
        }
        graph.freeze();
        graph
    }

    /// The reserved-root layer assignment for a synthetic graph (no packages).
    fn path_layers(graph: &ModuleGraph) -> Vec<Option<Layer>> {
        crate::layers::module_layers(graph, &[])
    }

    #[test]
    fn target_env_classification() {
        assert_eq!(TargetEnv::of_triple(None), TargetEnv::Hosted);
        assert_eq!(TargetEnv::of_triple(Some("")), TargetEnv::Hosted);
        // The OS field (third `-`-separated component) decides.
        assert_eq!(
            TargetEnv::of_triple(Some("x86_64-unknown-linux-gnu")),
            TargetEnv::Hosted
        );
        assert_eq!(
            TargetEnv::of_triple(Some("x86_64-pc-windows-msvc")),
            TargetEnv::Hosted
        );
        assert_eq!(TargetEnv::of_triple(Some("wasm32-wasi")), TargetEnv::Hosted);
        assert_eq!(
            TargetEnv::of_triple(Some("wasm32-unknown-unknown")),
            TargetEnv::Freestanding
        );
        assert_eq!(
            TargetEnv::of_triple(Some("thumbv7em-none-eabi")),
            TargetEnv::Freestanding
        );
    }

    #[test]
    fn hosted_target_accepts_std_modules() {
        let handler = diag::Handler::new();
        let graph = graph_with(&[&["main"], &["std", "io"]]);
        let layers = path_layers(&graph);
        check_target_availability(&graph, &layers, Some("x86_64-unknown-linux-gnu"), &handler);
        assert_eq!(handler.error_count(), 0, "{:?}", handler.diagnostics());
        // The host default is hosted as well.
        check_target_availability(&graph, &layers, None, &handler);
        assert_eq!(handler.error_count(), 0, "{:?}", handler.diagnostics());
    }

    #[test]
    fn freestanding_target_rejects_requested_std_module() {
        let handler = diag::Handler::new();
        let graph = graph_with(&[&["main"], &["std", "io"], &["std", "net"]]);
        let layers = path_layers(&graph);
        check_target_availability(&graph, &layers, Some("wasm32-unknown-unknown"), &handler);
        assert_eq!(
            handler
                .diagnostics()
                .iter()
                .filter(|d| d.code == TARGET_FACILITY_UNAVAILABLE)
                .count(),
            2,
            "{:?}",
            handler.diagnostics()
        );
    }

    #[test]
    fn freestanding_target_allows_core_and_alloc() {
        let handler = diag::Handler::new();
        let graph = graph_with(&[&["main"], &["core", "atomic"], &["alloc", "string"]]);
        let layers = path_layers(&graph);
        check_target_availability(&graph, &layers, Some("thumbv7em-none-eabi"), &handler);
        assert_eq!(handler.error_count(), 0, "{:?}", handler.diagnostics());
    }

    #[test]
    fn std_build_is_host_tooling_and_stays_available() {
        let handler = diag::Handler::new();
        let graph = graph_with(&[&["build"], &["std", "build"]]);
        let layers = path_layers(&graph);
        check_target_availability(&graph, &layers, Some("wasm32-unknown-unknown"), &handler);
        assert_eq!(handler.error_count(), 0, "{:?}", handler.diagnostics());
    }

    #[test]
    fn package_assigned_std_module_is_also_unavailable_freestanding() {
        // A package-level `std` assignment (non-reserved module root) is checked
        // exactly like a reserved `std.*` root.
        let handler = diag::Handler::new();
        let graph = graph_with(&[&["main"], &["vendor", "io"]]);
        let layers = vec![None, Some(Layer::Std)];
        check_target_availability(&graph, &layers, Some("wasm32-unknown-unknown"), &handler);
        assert_eq!(
            handler
                .diagnostics()
                .iter()
                .filter(|d| d.code == TARGET_FACILITY_UNAVAILABLE)
                .count(),
            1,
            "{:?}",
            handler.diagnostics()
        );
    }

    fn crate_of(text: &str) -> ast::Crate {
        let mut sm = span::SourceMap::new();
        let src = sm.add("t.tn", text.to_string());
        let parsed = parser::parse(&sm, src);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        parsed.ast
    }

    #[test]
    fn core_module_with_platform_binding_is_e5002() {
        let graph = graph_with(&[&["core", "mem"]]);
        let asts = vec![crate_of(
            "extern(C) function malloc(read size: u64): u64;\n",
        )];
        let layers = vec![Some(Layer::Core)];
        let handler = diag::Handler::new();
        check_capability_closure(&graph, &asts, &layers, &handler);
        assert_eq!(
            handler
                .diagnostics()
                .iter()
                .filter(|d| d.code == CAPABILITY_CLOSURE)
                .count(),
            1,
            "{:?}",
            handler.diagnostics()
        );
    }

    #[test]
    fn alloc_module_with_platform_binding_is_e5002() {
        let graph = graph_with(&[&["alloc", "string"]]);
        let asts = vec![crate_of(
            "extern(C) function getenv(read name: u64): u64;\n",
        )];
        let layers = vec![Some(Layer::Alloc)];
        let handler = diag::Handler::new();
        check_capability_closure(&graph, &asts, &layers, &handler);
        assert_eq!(handler.error_count(), 1, "{:?}", handler.diagnostics());
    }

    #[test]
    fn std_module_may_declare_platform_bindings() {
        // Platform bindings belong to the hosted `std` layer; E5002 is scoped
        // to `core`/`alloc` (Phase 50 §2.3/§6).
        let graph = graph_with(&[&["std", "io"]]);
        let asts = vec![crate_of(
            "extern(C) function host_write(read fd: i32): i64;\n",
        )];
        let layers = vec![Some(Layer::Std)];
        let handler = diag::Handler::new();
        check_capability_closure(&graph, &asts, &layers, &handler);
        assert_eq!(handler.error_count(), 0, "{:?}", handler.diagnostics());
    }

    #[test]
    fn core_module_without_platform_bindings_is_accepted() {
        let graph = graph_with(&[&["core", "numeric"]]);
        let asts = vec![crate_of("export struct S {\n    x: u64,\n}\n")];
        let layers = vec![Some(Layer::Core)];
        let handler = diag::Handler::new();
        check_capability_closure(&graph, &asts, &layers, &handler);
        assert_eq!(handler.error_count(), 0, "{:?}", handler.diagnostics());
    }

    #[test]
    fn extern_native_is_not_a_platform_binding() {
        // `extern(native)` is TypedNative's own binary ABI (Phase 49 §5), not
        // libc/OS, so a `core`/`alloc` module declaring it is not E5002.
        let graph = graph_with(&[&["core", "mem"]]);
        let asts = vec![crate_of(
            "extern(native) function helper(read x: u64): u64;\n",
        )];
        let layers = vec![Some(Layer::Core)];
        let handler = diag::Handler::new();
        check_capability_closure(&graph, &asts, &layers, &handler);
        assert_eq!(handler.error_count(), 0, "{:?}", handler.diagnostics());
    }

    #[test]
    fn extern_c_in_export_wrapper_is_e5002() {
        // `export`/`internal` wrappers are transparent to the capability scan.
        let graph = graph_with(&[&["alloc", "string"]]);
        let asts = vec![crate_of(
            "export extern(C) function malloc(read size: u64): u64;\n",
        )];
        let layers = vec![Some(Layer::Alloc)];
        let handler = diag::Handler::new();
        check_capability_closure(&graph, &asts, &layers, &handler);
        assert_eq!(
            handler
                .diagnostics()
                .iter()
                .filter(|d| d.code == CAPABILITY_CLOSURE)
                .count(),
            1,
            "{:?}",
            handler.diagnostics()
        );
    }

    #[test]
    fn core_module_with_platform_global_is_e5002() {
        // A foreign global is a libc/OS facility exactly as a foreign function
        // is: Phase 49 §2.7 declares them through the same `extern(C)`
        // selector, so a `core`/`alloc` module that reaches one is outside its
        // layer's capability closure.
        let graph = graph_with(&[&["core", "mem"]]);
        let asts = vec![crate_of("extern(C) let errno: i32;\n")];
        let layers = vec![Some(Layer::Core)];
        let handler = diag::Handler::new();
        check_capability_closure(&graph, &asts, &layers, &handler);
        assert_eq!(handler.error_count(), 1, "{:?}", handler.diagnostics());
    }

    #[test]
    fn extern_native_global_is_not_a_platform_binding() {
        // `extern(native)` is TypedNative's own binary ABI (Phase 49 §5).
        let graph = graph_with(&[&["core", "mem"]]);
        let asts = vec![crate_of("extern(native) let tick: u64;\n")];
        let layers = vec![Some(Layer::Core)];
        let handler = diag::Handler::new();
        check_capability_closure(&graph, &asts, &layers, &handler);
        assert_eq!(handler.error_count(), 0, "{:?}", handler.diagnostics());
    }
}
