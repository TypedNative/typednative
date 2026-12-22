//! The compiler-known member surface (Phase 56 rev 25).
//!
//! These members have no `Def`: the checker resolves them in `ty`'s builtin
//! branches. Completion and hover read this table so the editor covers the same
//! surface; `crates/analysis/tests/members.rs` checks every category against a
//! program that the checker accepts.

use ast::{Expr, ExprKind, TypeRef, TypeRefKind};
use resolve::{DefId, DefKind};
use ty::TyKind;

use crate::frontend::FrontendData;
use crate::typetext::type_text;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MemberKind {
    Method,
    Property,
}

#[derive(Clone, Debug)]
pub(crate) struct Member {
    pub name: String,
    pub signature: String,
    pub documentation: &'static str,
    pub kind: MemberKind,
}

fn method(
    name: impl Into<String>,
    signature: impl Into<String>,
    documentation: &'static str,
) -> Member {
    Member {
        name: name.into(),
        signature: signature.into(),
        documentation,
        kind: MemberKind::Method,
    }
}

fn property(name: impl Into<String>, ty: impl Into<String>, documentation: &'static str) -> Member {
    Member {
        name: name.into(),
        signature: ty.into(),
        documentation,
        kind: MemberKind::Property,
    }
}

/// Structural handles are identified by resolution, even though they have no
/// runtime value type. Never infer a handle from its spelling or error type.
pub(crate) fn metadata_members(data: &FrontendData, expr: &Expr) -> Option<Vec<Member>> {
    let def = data.resolution.def_of(expr.id)?;
    if data.resolution.field_handles.contains(&def) {
        Some(vec![
            property("name", "string", "The field's declared name."),
            property("index", "usize", "The field's declaration index."),
            property(
                "Type",
                "type",
                "The field's type, usable in a type position.",
            ),
            method(
                "has_attr",
                "function(name: string): bool",
                "Tests a retained attribute.",
            ),
        ])
    } else if data.resolution.item_handles.contains(&def) {
        Some(vec![
            property("name", "string", "The item's declared name."),
            property("IsFunction", "bool", "Whether the item is a function."),
            property("IsType", "bool", "Whether the item is a type."),
            property(
                "Type",
                "type",
                "The item's type, usable in a type position.",
            ),
        ])
    } else if data.check.tables.item_set_counts.contains_key(&def) {
        Some(vec![property(
            "count",
            "usize",
            "The number of items in the set.",
        )])
    } else {
        None
    }
}

/// A descriptor's `Type` expression is recorded as a type receiver by the
/// checker in each structural iteration. Only offer members shared by all
/// recorded iterations; choosing one field/item would invent applicability.
pub(crate) fn metadata_type_defs(
    data: &FrontendData,
    expr: &Expr,
) -> Option<Vec<(Option<DefId>, ty::TyId)>> {
    let ExprKind::Field { base, name, .. } = &expr.kind else {
        return None;
    };
    if name.as_ref() != "Type" {
        return None;
    }
    let handle = data.resolution.def_of(base.id)?;
    if !data.resolution.field_handles.contains(&handle)
        && !data.resolution.item_handles.contains(&handle)
    {
        return None;
    }
    let mut defs = Vec::new();
    for ty in data.check.types.get(&expr.id).into_iter().chain(
        data.check
            .field_types
            .values()
            .filter_map(|layer| layer.get(&expr.id)),
    ) {
        let kind = data.check.cx.kind(data.check.cx.resolve(*ty));
        let def = match kind {
            TyKind::Struct(def, _)
            | TyKind::Class(def, _)
            | TyKind::Enum(def, _)
            | TyKind::Interface(def, _)
            | TyKind::Distinct(def) => Some(*def),
            TyKind::Error => return Some(Vec::new()),
            _ => ty::builtin_type_def(&data.defs, kind),
        };
        let member = (def, *ty);
        if !defs.contains(&member) {
            defs.push(member);
        }
    }
    defs.sort();
    Some(defs)
}

/// A type wrapper is erased before the member lookup, as at a call site.
fn unpack(cx: &ty::TyCtx, ty: ty::TyId) -> ty::TyId {
    let mut current = cx.resolve(ty);
    loop {
        match cx.kind(current).clone() {
            TyKind::PackElement(inner, _) => current = cx.resolve(inner),
            _ => return current,
        }
    }
}

