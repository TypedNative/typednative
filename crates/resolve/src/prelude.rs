//! Phase 50 I1 (50-R1): the **fixed** standard-library prelude and the
//! prelude/extension activation check **E5004**.
//!
//! Design §5 and Phase 50 §2.5 fix the prelude as exactly three members plus a
//! single documented extension exemption:
//!
//! ```text
//! Result<T,E>            core.result
//! Ordering               core.cmp
//! Iterator<T>            core.iter
//! Result.map_error<E2>   the one Phase 48 extension active in every module
//! ```
//!
//! Everything else in `core`/`alloc`/`std` is always-importable but **not**
//! prelude-active: it is nameable only after an explicit `import` of its owning
//! module, and importing a module never activates an extension pack (Phase 48
//! §5.6). The prelude must not silently activate an extension pack or expose a
//! member beyond the fixed set; either is **E5004** (Phase 50 §2.5/§7).
//!
//! ## What this increment enforces
//!
//! **Condition (a) — no implicit extension activation.** The one prelude-active
//! *extension* is the injected `Result.map_error` (Phase 48 §5.12), which the
//! resolver records in
//! [`Resolution::global_extensions`](crate::Resolution::global_extensions).
//! `check_prelude_extensions` rejects every globally-active extension that is
//! not that single exemption, so no second pack can join the prelude implicitly.
//! (An extension owned by a standard-library layer module is separately
//! **E5004** when a library import would implicitly activate it; see
//! `modules::check_extension_visibility`.)
//!
//! **Condition (b) — no prelude member beyond the fixed set.** The compiler
//! seeds compiler-known names into the prelude (`table::PRELUDE_TYPES`).
//! `check_seeded_prelude` verifies every seeded name is either a fixed member
//! or one of the [`CROSS_PHASE_COMPILER_TYPES`] documented as compiler-known by
//! another phase; any other name is **E5004**.
//!
//! ### Recorded divergence (Phase 50 §2.5)
//!
//! §2.5 lists `Range<T>`/`RangeInclusive<T>` (`core.range`),
//! `Ptr<T>`/`NonNull<T>` (`core.ptr`), the `Slice<T>` view (Phase 54), and the
//! `usize`/`isize` scalars (Phase 49) as **always-importable but not
//! prelude-active**, yet this compiler seeds them as compiler-known prelude
//! types (Phases 40/49/54) so they remain nameable without an import. Removing
//! them would make them unnameable (`core.ptr`/`core.range` are placeholder
//! modules; `Slice`/`usize`/`isize` have no compiler-known spelling otherwise),
//! a cross-phase change owned by Phases 40/49/54 and Phase 50 I2. They are
//! therefore recorded in [`CROSS_PHASE_COMPILER_TYPES`] rather than silently
//! dropped; the guard still rejects any *new* unregistered name. Per Phase 50
//! §9.5#6 an added prelude member would be **E5004**, so these four groups are
//! the *recorded* divergence, not a prelude expansion.

use diag::Diagnostic;

use crate::table::{DefId, DefTable, Resolution};

/// The Phase 50 prelude/extension activation violation **E5004** (Phase 50 §7).
pub const PRELUDE_ACTIVATION: &str = "E5004";

/// One fixed prelude member and its owning library module (Phase 50 §2.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreludeMember {
    pub name: &'static str,
    pub module: &'static str,
}

/// The fixed prelude set (Phase 50 §2.5). It is deliberately small and closed:
/// adding a fourth member is **E5004**, not an implementation choice.
pub const PRELUDE_MEMBERS: [PreludeMember; 3] = [
    PreludeMember {
        name: "Result",
        module: "core.result",
    },
    PreludeMember {
        name: "Ordering",
        module: "core.cmp",
    },
    PreludeMember {
        name: "Iterator",
        module: "core.iter",
    },
];

