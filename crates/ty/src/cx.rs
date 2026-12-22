use crate::kind::{FloatTy, FnSig, FunctionAbi, GenericArgs, IntTy, TyId, TyKind, UintTy};
use resolve::DefId;
use std::collections::{HashMap, HashSet};

/// Types and inference variables.
#[derive(Clone)]
pub struct TyCtx {
    /// Canonical identity for substitution of await-result projections.
    pub(crate) task_def: Option<DefId>,
    interned: HashMap<TyKind, TyId>,
    kinds: Vec<TyKind>,
    var_states: Vec<Option<TyId>>,
    /// Inference variables produced by integer literals (constrained to integers).
    int_vars: HashSet<u32>,
    /// Inference variables produced by float literals (constrained to floats).
    float_vars: HashSet<u32>,
    /// Inference variables standing for the type pack of a bare generic
    /// constructor call (`Query()`); defaulted to the empty pack when nothing
    /// else determines them.
    pack_vars: HashSet<u32>,

    /// The target's pointer width in bits (A54-10).
    pointer_bits: u32,
}

impl Default for TyCtx {
    fn default() -> Self {
        TyCtx::new()
    }
}

impl TyCtx {
    pub fn new() -> TyCtx {
        let mut cx = TyCtx {
            task_def: None,
            interned: HashMap::new(),
            kinds: Vec::new(),
            var_states: Vec::new(),
            int_vars: HashSet::new(),
            float_vars: HashSet::new(),
            pack_vars: HashSet::new(),
            pointer_bits: 64,
        };
        for kind in [
            TyKind::Bool,
            TyKind::Unit,
            TyKind::Char,
            TyKind::Str,
            TyKind::Int(IntTy::I8),
            TyKind::Int(IntTy::I16),
            TyKind::Int(IntTy::I32),
            TyKind::Int(IntTy::I64),
            TyKind::Int(IntTy::Isize),
            TyKind::Uint(UintTy::U8),
            TyKind::Uint(UintTy::U16),
            TyKind::Uint(UintTy::U32),
            TyKind::Uint(UintTy::U64),
            TyKind::Uint(UintTy::Usize),
            TyKind::Float(FloatTy::F32),
            TyKind::Float(FloatTy::F64),
            // CR-ty-13: the read-only accessors (`unknown_id`/`error_id`) look
            // these up, so they must be interned up front; otherwise the old
            // `unwrap_or(TyId(0))` silently answered `bool`.
            TyKind::Unknown,
            TyKind::Error,
        ] {
            cx.mk(kind);
        }
        cx
    }

    /// The interned id of a primitive. `TyCtx::new` interns the whole fixed set,
    /// so a missing entry is a compiler bug — never a silent `TyId(0)` (which is
    /// `bool`) (CR-ty-13).
    fn primitive(&self, kind: TyKind) -> TyId {
        self.lookup(&kind)
            .expect("every primitive type is interned by TyCtx::new")
    }

    /// The structural key a kind is interned under. Phase 54 rev 17 (54-B1)
    /// gives the owned `[T]` (`OwnedSlice`) and the view (`Slice`) distinct
    /// identities: a `TyId` is the identity every table is keyed by (generic
    /// instances, struct instances, the backends' C type names), so the two
    /// must never share one.
    fn canonical_kind(kind: TyKind) -> TyKind {
        kind
    }

    pub fn mk(&mut self, kind: TyKind) -> TyId {
        let kind = Self::canonical_kind(kind);
        if let Some(&id) = self.interned.get(&kind) {
            return id;
        }
        let id = TyId(self.kinds.len() as u32);
        self.kinds.push(kind.clone());
        self.interned.insert(kind, id);
        id
    }

    pub fn kind(&self, id: TyId) -> &TyKind {
        &self.kinds[id.0 as usize]
    }

    /// Looks up an already-interned type by structure.
    pub fn lookup(&self, kind: &TyKind) -> Option<TyId> {
        self.interned
            .get(&Self::canonical_kind(kind.clone()))
            .copied()
    }

    /// Number of interned types. A caller that needs "the types minted since
    /// index N" — the aggregate registry closure after MIR lowering, which
    /// creates the substituted types a monomorphized body mentions — uses this
    /// with [`TyCtx::type_at`].
    pub fn type_count(&self) -> usize {
        self.kinds.len()
    }

    /// True when the first `len` interned kinds are identical in both contexts.
    /// The per-module type reuse (Phase 56 rev 70) requires the declaration
    /// phase to mint exactly the same prefix, so a cached body's `TyId`s stay
    /// valid.
    pub fn prefix_matches(&self, other: &TyCtx, len: usize) -> bool {
        self.task_def == other.task_def
            && len <= self.kinds.len()
            && len <= other.kinds.len()
            && self.kinds[..len] == other.kinds[..len]
    }

    /// Appends the type universe of `other` after `len`, preserving every
    /// cached `TyId`. The caller must have verified `self.type_count() == len`
    /// and [`TyCtx::prefix_matches`]: the suffix is then appended in its old
    /// order, so an id minted by the earlier check keeps its meaning. The
    /// inference-variable bookkeeping is carried over too, so a fresh variable
    /// never reuses a cached variable number.
    pub fn absorb_after(&mut self, other: &TyCtx, len: usize) -> bool {
        if self.kinds.len() != len || !self.prefix_matches(other, len) {
            return false;
        }
        for kind in &other.kinds[len..] {
            self.mk(kind.clone());
        }
        if self.var_states.len() < other.var_states.len() {
            self.var_states.resize(other.var_states.len(), None);
        }
        for (index, state) in other.var_states.iter().enumerate() {
            if self.var_states[index].is_none() {
                self.var_states[index] = *state;
            }
        }
        self.int_vars.extend(other.int_vars.iter().copied());
        self.float_vars.extend(other.float_vars.iter().copied());
        self.pack_vars.extend(other.pack_vars.iter().copied());
        true
    }

    /// The interned type at `index` (`index < type_count()`).
    pub fn type_at(&self, index: usize) -> TyId {
        TyId(index as u32)
    }

    pub fn bool_id(&self) -> TyId {
        self.primitive(TyKind::Bool)
    }

    pub fn i32_id(&self) -> TyId {
        self.primitive(TyKind::Int(IntTy::I32))
    }

    pub fn u32_id(&self) -> TyId {
        self.primitive(TyKind::Uint(UintTy::U32))
    }

    pub fn i64_id(&self) -> TyId {
        self.primitive(TyKind::Int(IntTy::I64))
    }

    /// `usize` is this implementation's `u64` (Phase 40 §3 / Phase 50 §5.1).
    /// Frozen Phase 40 §4 types every address (`address()`, `from_address`,
    /// `address_of`) and every address/count parameter (`from_raw_parts`'s len,
    /// `raw_copy`/`raw_move`, the typed range helpers) as `usize`; only
    /// `raw_offset` is signed.
    pub fn usize_id(&self) -> TyId {
        self.primitive(TyKind::Uint(UintTy::Usize))
    }

    /// The target's pointer width in bits (32 or 64). `usize`/`isize` lay out at
    /// this width (A54-10); it is set once per compilation from
    /// `--target-triple`, and defaults to the 64-bit answer the rest of the
    /// compiler (and the runtime ABI) assumes.
    pub fn pointer_bits(&self) -> u32 {
        self.pointer_bits
    }

    /// Records the target's pointer width. Called by `check_configured` before
    /// any checking, so layout and constant-range questions see the target.
    pub fn set_pointer_bits(&mut self, bits: u32) {
        self.pointer_bits = bits;
    }