/// The value members of a receiver type, in table order.
pub(crate) fn value_members(data: &FrontendData, receiver: ty::TyId) -> Vec<Member> {
    let cx = &data.check.cx;
    let receiver = unpack(cx, receiver);
    let kind = cx.kind(receiver).clone();
    let tables = &data.check.tables;
    match kind {
        TyKind::Str => vec![
            method(
                "clone",
                "function(): string",
                "Returns a new owned copy of the string's bytes.",
            ),
            method(
                "is_empty",
                "function(): bool",
                "True when the string has no bytes.",
            ),
            method("len", "function(): u64", "The string's byte length."),
        ],
        TyKind::Slice(element) | TyKind::OwnedSlice(element) => {
            let element = type_text(data, element);
            vec![
                method("len", "function(): u64", "The view's element count."),
                method(
                    "tail",
                    format!("function(start: u64): Slice<{element}>"),
                    "The view from `start` to the end (bounds-checked).",
                ),
                method(
                    "get_unchecked",
                    format!("function(index: u64): {element}"),
                    "Reads an element without a bounds check (requires `trusted`).",
                ),
            ]
        }
        TyKind::Array(element, _) => {
            let element = type_text(data, element);
            vec![
                method(
                    "len",
                    "function(): u64",
                    "The fixed array's length, a compile-time constant.",
                ),
                method(
                    "get_unchecked",
                    format!("function(index: u64): {element}"),
                    "Reads an element without a bounds check (requires `trusted`).",
                ),
            ]
        }
        TyKind::TypeSet(_) => vec![
            method("len", "function(): i64", "The number of types in the set."),
            method(
                "contains",
                "function(id: i64): bool",
                "Tests whether a type id is a member of the set.",
            ),
            method(
                "union",
                "function(other: TypeSet): TypeSet",
                "The union of the two type sets.",
            ),
            method(
                "intersection",
                "function(other: TypeSet): TypeSet",
                "The types present in both sets.",
            ),
            method(
                "difference",
                "function(other: TypeSet): TypeSet",
                "The types in this set but not in `other`.",
            ),
            method(
                "is_subset_of",
                "function(other: TypeSet): bool",
                "Whether every type here is also in `other`.",
            ),
            method(
                "intersects",
                "function(other: TypeSet): bool",
                "Whether the two sets share a type.",
            ),
        ],
        TyKind::Ptr(element)
        | TyKind::NonNull(element)
        | TyKind::AlignedPtr(element, _)
        | TyKind::Pinned(element) => {
            let element_text = type_text(data, element);
            let mut members = vec![method(
                "address",
                "function(): usize",
                "The machine address the handle carries.",
            )];
            if !matches!(cx.kind(receiver), TyKind::Pinned(_)) {
                members.push(method(
                    "is_null",
                    "function(): bool",
                    "Whether the pointer is null.",
                ));
            }
            if matches!(cx.kind(receiver), TyKind::Pinned(_)) {
                members.push(method(
                    "get",
                    format!("function(): {element_text}"),
                    "Reads the pinned value.",
                ));
                members.push(method(
                    "set",
                    format!("function(value: {element_text}): void"),
                    "Writes the pinned value in place.",
                ));
            } else {
                members.push(method(
                    "raw_read",
                    format!("function(): {element_text}"),
                    "Reads the pointed-to value (requires a `trusted` boundary).",
                ));
                members.push(method(
                    "raw_write",
                    format!("function(value: {element_text}): void"),
                    "Writes through the pointer (requires a `trusted` boundary).",
                ));
                members.push(method(
                    "raw_offset",
                    format!("function(offset: i64): {}", type_text(data, receiver)),
                    "The pointer moved by `offset` elements (requires `trusted`).",
                ));
            }
            members
        }
        TyKind::RawColumn(element) => {
            let element_text = type_text(data, element);
            let column = type_text(data, receiver);
            vec![
                method("len", "function(): i64", "The column's element count."),
                method(
                    "capacity",
                    "function(): i64",
                    "The column's allocated capacity.",
                ),
                method(
                    "get",
                    format!("function(index: i64): {element_text}"),
                    "Reads a bounds-checked element.",
                ),
                method(
                    "set",
                    format!("function(index: i64, value: {element_text}): void"),
                    "Writes a bounds-checked element.",
                ),
                method(
                    "get_unchecked",
                    format!("function(index: i64): {element_text}"),
                    "Reads without a bounds check (requires `trusted`).",
                ),
                method(
                    "push",
                    format!("function(value: {element_text}): {column}"),
                    "Appends a value to the column and returns the new column.",
                ),
            ]
        }
        TyKind::Distinct(def) => {
            let base = tables
                .distinct_base
                .get(&def)
                .copied()
                .map(|base| type_text(data, base))
                .unwrap_or_else(|| "the representation".to_string());
            vec![method(
                "underlying",
                format!("function(): {base}"),
                "Reads the underlying representation of the `distinct` value.",
            )]
        }
        TyKind::Enum(def, _) => tables
            .enum_repr
            .get(&def)
            .copied()
            .map(|repr| {
                vec![method(
                    "underlying",
                    format!("function(): {}", type_text(data, repr)),
                    "Reads the representation of the fieldless `@repr` enum.",
                )]
            })
            .unwrap_or_default(),
        TyKind::Result(ok, err) => vec![method(
            "map_error",
            format!(
                "function<U>(mapper: function(move {}) -> U): Result<{}, U>",
                type_text(data, err),
                type_text(data, ok)
            ),
            "Maps the error value with `mapper` and keeps the success value.",
        )],
        TyKind::Tuple(elements) => elements
            .iter()
            .enumerate()
            .map(|(index, element)| {
                property(
                    index.to_string(),
                    type_text(data, *element),
                    "A tuple element, by position.",
                )
            })
            .collect(),
        TyKind::Range(element, _) => {
            let element = type_text(data, element);
            vec![
                property("start", element.clone(), "The range's start bound."),
                property("end", element, "The range's end bound."),
            ]
        }
        TyKind::RangeFrom(element) => vec![property(
            "start",
            type_text(data, element),
            "The range's start bound.",
        )],
        TyKind::RangeTo(element, _) => vec![property(
            "end",
            type_text(data, element),
            "The range's end bound.",
        )],
        TyKind::Vector(element, lanes) => vector_members(data, element, lanes),
        TyKind::Struct(def, args)
            if Some(def) == data.resolution.atomic_type
                || Some(def) == data.resolution.shared_type =>
        {
            let value = args
                .types()
                .first()
                .copied()
                .map(|value| type_text(data, value))
                .unwrap_or_else(|| "T".to_string());
            if Some(def) == data.resolution.atomic_type {
                vec![
                    method(
                        "load",
                        format!("function(): {value}"),
                        "Atomically reads the value (with an optional ordering).",
                    ),
                    method(
                        "store",
                        format!("function(value: {value}): void"),
                        "Atomically writes the value (with an optional ordering).",
                    ),
                    method(
                        "fetch_add",
                        format!("function(delta: {value}): {value}"),
                        "Atomically adds `delta` and returns the previous value.",
                    ),
                    method(
                        "fetch_sub",
                        format!("function(delta: {value}): {value}"),
                        "Atomically subtracts `delta` and returns the previous value.",
                    ),
                    method(
                        "compare_exchange",
                        format!("function(expected: {value}, desired: {value}): bool"),
                        "Atomically exchanges the value when it equals `expected`.",
                    ),
                ]
            } else {
                vec![
                    method(
                        "read",
                        "function(reader): R",
                        "Runs `reader` while holding the lock for reading.",
                    ),
                    method(
                        "write",
                        "function(writer): R",
                        "Runs `writer` while holding the lock for writing.",
                    ),
                ]
            }
        }
        _ => Vec::new(),
    }
}