/// The single documented prelude extension exemption (Phase 50 §2.5): the
/// Phase 48 `Result.map_error` method, active in every module.
pub const PRELUDE_EXEMPT_EXTENSION: &str = "map_error";

/// Phase 50 I4 (**P50-07-R4**): the compiler-known **destructor protocol**
/// (`core.ops.Drop`). It is not a prelude member — it needs no import-time
/// name — but conformance to it is compiler-known: the implementing type
/// becomes `NeedsDrop` and not `Copyable`, and its `drop` method is the
/// type's whole-object destructor. Identification is by owning **module path**,
/// so a user interface that happens to be named `Drop` carries no semantics.
pub const DESTRUCTOR_PROTOCOL: PreludeMember = PreludeMember {
    name: "Drop",
    module: "core.ops",
};

/// S18 (phase 50 §3.2, 2026-11-12): the compiler-known **equality protocol**
/// (`core.cmp.Equatable`). Not a prelude member - it needs no import-time name -
/// but `==`/`!=` resolve to its `equals` method for a type that conforms, so
/// conformance is recognized by owning **module path**: a user interface named
/// `Equatable` carries no operator meaning.
pub const EQUATABLE_PROTOCOL: PreludeMember = PreludeMember {
    name: "Equatable",
    module: "core.cmp",
};

/// S18: the compiler-known **ordering protocol** (`core.cmp.Comparable`), the
/// `<`/`<=`/`>`/`>=` counterpart of [`EQUATABLE_PROTOCOL`].
pub const COMPARABLE_PROTOCOL: PreludeMember = PreludeMember {
    name: "Comparable",
    module: "core.cmp",
};

/// Phase 47 increment F: the compiler-recognized atomic surface of `core.atomic`
/// — the `Atomic<T>` type and its `AtomicOrdering`. They are *library*
/// declarations (importable, per Phase 50 §2), and the operations on them are
/// compiler-known primitives, so identification is by owning module path exactly
/// as it is for the `core.ops.Drop` protocol: a user declaration named `Atomic`
/// carries no semantics.
pub const ATOMIC_TYPE: PreludeMember = PreludeMember {
    name: "Atomic",
    module: "core.atomic",
};

/// Phase 47 increment F: the `core.atomic.AtomicOrdering` enum, recorded so an
/// operation's ordering argument is recognized by its variant identity.
pub const ATOMIC_ORDERING: PreludeMember = PreludeMember {
    name: "AtomicOrdering",
    module: "core.atomic",
};

/// Phase 47 increment F.2 (design §19): the compiler-recognized protected value of `std.sync`. Its
/// `read`/`write` operations are compiler-owned — a library body that hands the
/// protected place to a closure is rejected by the access rule E1102 — so the type is
/// recorded by owning module path and the operations are recognized by name on it.
pub const SYNC_SHARED: PreludeMember = PreludeMember {
    name: "Shared",
    module: "std.sync",
};

/// Phase 47 increment F (design §19): the compiler-recognized `std.sync.RwLock`
/// locking policy, identified by owning module path like `Shared` itself. The
/// `Policy` type argument of `Shared<T, Policy>` is matched against this
/// declaration, so a user type named `RwLock` carries no semantics.
pub const SYNC_RWLOCK: PreludeMember = PreludeMember {
    name: "RwLock",
    module: "std.sync",
};

/// Phase 47 increment F (design §19): the compiler-recognized `std.sync.Mutex`
/// locking policy, the v1 default. `Shared<T, Policy>` accepts only the policies
/// that appear here, so an unrecognized one is reported (E4718) instead of being
/// silently locked as a mutex.
pub const SYNC_MUTEX: PreludeMember = PreludeMember {
    name: "Mutex",
    module: "std.sync",
};

/// Phase 47 §35.2: the compiler-recognized cancellation checkpoint of
/// `core.cancellation`, identified by owning module path like the `core.ops.Drop`
/// protocol. A user function named `check` carries no semantics.
pub const CANCELLATION_CHECK: PreludeMember = PreludeMember {
    name: "check",
    module: "core.cancellation",
};