    /// The byte size of `usize`/`isize` for this target.
    pub fn pointer_bytes(&self) -> u32 {
        self.pointer_bits / 8
    }

    pub fn f32_id(&self) -> TyId {
        self.primitive(TyKind::Float(FloatTy::F32))
    }

    pub fn f64_id(&self) -> TyId {
        self.primitive(TyKind::Float(FloatTy::F64))
    }

    pub fn unit_id(&self) -> TyId {
        self.primitive(TyKind::Unit)
    }

    pub fn str_id(&self) -> TyId {
        self.primitive(TyKind::Str)
    }

    pub fn unknown_id(&self) -> TyId {
        self.primitive(TyKind::Unknown)
    }

    pub fn error_id(&self) -> TyId {
        self.primitive(TyKind::Error)
    }

    /// True when `var` is an unresolved integer inference variable.
    pub fn is_int_var(&self, var: u32) -> bool {
        self.int_vars.contains(&var)
    }

    /// True when `var` is an unresolved float inference variable.
    pub fn is_float_var(&self, var: u32) -> bool {
        self.float_vars.contains(&var)
    }

    pub fn error(&mut self) -> TyId {
        self.mk(TyKind::Error)
    }

    pub fn bool(&mut self) -> TyId {
        self.mk(TyKind::Bool)
    }

    pub fn unit(&mut self) -> TyId {
        self.mk(TyKind::Unit)
    }

    pub fn str(&mut self) -> TyId {
        self.mk(TyKind::Str)
    }

    pub fn unknown(&mut self) -> TyId {
        self.mk(TyKind::Unknown)
    }

    pub fn fresh(&mut self) -> TyId {
        let var = self.var_states.len() as u32;
        self.var_states.push(None);
        self.mk(TyKind::Infer(var))
    }

    /// A fresh variable constrained to integer types; defaults to `i32`.
    pub fn fresh_int(&mut self) -> TyId {
        let ty = self.fresh();
        if let TyKind::Infer(var) = self.kind(ty).clone() {
            self.int_vars.insert(var);
        }
        ty
    }

    /// A fresh variable constrained to float types; defaults to `f64`.
    pub fn fresh_float(&mut self) -> TyId {
        let ty = self.fresh();
        if let TyKind::Infer(var) = self.kind(ty).clone() {
            self.float_vars.insert(var);
        }
        ty
    }

    /// A fresh variable standing for a type pack; defaults to the empty pack
    /// (`Tuple([])`) if no expectation or argument determines it. An explicit
    /// type from context always wins because defaulting runs last.
    pub fn fresh_pack(&mut self) -> TyId {
        let ty = self.fresh();
        if let TyKind::Infer(var) = self.kind(ty).clone() {
            self.pack_vars.insert(var);
        }
        ty
    }

    fn bind_var(&mut self, v: u32, other: TyId) -> bool {
        let other = self.resolve(other);
        if let TyKind::Infer(w) = self.kind(other).clone() {
            if w == v {
                return true;
            }
            let v_int = self.int_vars.contains(&v);
            let w_int = self.int_vars.contains(&w);
            let v_float = self.float_vars.contains(&v);
            let w_float = self.float_vars.contains(&w);
            if (v_int && w_float) || (v_float && w_int) {
                return false;
            }
            if v_int {
                self.int_vars.insert(w);
            }
            if v_float {
                self.float_vars.insert(w);
            }
            self.var_states[v as usize] = Some(other);
            return true;
        }
        let kind = self.kind(other).clone();
        // Top/bottom types are satisfied by any type; do not bind the variable
        // to them, or we would lose numeric/structural information.
        if matches!(kind, TyKind::Unknown | TyKind::Never | TyKind::Error) {
            return true;
        }
        if self.int_vars.contains(&v) && !matches!(kind, TyKind::Int(_) | TyKind::Uint(_)) {
            return false;
        }
        if self.float_vars.contains(&v) && !matches!(kind, TyKind::Float(_)) {
            return false;
        }
        self.var_states[v as usize] = Some(other);
        true
    }

    /// Defaults still-free pack variables to the empty pack (`Tuple([])`), the
    /// same canonical form `lower_type_args` gives an empty argument list.
    pub fn default_packs(&mut self) {
        let packs: Vec<u32> = self.pack_vars.iter().copied().collect();
        let empty = self.mk(TyKind::Tuple(Vec::new()));
        for var in packs {
            // A pack variable may have been unified *into* another variable (a
            // generic parameter's), so default the root of its chain, not the
            // variable itself.
            let ty = self.mk(TyKind::Infer(var));
            let root = self.resolve(ty);
            if let TyKind::Infer(root_var) = self.kind(root).clone() {
                if self.var_states[root_var as usize].is_none() {
                    self.var_states[root_var as usize] = Some(empty);
                }
            }
        }
    }

    /// Defaults still-free literal variables (`i32` / `f64`).
    pub fn default_numeric(&mut self) {
        let int_vars: Vec<u32> = self.int_vars.iter().copied().collect();
        let i32_ty = self.mk(TyKind::Int(IntTy::I32));
        for var in int_vars {
            if self.var_states[var as usize].is_none() {
                self.var_states[var as usize] = Some(i32_ty);
            }
        }
        let float_vars: Vec<u32> = self.float_vars.iter().copied().collect();
        let f64_ty = self.mk(TyKind::Float(FloatTy::F64));
        for var in float_vars {
            if self.var_states[var as usize].is_none() {
                self.var_states[var as usize] = Some(f64_ty);
            }
        }
    }

    /// How many types are interned. Every id in `0..interned_count()` is a type this
    /// context knows; the copy/drop law test walks all of them.
    pub fn interned_count(&self) -> usize {
        self.kinds.len()
    }

    /// Follows resolved inference variables.
    pub fn resolve(&self, ty: TyId) -> TyId {
        self.resolve_inner(ty, 0)
    }

    fn resolve_inner(&self, ty: TyId, depth: usize) -> TyId {
        let mut current = ty;
        let mut guard = 0;
        loop {
            if guard > 10_000 {
                return current;
            }
            guard += 1;
            match self.kind(current) {
                TyKind::Awaited(inner) if depth < 128 => {
                    let inner = self.resolve_inner(*inner, depth + 1);
                    match self.kind(inner) {
                        TyKind::Struct(def, args) if Some(*def) == self.task_def => {
                            let Some(output) = args.types().first() else {
                                return current;
                            };
                            current = match self.kind(*output) {
                                TyKind::QualifiedOutput(value, _) => *value,
                                _ => *output,
                            };
                        }
                        TyKind::Param(_) | TyKind::Infer(_) | TyKind::Awaited(_) => return current,
                        _ => current = inner,
                    }
                }
                TyKind::Infer(var) => match self.var_states[*var as usize] {
                    Some(next) if next != current => {
                        current = next;
                    }
                    _ => return current,
                },
                _ => return current,
            }
        }
    }

    /// Whether a value of type `src` widens into `target` by being wrapped in an
    /// optional: `T` into `T?`, and `T?` into `T??` when `src` is exactly the inner
    /// type of a double-optional target. This is the one rule every coercion site
    /// uses (MIR `coerce` for `let`, assignment, `return`, fields and elements; HIR
    /// argument wrapping for calls), so the sites cannot disagree.
    pub fn wraps_into_optional(&self, src: TyId, target: TyId) -> bool {
        let target = self.resolve(target);
        let TyKind::Optional(inner) = self.kind(target) else {
            return false;
        };
        let inner = self.resolve(*inner);
        let src = self.resolve(src);
        let src_is_optional = matches!(self.kind(src), TyKind::Optional(_));
        !src_is_optional || (src != target && src == inner)
    }