pub(crate) fn value_member(data: &FrontendData, receiver: ty::TyId, name: &str) -> Option<Member> {
    value_members(data, receiver)
        .into_iter()
        .find(|member| member.name == name)
}

/// The components and two-component swizzles of a native vector. The
/// three/four-component combinations are accepted by the checker but not listed
/// (there are 64/256 of them); the user can type them.
fn vector_members(data: &FrontendData, element: ty::TyId, lanes: i64) -> Vec<Member> {
    let lanes = lanes.clamp(0, 4) as usize;
    let element = type_text(data, element);
    let swizzle = format!("vec<{element}, 2>");
    let components = ["x", "y", "z", "w"];
    let colors = ["r", "g", "b", "a"];
    let mut members = Vec::new();
    for index in 0..lanes {
        members.push(property(
            components[index],
            element.clone(),
            "A vector component.",
        ));
        members.push(property(
            colors[index],
            element.clone(),
            "A vector color component.",
        ));
    }
    for first in 0..lanes {
        for second in 0..lanes {
            members.push(property(
                format!("{}{}", components[first], components[second]),
                swizzle.clone(),
                "A two-component swizzle.",
            ));
            members.push(property(
                format!("{}{}", colors[first], colors[second]),
                swizzle.clone(),
                "A two-component color swizzle.",
            ));
        }
    }
    members
}