/// Phase 51 51A (Design §3.1): the compiler-recognized bootstrap context of
/// `std.context`. It is an ordinary library declaration — a program must import
/// it — and the *entry rule* recognizes it by owning module path, so a user
/// declaration named `ProcessContext` carries no semantics: the runtime hands a
/// context to the entry point only for this type.
pub const STD_CONTEXT: PreludeMember = PreludeMember {
    name: "ProcessContext",
    module: "std.context",
};

/// Phase 03 section 5.11 item 6: the owning `alloc.string.String`, the target of the annotated
/// `string` conversion, recognised by owning module path.
pub const ALLOC_STRING_TYPE: PreludeMember = PreludeMember {
    name: "String",
    module: "alloc.string",
};

/// Phase 03 section 5.11 item 6: the library function the annotated conversion lowers to.
pub const STRING_CONVERSION: PreludeMember = PreludeMember {
    name: "string_to_owned",
    module: "alloc.string",
};

/// Phase 47 rev 64 (increment H1): the library function a failing `parallel for` iteration calls to
/// record its error, recognised by owning module path. The iteration-conflict analysis does not count
/// a call to it as a write to the shared failure handle.
pub const PARALLEL_RECORD: PreludeMember = PreludeMember {
    name: "record_failure",
    module: "std.parallel",
};

/// Phase 47 rev 66 (H2): the region form's record call, with the failing node's id as an argument.
pub const PARALLEL_RECORD_NODE: PreludeMember = PreludeMember {
    name: "record_node_failure",
    module: "std.parallel",
};

/// Phase 47 rev 69: the serial schedule of a failing `parallel for` calls this with the iteration
/// index before each iteration (the pooled schedule publishes it in the runtime).
pub const PARALLEL_STEP: PreludeMember = PreludeMember {
    name: "step_failures",
    module: "std.parallel",
};

/// Phase 54 rev 14 (A54-02): the library `alloc.array.Array<T>`. The two-argument spelling
/// `Array<T, N>` is the alias of the fixed-size array `[T; N]` when `Array` resolves to this
/// declaration (recognised by owning module path, so a user type named `Array` is inert).
pub const ALLOC_ARRAY_TYPE: PreludeMember = PreludeMember {
    name: "Array",
    module: "alloc.array",
};