    /// Unifies two types, binding inference variables as needed.
    /// `isize` interoperates with the fixed-width signed integers.
    ///
    /// v1 has no implicit width conversion (Phase 03 §5.3), and the standard
    /// library spells pointer-sized quantities both ways (`Hasher::state` is
    /// `usize`, the value hashed as `u64`), so `isize`/`usize` accept the
    /// fixed-width counterpart they share a machine word with on the target -
    /// and, so that one source tree checks for every target, the 64-bit one
    /// too. A54-10 keeps *layout*, constant ranges and codegen target-aware;
    /// the value-width conflation is the recorded v1 semantics.
    fn same_int_width(&self, a: IntTy, b: IntTy) -> bool {
        let narrow = self.pointer_bits == 32;
        matches!(
            (a, b),
            (IntTy::Isize, IntTy::I64) | (IntTy::I64, IntTy::Isize)
        ) || (narrow
            && matches!(
                (a, b),
                (IntTy::Isize, IntTy::I32) | (IntTy::I32, IntTy::Isize)
            ))
    }

    /// `usize` interoperates with the fixed-width unsigned integers (see
    /// [`TyCtx::same_int_width`]).
    fn same_uint_width(&self, a: UintTy, b: UintTy) -> bool {
        let narrow = self.pointer_bits == 32;
        matches!(
            (a, b),
            (UintTy::Usize, UintTy::U64) | (UintTy::U64, UintTy::Usize)
        ) || (narrow
            && matches!(
                (a, b),
                (UintTy::Usize, UintTy::U32) | (UintTy::U32, UintTy::Usize)
            ))
    }

    pub fn unify(&mut self, a: TyId, b: TyId) -> bool {
        let a = self.resolve(a);
        let b = self.resolve(b);
        if a == b {
            return true;
        }
        let ka = self.kind(a).clone();
        let kb = self.kind(b).clone();
        match (ka, kb) {
            (TyKind::Infer(v), _) => self.bind_var(v, b),
            (_, TyKind::Infer(v)) => self.bind_var(v, a),
            (TyKind::Unknown, _) | (_, TyKind::Unknown) => true,
            (TyKind::Never, _) | (_, TyKind::Never) => true,
            (TyKind::Error, _) | (_, TyKind::Error) => true,
            (TyKind::Bool, TyKind::Bool) => true,
            // `usize`/`isize` interoperate with the fixed-width integer of the
            // same machine width (A54-10): on a 64-bit target that is `u64`/`i64`
            // (the v1 semantics, so `len()` still feeds a `usize`), on a 32-bit
            // target `u32`/`i32`. Widths that differ are not interchangeable.
            (TyKind::Int(x), TyKind::Int(y)) => x == y || self.same_int_width(x, y),
            (TyKind::Uint(x), TyKind::Uint(y)) => x == y || self.same_uint_width(x, y),
            (TyKind::Float(x), TyKind::Float(y)) => x == y,
            (TyKind::Char, TyKind::Char) => true,
            (TyKind::Str, TyKind::Str) => true,
            (TyKind::Unit, TyKind::Unit) => true,
            (TyKind::Struct(d1, s1), TyKind::Struct(d2, s2)) => {
                d1 == d2 && s1.consts == s2.consts && self.unify_all(s1.types(), s2.types())
            }
            (TyKind::Class(d1, s1), TyKind::Class(d2, s2)) => {
                d1 == d2 && s1.consts == s2.consts && self.unify_all(s1.types(), s2.types())
            }
            (TyKind::Enum(d1, s1), TyKind::Enum(d2, s2)) => {
                d1 == d2 && s1.consts == s2.consts && self.unify_all(s1.types(), s2.types())
            }
            (TyKind::Tuple(x), TyKind::Tuple(y)) => self.unify_all(&x, &y),
            (TyKind::Array(x, n1), TyKind::Array(y, n2)) => {
                // §5.2: "unify fields pairwise" — an array's length is one of its
                // fields. Two **concrete** lengths must agree (`[i32; 3]` is not
                // `[i32; 4]`); a still-symbolic length (`N`, `SizeOf(..)`) stays
                // compatible, so a const-generic array still infers.
                let lengths_agree = match (
                    crate::const_generic::as_usize(&n1),
                    crate::const_generic::as_usize(&n2),
                ) {
                    (Some(a), Some(b)) => a == b,
                    _ => true,
                };
                lengths_agree && self.unify(x, y)
            }
            // The owned `[T]` converts to the view at the coercion sites (Phase 50 rev 81); until the
            // view is split off, both are one element-wise shape.
            (TyKind::Slice(x), TyKind::Slice(y)) => self.unify(x, y),
            (TyKind::OwnedSlice(x), TyKind::OwnedSlice(y)) => self.unify(x, y),
            (TyKind::Vector(x, n1), TyKind::Vector(y, n2)) => n1 == n2 && self.unify(x, y),
            (TyKind::Matrix(x, r1, c1), TyKind::Matrix(y, r2, c2)) => {
                r1 == r2 && c1 == c2 && self.unify(x, y)
            }
            (TyKind::Simd(x, n1), TyKind::Simd(y, n2)) => n1 == n2 && self.unify(x, y),
            (TyKind::Mask(n1), TyKind::Mask(n2)) => n1 == n2,
            (TyKind::Optional(x), TyKind::Optional(y)) => self.unify(x, y),
            (TyKind::Result(a1, b1), TyKind::Result(a2, b2)) => {
                self.unify(a1, a2) && self.unify(b1, b2)
            }
            (TyKind::Range(x, i1), TyKind::Range(y, i2)) => i1 == i2 && self.unify(x, y),
            (TyKind::RangeFrom(x), TyKind::RangeFrom(y)) => self.unify(x, y),
            (TyKind::RangeTo(x, i1), TyKind::RangeTo(y, i2)) => i1 == i2 && self.unify(x, y),
            (TyKind::RangeFull, TyKind::RangeFull) => true,
            // Await is non-injective: equal outputs cannot infer equal inputs.
            (TyKind::QualifiedOutput(x, a), TyKind::QualifiedOutput(y, b)) => {
                a == b && self.unify(x, y)
            }
            (TyKind::Awaited(x), TyKind::Awaited(y)) => self.resolve(x) == self.resolve(y),
            (TyKind::Param(x), TyKind::Param(y)) => x == y,
            (TyKind::Ptr(x), TyKind::Ptr(y)) => self.unify(x, y),
            (TyKind::NonNull(x), TyKind::NonNull(y)) => self.unify(x, y),
            (TyKind::Pinned(x), TyKind::Pinned(y)) => self.unify(x, y),
            (TyKind::AlignedPtr(x, n1), TyKind::AlignedPtr(y, n2)) => n1 == n2 && self.unify(x, y),
            (TyKind::TypeSet(x), TyKind::TypeSet(y)) => {
                x.len() == y.len() && self.unify_all(&x, &y)
            }
            (TyKind::RawColumn(x), TyKind::RawColumn(y)) => self.unify(x, y),
            (TyKind::PackElement(x, a), TyKind::PackElement(y, b)) => a == b && self.unify(x, y),
            (
                TyKind::PackTuple {
                    fixed: f1,
                    pack: p1,
                },
                TyKind::PackTuple {
                    fixed: f2,
                    pack: p2,
                },
            ) => {
                self.unify_all(&f1, &f2)
                    && match (p1, p2) {
                        (None, None) => true,
                        (Some(a), Some(b)) => self.unify(a, b),
                        _ => false,
                    }
            }
            (TyKind::Func(s1), TyKind::Func(s2)) => {
                s1.abi == s2.abi
                    && s1.param_access == s2.param_access
                    && s1.params.len() == s2.params.len()
                    && self.unify_all(&s1.params, &s2.params)
                    && self.unify(s1.ret, s2.ret)
            }
            _ => false,
        }
    }