/// The type-level members of `def` (associated functions and enum variants are
/// projected from the checker tables separately).
pub(crate) fn type_members(data: &FrontendData, def: Option<DefId>) -> Vec<Member> {
    let mut members = vec![
        method("typeid", "function(): i64", "The type's stable id."),
        method("size_of", "function(): u64", "The type's size in bytes."),
        method(
            "align_of",
            "function(): u64",
            "The type's alignment in bytes.",
        ),
        method("type_name", "function(): string", "The type's source name."),
        method(
            "typeinfo",
            "function(): Ptr<i64>",
            "The runtime `TypeInfo` descriptor.",
        ),
        property("Size", "usize", "The type's size in bytes."),
        property("Align", "usize", "The type's alignment in bytes."),
        property(
            "Copyable",
            "bool",
            "Whether a valid instance can be copied.",
        ),
        property("Movable", "bool", "Whether the value can change address."),
        property(
            "TriviallyRelocatable",
            "bool",
            "Whether a bitwise move is valid.",
        ),
        property("FixedAddress", "bool", "Whether the address never changes."),
        property(
            "FixedAfterPin",
            "bool",
            "Whether the address is fixed once pinned.",
        ),
        property("NeedsDrop", "bool", "Whether the value has drop glue."),
        property(
            "ThreadTransferable",
            "bool",
            "Whether the value may move to another thread.",
        ),
        property(
            "ThreadShareable",
            "bool",
            "Whether the value may be shared across threads.",
        ),
        property(
            "PointerFree",
            "bool",
            "Whether the value contains no managed pointer.",
        ),
    ];
    let Some(def) = def else {
        return members;
    };
    let Some(definition) = data.defs.try_get(def) else {
        return members;
    };
    let kind = definition.kind;
    if matches!(kind, DefKind::Struct | DefKind::Class) {
        members.extend([
            method(
                "field_count",
                "function(): u64",
                "The number of declared fields.",
            ),
            method(
                "field_name",
                "function(index: usize): string",
                "The name of the field at `index`.",
            ),
            method(
                "field_type_name",
                "function(index: usize): string",
                "The source name of the field's type.",
            ),
            method(
                "generic_arg_count",
                "function(): u64",
                "The number of generic arguments.",
            ),
            method(
                "interface_count",
                "function(): u64",
                "The number of implemented interfaces.",
            ),
            method(
                "interface_name",
                "function(index: usize): string",
                "The name of the interface at `index`.",
            ),
            method(
                "attr_count",
                "function(): u64",
                "The number of declaration attributes.",
            ),
            method(
                "attr_name",
                "function(index: usize): string",
                "The name of the attribute at `index`.",
            ),
            method(
                "attr_arg_count",
                "function(index: usize): u64",
                "The argument count of the attribute at `index`.",
            ),
            method(
                "attr_arg_name",
                "function(index: usize, arg: usize): string",
                "The name of an attribute argument.",
            ),
            method(
                "attr_arg_value",
                "function(index: usize, arg: usize): string",
                "The rendered value of an attribute argument.",
            ),
            method(
                "type_guid",
                "function(): string",
                "The declared `@type_guid` value.",
            ),
            method(
                "has_attr",
                "function(name: string): bool",
                "Whether the type carries the named attribute.",
            ),
            method(
                "attr_index_of",
                "function(name: string): i64",
                "The index of the named attribute, or -1.",
            ),
            method(
                "typeinfo_flags",
                "function(): u64",
                "The runtime descriptor flags.",
            ),
            method("is_movable", "function(): bool", "The `Movable` query."),
            method("needs_drop", "function(): bool", "The `NeedsDrop` query."),
            method(
                "is_trivially_relocatable",
                "function(): bool",
                "The `TriviallyRelocatable` query.",
            ),
            method("is_copyable", "function(): bool", "The `Copyable` query."),
            method(
                "is_thread_transferable",
                "function(): bool",
                "The `ThreadTransferable` query.",
            ),
            method(
                "is_thread_shareable",
                "function(): bool",
                "The `ThreadShareable` query.",
            ),
            method(
                "is_pointer_free",
                "function(): bool",
                "The `PointerFree` query.",
            ),
            method(
                "allocate",
                format!("function(count: usize): RawColumn<{}>", definition.name),
                "Allocates a typed column of `count` values.",
            ),
        ]);
    }
    if kind == DefKind::Enum {
        members.extend([
            method(
                "variant_count",
                "function(): u64",
                "The number of variants.",
            ),
            method(
                "variant_index_of",
                "function(index: usize): i64",
                "The discriminant of the variant at `index`.",
            ),
        ]);
        if let Some(repr) = data.check.tables.enum_repr.get(&def).copied() {
            members.push(method(
                "underlying",
                format!(
                    "function(value: {}): {}",
                    definition.name,
                    type_text(data, repr)
                ),
                "The representation of a fieldless `@repr` enum value.",
            ));
        }
    }
    if kind == DefKind::Distinct {
        let base = data
            .check
            .tables
            .distinct_base
            .get(&def)
            .copied()
            .map(|base| type_text(data, base))
            .unwrap_or_else(|| "the representation".to_string());
        members.push(method(
            "distinct",
            format!("function(value: {base}): {}", definition.name),
            "Constructs the strong type from its representation.",
        ));
        members.push(method(
            "underlying",
            format!("function(value: {}): {base}", definition.name),
            "Reads the representation of a strong-type value.",
        ));
    }
    if data.check.tables.reflect.contains(&def) {
        members.push(method(
            "reflection",
            "function(): Ptr<i64>",
            "The runtime `ReflectionData` descriptor (`@reflect`).",
        ));
    }
    members
}

pub(crate) fn type_member(data: &FrontendData, def: Option<DefId>, name: &str) -> Option<Member> {
    type_members(data, def)
        .into_iter()
        .find(|member| member.name == name)
}