/// not Phase 50 prelude *members*; they are primitives and compiler-provided
/// types from earlier phases that remain nameable without an import. Any seeded
/// name not listed here and not a fixed member is **E5004** (condition (b)), so
/// a new prelude member must be registered explicitly.
///
/// The `Range`/`RangeInclusive` (Phase 54) and `Ptr`/`NonNull` (Phase 40)
/// entries are the recorded §2.5 divergence (see the module docs).
pub const CROSS_PHASE_COMPILER_TYPES: &[&str] = &[
    // Primitive and built-in scalar/aggregate types (compiler-known, Design §5).
    "bool",
    "i8",
    "i16",
    "i32",
    "i64",
    "u8",
    "u16",
    "u32",
    "u64",
    "f32",
    "f64",
    "char",
    "string",
    "void",
    "unknown",
    // Phase 49 §3.5 / Phase 50 §3.5 scalar aliases: `usize`/`isize` are
    // 64-bit (size_t/intptr_t) on the supported profiles. The compiler lowers
    // them to `u64`/`i64`; `core.hash`'s `Hasher` declarations need them.
    // (Recorded §2.5 divergence: seeded, though §2.5 does not list them.)
    "usize",
    "isize",
    // Phase 49 §3.8/§6.6 (Table 3.8): the target-correct C integer aliases.
    // They are seeded into the prelude (resolver `seed_c_int_aliases`) as
    // aliases to the concrete scalar of the selected target profile, so a
    // `translate-c` binding that spells `c_long` is target-independent.
    "c_char",
    "c_schar",
    "c_uchar",
    "c_short",
    "c_ushort",
    "c_int",
    "c_uint",
    "c_long",
    "c_ulong",
    "c_longlong",
    "c_ulonglong",
    "c_size_t",
    "c_ptrdiff_t",
    // Phase 54 slice view. `[T]` and `Slice<T>` name the same compiler view
    // type; `Slice<u8>` is required by `Hasher::write_bytes` (Phase 50 §3.5).
    // (Recorded §2.5 divergence: seeded, though §2.5 does not list it.)
    "Slice",
    // Phase 54 range types (recorded §2.5 divergence: should be import-gated).
    "Range",
    "RangeInclusive",
    // The rest of the Phase 50 §3.3 range family: seeded for the same reason as
    // `Range`/`RangeInclusive` (the `core.range` module is a placeholder, so
    // removing the seeded names would leave the forms unnameable).
    "RangeFrom",
    "RangeTo",
    "RangeToInclusive",
    "RangeFull",
    // Phase 40 raw-pointer types (recorded §2.5 divergence: should be import-gated).
    "Ptr",
    "NonNull",
    // Phase 40 §3/§12: `Pinned<T>` is a distinct, **nameable** handle type
    // (`Pinned<Node>` in a signature), not only the inferred result of `pin`.
    "Pinned",
    // Phase 54 §2.11: the alignment-invariant raw pointer (closes the Phase 40
    // `AlignedPtr<T, N>` deferral). Seeded as a cross-phase compiler type.
    "AlignedPtr",
    // Phase 41/42 meta-programming types.
    "TypeSet",
    "RawColumn",
    // Phase 30 vector/matrix types.
    "vec",
    "mat",
    "vec2",
    "vec3",
    "vec4",
    "ivec2",
    "ivec3",
    "ivec4",
    "uvec2",
    "uvec3",
    "uvec4",
    "mat2",
    "mat3",
    "mat4",
    "simd",
    "mask",
];

/// Whether `name` is one of the fixed prelude members.
pub fn is_prelude_member(name: &str) -> bool {
    PRELUDE_MEMBERS.iter().any(|member| member.name == name)
}

/// Whether a fixed prelude member is **compiler-provided** and therefore needs
/// no library module to be loaded: `Result` is seeded as a compiler builtin
/// (`table::PRELUDE_TYPES`) and its owning `core.result` module declares
/// nothing. Such members are excluded from the on-demand prelude module load so
/// an ordinary program that names `Result` stays on the single-file resolution
/// path (Phase 50 I2 fix; §2.5).
pub fn is_compiler_provided_member(name: &str) -> bool {
    crate::table::PRELUDE_TYPES.contains(&name)
}

/// The distinct library modules that own the fixed prelude members that are
/// **library declarations** (Phase 50 §2.5): `core.cmp` (`Ordering`) and
/// `core.iter` (`Iterator`). A member's module is loaded on demand when a source
/// mentions the member, so the prelude resolves it without an `import`; these
/// are allocation-free `core` modules and perform no runtime initialization
/// (§2.4). Compiler-provided members (`Result`) are excluded.
pub fn prelude_library_modules() -> Vec<&'static str> {
    let mut modules: Vec<&'static str> = Vec::new();
    for member in PRELUDE_MEMBERS {
        if is_compiler_provided_member(member.name) {
            continue;
        }
        if !modules.contains(&member.module) {
            modules.push(member.module);
        }
    }
    modules
}