    fn unify_all(&mut self, a: &[TyId], b: &[TyId]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| self.unify(*x, *y))
    }

    pub fn display(&self, ty: TyId) -> String {
        let ty = self.resolve(ty);
        match self.kind(ty) {
            TyKind::Bool => "bool".into(),
            TyKind::Int(i) => match i {
                IntTy::I8 => "i8",
                IntTy::I16 => "i16",
                IntTy::I32 => "i32",
                IntTy::I64 => "i64",
                IntTy::Isize => "isize",
            }
            .into(),
            TyKind::Uint(u) => match u {
                UintTy::U8 => "u8",
                UintTy::U16 => "u16",
                UintTy::U32 => "u32",
                UintTy::U64 => "u64",
                UintTy::Usize => "usize",
            }
            .into(),
            TyKind::Float(f) => match f {
                FloatTy::F32 => "f32",
                FloatTy::F64 => "f64",
            }
            .into(),
            TyKind::Char => "char".into(),
            TyKind::Str => "string".into(),
            TyKind::Unit => "void".into(),
            TyKind::Never => "never".into(),
            TyKind::Unknown => crate::UNKNOWN_TYPE_TEXT.into(),
            TyKind::Infer(_) => "_".into(),
            TyKind::Error => "<error>".into(),
            TyKind::Optional(inner) => format!("{}?", self.display(*inner)),
            TyKind::Slice(inner) => format!("Slice<{}>", self.display(*inner)),
            TyKind::OwnedSlice(inner) => format!("[{}]", self.display(*inner)),
            TyKind::Array(inner, n) => format!("[{}; {}]", self.display(*inner), n),
            TyKind::Vector(inner, n) => format!("vec<{}, {}>", self.display(*inner), n),
            TyKind::Matrix(inner, r, c) => {
                format!("mat<{}, {}, {}>", self.display(*inner), r, c)
            }
            TyKind::Simd(inner, n) => format!("simd<{}, {}>", self.display(*inner), n),
            TyKind::Mask(n) => format!("mask<{n}>"),
            TyKind::PackElement(inner, code) => {
                let prefix = match code {
                    1 => "read ",
                    2 => "write ",
                    3 => "move ",
                    _ => "",
                };
                format!("{prefix}{}", self.display(*inner))
            }
            TyKind::Tuple(elems) => {
                let parts: Vec<_> = elems.iter().map(|t| self.display(*t)).collect();
                format!("({})", parts.join(", "))
            }
            TyKind::PackTuple { fixed, pack } => {
                let mut parts: Vec<String> = fixed.iter().map(|t| self.display(*t)).collect();
                if let Some(pack) = pack {
                    parts.push(format!("{}...", self.display(*pack)));
                }
                format!("({})", parts.join(", "))
            }
            TyKind::Range(inner, inclusive) => {
                format!("Range<{}>", self.display(*inner)) + if *inclusive { "=" } else { "" }
            }
            // Phase 50 §3.3: the bound descriptors are distinct types, so a
            // diagnostic can name the form a value actually has.
            TyKind::RangeTo(inner, inclusive) => {
                format!("RangeTo<{}>", self.display(*inner)) + if *inclusive { "=" } else { "" }
            }
            TyKind::RangeFull => "RangeFull".into(),
            TyKind::RangeFrom(inner) => format!("RangeFrom<{}>", self.display(*inner)),
            TyKind::Struct(_, _) => "struct".into(),
            TyKind::Class(_, _) => "class".into(),
            TyKind::Interface(_, _) => "interface".into(),
            TyKind::Distinct(_) => "distinct".into(),
            TyKind::Ptr(inner) => format!("Ptr<{}>", self.display(*inner)),
            TyKind::NonNull(inner) => format!("NonNull<{}>", self.display(*inner)),
            TyKind::AlignedPtr(inner, n) => {
                format!("AlignedPtr<{}, {}>", self.display(*inner), n)
            }
            TyKind::Pinned(inner) => format!("Pinned<{}>", self.display(*inner)),
            TyKind::TypeSet(elems) => {
                let names: Vec<String> = elems.iter().map(|e| self.display(*e)).collect();
                format!("TypeSet<{}>", names.join(", "))
            }
            TyKind::RawColumn(inner) => format!("RawColumn<{}>", self.display(*inner)),
            TyKind::Enum(_, _) => "enum".into(),
            TyKind::QualifiedOutput(inner, access) => format!(
                "{} {}",
                match access {
                    ast::Access::Read => "read",
                    ast::Access::Write => "write",
                    ast::Access::Move => "move",
                },
                self.display(*inner)
            ),
            TyKind::Awaited(inner) => format!("awaited<{}>", self.display(*inner)),
            TyKind::Param(_) => "T".into(),
            TyKind::Func(sig) => {
                let prefix = match sig.abi {
                    FunctionAbi::Internal => "function",
                    FunctionAbi::C => "extern(C) function",
                    FunctionAbi::Native => "extern(native) function",
                    FunctionAbi::Public => "extern(public) function",
                };
                // The parameter list is what makes a function-type mismatch
                // legible: without it a `function(write T) -> R` argument against
                // a `function(read T) -> R` parameter prints as `function` against
                // `function`. A `read` parameter is the unmarked default, so only
                // the qualifiers that carry information are printed (Phase 47 §19).
                let params: Vec<String> = sig
                    .params
                    .iter()
                    .enumerate()
                    .map(|(i, param)| {
                        let qualifier = match sig.param_access.get(i) {
                            Some(ast::Access::Write) => "write ",
                            Some(ast::Access::Move) => "move ",
                            _ => "",
                        };
                        format!("{qualifier}{}", self.display(*param))
                    })
                    .collect();
                format!(
                    "{prefix}({}) -> {}",
                    params.join(", "),
                    self.display(sig.ret)
                )
            }
            TyKind::Result(ok, err) => {
                format!("Result<{}, {}>", self.display(*ok), self.display(*err))
            }
        }
    }
}

/// Rewrites a type, replacing generic parameters (`TyKind::Param`) using `map`,
/// interning the result in `cx`.
pub fn substitute_type(cx: &mut TyCtx, ty: TyId, map: &HashMap<DefId, TyId>) -> TyId {
    rewrite_type(cx, ty, map, &HashMap::new(), true)
}

/// Like [`substitute_type`], but also substitutes **const parameters**: a const
/// term `Param(p)` is replaced from `const_map` (keyed by the param's `DefId.0`).
/// This is the phase-54 symbolic-const substitution (layer 4) — a field or
/// argument type that names a const parameter (`[T; N]`, `Buf<N>`) becomes
/// concrete at monomorphization.
pub fn substitute_type_consts(
    cx: &mut TyCtx,
    ty: TyId,
    map: &HashMap<DefId, TyId>,
    const_map: &HashMap<u32, crate::const_generic::ConstTerm>,
) -> TyId {
    rewrite_type(cx, ty, map, const_map, true)
}