// ---------------------------------------------------------------------------
// Prelude builtins
// ---------------------------------------------------------------------------

/// The standard-library module paths the editor offers in an `import`.
pub(crate) const STDLIB_MODULES: &[&str] = &[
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
    "core.cancellation",
    "core.numeric",
    "core.default",
    "core.parse",
    "core.metadata",
    "alloc.allocator",
    "alloc.scratch",
    "alloc.unique",
    "alloc.rc",
    "alloc.arc",
    "alloc.io",
    "alloc.encoding",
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
    "std.locale",
    "std.math",
    "std.rand",
    "std.log",
    "std.tracing",
    "std.metrics",
    "std.csv",
    "std.regex",
    "std.yaml",
    "std.toml",
    "std.sync",
    "std.parallel",
    "std.thread",
    "std.net",
    "std.http",
    "std.net.http",
    "std.net.http.tls",
    "std.net.tls",
    "std.dynlib",
];

pub(crate) struct BuiltinInfo {
    pub name: &'static str,
    pub signature: &'static str,
    pub documentation: &'static str,
}

pub(crate) const BUILTINS: &[BuiltinInfo] = &[
    BuiltinInfo {
        name: "print",
        signature: "function(value: unknown): void",
        documentation: "Prints a value without a trailing newline.",
    },
    BuiltinInfo {
        name: "println",
        signature: "function(value: unknown): void",
        documentation: "Prints a value followed by a newline.",
    },
    BuiltinInfo {
        name: "vec2",
        signature: "function(x: T, y: T): vec<T, 2>",
        documentation: "Constructs a two-lane vector.",
    },
    BuiltinInfo {
        name: "vec3",
        signature: "function(x: T, y: T, z: T): vec<T, 3>",
        documentation: "Constructs a three-lane vector.",
    },
    BuiltinInfo {
        name: "vec4",
        signature: "function(x: T, y: T, z: T, w: T): vec<T, 4>",
        documentation: "Constructs a four-lane vector.",
    },
    BuiltinInfo {
        name: "ivec2",
        signature: "function(x: i32, y: i32): vec<i32, 2>",
        documentation: "Constructs a two-lane signed-integer vector.",
    },
    BuiltinInfo {
        name: "ivec3",
        signature: "function(x: i32, y: i32, z: i32): vec<i32, 3>",
        documentation: "Constructs a three-lane signed-integer vector.",
    },
    BuiltinInfo {
        name: "ivec4",
        signature: "function(x: i32, y: i32, z: i32, w: i32): vec<i32, 4>",
        documentation: "Constructs a four-lane signed-integer vector.",
    },
    BuiltinInfo {
        name: "uvec2",
        signature: "function(x: u32, y: u32): vec<u32, 2>",
        documentation: "Constructs a two-lane unsigned-integer vector.",
    },
    BuiltinInfo {
        name: "uvec3",
        signature: "function(x: u32, y: u32, z: u32): vec<u32, 3>",
        documentation: "Constructs a three-lane unsigned-integer vector.",
    },
    BuiltinInfo {
        name: "uvec4",
        signature: "function(x: u32, y: u32, z: u32, w: u32): vec<u32, 4>",
        documentation: "Constructs a four-lane unsigned-integer vector.",
    },
    BuiltinInfo {
        name: "mat2",
        signature: "function(...): mat<T, 2, 2>",
        documentation: "Constructs a 2x2 matrix.",
    },
    BuiltinInfo {
        name: "mat3",
        signature: "function(...): mat<T, 3, 3>",
        documentation: "Constructs a 3x3 matrix.",
    },
    BuiltinInfo {
        name: "mat4",
        signature: "function(...): mat<T, 4, 4>",
        documentation: "Constructs a 4x4 matrix.",
    },
    BuiltinInfo {
        name: "dot",
        signature: "function(a: vec<T, N>, b: vec<T, N>): T",
        documentation: "The dot product of two vectors.",
    },
    BuiltinInfo {
        name: "cross",
        signature: "function(a: vec<T, 3>, b: vec<T, 3>): vec<T, 3>",
        documentation: "The cross product of two three-lane vectors.",
    },
    BuiltinInfo {
        name: "length",
        signature: "function(value: vec<T, N>): T",
        documentation: "The Euclidean length of a vector.",
    },
    BuiltinInfo {
        name: "length_squared",
        signature: "function(value: vec<T, N>): T",
        documentation: "The squared length of a vector.",
    },
    BuiltinInfo {
        name: "normalize",
        signature: "function(value: vec<T, N>): vec<T, N>",
        documentation: "The unit vector in the same direction.",
    },
    BuiltinInfo {
        name: "normalize_or_zero",
        signature: "function(value: vec<T, N>): vec<T, N>",
        documentation: "The unit direction, or zero for a zero or non-finite vector.",
    },
    BuiltinInfo {
        name: "transpose",
        signature: "function(value: mat<T, R, C>): mat<T, C, R>",
        documentation: "The transposed matrix.",
    },
    BuiltinInfo {
        name: "sqrt",
        signature: "function(value: T): T",
        documentation: "The square root.",
    },
    BuiltinInfo {
        name: "abs",
        signature: "function(value: T): T",
        documentation: "The absolute value.",
    },
    BuiltinInfo {
        name: "sin",
        signature: "function(value: T): T",
        documentation: "The sine.",
    },
    BuiltinInfo {
        name: "cos",
        signature: "function(value: T): T",
        documentation: "The cosine.",
    },
    BuiltinInfo {
        name: "tan",
        signature: "function(value: T): T",
        documentation: "The tangent.",
    },
    BuiltinInfo {
        name: "floor",
        signature: "function(value: T): T",
        documentation: "The largest integer not greater than the value.",
    },
    BuiltinInfo {
        name: "ceil",
        signature: "function(value: T): T",
        documentation: "The smallest integer not less than the value.",
    },
    BuiltinInfo {
        name: "round",
        signature: "function(value: T): T",
        documentation: "The nearest integer, halfway away from zero.",
    },
    BuiltinInfo {
        name: "trunc",
        signature: "function(value: T): T",
        documentation: "The integer part of the value.",
    },
    BuiltinInfo {
        name: "min",
        signature: "function(a: T, b: T): T",
        documentation: "The smaller of two values.",
    },
    BuiltinInfo {
        name: "max",
        signature: "function(a: T, b: T): T",
        documentation: "The larger of two values.",
    },
    BuiltinInfo {
        name: "clamp",
        signature: "function(value: T, low: T, high: T): T",
        documentation: "The value limited to the inclusive range. Each vector or SIMD bound can also be a scalar.",
    },
    BuiltinInfo {
        name: "simd",
        signature: "function(...): simd<T, N>",
        documentation: "Constructs an explicit SIMD vector.",
    },
    BuiltinInfo {
        name: "select",
        signature: "function(mask: mask<N>, a: simd<T, N>, b: simd<T, N>): simd<T, N>",
        documentation: "Selects lanes from `a` where the mask is set, else from `b`.",
    },
    BuiltinInfo {
        name: "any",
        signature: "function(mask: mask<N>): bool",
        documentation: "Whether any lane of the mask is set.",
    },
    BuiltinInfo {
        name: "all",
        signature: "function(mask: mask<N>): bool",
        documentation: "Whether every lane of the mask is set.",
    },
    BuiltinInfo {
        name: "reduce_add",
        signature: "function(value: simd<T, N>): T",
        documentation: "The sum of the lanes.",
    },
    BuiltinInfo {
        name: "reduce_min",
        signature: "function(value: simd<T, N>): T",
        documentation: "The smallest lane.",
    },
    BuiltinInfo {
        name: "reduce_max",
        signature: "function(value: simd<T, N>): T",
        documentation: "The largest lane.",
    },
    BuiltinInfo {
        name: "reduce_and",
        signature: "function(value: simd<T, N>): T",
        documentation: "The bitwise AND of the lanes.",
    },
    BuiltinInfo {
        name: "reduce_or",
        signature: "function(value: simd<T, N>): T",
        documentation: "The bitwise OR of the lanes.",
    },
    BuiltinInfo {
        name: "shuffle",
        signature: "function(a: simd<T, N>, b: simd<T, N>, indices: ...): simd<T, N>",
        documentation: "Shuffles lanes from two SIMD vectors.",
    },
    BuiltinInfo {
        name: "simd_load",
        signature: "function(values: Slice<T>, index: usize): simd<T, N>",
        documentation: "Loads a SIMD vector from consecutive elements.",
    },
    BuiltinInfo {
        name: "simd_store",
        signature: "function(values: Slice<T>, index: usize, value: simd<T, N>): void",
        documentation: "Stores a SIMD vector into consecutive elements.",
    },
    BuiltinInfo {
        name: "address_of",
        signature: "function(read value: T): usize",
        documentation: "The machine address of a place (requires `trusted`).",
    },
    BuiltinInfo {
        name: "place",
        signature: "function(pointer: Ptr<T>): write T",
        documentation: "Views the pointed-to storage as a place (requires `trusted`).",
    },
    BuiltinInfo {
        name: "compile_error",
        signature: "function(message: string): void",
        documentation: "Reports a compile-time error in a selected structural arm.",
    },
    BuiltinInfo {
        name: "size_of",
        signature: "function(): usize",
        documentation: "The size of a type in bytes.",
    },
    BuiltinInfo {
        name: "align_of",
        signature: "function(): usize",
        documentation: "The alignment of a type in bytes.",
    },
    BuiltinInfo {
        name: "try_cast",
        signature: "function(value: T): U?",
        documentation: "The value converted to `U`, or `none` when it does not fit.",
    },
    BuiltinInfo {
        name: "function_at",
        signature: "function(address: usize): F",
        documentation: "A public function value from an address (requires `trusted`).",
    },
    BuiltinInfo {
        name: "public_required",
        signature: "function(): string",
        documentation: "The canonical signature text a host requires of a public member.",
    },
    BuiltinInfo {
        name: "wrapping_cast",
        signature: "function(value: T): U",
        documentation: "A cast that wraps an out-of-range value.",
    },
    BuiltinInfo {
        name: "saturating_cast",
        signature: "function(value: T): U",
        documentation: "A cast that saturates an out-of-range value.",
    },
    BuiltinInfo {
        name: "round_cast",
        signature: "function(value: T): U",
        documentation: "A float-to-integer cast that rounds.",
    },
    BuiltinInfo {
        name: "widen",
        signature: "function(value: T): U",
        documentation: "The vector widened to a wider element type.",
    },
    BuiltinInfo {
        name: "narrow",
        signature: "function(value: T): U",
        documentation: "The vector narrowed to a narrower element type.",
    },
    BuiltinInfo {
        name: "saturating_add",
        signature: "function(a: T, b: T): T",
        documentation: "An addition that saturates at the type's bounds.",
    },
    BuiltinInfo {
        name: "saturating_sub",
        signature: "function(a: T, b: T): T",
        documentation: "A subtraction that saturates at the type's bounds.",
    },
    BuiltinInfo {
        name: "wrapping_add",
        signature: "function(a: T, b: T): T",
        documentation: "An addition that wraps on overflow.",
    },
    BuiltinInfo {
        name: "wrapping_mul",
        signature: "function(a: T, b: T): T",
        documentation: "A multiplication that wraps on overflow.",
    },
    BuiltinInfo {
        name: "gather",
        signature: "function(values: Slice<T>, indices: simd<I, N>): simd<T, N>",
        documentation: "Loads lanes from indexed elements.",
    },
    BuiltinInfo {
        name: "scatter",
        signature: "function(values: Slice<T>, indices: simd<I, N>, source: simd<T, N>): void",
        documentation: "Stores lanes into indexed elements.",
    },
    BuiltinInfo {
        name: "pack_access",
        signature: "function(value: T): T",
        documentation: "Accesses a type-pack element with the requested access.",
    },
    BuiltinInfo {
        name: "relocate",
        signature: "function(value: T): T",
        documentation: "Moves a value without running its destructor.",
    },
    BuiltinInfo {
        name: "from_raw_parts",
        signature: "function(pointer: Ptr<T>, len: usize): Slice<T>",
        documentation: "A view from a raw pointer and a length (requires `trusted`).",
    },
    BuiltinInfo {
        name: "pin",
        signature: "function(value: T): Pinned<T>",
        documentation: "Moves a value into stable-address storage.",
    },
    BuiltinInfo {
        name: "unpin",
        signature: "function(value: Pinned<T>): T",
        documentation: "Moves a pinned value back out (when the type permits it).",
    },
    BuiltinInfo {
        name: "none",
        signature: "T?",
        documentation: "The absent value of an optional.",
    },
];