/// **E5004** condition (b): rejects a seeded prelude name that is neither a
/// fixed member nor a documented cross-phase compiler-known type (Phase 50
/// §2.5/§9.5#6). `seeded` is `table::PRELUDE_TYPES`; this makes adding a fourth
/// prelude member an explicit, enforced act rather than an implementation
/// detail.
pub fn check_seeded_prelude(seeded: &[&str], handler: &diag::Handler) {
    for &name in seeded {
        if is_prelude_member(name) || CROSS_PHASE_COMPILER_TYPES.contains(&name) {
            continue;
        }
        handler.emit(
            Diagnostic::error(
                PRELUDE_ACTIVATION,
                format!("`{name}` is seeded as a prelude name but is not a fixed prelude member"),
            )
            .with_note(Diagnostic::note(
                "the Phase 50 prelude is the fixed set Result/Ordering/Iterator; a prelude \
                 member beyond it is E5004 (Phase 50 §2.5)",
            ))
            .with_note(Diagnostic::note(
                "register a compiler-known type in `CROSS_PHASE_COMPILER_TYPES` only when a \
                 phase owns it as compiler-provided",
            ))
            // An internal seed-table invariant, not a source location (P00.6.2).
            .unlocated(),
        );
    }
}

/// The compiler-provided builtin **values** the prelude seeds, registered with
/// the phase that owns each group (Phase 50 §2.5/§9.5#6 pattern). The list is
/// the value-namespace counterpart of [`CROSS_PHASE_COMPILER_TYPES`]: a value
/// that `Scope::seed_prelude` seeds must be registered here, and the E5004 guard
/// [`check_seeded_builtin_values`] enforces it (CR-resolve-04).
pub const CROSS_PHASE_COMPILER_VALUES: &[&str] = &[
    // Phase 00/50: the compiler's output primitive.
    "print",
    // Phase 00 rev: `print` followed by a line break.
    "println",
    // Phase 30: vector/matrix constructors and their operators.
    "vec2",
    "vec3",
    "vec4",
    "ivec2",
    "ivec3",
    "ivec4",
    "uvec2",
    "uvec3",
    "uvec4",
    "mat2",
    "mat3",
    "mat4",
    "dot",
    "cross",
    "length",
    "length_squared",
    "normalize",
    "normalize_or_zero",
    "transpose",
    // Phase 34/52B: scalar math on vectors and floats (`trunc` is 52B §26).
    "sqrt",
    "abs",
    "sin",
    "cos",
    "tan",
    "floor",
    "ceil",
    "round",
    "trunc",
    "min",
    "max",
    "clamp",
    // Phase 34/50: SIMD construction, reduction and memory operations.
    "simd",
    "select",
    "any",
    "all",
    "none",
    "reduce_add",
    "reduce_min",
    "reduce_max",
    "reduce_and",
    "reduce_or",
    "shuffle",
    "simd_load",
    "simd_store",
    "gather",
    "scatter",
    // Phase 40/41/50: raw-pointer and relocation builtins.
    "address_of",
    // Phase 41 rev 13 (BLK-3 slice 1): the only producer of a `-> write T` place.
    "place",
    // Phase 42 rev 25: a source-level diagnostic, allowed in a `when` arm or a structural loop.
    "compile_error",
    "relocate",
    "from_raw_parts",
    "pin",
    "unpin",
    "pack_access",
    // Phase 50 §2.5: `core.mem`'s always-importable layout queries.
    "size_of",
    "align_of",
    // Phase 52 52B: the checked/modular/clamping/rounding conversions.
    "try_cast",
    "function_at",
    "public_required",
    "wrapping_cast",
    "saturating_cast",
    "round_cast",
    "widen",
    "narrow",
    // Phase 47 §21.1 / 52B: the combines a reduction may declare.
    "saturating_add",
    "saturating_sub",
    "wrapping_add",
    "wrapping_mul",
];

/// Prelude primitives also exported by identity through std.math.
pub const MATH_EXPORTS: &[&str] = &[
    "wrapping_add",
    "wrapping_mul",
    "saturating_add",
    "saturating_sub",
    "dot",
    "cross",
    "length",
    "length_squared",
    "normalize",
    "normalize_or_zero",
    "transpose",
    "sqrt",
    "abs",
    "sin",
    "cos",
    "tan",
    "floor",
    "ceil",
    "round",
    "trunc",
    "min",
    "max",
    "clamp",
];