/// Phase 54 §2.3 item 1 / 1b: materializes the layout-dependent const terms a
/// type carries (an `Array` length and a `GenericArgs` const), recursing through
/// the type's structure. Called after substitution, where the layout context and
/// the ability to re-intern exist.
pub fn materialize_type_consts(
    cx: &mut TyCtx,
    tables: &crate::tables::TypeTables,
    ty: TyId,
) -> TyId {
    let ty = cx.resolve(ty);
    let kind = cx.kind(ty).clone();
    match kind {
        TyKind::QualifiedOutput(inner, access) => {
            let inner = materialize_type_consts(cx, tables, inner);
            cx.mk(TyKind::QualifiedOutput(inner, access))
        }
        TyKind::Awaited(inner) => {
            let inner = materialize_type_consts(cx, tables, inner);
            crate::await_output(cx, tables, inner)
        }
        TyKind::Array(e, len) => {
            let e = materialize_type_consts(cx, tables, e);
            let len = crate::const_generic::materialize_const_term(cx, tables, &len);
            cx.mk(TyKind::Array(e, len))
        }
        TyKind::Slice(e) => {
            let e = materialize_type_consts(cx, tables, e);
            cx.mk(TyKind::Slice(e))
        }
        TyKind::OwnedSlice(e) => {
            let e = materialize_type_consts(cx, tables, e);
            cx.mk(TyKind::OwnedSlice(e))
        }
        TyKind::Optional(e) => {
            let e = materialize_type_consts(cx, tables, e);
            cx.mk(TyKind::Optional(e))
        }
        TyKind::Ptr(e) => {
            let e = materialize_type_consts(cx, tables, e);
            cx.mk(TyKind::Ptr(e))
        }
        TyKind::NonNull(e) => {
            let e = materialize_type_consts(cx, tables, e);
            cx.mk(TyKind::NonNull(e))
        }
        TyKind::Pinned(e) => {
            let e = materialize_type_consts(cx, tables, e);
            cx.mk(TyKind::Pinned(e))
        }
        TyKind::AlignedPtr(e, n) => {
            let e = materialize_type_consts(cx, tables, e);
            cx.mk(TyKind::AlignedPtr(e, n))
        }
        TyKind::RawColumn(e) => {
            let e = materialize_type_consts(cx, tables, e);
            cx.mk(TyKind::RawColumn(e))
        }
        TyKind::Vector(e, n) => {
            let e = materialize_type_consts(cx, tables, e);
            cx.mk(TyKind::Vector(e, n))
        }
        TyKind::Simd(e, n) => {
            let e = materialize_type_consts(cx, tables, e);
            cx.mk(TyKind::Simd(e, n))
        }
        TyKind::Matrix(e, r, c) => {
            let e = materialize_type_consts(cx, tables, e);
            cx.mk(TyKind::Matrix(e, r, c))
        }
        TyKind::Range(e, i) => {
            let e = materialize_type_consts(cx, tables, e);
            cx.mk(TyKind::Range(e, i))
        }
        TyKind::RangeTo(e, i) => {
            let e = materialize_type_consts(cx, tables, e);
            cx.mk(TyKind::RangeTo(e, i))
        }
        TyKind::RangeFrom(e) => {
            let e = materialize_type_consts(cx, tables, e);
            cx.mk(TyKind::RangeFrom(e))
        }
        TyKind::Result(a, b) => {
            let a = materialize_type_consts(cx, tables, a);
            let b = materialize_type_consts(cx, tables, b);
            cx.mk(TyKind::Result(a, b))
        }
        TyKind::Tuple(es) => {
            let es: Vec<TyId> = es
                .iter()
                .map(|t| materialize_type_consts(cx, tables, *t))
                .collect();
            cx.mk(TyKind::Tuple(es))
        }
        TyKind::Struct(def, args) => {
            let args = materialize_args(cx, tables, &args);
            cx.mk(TyKind::Struct(def, args))
        }
        TyKind::Enum(def, args) => {
            let args = materialize_args(cx, tables, &args);
            cx.mk(TyKind::Enum(def, args))
        }
        TyKind::Class(def, args) => {
            let args = materialize_args(cx, tables, &args);
            cx.mk(TyKind::Class(def, args))
        }
        TyKind::Interface(def, args) => {
            let args = materialize_args(cx, tables, &args);
            cx.mk(TyKind::Interface(def, args))
        }
        other => cx.mk(other),
    }
}

fn materialize_args(
    cx: &mut TyCtx,
    tables: &crate::tables::TypeTables,
    args: &GenericArgs,
) -> GenericArgs {
    let types: Vec<TyId> = args
        .types()
        .iter()
        .map(|t| materialize_type_consts(cx, tables, *t))
        .collect();
    let consts = crate::const_generic::ConstSubsts::new(
        args.consts
            .iter()
            .map(|t| crate::const_generic::materialize_const_term(cx, tables, t))
            .collect(),
    );
    GenericArgs { types, consts }
}

/// Substitutes const parameters in a term using `map`/`const_map`, rewriting a
/// `SizeOf`/`AlignOf` operand's inner type too — the public wrapper the MIR
/// per-node `call_name` uses to const-substitute a call's arguments.
pub fn substitute_const_term(
    cx: &mut TyCtx,
    term: &crate::const_generic::ConstTerm,
    map: &HashMap<DefId, TyId>,
    const_map: &HashMap<u32, crate::const_generic::ConstTerm>,
) -> crate::const_generic::ConstTerm {
    rewrite_const_term(cx, term, map, const_map, true)
}

/// Substitutes a const parameter in a term, re-normalizing (§2.3 item 4), and
/// rewrites a `SizeOf`/`AlignOf` operand's inner type with the type `map`, so a
/// substitution can expose a concrete size (Phase 54 §2.3 item 1 / 1b).
fn rewrite_const_term(
    cx: &mut TyCtx,
    term: &crate::const_generic::ConstTerm,
    map: &HashMap<DefId, TyId>,
    const_map: &HashMap<u32, crate::const_generic::ConstTerm>,
    flatten_packs: bool,
) -> crate::const_generic::ConstTerm {
    use crate::const_generic::{normalize, ConstTerm};
    match term {
        ConstTerm::Value(v) => ConstTerm::Value(*v),
        ConstTerm::Param(p) => const_map.get(p).cloned().unwrap_or(ConstTerm::Param(*p)),
        ConstTerm::SizeOf(ty) => {
            ConstTerm::SizeOf(rewrite_type(cx, *ty, map, const_map, flatten_packs))
        }
        ConstTerm::AlignOf(ty) => {
            ConstTerm::AlignOf(rewrite_type(cx, *ty, map, const_map, flatten_packs))
        }
        ConstTerm::Add(a, b) => normalize(&ConstTerm::Add(
            Box::new(rewrite_const_term(cx, a, map, const_map, flatten_packs)),
            Box::new(rewrite_const_term(cx, b, map, const_map, flatten_packs)),
        )),
        ConstTerm::Mul(a, b) => normalize(&ConstTerm::Mul(
            Box::new(rewrite_const_term(cx, a, map, const_map, flatten_packs)),
            Box::new(rewrite_const_term(cx, b, map, const_map, flatten_packs)),
        )),
    }
}

/// Returns the canonical structural identity of an already-substituted `ty`,
/// replacing every reachable inference variable with its current binding and
/// re-interning the result (Phase 22 rev 2, G05).
///
/// Unlike [`substitute_type`], canonicalization leaves `TyKind::Param` and the
/// shape of `TyKind::PackTuple` untouched: it normalizes inference, not
/// substitution. Applied once inference is complete, it gives two paths to the
/// same concrete type — for example one built while a nested generic argument
/// was still an inference variable — a single `TyId`, so the instance registry
/// and both backends agree on one name, layout, and trace/drop glue per
/// concrete substitution.
pub fn canonicalize_type(cx: &mut TyCtx, ty: TyId) -> TyId {
    rewrite_type(cx, ty, &HashMap::new(), &HashMap::new(), false)
}

