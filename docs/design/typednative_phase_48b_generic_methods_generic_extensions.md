
TypedNative Design — Phase 48b
Generic extends (Inheritance/Composition), and Why It Does Not Unify With extension

Status: Draft Design — Revision 1 Phase: 48b — addendum to Phase 48 (Generic Methods / Generic Extensions). Dependency: Phase 48 (frozen decisions §50), Phase 54 (Fixed Arrays + Const Generics, adopted), Phase 24 (method/extension lookup), Phase 43 (modules/imports). Trigger: design discussion asking whether extension and extends should be unified into a single generic mechanism now that extension supports generics, constraints, and conditional applicability.

Position: No. extension and extends remain two distinct constructs. Both gain generic parameters and where-style constraints, using the same surface vocabulary established in Phase 48 — but they are not merged, because they differ in declaration topology, not just in spelling.
1. The question

Phase 48 generalized extension with generic parameters, constraints, and conditional applicability:

extension<T, const N: usize> Array<T, N>
where N > 0
{
    function first(read self): read T { ... }
}

Given that extends (inheritance/composition) is conceptually similar — "associating behavior/structure with a type" — the question raised is whether extends should reuse the exact same mechanism, so that "generic extends" is simply extension applied to inheritance instead of a second, parallel generalization.

This document explains why that unification is rejected, and specifies what "generics for extends" looks like instead.
2. The real difference is declaration topology, not spelling

extends
    closed, single site
    declared exactly once, at the type's own point of definition
    determines field layout, vtable chain, ABI
    must resolve uniquely and deterministically so the compiler
    knows the type's size/shape