pub(crate) fn builtin(name: &str) -> Option<&'static BuiltinInfo> {
    BUILTINS.iter().find(|builtin| builtin.name == name)
}

// ---------------------------------------------------------------------------
// Attributes
// ---------------------------------------------------------------------------

pub(crate) struct AttributeInfo {
    pub name: &'static str,
    pub arguments: &'static str,
    pub documentation: &'static str,
}

pub(crate) const ATTRIBUTES: &[AttributeInfo] = &[
    AttributeInfo {
        name:"experimental_opt",arguments:"(dynamic_loop, owner_return_slots)",
        documentation:"Requests named bounded experimental optimizations within this function. Proofs, profiles and scalar fallback remain mandatory.",
    },
    AttributeInfo {
        name:"group_attr",arguments:"(@attribute, ...)",
        documentation:"Expands a nonempty group into ordinary attributes in source order; groups may nest and the formatter prints the expanded attributes.",
    },
    AttributeInfo {
        name: "abi",
        arguments: "(\"family\", major = N)",
        documentation:
            "Declares the public ABI family and major version of an `extern(public)` function.",
    },
    AttributeInfo {
        name: "address_sensitive",
        arguments: "",
        documentation: "Retired: use `@fixed_after_pin`.",
    },
    AttributeInfo {
        name: "align",
        arguments: "(N)",
        documentation: "Sets the declaration's alignment to a power-of-two constant.",
    },
    AttributeInfo {
        name: "extraction_target",
        arguments: "",
        documentation: "Marks the variant a result extraction targets.",
    },
    AttributeInfo {
        name: "fast_math",
        arguments: "",
        documentation: "Allows fused and reassociated floating-point operations in the body.",
    },
    AttributeInfo {
        name: "fixed_address",
        arguments: "",
        documentation: "The value's address never changes; it cannot be moved or unpinned.",
    },
    AttributeInfo {
        name: "fixed_after_pin",
        arguments: "",
        documentation: "The value's address is fixed once pinned; `unpin` is forbidden.",
    },
    AttributeInfo {
        name: "global_allocator",
        arguments: "",
        documentation: "Marks the program's single global allocator.",
    },
    AttributeInfo {
        name: "must_handle",
        arguments: "",
        documentation: "Marks a variant that every `match` must handle explicitly.",
    },
    AttributeInfo {
        name: "non_movable",
        arguments: "",
        documentation: "Retired: use `@fixed_address`.",
    },
    AttributeInfo {
        name: "opaque",
        arguments: "",
        documentation: "Keeps a C declaration opaque (its fields are not projected).",
    },
    AttributeInfo {
        name: "reflect",
        arguments: "",
        documentation: "Emits runtime reflection data and enables the `reflection` queries.",
    },
    AttributeInfo {
        name: "repr",
        arguments: "(C | packed | column_major | row_major | public, ...)",
        documentation: "Selects the type's representation.",
    },
    AttributeInfo {
        name: "symbol",
        arguments: "(\"name\")",
        documentation: "Overrides the linker symbol of an `extern` declaration.",
    },
    AttributeInfo {
        name: "test",
        arguments: "",
        documentation: "Marks a function as a native test (test mode only).",
    },
    AttributeInfo {
        name: "thread_bound",
        arguments: "",
        documentation: "The type may be used only by its owning thread.",
    },
    AttributeInfo {
        name: "thread_follows",
        arguments: "",
        documentation: "The type follows its owner's thread affinity.",
    },
    AttributeInfo {
        name: "thread_safe",
        arguments: "",
        documentation: "The type is safe to share across threads.",
    },
    AttributeInfo {
        name: "trusted_access",
        arguments: "",
        documentation: "The method may be called only inside a `trusted` boundary.",
    },
    AttributeInfo {
        name: "type_guid",
        arguments: "(\"...\")",
        documentation: "Assigns a stable type GUID.",
    },
];