/// Shared rewrite behind [`substitute_type`] and [`canonicalize_type`].
/// `flatten_packs` splices a `PackTuple`'s expansion into a `Tuple`
/// (substitution); otherwise the pack shape is preserved (canonicalization).
fn rewrite_type(
    cx: &mut TyCtx,
    ty: TyId,
    map: &HashMap<DefId, TyId>,
    const_map: &HashMap<u32, crate::const_generic::ConstTerm>,
    flatten_packs: bool,
) -> TyId {
    let ty = cx.resolve(ty);
    let kind = cx.kind(ty).clone();
    match kind {
        TyKind::QualifiedOutput(inner, access) => {
            let inner = rewrite_type(cx, inner, map, const_map, flatten_packs);
            cx.mk(TyKind::QualifiedOutput(inner, access))
        }
        TyKind::Awaited(inner) => {
            let inner = rewrite_type(cx, inner, map, const_map, flatten_packs);
            normalize_await(cx, inner)
        }
        TyKind::Param(def) => map.get(&def).copied().unwrap_or(ty),
        TyKind::PackElement(inner, code) => {
            let inner = rewrite_type(cx, inner, map, const_map, flatten_packs);
            cx.mk(TyKind::PackElement(inner, code))
        }
        TyKind::Ptr(inner) => {
            let inner = rewrite_type(cx, inner, map, const_map, flatten_packs);
            cx.mk(TyKind::Ptr(inner))
        }
        TyKind::NonNull(inner) => {
            let inner = rewrite_type(cx, inner, map, const_map, flatten_packs);
            cx.mk(TyKind::NonNull(inner))
        }
        TyKind::Pinned(inner) => {
            let inner = rewrite_type(cx, inner, map, const_map, flatten_packs);
            cx.mk(TyKind::Pinned(inner))
        }
        TyKind::AlignedPtr(inner, n) => {
            let inner = rewrite_type(cx, inner, map, const_map, flatten_packs);
            cx.mk(TyKind::AlignedPtr(inner, n))
        }
        TyKind::TypeSet(elems) => {
            let elems: Vec<TyId> = elems
                .iter()
                .map(|t| rewrite_type(cx, *t, map, const_map, flatten_packs))
                .collect();
            cx.mk(TyKind::TypeSet(elems))
        }
        TyKind::RawColumn(inner) => {
            let inner = rewrite_type(cx, inner, map, const_map, flatten_packs);
            cx.mk(TyKind::RawColumn(inner))
        }
        TyKind::PackTuple { fixed, pack } => {
            let fixed: Vec<TyId> = fixed
                .iter()
                .map(|t| rewrite_type(cx, *t, map, const_map, flatten_packs))
                .collect();
            let pack = pack.map(|p| rewrite_type(cx, p, map, const_map, flatten_packs));
            if flatten_packs {
                let mut out = fixed;
                if let Some(pack) = pack {
                    match cx.kind(cx.resolve(pack)).clone() {
                        TyKind::Tuple(elems) => out.extend(elems),
                        _ => out.push(pack),
                    }
                }
                cx.mk(TyKind::Tuple(out))
            } else {
                cx.mk(TyKind::PackTuple { fixed, pack })
            }
        }
        TyKind::Struct(def, substs) => {
            let types: Vec<TyId> = substs
                .types()
                .iter()
                .map(|t| rewrite_type(cx, *t, map, const_map, flatten_packs))
                .collect();
            // Phase 54 §2.3 item 5: keep the const arguments — rewriting a type
            // must not drop identity — and substitute a symbolic term (layer 4).
            let consts = crate::const_generic::ConstSubsts::new(
                substs
                    .consts
                    .iter()
                    .map(|t| rewrite_const_term(cx, t, map, const_map, flatten_packs))
                    .collect(),
            );
            cx.mk(TyKind::Struct(def, GenericArgs { types, consts }))
        }
        TyKind::Enum(def, substs) => {
            let types: Vec<TyId> = substs
                .types()
                .iter()
                .map(|t| rewrite_type(cx, *t, map, const_map, flatten_packs))
                .collect();
            let consts = crate::const_generic::ConstSubsts::new(
                substs
                    .consts
                    .iter()
                    .map(|t| rewrite_const_term(cx, t, map, const_map, flatten_packs))
                    .collect(),
            );
            cx.mk(TyKind::Enum(def, GenericArgs { types, consts }))
        }
        TyKind::Class(def, substs) => {
            let types: Vec<TyId> = substs
                .types()
                .iter()
                .map(|t| rewrite_type(cx, *t, map, const_map, flatten_packs))
                .collect();
            let consts = crate::const_generic::ConstSubsts::new(
                substs
                    .consts
                    .iter()
                    .map(|t| rewrite_const_term(cx, t, map, const_map, flatten_packs))
                    .collect(),
            );
            cx.mk(TyKind::Class(def, GenericArgs { types, consts }))
        }
        TyKind::Interface(def, args) => {
            let types: Vec<TyId> = args
                .types()
                .iter()
                .map(|t| rewrite_type(cx, *t, map, const_map, flatten_packs))
                .collect();
            let consts = crate::const_generic::ConstSubsts::new(
                args.consts
                    .iter()
                    .map(|t| rewrite_const_term(cx, t, map, const_map, flatten_packs))
                    .collect(),
            );
            cx.mk(TyKind::Interface(def, GenericArgs { types, consts }))
        }
        TyKind::Tuple(elems) => {
            let elems: Vec<TyId> = elems
                .iter()
                .map(|t| rewrite_type(cx, *t, map, const_map, flatten_packs))
                .collect();
            cx.mk(TyKind::Tuple(elems))
        }
        TyKind::Array(elem, len) => {
            let elem = rewrite_type(cx, elem, map, const_map, flatten_packs);
            let len = rewrite_const_term(cx, &len, map, const_map, flatten_packs);
            cx.mk(TyKind::Array(elem, len))
        }
        TyKind::Slice(elem) => {
            let elem = rewrite_type(cx, elem, map, const_map, flatten_packs);
            cx.mk(TyKind::Slice(elem))
        }
        TyKind::OwnedSlice(elem) => {
            let elem = rewrite_type(cx, elem, map, const_map, flatten_packs);
            cx.mk(TyKind::OwnedSlice(elem))
        }
        TyKind::Vector(elem, lanes) => {
            let elem = rewrite_type(cx, elem, map, const_map, flatten_packs);
            cx.mk(TyKind::Vector(elem, lanes))
        }
        TyKind::Matrix(elem, rows, cols) => {
            let elem = rewrite_type(cx, elem, map, const_map, flatten_packs);
            cx.mk(TyKind::Matrix(elem, rows, cols))
        }
        TyKind::Simd(elem, lanes) => {
            let elem = rewrite_type(cx, elem, map, const_map, flatten_packs);
            cx.mk(TyKind::Simd(elem, lanes))
        }
        TyKind::Mask(lanes) => cx.mk(TyKind::Mask(lanes)),
        TyKind::Optional(inner) => {
            let inner = rewrite_type(cx, inner, map, const_map, flatten_packs);
            cx.mk(TyKind::Optional(inner))
        }
        TyKind::Result(ok, err) => {
            let ok = rewrite_type(cx, ok, map, const_map, flatten_packs);
            let err = rewrite_type(cx, err, map, const_map, flatten_packs);
            cx.mk(TyKind::Result(ok, err))
        }
        TyKind::Range(inner, inclusive) => {
            let inner = rewrite_type(cx, inner, map, const_map, flatten_packs);
            cx.mk(TyKind::Range(inner, inclusive))
        }
        TyKind::RangeFrom(inner) => {
            let inner = rewrite_type(cx, inner, map, const_map, flatten_packs);
            cx.mk(TyKind::RangeFrom(inner))
        }
        TyKind::RangeTo(inner, inclusive) => {
            let inner = rewrite_type(cx, inner, map, const_map, flatten_packs);
            cx.mk(TyKind::RangeTo(inner, inclusive))
        }
        TyKind::RangeFull => cx.mk(TyKind::RangeFull),
        TyKind::Func(func) => {
            let params: Vec<TyId> = func
                .params
                .iter()
                .map(|t| rewrite_type(cx, *t, map, const_map, flatten_packs))
                .collect();
            let ret = rewrite_type(cx, func.ret, map, const_map, flatten_packs);
            cx.mk(TyKind::Func(FnSig {
                params,
                param_access: func.param_access.clone(),
                ret,
                generics: func.generics,
                abi: func.abi,
            }))
        }
        _ => ty,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CR-ty-13: every read-only accessor names its own primitive; a missing
    /// interning would have made `unknown_id`/`error_id` answer `bool`.
    #[test]
    fn primitive_accessors_name_their_own_type() {
        let cx = TyCtx::new();
        let cases = [
            (cx.bool_id(), TyKind::Bool),
            (cx.i32_id(), TyKind::Int(IntTy::I32)),
            (cx.u32_id(), TyKind::Uint(UintTy::U32)),
            (cx.i64_id(), TyKind::Int(IntTy::I64)),
            (cx.usize_id(), TyKind::Uint(UintTy::Usize)),
            (cx.f32_id(), TyKind::Float(FloatTy::F32)),
            (cx.f64_id(), TyKind::Float(FloatTy::F64)),
            (cx.unit_id(), TyKind::Unit),
            (cx.str_id(), TyKind::Str),
            (cx.unknown_id(), TyKind::Unknown),
            (cx.error_id(), TyKind::Error),
        ];
        for (id, expected) in cases {
            assert_eq!(cx.kind(id), &expected);
        }
        assert_ne!(cx.unknown_id(), cx.bool_id());
        assert_ne!(cx.error_id(), cx.bool_id());
    }

    /// Phase 54 rev 17 / 54-B1: the owned `[T]` and the view `Slice<T>` are
    /// distinct identities. Before the split `canonical_kind` interned the
    /// owner as the view and `unify` equated them, so `Option<[T]>`,
    /// `[[T]]` and a generic instance over `[T]` could alias a view.
    #[test]
    fn owned_slice_and_view_do_not_unify() {
        let mut cx = TyCtx::new();
        let elem = cx.i32_id();
        let owned = cx.mk(TyKind::OwnedSlice(elem));
        let view = cx.mk(TyKind::Slice(elem));
        assert_ne!(owned, view);
        assert!(!cx.unify(owned, view));
        assert!(!cx.unify(view, owned));
        // Interning must keep the distinction on a second `mk` too.
        assert_eq!(cx.mk(TyKind::OwnedSlice(elem)), owned);
        assert_eq!(cx.mk(TyKind::Slice(elem)), view);
    }

    /// Phase 56 rev 70: absorbing a completed check's type universe after the
    /// declaration prefix keeps every cached `TyId` valid and mints new ids
    /// after them.
    #[test]
    fn absorbing_a_cached_type_universe_preserves_ids() {
        let mut prefix = TyCtx::new();
        let tuple = prefix.mk(TyKind::Tuple(vec![prefix.i32_id(), prefix.bool_id()]));
        let prefix_len = prefix.type_count();

        let mut complete = prefix.clone();
        let slice = complete.mk(TyKind::Slice(complete.i32_id()));
        let var = complete.fresh();
        complete.var_states[0] = Some(complete.i32_id());

        let mut resumed = prefix.clone();
        assert!(resumed.absorb_after(&complete, prefix_len));
        assert_eq!(resumed.kind(tuple), complete.kind(tuple));
        assert_eq!(resumed.kind(slice), complete.kind(slice));
        assert_eq!(resumed.kind(var), complete.kind(var));
        assert_eq!(resumed.resolve(var), resumed.i32_id());

        // A fresh variable continues above the cached variable numbers.
        let next = resumed.fresh();
        assert_ne!(next, var);

        // A prefix that is not the cached declaration phase is refused.
        let mut different = TyCtx::new();
        different.mk(TyKind::Tuple(vec![different.bool_id()]));
        let mut untouched = prefix.clone();
        assert!(!untouched.absorb_after(&complete, prefix_len - 1));
        assert!(!different.absorb_after(&complete, prefix_len));
    }
}

/// Logical value and access carried by a canonical Task output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskOutput {
    pub ty: TyId,
    pub access: Option<ast::Access>,
}

