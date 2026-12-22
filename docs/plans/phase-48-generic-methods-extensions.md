# Phase 48 — Generic Methods & Generic Extensions

> **Revision:** 15 · **Spec:** frozen — rev 15 (S20, 2026-11-16): an extension pack declared by the **receiver type's own module** is active in every module that reaches that module through an import (§5.6); a containing-module import still activates nothing when the pack extends a type of another module, and a module-import alias or a group item counts as an import. rev 13 (A24-03, 2026-11-05): corrects §14's "reused, not redefined" list: **E2802** is retired by Phase 24 rev 20 and two applicable same-tier extension candidates are this phase's **E4805**; E2801 (no method candidate) stays reused. No behaviour changed. rev 12 (S02, 2026-10-24): the extension block keyword is `extension` (was `extend`); `extension<T> Name<T> { … }` and the named/anonymous forms are unchanged otherwise, and `extends` is untouched. The old `extension` spelling is **E3514** with a migration hint, no coexistence (CHANGELOG 2026-10-24).
> **Implementation status:** Partial — detalhes e histórico: [`docs/status/phase-48.md`](../status/phase-48.md)

<!-- revision-notes -->
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 15 (frozen) — rev 15 lands **S20** (same-module activation). A pack declared by the module that declares its receiver type is **implicitly active** in a module that reaches that module by import, under three conditions (§5.6 P48.5.6.e): the pack belongs to the receiver type's own module, the calling module imports that module (directly, by name, under an alias, or as a group item), and the pack is visible to the calling module — activation never grants visibility. A **foreign** pack (its declaring module is not the receiver type's) keeps the explicit named-extension import and the **E4806**/**E5004** diagnostics; a receiver with no defining module (primitive, tuple, `[T; N]`, `Slice<T>`, function type) can never satisfy the rule. The boundary is module-level, not type-level, so a type obtained from an imported function carries its own methods without its name being in scope; it is not transitive. A consumer that imports only a **re-exporting** module does not activate the pack (import the re-exported name or the pack's module) — no regression, because the explicit pack import was always required. Associated (receiver-less) methods are unchanged: they are selected by the receiver type and never needed activation. This reverses Phase 48's earlier blanket "importing the containing module activates nothing" for the receiver type's own module only, and it is the reason Phase 50 rev 103 moves the iterator adapters to `core.iter_adapters` — keeping the pack's deliberate opt-in (Phase 50 §2.5) while the type's own methods become implicit. CHANGELOG 2026-11-16.
>
> **Revision:** 14 (frozen) — rev 14 aligns the text with the implementation; (A48-06, A48-07, A48-08) The const-generic increment **I3** is not blocked on Phase 54: `tests/arrays/const_generic_{extend,predicate,when}.tn` run (§12's "blocked" line is withdrawn). A method-level `where` failure is **E4804** for every receiver kind, class and interface methods included (the class case used to reuse E4201; fixture `generic_method_class_where_violation.tn`). **E4808** is removed from the active codes (lifted in I1-B). **E4810** (a generic interface method called through a `T: I` bound) stays deferred; its trigger is a dispatch design for bound-call generic methods with its own fixture, and until then E4810 plus `generic_method_bound_call_deferred.tn` is the specified behaviour. CHANGELOG 2026-11-06.
>
> **Revision:** 11 (frozen) — rev 11 corrects the rev 10 attribution: the module-qualified generic type receiver (Wrap<i32>.make(…)) already retained the written substitution, and the UniquePtr<i32>.try_with_allocator(…) failure recorded there as Phase 50 P50-I4-R3 was the *inner* parametric Layout.of<T>() call — the Phase 22 rev 7 function-instance iteration defect, now fixed. No surface or rule change. rev 10 records that an associated function declared by a **generic** extension (extension<T> Wrap<T>) now binds the block generic from the receiver *type* written at the call site (Wrap<i32>.make(7) monomorphizes for i32); the receiver-dot and qualified forms already inferred it, only the unqualified type-receiver form did not. A *module-qualified* generic type receiver (UniquePtr<i32>.try_with_allocator) still resolves to the declaration type and is recorded as Phase 50 P50-I4-R3). rev 9 records the **associated-function** surface: a method whose first parameter is not the receiver shorthand `self` has no receiver, takes ordinary arguments only, and is called on the type as `Type.name(args)` (type-as-receiver), selecting the declaration directly without activation gating (like a qualified call); rev 8 (frozen — promoted from `docs/design/typednative_phase_48_generic_methods_generic_extensions.md`, Draft Design Revision 2, by the G14 adoption of the Phase 54 const-generics spec and this phase's feature Plan; rev 2 records the I1 sub-staging — I1-A landed, I1-B/I1-C not started — see §14; rev 3 records the E4808 generic-overload-member guard and the I1-A reuse of E4201 for method-`where` failures, deferring a distinct E4804 to I1-B — see §5.3, §5.4, §7, §14; rev 4 freezes the required standard-library `Result.map_error` generic extension — see §5.12, §12, §14; rev 5 records I1-B landing: block generics, receiver-first block-generic inference, repeated-generic receiver patterns, extension-level predicates, generic-member overload ranking that lifts E4808, and the distinct E4804 — see §5.3, §5.4, §7, §14; rev 6 records I4 landing: the required standard-library `Result.map_error` generic extension is implemented — see §5.12, §12 item 16, §14; rev 7 records the `Result.map_error` standard-library **prelude exemption** from the module-scoped active set of §5.6 — see §5.6, §5.12, §12 item 16; rev 8 records I1-C landing: interface/class generic methods, the E2506 object-safety rejection at dynamic value formation, the new **E4809** generic-virtual guard, and the **E4810** bound-call generic-method guard — see §5.10, §7, §14).

</details>
> **Dependencies:** Phase 24, Phase 27, Phase 42, Phase 43, Phase 44, Phase 54
> **Inputs:** `extension` blocks (anonymous / generic / named / exported), generic method declarations, `where` predicates, explicit named-extension imports, qualified extension calls
> **Outputs:** extension declaration identity, module-scoped active extension set, receiver-first candidate selection, extension/method predicates, definition-site generic resolution, E48xx diagnostics
> **Estimated effort:** 6–10 weeks

---

## 0. Relationship to the frozen phases

This phase **revises Phases 24 and 43** and must be read together with them; the three documents describe one extension model.

- **Phase 24** keeps lookup tiers, explicit overload groups, receiver access, static dispatch, and explicit conformance. Rev 9 replaces the "extension methods are globally attached to a type" model with declaration identity plus a module-scoped active set, and records that generic methods and generic `extension` now exist.
- **Phase 43** keeps `export`, aliases, non-transitivity, and the rejection of reexports and wildcard imports. Rev 8 replaces **containing-module import activation** with **explicit named-extension import activation**.
- **Phase 48** defines generic methods, generic/conditional `extension`, named/exported extensions, explicit activation, and definition-site generic resolution.

The migration is **source-breaking and intentional** (big-bang; no compatibility shim). A program that relied on importing a module to activate its exported extensions must add explicit extension imports.

---

## 1. Objective

Generalize TypedNative's existing method/extension system **without introducing a second extension mechanism**. The vocabulary is unchanged:

```text
extends      inheritance / composition
implements   explicit nominal conformance
extension       behavior association
```

Phase 48 makes that behavior association generic, constrained, and optionally nameable/importable:

```text
generic methods
generic extension blocks
const-generic extension blocks      (consumes Phase 54)
conditional extensions           (where-clauses)
named extensions
exportable/importable extensions
definition-site generic resolution
```

---

## 2. Scope

**In scope**

- `extension<...>` block generics; generic methods (`function m<U>(...)`); method-level `where`.
- Extension-level and method-level predicates; `T.Implements(I)` (Phase 42) and const predicates (Phase 54 §23).
- Receiver patterns with repeated generics (structural equality); no implicit specificity.
- Named extensions (`extension Name for T`), `export extension`, anonymous (local-only) extensions.
- Extension declaration identity; module-scoped active set; explicit named-extension import.
- Qualified extension calls (`Name.method(x)`, `module.Name.method(x)`).
- Definition-site generic resolution; static dispatch; Phase 27 object-safety interaction.
- The E48xx diagnostics and the migration of Phases 24/43.

**Out of scope** (v1 non-goals)

- Specialization / priority annotations; negative extension constraints; implicit specificity ranking.
- Arbitrary user-code (comptime) execution during method lookup.
- Extension fields/state; package-wide ambient activation; implicit cross-module discovery.
- Reexports and wildcard imports (remain rejected by Phase 43).
- Generic virtual/interface-object dispatch, generic vtable families.
- Runtime extension lookup, runtime extension registry.
- The Phase 54 library-representation and source-migration items (`Slice<T>` representation, owning `Array<T>`) — Phase 54 `P54-09`/`P54-11`.
- ABI/FFI: extension lookup itself has no ABI. Phase 49 must still reject any inference that a generic method creates a linker-level generic symbol.

---

## 3. Data model

Language-neutral shapes; internal representation is free (§6 of the companion design, and §11 below).

```text
GenericParams   = [ TypeParam | ConstParam ]          // ConstParam is Phase 54
TypeParam       = { name: Symbol, bounds: [TyId] }
ConstParam      = { name: Symbol, ty: usize }         // Phase 54

Predicate       = Implements(type, interface)         // Phase 42, E4203
                | ConstPredicate                       // Phase 54 §23 (== != < <= > >= && || !)

ExtensionDecl   = { id: ExtensionDefId
                  , name: Option<Symbol>              // None = anonymous
                  , module: ModuleId
                  , exported: bool
                  , generics: GenericParams
                  , receiver_pattern: TypeRef         // may repeat generics
                  , predicates: [Predicate]           // extension-level `where`
                  , methods: [MethodDeclId] }

MethodDecl      = { id: MethodDeclId
                  , name: Symbol
                  , generics: GenericParams
                  , predicates: [Predicate]           // method-level `where`
                  , receiver_access: read | write | move
                  , params: [...], ret: TypeRef, body: Option<Body> }

ExtensionDefId  = PackageInstanceId + ModuleId + LocalExtensionDefId   // Phase 44
MethodDeclId    = ExtensionDefId + LocalMethodDefId
MethodInstanceId= MethodDeclId + ExtensionTypeSubsts + ExtensionConstSubsts
                               + MethodTypeSubsts    + MethodConstSubsts

ActiveExtensions(ModuleId) = LocallyDeclaredExtensions(ModuleId)
                           ∪ ExplicitlyImportedExtensionDecls(ModuleId)
```

A named extension is a **declaration identity**, not a runtime object, value, data type, constructor, interface, or conformance relation. Identity is by `ExtensionDefId`, never by imported spelling; an alias import does not clone the declaration.

---

## 4. Interfaces

- **To Phase 24 (lookup):** candidate collection adds the module's **active** extensions to the shared first tier with inherent methods. Every `x.m(args)` still binds to exactly one concrete target or reports a diagnostic.
- **To Phase 27 (object safety):** an interface containing any generic method cannot form a dynamic interface value (**E2506**), at value formation.
- **To Phase 42 (predicates):** `T.Implements(I)` is reused unchanged (**E4203**); method `where` is the surface that closes the G10 gap.
- **To Phase 43 (modules):** an explicit import of a named exported extension adds its `ExtensionDefId` to the current module's active set. Reexports/wildcards remain rejected.
- **To Phase 44 (identity):** nominal declaration identity is package/module scoped; physical compilation identity may additionally use `CompilationInstanceId`.
- **To Phase 54 (const generics):** const parameters, const-predicate grammar, equality, and normalization are consumed from Phase 54 §23; Phase 48 defines no separate solver.

**Postconditions**

- Every extension method call is statically bound before backend lowering.
- No runtime registry, extra object state, or new destruction rule is introduced.

---

## 5. Algorithm

### 5.1 Syntax and declaration validity

```text
extend_block := attrs? export? 'extension' generics? receiver where? '{' method* '}'
             |  attrs? export? 'extension' generics? name 'for' receiver where? '{' method* '}'
generics     := '<' gparam (',' gparam)* '>'
gparam       := IDENT (':' bound ('+' bound)*)?    |  'const' IDENT ':' 'usize'
method       := attrs? 'function' name generics? '(' params ')' (':' type)? where? (block | ';')?
where        := 'where' predicate ('&&' predicate)*
```

<a id="P48.5.1.1"></a>

1. `extension` remains the only behavior-association construct; `extends` and `implements` are unchanged.
<a id="P48.5.1.2"></a>

2. Every **block** generic parameter must be structurally inferable from the receiver pattern; otherwise **E4801**.
<a id="P48.5.1.3"></a>

3. A **method** generic parameter may not reuse the name of an enclosing block/extension generic; otherwise **E4802**.
<a id="P48.5.1.4"></a>

4. Generic methods are permitted on `extension`, `implements`, class, and interface methods.
<a id="P48.5.1.5"></a>

5. An exported extension must be named: `export extension Receiver { ... }` is **E4807**.
<a id="P48.5.1.6"></a>

6. Same-name methods do not form overloads; only `function name = overload { ... }` groups (Phase 24).
<a id="P48.5.1.7"></a>

7. `extension` never implies `implements`, alters layout, or creates a virtual slot.
<a id="P48.5.1.8"></a>

8. A method whose first parameter is **not** the receiver shorthand `self` is an
   **associated function**: it has no receiver, takes ordinary arguments only,
   and is called on the type as `Type.name(args)` (type-as-receiver, Phase 01
   §5.4 / Phase 35). Its selection is direct — receiver-dot activation does not
   gate it (rev 9, §5.6).

### 5.2 Generic parameter scopes

Block generics are visible to every method in the block. A method adds its own generics on top. The two scopes are disjoint by name (§5.1 rule 3). Const parameters follow Phase 54.

### 5.3 Receiver-first inference and candidate selection

Normative order for `x.m(args)`:

<a id="P48.5.3.a"></a>

```text
1. resolve receiver type
2. collect candidates: inherent methods + ACTIVE extension methods (shared first tier)
3. match receiver pattern (structural unification; repeated generics = equality)
4. infer extension TypeSubsts / ConstSubsts
5. check extension predicates
6. infer method TypeSubsts / ConstSubsts
7. check method predicates
8. check receiver access
9. apply explicit overload ranking (only inside an explicit overload group)
10. require exactly one target
```

<a id="P48.5.3.b"></a>

- A candidate that matches but fails an extension predicate is unavailable and is reported with the failed predicate (**E4803**), not "method not found".
<a id="P48.5.3.c"></a>

- A candidate that passes the extension predicate but fails a method `where` is reported with that predicate (**E4804**).
- **I1-A (rev 3):** a method-`where` failure is reported with the reused Phase 42 predicate result (**E4201**), not a distinct E4804; the separate E4804 is deferred to I1-B. A generic method that is a member of an explicit `overload` group is rejected outright in I1-A with **E4808** (§5.4, §7); generic-member overload ranking is deferred to I1-B.
- **I1-B (rev 5):** block generics are inferred by structural unification against the receiver pattern; extension-level predicates gate applicability with **E4803**; a method-`where` failure now reports the distinct **E4804**; generic members of an explicit `overload` group are permitted and ranked by §5.4, lifting **E4808**; two applicable same-tier extension candidates report **E4805**.
<a id="P48.5.3.d"></a>

- No implicit priority by receiver specificity, constraint specificity, access strength, import order, lexical proximity, or package order. Two applicable candidates in the same tier are an ambiguity (**E4805**).
<a id="P48.5.3.e"></a>

- Inherent methods do not outrank active extensions; distinct applicable candidates tie.

### 5.4 Constraints

<a id="P48.5.4.a"></a>

- **Extension-level** predicates gate the whole extension's applicability; the declaration remains valid for other instantiations. `extension<T: Comparable> Array<T>` simply does not apply to `Array<Foo>` unless `Foo: Comparable`.
- **Method-level** `where` gates only that method.
- **I1-A (rev 3):** a method-level `where` failure is reported with the reused Phase 42 predicate result (**E4201**); the distinct method-`where` diagnostic **E4804** is deferred to I1-B. A generic method may not be a member of an explicit `overload` group in I1-A (**E4808**); generic-member overload ranking is deferred to I1-B.
<a id="P48.5.4.d"></a>

- **I1-B (rev 5):** the distinct method-`where` diagnostic **E4804** is emitted; a generic method may be a member of an explicit `overload` group and is ranked by §5.4, so **E4808** is lifted.
<a id="P48.5.4.b"></a>

- Header bounds `<T: I>` and `where T.Implements(I)` are the same predicate (reuse **E4203**).
<a id="P48.5.4.c"></a>

- Const predicates (`N > 0`, `R == C`, `N >= 2 && N <= 16`) consume Phase 54 §23's bounded grammar and evaluate-when-concrete / canonical-structural equality. Lookup must not execute arbitrary user code.
- Final applicability = extension predicates ∧ method predicates.

### 5.5 Receiver patterns

<a id="P48.5.5.a"></a>

- Repeated generic parameters express structural equality: `extension<T, const N: usize> mat<T, N, N>` matches `mat<f32, 4, 4>` with `T = f32, N = 4`, and does not match `mat<f32, 3, 4>`.
- This is receiver-pattern unification, not specialization. A narrower pattern gains no priority; overlap is ambiguity (**E4805**) unless deliberately related by an explicit overload group.
<a id="P48.5.5.b"></a>

- Receiver access (`read`/`write`/`move`) is part of applicability (Phase 24 §5.3, **E2803**); there is no access-strength ranking.

### 5.6 Identity, visibility, and activation

<a id="P48.5.6.a"></a>

```text
ActiveExtensions(ModuleId) = locally declared
                           ∪ explicitly imported extension declarations
                           ∪ packs of a type's own module, for every module this
                             module imports a name or module from (rev 15)
```

<a id="P48.5.6.c"></a>

| Situation | Participates in receiver-dot lookup? |
|---|---|
| extension declared in the current module | yes |
| explicit import of a named exported extension | yes |
| explicit import with an alias | yes — same declaration identity |
| explicit import inside a group (`import a.b.{X, Y as Z};`) | yes — a group is one import per name, so each item activates independently |
| pack declared by the **receiver type's own module**, and the current module imports that module or a name defined by it | **yes** (rev 15) |
| import of a module other than the one that declares the pack | **no** |
| transitive import through another module | no |
| import of a module that only **re-exports** the type | no — import the re-exported name or the pack's module (rev 15) |
| wildcard/glob import | unsupported (Phase 43) |

<a id="P48.5.6.b"></a>

The active set is keyed by `ExtensionDefId`; identical declarations imported under two aliases contribute one candidate. Name, `export`, and `import` are three independent concepts: a name gives identity; `export` gives external visibility; an import activates.

**Associated functions (rev 9).** A receiver-less method (§5.1 rule 8) is **not**
part of receiver-dot lookup; the call `Type.name(args)` names its receiver type
explicitly, so it selects the declaration **directly** without activation — the
same rationale as a qualified call (§5.8).

<a id="P48.5.6.e"></a>

**Same-module activation (rev 15, S20).** A pack is **implicitly active** in a
module `M` when all three hold:

1. **The pack is declared by the receiver type's own module** — the module that
   declares the `extension` is the module that declares the receiver type's
   defining declaration. A pack that extends a type of another module (a
   *foreign* pack) is never implicitly active, and neither is one whose receiver
   has no defining module at all (a primitive, a tuple, `[T; N]`, `Slice<T>` or
   a function type).
2. **`M` reaches that module by import** — `M` has an import whose target module
   is that module, or an import of a named declaration whose *defining* module is
   that one. A module-import alias (`import a.b as c;`) and an item of a group
   import (`import a.b.{X, Y as Z};`) both count: each is an import of the same
   target module and binds the same declaration identities.
3. **The pack is visible to `M`** (§5.7): an `export`ed pack is visible to any
   importer, an `internal` one within its package, a non-exported one only in its
   own module (where it is already locally active). Activation never grants
   visibility.

The boundary is deliberately **module-level, not type-level**: a module that
imports `std.fs.open_options` and receives an `OpenOptions` from it sees the
type's own pack even though the type's *name* is not in scope. It is not
transitive: importing a module that itself imports the type's module activates
nothing.

**Re-export advice (rev 15).** Activation follows the import of the *defining*
module, so a consumer that imports only a **re-exporting** module (Phase 43
rev 15) does not activate the pack: it imports the re-exported **name**
(`import b.Shared;`) or the pack's module. Before rev 15 every consumer needed
the explicit pack import, so this is a strict improvement, and it keeps the
identity rule (a re-export publishes the defining module's `DefId`).

<a id="P48.5.6.f"></a>

**No new precedence (rev 15).** An implicitly active pack sits in the **same tier**
as a locally declared or explicitly imported one. When two of them declare the same
method for the same receiver the call is **E4805** — the existing rule (§5.4, §6
invariant 5, Phase 24 §5.3): no candidate silently wins, and not even an inherent
method outranks an active extension. A program that declares a local extension whose
method name collides with a now-implicit library pack therefore qualifies one of them
explicitly (`LocalPack.validate(o)`, §5.8) instead of relying on declaration order.
Measured at the change: no fixture under `tests/` or `manual/` declares such an
overlap (**0** collisions across every `extension` block whose receiver is a library
type), so no fixture changes verdict for this reason.

<a id="P48.5.6.d"></a>

**Prelude exemption (rev 7).** The standard-library `Result.map_error` extension (§5.12) is **not** part of `ActiveExtensions(ModuleId)`; it is a prelude declaration active in every module, analogous to the prelude `Result`/`none` builtins. This is the only such exemption.

### 5.7 Anonymous, named, and exported extensions

<a id="P48.5.7"></a>

- **Anonymous** (`extension Receiver { ... }`, optionally generic): active only in the declaring module; no importable name; cannot be exported (**E4807**).
- **Named, non-exported** (`extension Name for Receiver { ... }`): qualified locally (`Name.method(x)`); not externally importable.
- **Named, exported** (`export extension Name for Receiver { ... }`): externally importable; becomes active in an importing module through an explicit import, or implicitly when §5.6's same-module rule applies (rev 15).

### 5.8 Explicit imports and qualified calls

- An explicit import of a named exported extension binds the lexical name or alias and adds its `ExtensionDefId` to `ActiveExtensions(current module)`.
- A group import is one import per name (Phase 43), so each item contributes its own activation exactly as the single-import form would, and an alias binds the item's identity without changing what is activated (rev 15).
<a id="P48.5.8.a"></a>

- A qualified call `Name.method(receiver, ...)` — or `module.Name.method(...)` for a visible exported extension — selects that declaration **without** activating receiver-dot lookup for the module's ordinary calls.
<a id="P48.5.8.b"></a>

- A qualified call still validates receiver compatibility, receiver access, extension generic inference, extension predicates, method generic inference, method predicates, and arguments.
- An extension that is not active, not exported, or not visible at the qualification site is **E4806**.

### 5.9 Definition-site generic resolution

<a id="P48.5.9"></a>

- A generic body resolves method calls in the **lexical environment of its definition** (its defining module's active extensions and visible declarations).
- Caller imports never add candidates to the instantiated body. The same generic definition with the same substitutions produces the same target (or the same diagnostic) regardless of caller imports.
<a id="P48.5.9.v"></a>

- Visibility is not applicability: an extension that is visible but cannot be proven applicable to the (possibly symbolic) receiver type does not make the body valid.
- Implementation may either resolve candidate origin at definition time (strategy A) or store the definition-site resolution environment for delayed resolution after substitution (strategy B). Both are permitted if the invariant above holds.

### 5.10 Dispatch, interfaces, object safety

<a id="P48.5.10.a"></a>

- Extension calls are statically resolved and monomorphized; no runtime extension lookup.
<a id="P48.5.10.b"></a>

- An interface with any generic method cannot form a dynamic interface value (**E2506**), reported at value formation, even if only a non-generic method is called.
- No generic virtual dispatch or unbounded vtable family is introduced.
<a id="P48.5.10.c"></a>
<a id="P48.5.10.d"></a>

- **I1-C (rev 8):** interface and class methods may declare their own generics (and a method-level `where`). A class generic method on a concrete receiver, a concrete implementer's interface generic method, and a generic interface **default** method monomorphized for a concrete receiver all dispatch statically through the existing generic-method call path. A class method declaring its own generics cannot be `virtual`/`override` (**E4809**). A generic interface method called through a `T: I` static constraint is rejected with **E4810** (owner: I1-C follow-up; trigger: bound-call generic methods).

### 5.11 Library-evolution note

Explicit activation reduces ambient breakage but does not make additions universally compatible. Adding a method to an already-imported extension may create ambiguity; strengthening a constraint, changing a receiver pattern, or changing receiver access is potentially breaking; renaming an exported extension breaks imports. The specification must not claim that adding extension behavior is universally source-compatible.

<a id="P48.5.12"></a>

### 5.12 Required standard-library generic extension: `Result.map_error`

Phase 48 additionally specifies one **required** standard-library generic
extension over `Result<T,E>`:

```text
extension Result<T,E> {
    function map_error<E2>(move self, mapper: function(move E) -> E2) -> Result<T,E2>
}
```

- It maps **only** the residual: `.Ok(v) -> .Ok(v)`; `.Err(e) -> .Err(mapper(e))`.
- It has **zero semantic overhead**: no allocation, no tag change, no wrapper; the
  `Ok` payload is untouched and the mapped value becomes the new `Err` payload.
- `mapper` is an ordinary function value of type `function(move E) -> E2`. A
  contextual enum constructor `.Fs` is valid when it satisfies that type; the
  explicit lambda (`.map_error(|error| LoadError.Fs(error))`) is equivalent.
- The residual payload is moved into `mapper` and the mapped value is the new
  residual, following ordinary call-argument ownership exactly once.
- It is an **ordinary active-extension method**: it obeys the same receiver-first
  inference, receiver-access, and predicate rules as any other extension
  (§5.3–§5.5) and adds no new lookup tier.
- It is a **standard-library prelude declaration active in every module**: unlike
  the module-scoped active set of §5.6 (which contains only locally declared and
  explicitly imported extensions), this one prelude extension is part of the
  language's standard environment, analogous to the prelude `Result`/`none`
  builtins. It is a documented **prelude exemption** from §5.6's module scoping;
  it introduces **no user-visible lookup rule** (no new tier, no implicit
  conversion, no ambient user extension). Until a standard-library source module
  exists (Phase 50), the declaration is injected as a synthetic prelude item by
  the compiler, but it is observable only as the `map_error` method on
  `Result<T,E>`.
- It is the explicit error-composition path for required extraction (Phase 3
  §5.4): `else return` propagates the **already-transformed** residual.
  `map_error` performs no hidden conversion, and no arbitrary error conversion is
  searched for.

---

## 6. Invariants

1. The same extension declaration imported under two aliases contributes one candidate and has one identity.
2. A generic body with the same substitutions resolves independently of caller imports.
3. Visibility never proves receiver-pattern or predicate applicability.
4. Receiver access and explicit overload rules remain in force.
5. A narrower receiver pattern does not silently win; unresolved overlap is diagnosed.
6. `extension` never implies `implements`, alters layout, or creates a virtual slot.
<a id="P48.6.7"></a>

7. All extension dispatches are static; no vtable/runtime registry is introduced.

---

## 7. Diagnostics

New **E48xx** range (added to `docs/IMPLEMENTATION_PLAN.md` §1.4):

| Code | Condition |
|---|---|
| E3514 | the old block keyword `extend` (renamed `extension`, S02); parsed as an extension block, one error, with a migration note |
| E4801 | extension generic parameter is not structurally inferable from the receiver pattern |
| E4802 | method generic parameter shadows an enclosing block/extension generic parameter |
| E4803 | extension-level predicate not satisfied — candidate shown with the failed predicate and inferred const values |
| E4804 | method-level `where` predicate not satisfied — emitted from I1-B (I1-A reported the reused Phase 42 predicate result **E4201**) |
| E4805 | two applicable same-tier extension candidates (ambiguity; contextual help: qualify the extension explicitly) |
| E4806 | extension is not active / not accessible (distinguishes "import the named extension" from "non-exported or unimported") |
| E4807 | `export extension` without a name (anonymous export rejected) |
| E4808 (removed, never emitted since I1-B) | a generic method is not permitted as a member of an explicit method overload group (I1-A v1 restriction; **lifted in I1-B** — generic members are ranked by §5.4) |
| E4809 | a generic class method cannot be `virtual`/`override` (no generic virtual dispatch or vtable family; I1-C rev 8) |
| E4810 | a generic interface method cannot be called through a `T: I` static bound (I1-C v1 restriction; deferred to the I1-C follow-up — bound-call generic methods) |

**Reused, not redefined:** E2506 (object safety), E4203 (`T.Implements` evaluation), E4301/E02xx/E4305 (module/import resolution and export visibility), E2801 (no method candidate when no extension-specific precision applies; the multiple-candidate case is E4805 here, E2802 being retired by Phase 24 rev 20), E2803 (receiver access), E2701/E2702 (inside explicit overload groups). The generic-parameter collision and unconstrained-block rules are Phase 48 declaration checks and are reported at the offending parameter.

Exact spans and note wording are implementation details of the phase; the conditions and the diagnostic subject are normative.

---

<a id="P48.8"></a>

## 8. Migration and changelog (P48-12b closed)

Freezing this phase is accompanied by, in the same change:

- **Phase 24** rev 8 → **9**: extension model revised from globally type-attached visibility to declaration identity plus a module-scoped active set; generic methods and generic `extension` recorded as existing language surface (Phase 48). Lookup tiers, explicit overload groups, receiver access, and static dispatch are unchanged.
- **Phase 43** rev 7 → **8**: importing a containing module no longer activates its extensions; an explicit import of a named exported extension activates it; aliases preserve identity; reexports and wildcard imports remain unsupported. The `E4305` extension clause is superseded by E4806 for extension activation (E4305 keeps module-export visibility).
- **`docs/plans/CHANGELOG.md`**, **`docs/plans/README.md`** (phase index + frontier note), and **`docs/IMPLEMENTATION_PLAN.md`** (roadmap row + E48xx range) are synchronized.

**Migration cases.** Existing extension fixtures that relied on containing-module activation are migrated to explicit extension imports in the implementing change (big-bang; no shim). A program that imports only the containing module and calls an extension method must add `import <module>.<ExtensionName>`.

**Rev 15 migration (S20).** The standard library moves the iterator-adapter pack from `core.iter` to `core.iter_adapters` (Phase 50 rev 103), so `IteratorMethods` becomes a foreign pack — its receiver `Iterator<T>` stays in `core.iter` — and keeps its opt-in (Phase 50 §2.5). Every other same-module pack in the library becomes implicit: the 36 explicit `*Methods` imports are removed and the three `core.iter.IteratorMethods` imports are renamed to `core.iter_adapters.IteratorMethods`. Three fixtures that pinned "a containing-module import activates nothing" are re-based onto a foreign pack, one that became vacuous (`tests/surface/import_group.tn`, which imported a pack and never used it) is re-based onto a receiver method, and §9 pins the new boundary. Measured at the change: `std.dynlib.Library.load` is a receiver-less associated function, so it never needed activation and the nine `std.dynlib` imports (`LibraryMethods` 5, `LibraryOpen` 4) were already inert, because every call site uses `load`/`open`, which are associated.

---

## 9. Conformance and counterexamples

| Scenario | Expected boundary |
|---|---|
| `Box<User>.map(to_name)` | receiver infers block `T`; argument/context infers method `U` |
| `Array<Foo>.contains(...)` without `Foo: Comparable` | unavailable with the failed-constraint note (**E4803**); an unconstrained `len` stays available |
| `mat<f32,4,4>.trace()` with broad and square extensions active | ambiguity (**E4805**), not implicit specialization; `mat<f32,3,4>` does not match the square pattern |
| Two aliases import the same named extension | one candidate, identical declaration identity |
| Pack declared by the receiver type's own module, module imported (`import std.fs;`) | active: `o.validate()` compiles with no pack import |
| Same, under a module alias (`import std.fs as f;`) | active — the alias is a qualifier, the import is the activation |
| Same, through a group item (`import std.fs.{OpenOptions};`) | active — a group is one import per name |
| Foreign pack (`alloc.encoding.ReaderDecoding` over `core.io.Reader`) with only the module imported | not active: **E5004** (library) / **E4806** (user module) |
| Consumer imports only a module that re-exports the type | not active; importing the re-exported **name** activates it |
| Two active packs define the same method name | **E4805**, unchanged by the size of the active set |
| A local extension declares a method the now-implicit library pack also declares | **E4805**: same tier, no new precedence; one is qualified explicitly (measured: 0 corpus hits) |
| `import formatting;` vs `import formatting.StringFormatting;` | qualified access may be visible; receiver-dot activation only with the explicit extension import |
| Generic function instantiated by callers with different extension imports | same definition-site target (or same diagnostic) for equal substitutions |
| `export extension Receiver { ... }` | **E4807** (a name is required) |
| Dynamic interface value with any generic method | **E2506** at value formation even if only another method is called |

Counterexamples that must fail:

1. If a broad and a square `trace` extension resolve to the square one on one backend but report ambiguity on another, the rule is underdefined.
2. If a containing-module import activates a **foreign** pack in one compilation mode but not another, the migration is inconsistent; the same-module case must activate in every mode.

---

## 10. Acceptance (DoD)

1. Generic `extension`, generic methods, receiver-first inference, and extension/method predicates are specified with positive, negative, and boundary cases.
2. Extension declaration identity, the module-scoped active set, explicit named-extension activation and the rev-15 same-module rule are specified; containing-module activation of a **foreign** pack remains removed.
3. Phases 24 and 43 agree with this phase; reexports/wildcards remain rejected.
4. Static dispatch, explicit conformance, receiver access, and explicit overload groups are preserved; no vtable or runtime registry is introduced.
5. Dynamic interface values with generic methods are rejected (E2506).
6. Const-generic `extension`/predicates reference Phase 54 §23 without defining a second solver.
7. Implementation increments are recorded with their status (§14).

---

## 11. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Definition-site vs caller-site resolution divergence | Normative definition-site rule (§5.9); conformance case with differing caller imports. |
| Hidden specificity via receiver/const patterns | No specificity dimension (§5.5); overlap reports E4805. |
| Migration breaks existing sources | Big-bang recorded with migration cases; `E4305` extension clause superseded by E4806; CHANGELOG entry. |
| Generic interface methods leaking into dynamic dispatch | E2506 at value formation (§5.10). |
| Const predicates overreaching into a solver | Consume Phase 54 §23's bounded contract; no solver (§5.4). |
| Implementation freedom (HIR shape) leaking into observable behavior | §5.9 permits strategies A/B; only the invariant is normative. |

---

## 12. Frozen decisions

1. `extension` remains the only behavior-association construct.
2. `extension<...>` declares generic parameters for a receiver family; every block generic is inferable from the receiver.
3. Methods may add type/const generic parameters; method generics may not shadow block generics.
4. Extension constraints control applicability, not declaration validity; method constraints affect only that method.
5. Repeated generics in the receiver express equality; more specific patterns gain no priority.
6. Same-name methods do not form overloads automatically; explicit overload groups remain authoritative.
7. Receiver access is part of applicability; there is no access-strength ranking.
8. Named extensions are declaration identities, not runtime values/types; a name does not imply export.
9. Only named exported extensions may be imported externally; anonymous extensions are active only in the declaring module.
10. Explicit extension import activates the declaration in the current module; importing the containing module does not; transitive imports do not.
11. Alias imports preserve `ExtensionDefId`; reexports and wildcard imports remain unsupported.
12. Generic instantiation preserves the definition-site resolution environment; caller imports never add candidates.
13. Visibility and applicability are independent.
14. Extension calls are static and monomorphized; no runtime extension lookup.
15. Forming a dynamic value of an interface with a generic method is rejected (E2506).
16. **(rev 4)** The standard-library `Result.map_error<E2>` generic extension is
    required: it maps only the residual (`.Ok(v) -> .Ok(v)`,
    `.Err(e) -> .Err(mapper(e))`) with zero semantic overhead, is an ordinary
    generic-extension method with no new lookup rule, and is the explicit error
    composition path (`else return` propagates the already-transformed residual).
    **(rev 7)** It is a standard-library **prelude declaration active in every
    module** — a documented exemption from the module-scoped active set of §5.6,
    analogous to the prelude `Result`/`none` builtins — and it introduces no
    user-visible lookup rule.

---

## 13. Deferred / open

- **Const-generic implementation** (I3) landed (rev 14; `tests/arrays/const_generic_{extend,predicate,when}.tn`); `Slice<T>` representation and owning `Array<T>` migration remain Phase 54 `P54-09`/`P54-11`.
- **Object safety**: exact wording of E2506 for generically-parameterized interface methods is finalized against Phase 27's frozen rule; no new object-safety law is introduced here.
- **Orphan/coherence rules across modules** (also Phase 24 §12) remain open; single-crate behaviour is defined, cross-package extension coherence is future work.
- **Specialization, negative constraints, extension state, priority annotations, runtime lookup** are v1 non-goals (§2).

---

## 14. Implementation status and increments

> _Estado de implementação: ver [status](../status/phase-48.md#7-movido-da-spec)._

<a id="P48.I3"></a>

| Increment | Content | Status |
|---|---|---|
| **I1-A** | Generic methods on `extension`/`implements` with a concrete receiver, receiver-dot calls, single-call inference, method-level `where` (closes G10; failures reported with the reused **E4201**), monomorphization, both backends, tests; generic members of an explicit `overload` group are rejected with **E4808** (rev 3) | ver [status](../status/phase-48.md#7-movido-da-spec) |
| **I1-B** | Type-generic surface: generic `extension<...>` block generics, receiver-first block-generic inference, extension-level predicates, repeated-generic receiver patterns, generic-member overload ranking (lifts **E4808**), distinct method-`where` diagnostic **E4804** | ver [status](../status/phase-48.md#7-movido-da-spec) |
| **I1-C** | Interface/class generic methods (generic methods on `interface`/class declarations; method-level `where`; static dispatch for a class generic method on a concrete receiver, a concrete implementer's interface generic method, and a generic interface default method; **E2506** object-safety rejection at value formation; new **E4809** generic-virtual guard). A generic interface method through a `T: I` static constraint is rejected with **E4810** (owner I1-C follow-up; trigger: bound-call generic methods) | ver [status](../status/phase-48.md#7-movido-da-spec) |
| **I2** | Named/exported extensions, explicit named-extension import activation, the Phase 43 containing-module migration, qualified calls, E48xx activation diagnostics, migration of existing extension fixtures | ver [status](../status/phase-48.md#7-movido-da-spec) |
| **I3** | Const-generic `extension` and const predicates | ver [status](../status/phase-48.md#7-movido-da-spec) |
| **I4** | Required standard-library `Result.map_error` generic extension (§5.12, §12 item 16) | ver [status](../status/phase-48.md#7-movido-da-spec) |
| **I5** | Associated functions: a receiver-less `extension` method is called on the type (`Type.name(args)`), type-as-receiver lookup, direct (unactivated) selection, ordinary-argument arity (**E0303**), both backends | ver [status](../status/phase-48.md#7-movido-da-spec) |

> _Estado de implementação: ver [status](../status/phase-48.md#7-movido-da-spec)._