pub(crate) fn attribute(name: &str) -> Option<&'static AttributeInfo> {
    ATTRIBUTES.iter().find(|attribute| attribute.name == name)
}

// ---------------------------------------------------------------------------
// Receiver resolution
// ---------------------------------------------------------------------------

/// The type definition a receiver expression names: a `TypeRef` (`TypeSet<...>`)
/// or a plain `Path` that resolves to a type (`Counter`), preferring the
/// resolved definition so a local value that shadows the type wins.
pub(crate) fn type_receiver_def(
    data: &FrontendData,
    frontend: &crate::Frontend,
    src: span::SourceId,
    expr: &Expr,
) -> Option<DefId> {
    if let ExprKind::TypeRef(ty) = &expr.kind {
        if let Some(def) = data.resolution.def_of(ty.id) {
            return Some(def);
        }
        return type_ref_def(data, src, ty);
    }
    let ExprKind::Path(name) = &expr.kind else {
        return None;
    };
    let end = expr.span.hi.0.checked_sub(1)?;
    if let Some(def) = frontend.def_at(src, end) {
        let definition = data.defs.try_get(def)?;
        return is_type_kind(definition.kind).then_some(def);
    }
    find_type_def(data, src, name.as_ref())
}

fn is_type_kind(kind: DefKind) -> bool {
    matches!(
        kind,
        DefKind::Struct
            | DefKind::Class
            | DefKind::Interface
            | DefKind::Enum
            | DefKind::Distinct
            | DefKind::BuiltinType
    )
}

/// The type definition a `TypeRef` receiver names, preferring a declaration in
/// the same source and then a compiler builtin.
pub(crate) fn type_ref_def(
    data: &FrontendData,
    src: span::SourceId,
    ty: &TypeRef,
) -> Option<DefId> {
    let name = type_ref_name(ty)?;
    find_type_def(data, src, name)
}

fn find_type_def(data: &FrontendData, src: span::SourceId, name: &str) -> Option<DefId> {
    data.defs
        .iter()
        .filter(|def| def.name.as_ref() == name && is_type_kind(def.kind))
        .min_by_key(|def| u8::from(def.name_span.src != src))
        .map(|def| def.id)
}

fn type_ref_name(ty: &TypeRef) -> Option<&str> {
    match &ty.kind {
        TypeRefKind::Path { segments } => segments.last().map(|segment| segment.name.as_ref()),
        _ => None,
    }
}

/// The type of a value receiver's expression, looked up at its last byte.
pub(crate) fn receiver_type(
    frontend: &crate::Frontend,
    src: span::SourceId,
    expr: &Expr,
) -> Option<ty::TyId> {
    let end = expr.span.hi.0.checked_sub(1)?;
    frontend.type_at(src, end)
}