impl TaskOutput {
    /// Phase41 ordinary place-return classification; Optional/Slice remain views by value.
    pub fn is_place(self, cx: &TyCtx) -> bool {
        self.access == Some(ast::Access::Write)
            && !matches!(
                cx.kind(cx.resolve(self.ty)),
                TyKind::Optional(_) | TyKind::Slice(_)
            )
    }
}

/// Output category carried by a substituted type itself.
pub fn output_info(cx: &TyCtx, ty: TyId) -> TaskOutput {
    match cx.kind(cx.resolve(ty)) {
        TyKind::QualifiedOutput(value, access) => TaskOutput {
            ty: *value,
            access: Some(*access),
        },
        _ => TaskOutput { ty, access: None },
    }
}

/// The result of a call after substitution. Async constructors remain owned Tasks.
pub fn call_output_info(
    cx: &TyCtx,
    tables: &crate::TypeTables,
    def: DefId,
    ret: TyId,
) -> TaskOutput {
    let mut output = output_info(cx, ret);
    if tables.async_outputs.contains_key(&def) {
        return output;
    }
    let declared = tables.fn_ret_access.get(&def).copied();
    // Explicit read intent may narrow a propagated place; no declaration can
    // strengthen a propagated read view or turn a borrowed result into ownership.
    output.access = match (output.access, declared) {
        (Some(ast::Access::Read), _) | (_, Some(ast::Access::Read)) => Some(ast::Access::Read),
        (Some(access), _) => Some(access),
        (None, access) => access,
    };
    output
}

/// Canonical Task output descriptor; same-named user types have no special semantics.
pub fn task_output_info(cx: &TyCtx, tables: &crate::TypeTables, ty: TyId) -> Option<TaskOutput> {
    let TyKind::Struct(def, args) = cx.kind(cx.resolve(ty)) else {
        return None;
    };
    if Some(*def) != tables.task_def {
        return None;
    }
    let output = *args.types().first()?;
    Some(output_info(cx, output))
}

/// The logical value type, without erasing the descriptor in Task type identity.
pub fn task_output(cx: &TyCtx, tables: &crate::TypeTables, ty: TyId) -> Option<TyId> {
    task_output_info(cx, tables, ty).map(|output| output.ty)
}

/// Logical output of a callable body, separate from an async constructor's Task result.
pub fn logical_output_info(
    cx: &TyCtx,
    tables: &crate::TypeTables,
    def: DefId,
) -> Option<TaskOutput> {
    let sig = tables.fn_sigs.get(&def)?;
    if tables.async_outputs.contains_key(&def) {
        return task_output_info(cx, tables, sig.ret);
    }
    Some(call_output_info(cx, tables, def, sig.ret))
}

/// Await Task<T> -> T; ready values are identities and unresolved operands defer.
pub fn await_output(cx: &mut TyCtx, tables: &crate::TypeTables, ty: TyId) -> TyId {
    cx.task_def = tables.task_def;
    normalize_await(cx, ty)
}