/// **E5004** condition (b) for the value namespace: rejects a seeded prelude
/// value that is not registered in [`CROSS_PHASE_COMPILER_VALUES`] (or is not a
/// fixed prelude member). `seeded` is `table::PRELUDE_BUILTIN_VALUES`; this
/// makes adding a prelude builtin an explicit, enforced act, the same way
/// [`check_seeded_prelude`] does for types (CR-resolve-04).
pub fn check_seeded_builtin_values(seeded: &[&str], handler: &diag::Handler) {
    for &name in seeded {
        if is_prelude_member(name) || CROSS_PHASE_COMPILER_VALUES.contains(&name) {
            continue;
        }
        handler.emit(
            Diagnostic::error(
                PRELUDE_ACTIVATION,
                format!("`{name}` is seeded as a prelude value but is not a fixed prelude member"),
            )
            .with_note(Diagnostic::note(
                "the Phase 50 prelude is the fixed set Result/Ordering/Iterator; a prelude value \
                 beyond it is E5004 (Phase 50 §2.5)",
            ))
            .with_note(Diagnostic::note(
                "register a compiler-provided builtin value in \
                 `CROSS_PHASE_COMPILER_VALUES` only when a phase owns it",
            ))
            // An internal seed-table invariant, not a source location (P00.6.2).
            .unlocated(),
        );
    }
}

/// Whether `extension` is the single prelude exemption: the **anonymous**
/// Phase 48 `Result.map_error` pack. Identity is the anonymous extension name
/// (`extension`) plus a method named `map_error`, so a named user pack with a
/// `map_error` method is not accidentally exempted.
fn is_exempt_extension(defs: &DefTable, res: &Resolution, extension: DefId) -> bool {
    let anonymous = defs.get(extension).name.as_ref() == "extension";
    anonymous
        && res.extension_block_of_method.iter().any(|(method, block)| {
            *block == extension && defs.get(*method).name.as_ref() == PRELUDE_EXEMPT_EXTENSION
        })
}

/// **E5004**: rejects a globally-active extension that is not the single
/// documented prelude exemption (Phase 50 §2.5). A globally-active extension is
/// one the prelude would inject into every module; allowing any other pack
/// would silently bypass Phase 48 activation and expose a prelude member beyond
/// the fixed set.
pub fn check_prelude_extensions(defs: &DefTable, res: &Resolution, handler: &diag::Handler) {
    for &extension in &res.global_extensions {
        if is_exempt_extension(defs, res, extension) {
            continue;
        }
        let data = defs.get(extension);
        handler.emit(
            Diagnostic::error(
                PRELUDE_ACTIVATION,
                format!(
                    "`{}` is active in every module but is not the single prelude exemption",
                    data.name
                ),
            )
            .with_primary(
                data.span,
                "this extension pack would be implicitly activated by the prelude",
            )
            .with_note(Diagnostic::note(format!(
                "the prelude is the fixed set Result/Ordering/Iterator plus the single \
                 `{PRELUDE_EXEMPT_EXTENSION}` exemption; a fourth member or an \
                 auto-activated pack is E5004 (Phase 50 §2.5)"
            )))
            .with_note(Diagnostic::note(
                "an extension is active only when locally declared or explicitly imported \
                 by name (Phase 48 §5.6)",
            )),
        );
    }
}