extension
    open, multiple sites
    may be declared in any module, by any author, at any time
    after the type already exists
    adds no field, no vtable slot (Phase 48 §31 — "no unbounded
    family of vtable slots")
    resolved by lexical import scope, not by type identity

Phase 48's central achievement — avoiding Rust's orphan rule and avoiding the implicit-priority complexity that Swift/C# extension methods eventually grew — depends entirely on extension never affecting layout or dispatch tables. That property only holds because extension sites are open and plural while carrying zero structural authority over the type.

extends is the opposite by necessity: a type's field layout and vtable chain must be resolved once, deterministically, at one location — that is what makes monomorphization and static layout computation possible at all.
3. Why coherence-free extension does not survive unification

Phase 48 (§ "final design position") does not need a global coherence rule (no orphan rule, no priority annotations between extensions) because extension dispatch is static, per-call-site name resolution against a monomorphized target — never dictionary/vtable passing. There is no single global truth about "the" implementation of a method for a type that needs protecting across modules, because there isn't supposed to be one.

If extension and extends were unified, a generic extension declared in a third-party module could plausibly:

- add conformance to an interface (implements-like)
- participate in a vtable chain
- affect field layout

At that point the coherence-free property no longer holds — two modules could declare conflicting structural extensions of the same type, and nothing in the current design specifies which one wins, because "which one wins" was never a question extension was built to answer. Reopening it means reopening the orphan-rule problem Phase 48 deliberately avoided.
4. Precedent: Swift already ran this experiment

Swift's extension can both add methods and add protocol conformance:

extension Dog: Comparable { ... }

This is documented, real-world evidence of what happens when the "open, plural, no structural authority" mechanism is allowed to also carry "closed, structural" responsibilities:

    Retroactive conformance — two modules declaring conflicting conformances for the same type via extension is a known, long-discussed coherence problem in the Swift ecosystem, without a fully satisfying general solution.
    Conditional conformance (extension Array: Equatable where Element: Equatable) had to be designed as an entirely separate sub-feature to bring generics into conformance-bearing extensions — which is, in effect, "generics for the closed/structural case," arrived at independently from ordinary method-adding extensions.
    Even Swift, having gone further than TypedNative in blurring this line, still does not allow extension to add stored properties — i.e. even there, the line stops exactly where Phase 48 already drew it: extension never touches layout.

Conclusion: the two responsibilities (open behavior association vs. closed structural definition) resist unification even in a language that deliberately tried to merge them. TypedNative should not re-run this experiment starting from a design that already avoids the problem.
5. Decision

`extension` and `extends` remain two distinct constructs.

Both may carry generic parameters and `where`-style constraints,
using the same surface vocabulary (generic parameter lists,
`where T.Implements(...)`, const-generic predicates).

`extends` remains closed/single-site: resolved once, at the type's
own point of definition, and continues to determine layout and
vtable chain exactly as before Phase 48b.

`extension` remains open/plural: resolved by lexical module scope,
per Phase 48, and continues to add no field and no vtable slot.

The shared vocabulary is intentional reuse of surface syntax and inference machinery — not evidence that the two should become one mechanism.
6. Generic extends — the actual feature being asked for

What the original question is really asking for already has a clean, narrow answer: inheritance/composition should be able to carry generic parameters and constraints, the same way extension blocks do. This is Phase 48b's actual scope.
6.1 Generic parameters on extends

class SortedList<T> extends List<T>
where T.Implements(Comparable)
{
    ...
}

Interpretation, directly mirroring Phase 48 §2–§6:

class generic:
    T

base pattern:
    List<T>

constraint:
    T.Implements(Comparable)

T is declared once, by the type itself, at its single declaration site — unlike extension<T>, there is no receiver-pattern inference step, because there is only ever one declaration to resolve. The generic parameter is simply the class's own generic parameter, reused in the base-type expression.
6.2 Const-generic base patterns

Reusing the const-generic predicate contract already established (Phase 48 §7–§9, Phase 54 §23):

class SquareMatrixView<T, const N: usize>
extends MatrixView<T, N, N>
where N > 0
{
    ...
}

Base-pattern unification follows the same rule as Phase 48 §9 (repeated generic parameters express equality structurally) — MatrixView<T, N, N> requires a single N satisfying both dimensions, exactly as mat<T, N, N> did for extension.
6.3 Conditional structural constraints are checked once, not per call site

This is the key semantic difference from extension, and it must be stated explicitly to avoid confusion:

extension's `where` clause
    controls per-call applicability — a candidate may or may not
    apply to a given receiver at a given call site, and multiple
    extensions may coexist as candidates for the same type

extends' `where` clause
    controls whether the TYPE ITSELF is well-formed — checked once,
    at the type's own definition/instantiation, never re-evaluated
    per call site, and there is exactly one base — no candidate set,
    no ambiguity resolution

SortedList<Foo> where Foo does not implement Comparable is not "a missing candidate" (Phase 48 §5's model) — it is a type that fails to exist. The diagnostic differs accordingly:

error: `SortedList<Foo>` requires `Foo` to implement `Comparable`

note: constraint declared on `class SortedList<T> extends List<T>`

versus Phase 48 §5's:

error: method `contains` is not available for `Array<Foo>`

note: candidate extension requires:
      Foo implements Comparable

The first is a type-formation error; the second is a method-lookup availability note. They must not be collapsed into the same diagnostic category despite superficially similar wording.
6.4 No ambiguity model needed

Because extends has exactly one base per type, Phase 48 §10's "no implicit specialization priority" and §35's "candidate ambiguity" have no equivalent here — there is nothing to disambiguate. A type either has one well-formed base (constraints satisfied) or it is ill-formed. This is a simplification, not a gap: it falls out directly from §3's core distinction (single site vs. multiple sites).
7. What is explicitly reused from Phase 48

reused unchanged:
    generic parameter list syntax  <T, const N: usize>
    `where T.Implements(Interface)` predicate spelling
    const-generic predicate grammar (==, !=, <, <=, >, >=, &&, ||, !)
    repeated-generic-parameter structural equality in base patterns
    CompilationInstanceId as an implementation-level addition to
        identity, not part of nominal identity (Phase 44 §10.2,
        already the model Phase 48 §13 follows)

NOT reused / explicitly different:
    candidate collection / ambiguity resolution (§6.4 — not applicable)
    module-scoped activation via import (extends is not import-activated;
        it is resolved once at the type's own declaration, in whichever
        module that declaration lives)
    "extension does not imply implements" (Phase 48 §32) has no
        counterpart question here — extends with a constraint that
        happens to require interface conformance on T does not
        itself grant conformance to anything; it only gates whether
        the type exists

8. Interaction with Phase 48's extension for the same generic type

A generic class using generic extends still receives extension normally, per Phase 48's existing rules — the two coexist without special-casing:

class SortedList<T> extends List<T>
where T.Implements(Comparable)
{
    ...
}

extension<T> SortedList<T> {
    function median(read self): read T {
        ...
    }
}

extension<T> SortedList<T> follows Phase 48 in full — module-scoped activation, candidate collection, ambiguity rules — completely independent of the constraint that gated SortedList<T>'s own existence. No new interaction rule is needed: extends-level constraints are already satisfied by the time any SortedList<T> value exists for extend to be called against.
9. Required tests

Generic extends — base type parameter
    class Box<T> extends Container<T> { ... }
    T flows from the class's own generic parameter, no receiver
    inference step.

Const-generic extends
    class FixedBuffer<T, const N: usize> extends Buffer<T, N> { ... }

Constrained extends — well-formedness, not candidacy
    class SortedList<T> extends List<T> where T.Implements(Comparable)
    SortedList<Foo> with Foo not implementing Comparable is a
    type-formation error, not a missing-candidate diagnostic.

Repeated generic parameter in base pattern
    class SquareMatrixView<T, const N: usize>
        extends MatrixView<T, N, N>

extends does not gain a candidate/ambiguity model
    Two `extends` declarations for the same class are not "candidates" —
    a class has exactly one base; a second `extends` on the same
    declaration is a syntax/redeclaration error, not an ambiguity.

extends and extension coexist without special interaction
    A generic class with constrained `extends` still receives
    ordinary Phase 48 `extension` blocks, unaffected by the extends-level
    constraint.

extension still does not imply structural conformance
    Phase 48 §32 invariant re-tested unchanged in the presence of
    generic extends.

10. Decisions to freeze

1. `extension` and `extends` remain two distinct constructs; Phase 48b
   does not unify them.

2. Both may declare generic parameters and `where`-style constraints,
   using Phase 48's surface vocabulary.

3. `extends` constraints are checked once, at the type's own
   declaration/instantiation — never per call site, never producing
   a candidate set.

4. A type whose `extends` constraint is not satisfied by its
   substituted arguments is ill-formed (type-formation error), not
   "missing a candidate."

5. `extends` introduces no ambiguity/candidate-collection model —
   Phase 48 §10/§35 have no counterpart here, by construction (single
   base per type).

6. `extends`-level constraints and `extension`-level constraints are
   fully independent; satisfying one does not imply or interact with
   the other beyond ordinary substitution.

7. The coherence-free property of `extension` (Phase 48, no orphan rule
   needed) depends on `extension` never gaining structural/layout
   authority. Generic `extends` must not be routed through the
   `extension` mechanism, precisely to preserve that property.

11. Non-goals

- extension gaining the ability to add fields or vtable slots
- extends gaining module-scoped multiple-activation semantics
- a unified `ExtensionDeclId`-style identity shared between extends
  and extension
- retroactive/third-party structural conformance via extension
  (rejected outright — see §4, Swift precedent)