fn normalize_await(cx: &mut TyCtx, ty: TyId) -> TyId {
    let ty = cx.resolve(ty);
    match cx.kind(ty).clone() {
        TyKind::Struct(def, args) if Some(def) == cx.task_def => {
            match args.types().first().copied() {
                Some(output) => match cx.kind(cx.resolve(output)) {
                    TyKind::QualifiedOutput(value, _) => *value,
                    _ => output,
                },
                None => ty,
            }
        }
        // Numeric inference variables are constrained to scalar ready values.
        TyKind::Infer(var) if cx.is_int_var(var) || cx.is_float_var(var) => ty,
        TyKind::Param(_) | TyKind::Infer(_) | TyKind::Awaited(_) => cx.mk(TyKind::Awaited(ty)),
        _ => ty,
    }
}

#[cfg(test)]
mod async_tests {
    use super::*;
    use crate::{await_output, task_output, TypeTables};

    fn context() -> (TyCtx, TypeTables) {
        let mut cx = TyCtx::new();
        let tables = TypeTables {
            task_def: Some(DefId(71)),
            ..TypeTables::default()
        };
        cx.task_def = tables.task_def;
        (cx, tables)
    }

    #[test]
    fn qualified_write_optional_and_slice_outputs_keep_value_view_abi() {
        let (mut cx, tables) = context();
        let i32 = cx.i32_id();
        let slice = cx.mk(TyKind::Slice(i32));
        let optional = cx.mk(TyKind::Optional(i32));
        for value in [slice, optional] {
            let qualified = cx.mk(TyKind::QualifiedOutput(value, ast::Access::Write));
            let task = cx.mk(TyKind::Struct(
                tables.task_def.unwrap(),
                vec![qualified].into(),
            ));
            let output = crate::task_output_info(&cx, &tables, task).unwrap();
            assert_eq!(output.access, Some(ast::Access::Write));
            assert!(!output.is_place(&cx));
            assert_eq!(
                crate::size_align(&tables, &cx, qualified),
                crate::size_align(&tables, &cx, value)
            );
            assert!(!crate::needs_drop_of(&cx, &tables, &[], qualified));
        }
    }

    #[test]
    fn qualified_task_output_identity_and_projection_survive_substitution() {
        let (mut cx, tables) = context();
        let param_def = DefId(80);
        let input_def = DefId(81);
        let value = cx.mk(TyKind::Param(param_def));
        let write = cx.mk(TyKind::QualifiedOutput(value, ast::Access::Write));
        let read = cx.mk(TyKind::QualifiedOutput(value, ast::Access::Read));
        let task = tables.task_def.unwrap();
        let owned_task = cx.mk(TyKind::Struct(task, vec![value].into()));
        let write_task = cx.mk(TyKind::Struct(task, vec![write].into()));
        let read_task = cx.mk(TyKind::Struct(task, vec![read].into()));
        assert!(!cx.unify(write_task, read_task));
        assert!(!cx.unify(write_task, owned_task));
        assert_eq!(
            crate::task_output_info(&cx, &tables, write_task)
                .unwrap()
                .access,
            Some(ast::Access::Write)
        );
        let input = cx.mk(TyKind::Param(input_def));
        let projection = await_output(&mut cx, &tables, input);
        let i32 = cx.i32_id();
        let concrete_task =
            substitute_type(&mut cx, write_task, &HashMap::from([(param_def, i32)]));
        assert_eq!(task_output(&cx, &tables, concrete_task), Some(i32));
        assert_eq!(
            substitute_type(
                &mut cx,
                projection,
                &HashMap::from([(input_def, concrete_task)])
            ),
            i32
        );
        assert!(crate::task_output_info(&cx, &tables, concrete_task)
            .unwrap()
            .is_place(&cx));
        assert!(crate::is_concrete(&cx, concrete_task));
        assert!(!crate::is_concrete(&cx, write_task));
        let raw_projection = cx.mk(TyKind::Awaited(concrete_task));
        assert_eq!(cx.resolve(raw_projection), i32);
        let canonical = canonicalize_type(&mut cx, concrete_task);
        assert_eq!(canonical, concrete_task);
        assert_eq!(
            materialize_type_consts(&mut cx, &tables, concrete_task),
            concrete_task
        );
        assert!(cx.display(write).starts_with("write "));
    }

    #[test]
    fn await_projection_substitutes_task_or_ready_without_name_heuristics() {
        let (mut cx, tables) = context();
        let p = DefId(72);
        let param = cx.mk(TyKind::Param(p));
        let projection = await_output(&mut cx, &tables, param);
        assert!(
            !crate::type_copyable_of(&cx, &tables, &[], projection),
            "a deferred await may produce an owned Task"
        );
        assert!(matches!(cx.kind(projection), TyKind::Awaited(t) if *t == param));
        let i32 = cx.i32_id();
        let task = cx.mk(TyKind::Struct(tables.task_def.unwrap(), vec![i32].into()));
        assert_eq!(
            substitute_type(&mut cx, projection, &HashMap::from([(p, task)])),
            i32
        );
        assert_eq!(
            substitute_type(&mut cx, projection, &HashMap::from([(p, i32)])),
            i32
        );
        let impostor = cx.mk(TyKind::Struct(DefId(73), vec![i32].into()));
        assert_eq!(task_output(&cx, &tables, impostor), None);
        assert_eq!(await_output(&mut cx, &tables, impostor), impostor);
    }

    #[test]
    fn await_projection_resolves_after_inference_and_unifies_structurally() {
        let (mut cx, tables) = context();
        let inferred = cx.fresh();
        let projected = await_output(&mut cx, &tables, inferred);
        let i32 = cx.i32_id();
        let task = cx.mk(TyKind::Struct(tables.task_def.unwrap(), vec![i32].into()));
        assert!(cx.unify(inferred, task));
        assert_eq!(cx.resolve(projected), i32);
        assert!(cx.unify(projected, i32));
        let p = cx.mk(TyKind::Param(DefId(72)));
        let other = cx.mk(TyKind::Param(DefId(74)));
        let a = await_output(&mut cx, &tables, p);
        let b = await_output(&mut cx, &tables, other);
        assert!(!cx.unify(a, b));
        assert!(
            !cx.unify(a, p),
            "unresolved await must not guess ready identity"
        );
    }

    #[test]
    fn await_projection_equality_does_not_guess_its_operand() {
        let (mut cx, tables) = context();
        let input = cx.fresh();
        let p = cx.mk(TyKind::Param(DefId(72)));
        let a = await_output(&mut cx, &tables, input);
        let b = await_output(&mut cx, &tables, p);
        assert!(
            !cx.unify(a, b),
            "await output is not injective: T and Task<T> can both yield T"
        );
        assert_eq!(cx.resolve(input), input);
    }

    #[test]
    fn nested_await_projection_unwraps_each_task_once() {
        let (mut cx, tables) = context();
        let p = DefId(72);
        let param = cx.mk(TyKind::Param(p));
        let once = await_output(&mut cx, &tables, param);
        let twice = await_output(&mut cx, &tables, once);
        let i32 = cx.i32_id();
        let inner = cx.mk(TyKind::Struct(tables.task_def.unwrap(), vec![i32].into()));
        let outer = cx.mk(TyKind::Struct(tables.task_def.unwrap(), vec![inner].into()));
        assert_eq!(
            substitute_type(&mut cx, once, &HashMap::from([(p, outer)])),
            inner
        );
        assert_eq!(
            substitute_type(&mut cx, twice, &HashMap::from([(p, outer)])),
            i32
        );
    }
}