/// **E5004** condition (b), library form: every prelude member seeded from a
/// library module export must be a fixed `PRELUDE_MEMBERS` name.
///
/// This is **defensive-only**: `seed_library_prelude` only ever pushes fixed
/// `PRELUDE_MEMBERS` names, so through the real seeding path the guard is
/// always satisfied. It exists to catch a future seeding change that would
/// expose a non-fixed declaration in every module (Phase 50 §2.5).
pub fn check_library_prelude(defs: &DefTable, res: &Resolution, handler: &diag::Handler) {
    for &def in &res.library_prelude {
        let data = defs.get(def);
        if is_prelude_member(data.name.as_ref()) {
            continue;
        }
        handler.emit(
            Diagnostic::error(
                PRELUDE_ACTIVATION,
                format!(
                    "`{}` is seeded as a library prelude member but is not a fixed prelude member",
                    data.name
                ),
            )
            .with_primary(
                data.span,
                "this declaration would be implicitly visible in every module",
            )
            .with_note(Diagnostic::note(
                "the fixed prelude is Result/Ordering/Iterator; a member beyond it is E5004 \
                 (Phase 50 §2.5)",
            )),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::DefKind;
    use span::{BytePos, SourceId, Span};
    use symbol::sym;

    fn span() -> Span {
        Span::new(SourceId(0), BytePos(0), BytePos(0))
    }

    #[test]
    fn fixed_set_is_exactly_result_ordering_iterator() {
        let names: Vec<&str> = PRELUDE_MEMBERS.iter().map(|m| m.name).collect();
        assert_eq!(names, ["Result", "Ordering", "Iterator"]);
        assert!(is_prelude_member("Result"));
        assert!(is_prelude_member("Ordering"));
        assert!(is_prelude_member("Iterator"));
        assert!(!is_prelude_member("Equatable"));
        assert!(!is_prelude_member("Deref"));
        assert_eq!(PRELUDE_EXEMPT_EXTENSION, "map_error");
    }

    /// CR-resolve-04: every seeded builtin value is registered, and an
    /// unregistered one is E5004. The first half also pins that the seeded list
    /// (`table::PRELUDE_BUILTIN_VALUES`) and the registration
    /// (`CROSS_PHASE_COMPILER_VALUES`) cannot drift.
    #[test]
    fn seeded_builtin_values_must_be_registered() {
        let handler = diag::Handler::new();
        check_seeded_builtin_values(crate::table::PRELUDE_BUILTIN_VALUES, &handler);
        assert!(
            handler.diagnostics().is_empty(),
            "{:?}",
            handler.diagnostics()
        );

        let handler = diag::Handler::new();
        check_seeded_builtin_values(&["brand_new_builtin"], &handler);
        let diagnostics = handler.diagnostics();
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        assert_eq!(diagnostics[0].code, PRELUDE_ACTIVATION);
        assert!(diagnostics[0].message.contains("brand_new_builtin"));
    }

    /// Builds a resolver-like `(DefTable, Resolution)` with `extensions` globally
    /// active, each mapping to its method names.
    fn global_extensions(extensions: &[(&str, &[&str])]) -> (DefTable, Resolution) {
        let mut defs = DefTable::default();
        let mut res = Resolution::default();
        for (ext_name, methods) in extensions {
            let ext = alloc_def(&mut defs, ext_name);
            res.global_extensions.insert(ext);
            for method in *methods {
                let method = alloc_def(&mut defs, method);
                res.extension_block_of_method.insert(method, ext);
            }
        }
        (defs, res)
    }

    fn alloc_def(defs: &mut DefTable, name: &str) -> DefId {
        defs.alloc(DefKind::Extension, sym(name), span(), span(), None, None)
    }

    #[test]
    fn the_single_map_error_exemption_is_accepted() {
        let (defs, res) = global_extensions(&[("extension", &["map_error"])]);
        let handler = diag::Handler::new();
        check_prelude_extensions(&defs, &res, &handler);
        assert_eq!(handler.error_count(), 0, "{:?}", handler.diagnostics());
    }

    #[test]
    fn a_second_prelude_extension_is_rejected() {
        let (defs, res) = global_extensions(&[("extension", &["map_error"]), ("Adapt", &["map"])]);
        let handler = diag::Handler::new();
        check_prelude_extensions(&defs, &res, &handler);
        assert_eq!(
            handler
                .diagnostics()
                .iter()
                .filter(|d| d.code == PRELUDE_ACTIVATION)
                .count(),
            1,
            "{:?}",
            handler.diagnostics()
        );
    }

    #[test]
    fn a_named_map_error_pack_is_not_exempt() {
        // Only the *anonymous* `Result.map_error` pack is exempt; a named pack
        // with a `map_error` method is not.
        let (defs, res) = global_extensions(&[("Foo", &["map_error"])]);
        let handler = diag::Handler::new();
        check_prelude_extensions(&defs, &res, &handler);
        assert_eq!(
            handler
                .diagnostics()
                .iter()
                .filter(|d| d.code == PRELUDE_ACTIVATION)
                .count(),
            1,
            "{:?}",
            handler.diagnostics()
        );
    }

    #[test]
    fn no_global_extensions_is_a_noop() {
        let handler = diag::Handler::new();
        check_prelude_extensions(&DefTable::default(), &Resolution::default(), &handler);
        assert_eq!(handler.error_count(), 0);
    }

    #[test]
    fn every_seeded_name_is_fixed_or_cross_phase() {
        // Condition (b): the compiler's seeded prelude (table::PRELUDE_TYPES)
        // contains no unregistered member beyond the fixed set.
        let handler = diag::Handler::new();
        check_seeded_prelude(crate::table::PRELUDE_TYPES, &handler);
        assert_eq!(handler.error_count(), 0, "{:?}", handler.diagnostics());
        // `Result` is fixed; the range/pointer types are recorded cross-phase.
        assert!(is_prelude_member("Result"));
        assert!(CROSS_PHASE_COMPILER_TYPES.contains(&"Range"));
        assert!(CROSS_PHASE_COMPILER_TYPES.contains(&"Ptr"));
        assert!(CROSS_PHASE_COMPILER_TYPES.contains(&"NonNull"));
    }

    #[test]
    fn an_unregistered_seeded_member_is_e5004() {
        let handler = diag::Handler::new();
        check_seeded_prelude(&["Result", "Map"], &handler);
        assert_eq!(
            handler
                .diagnostics()
                .iter()
                .filter(|d| d.code == PRELUDE_ACTIVATION)
                .count(),
            1,
            "{:?}",
            handler.diagnostics()
        );
    }

    #[test]
    fn library_prelude_modules_are_the_owning_modules() {
        let modules = prelude_library_modules();
        assert!(modules.contains(&"core.cmp"), "{modules:?}");
        assert!(modules.contains(&"core.iter"), "{modules:?}");
        // `Result` is compiler-provided (`PRELUDE_TYPES`), so its empty
        // placeholder module is excluded from the on-demand load.
        assert!(!modules.contains(&"core.result"), "{modules:?}");
        assert_eq!(modules.len(), 2, "{modules:?}");
        assert!(is_compiler_provided_member("Result"));
        assert!(!is_compiler_provided_member("Ordering"));
        assert!(!is_compiler_provided_member("Iterator"));
    }

    #[test]
    fn a_fixed_library_prelude_member_is_accepted() {
        let mut defs = DefTable::default();
        let mut res = Resolution::default();
        let ordering = alloc_def(&mut defs, "Ordering");
        let iterator = alloc_def(&mut defs, "Iterator");
        res.library_prelude.push(ordering);
        res.library_prelude.push(iterator);
        let handler = diag::Handler::new();
        check_library_prelude(&defs, &res, &handler);
        assert_eq!(handler.error_count(), 0, "{:?}", handler.diagnostics());
    }

    #[test]
    fn a_non_member_library_prelude_name_is_e5004() {
        let mut defs = DefTable::default();
        let mut res = Resolution::default();
        let map = alloc_def(&mut defs, "Map");
        res.library_prelude.push(map);
        let handler = diag::Handler::new();
        check_library_prelude(&defs, &res, &handler);
        assert_eq!(
            handler
                .diagnostics()
                .iter()
                .filter(|d| d.code == PRELUDE_ACTIVATION)
                .count(),
            1,
            "{:?}",
            handler.diagnostics()
        );
    }
}
