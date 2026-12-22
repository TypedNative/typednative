# TypedNative Design — Phase 48
## Generic Methods / Generic Extensions

**Status:** Draft Design — Revision 2  
**Phase:** 48 — provisional draft identifier, not a frozen roadmap entry.
**Dependency:** [Fixed Arrays + Const Generics (adopted Phase 54 draft)](typednative_phase_47_fixed_arrays_const_generics.md),
whose historical identifier 47 survives only in the filename and conflicts with
the frozen async Phase 47. “Phase 47 const generics” below means that feature,
now adopted as **Phase 54**, not Async/Parallel.

**Authority:** This document proposes a future migration. Until frozen with
changelog, revision and roadmap updates, Phases 24/43 remain authoritative.
Their module-import activation rule is not silently superseded by this draft.
Ellipsis examples are schematic; existing TypedNative spelling is preserved.

**Revision 2:** preserves lookup tiers, tightens generic eligibility/object
safety, and reuses the existing Implements predicate for method constraints.  
**Cross-phase alignment required:** Phase 24 and Phase 43

---

# 1. Objective

Phase 48 generalizes TypedNative's existing method and extension system without introducing a second extension mechanism.

The established vocabulary remains:

```text
extends
    inheritance/composition

implements
    explicit nominal conformance

extension
    behavior association
```

Phase 48 adds:

```text
generic methods
generic extension blocks
const-generic extension blocks
conditional extensions
named extensions
exportable/importable extensions
definition-site generic resolution
```

The core idea is:

> `extension` remains the single language construct for associating behavior with a type. Phase 48 makes that association generic, constrained, and optionally nameable/importable.

---

# 2. Basic generic extension

```tn
extension<T> Box<T> {
    function map<U>(
        read self,
        mapper: function(read T) -> U
    ): Box<U> {
        ...
    }
}
```

Interpretation:

```text
extension generic:
    T

receiver pattern:
    Box<T>

method generic:
    U
```

The receiver determines `T`. Every extension-level generic parameter must
be inferable by structural receiver matching. A parameter appearing only in
constraints or return types is rejected as unconstrained; it belongs on the
method instead. This also applies to qualified extension calls.

Method arguments and contextual typing determine `U`.

---

# 3. Generic parameter scopes

Generic parameters declared by an `extension` block are available to every method inside it.

```tn
extension<T, const N: usize> Array<T, N> {
    ...
}
```

A method may declare additional generic parameters:

```tn
extension<T, const N: usize> Array<T, N> {
    function map<U>(
        read self,
        mapper: function(read T) -> U
    ): Array<U, N> {
        ...
    }
}
```

The method may not redeclare a generic name owned by the enclosing extension.

Invalid:

```tn
extension<T> Box<T> {
    function map<T>(...) {
        ...
    }
}
```

Diagnostic:

```text
error: generic parameter `T` is already declared by the enclosing extension
```

This prevents generic shadowing between receiver-level and method-level parameters.

---

# 4. Generic method inference

Inference proceeds receiver-first.

Given:

```tn
extension<T> Box<T> {
    function map<U>(
        read self,
        mapper: function(read T) -> U
    ): Box<U> {
        ...
    }
}
```

and:

```tn
let box: Box<User>
let names = box.map(to_name)
```

resolution conceptually performs:

```text
receiver:
    Box<User>

match against:
    Box<T>

infer:
    T = User

argument:
    to_name: function(read User) -> string

infer:
    U = string
```

Result:

```text
Box<string>
```

Normative order:

```text
1. resolve receiver type
2. collect visible candidates
3. match receiver pattern
4. infer extension TypeSubsts / ConstSubsts
5. check extension constraints
6. infer method TypeSubsts / ConstSubsts
7. check method constraints
8. check receiver access
9. apply explicit overload resolution if applicable
10. require one unambiguous target
```

---

# 5. Extension constraints

Constraints declared on the extension control whether the entire extension is applicable.

```tn
extension<T: Comparable> Array<T> {
    function contains(
        read self,
        value: read T
    ): bool {
        ...
    }
}
```

This does **not** mean the declaration is invalid for other `Array<T>` instantiations.

Instead:

```text
Array<Foo>
```

simply does not receive this candidate unless:

```text
Foo implements Comparable
```

Preferred diagnostic:

```text
error: method `contains` is not available for `Array<Foo>`

note: candidate extension requires:
      Foo implements Comparable
```

A rejected constrained candidate should not be reduced to a generic "method not found" when the compiler has more precise information.

---

# 6. Method-level constraints

A method may add constraints that affect only itself.

```tn
extension<T> Array<T> {
    function len(read self): usize {
        ...
    }

    function contains(
        read self,
        value: read T
    ): bool
    where T.Implements(Comparable)
    {
        ...
    }
}
```

Then:

```text
len
    available for all matching Array<T>

contains
    available only when T satisfies Comparable
```

`where T.Implements(Comparable)` reuses the existing nominal-satisfaction
predicate (see `tests/meta/predicate_implements.tn`). Header bounds retain
`<T: Comparable>`. Do not redeclare outer T on the method or model an interface
as a compiler-derived property. This draft extends where-clause availability
to methods; it does not introduce another conformance-predicate spelling.

Final applicability is:

```text
ExtensionPredicates
AND
MethodPredicates
```

---

# 7. Const-generic extensions

Phase 47 const generics participate naturally.

```tn
extension<T, const N: usize> Array<T, N> {
    function map<U>(
        read self,
        mapper: function(read T) -> U
    ): Array<U, N> {
        ...
    }
}
```

A method may add new const parameters:

```tn
extension<T, const N: usize> Array<T, N> {
    function resize<const M: usize>(
        read self,
        fill: T
    ): Array<T, M>
    where T.Copyable
    {
        ...
    }
}
```

Here:

```text
T, N
    inferred from receiver

M
    method-level const generic
```

---

# 8. Const predicates

Conditional extensions may use const-generic predicates:

```tn
extension<T, const N: usize> Array<T, N>
where N > 0
{
    function first(read self): read T {
        return self[0]
    }
}
```

Use the bounded predicate/normalization contract in §23 of the const-generics
draft. Symbolic predicates may be deferred in definition-site HIR, but must
be validated after substitution. Visibility never proves applicability.

Candidate operators:

```text
==
!=
<
<=
>
>=
&&
||
!
```

over const expressions already legal in the const-generic system.

Examples:

```tn
where N > 0
```

```tn
where R == C
```

```tn
where N >= 2 && N <= 16
```

Method lookup must not execute arbitrary user code merely to select candidates.

---

# 9. Receiver-pattern relations

Repeated generic parameters in the receiver pattern express equality constraints structurally.

```tn
extension<T, const N: usize> mat<T, N, N> {
    function trace(read self): T {
        ...
    }
}
```

Matches:

```text
mat<f32, 4, 4>
```

with:

```text
T = f32
N = 4
```

Does not match:

```text
mat<f32, 3, 4>
```

because no single `N` satisfies both dimensions.

This is receiver-pattern unification, not specialization.

---

# 10. No implicit specialization priority

A narrower receiver pattern does not automatically override a broader one.

Example:

```tn
extension<T, const R: usize, const C: usize>
mat<T, R, C>
{
    function trace(read self): T {
        ...
    }
}
```

and:

```tn
extension<T, const N: usize>
mat<T, N, N>
{
    function trace(read self): T {
        ...
    }
}
```

For:

```text
mat<f32, 4, 4>
```

both may be applicable.

Phase 48 does not define:

```text
more specific receiver wins
```

If both remain candidates:

```text
ambiguity error
```

unless they are deliberately related through the existing explicit overload mechanism.

---

# 11. Explicit overloads remain authoritative

Same-name methods do not become overload groups automatically.

This remains true inside generic extensions.

The existing principle remains:

```text
same name != overload
```

If overload behavior is intended, the programmer must use an explicit overload group.

Generic extension applicability filters candidates.

Overload ranking happens only within an explicit overload group.

---

# 12. Receiver access

Existing receiver modes remain part of the method contract:

```tn
read self
write self
move self
```

Example:

```tn
extension<T> Array<T> {
    function inspect(read self) {
        ...
    }

    function mutate(write self) {
        ...
    }

    function consume(move self) {
        ...
    }
}
```

Access mode participates in candidate validity.

Phase 48 does not introduce a ranking rule such as:

```text
move > write > read
```

to resolve extension ambiguity.

Ties remain errors.

---

# 13. Extension identity

Conceptually:

```text
ExtensionDeclId =
    PackageInstanceId
    + ModuleId
    + LocalExtensionDefId
```

Methods belong to the extension declaration:

```text
MethodDeclId =
    ExtensionDeclId
    + LocalMethodDefId
```

A concrete method instance is identified by:

```text
MethodInstanceId =
    MethodDeclId
    + ExtensionTypeSubsts
    + ExtensionConstSubsts
    + MethodTypeSubsts
    + MethodConstSubsts
```

Example:

```text
Array<i32, 4>.map<string>
```

contains:

```text
ExtensionTypeSubsts:
    T = i32

ExtensionConstSubsts:
    N = 4

MethodTypeSubsts:
    U = string
```

Physical code generation may additionally include `CompilationInstanceId`.

---

# 14. Named extensions

A named extension has declaration identity.

```tn
extension JsonString for string {
    function parse(read self): Json {
        ...
    }
}
```

`JsonString` is not:

```text
a runtime object
a value
a data type
a constructor
an interface
a conformance relation
```

Its purpose is:

```text
import identity
qualification
diagnostics
reflection metadata
incremental compilation identity
```

---

# 15. Named generic extensions

Named extensions may be generic:

```tn
extension<T> BoxMethods for Box<T> {
    function map<U>(
        read self,
        mapper: function(read T) -> U
    ): Box<U> {
        ...
    }
}
```

Const-generic:

```tn
extension<T, const N: usize>
FixedArrayMethods for Array<T, N>
{
    function map<U>(
        read self,
        mapper: function(read T) -> U
    ): Array<U, N> {
        ...
    }
}
```

Conditional:

```tn
extension<T, const N: usize>
NonEmptyArrayMethods for Array<T, N>
where N > 0
{
    function first(read self): read T {
        return self[0]
    }
}
```

Shape-specific:

```tn
extension<T, const N: usize>
SquareMatrixMethods for mat<T, N, N>
{
    function trace(read self): T {
        ...
    }
}
```

---

# 16. Exported extensions

The module system already uses:

```tn
export
```

for declarations made available outside the module.

Phase 48 therefore uses:

```tn
export extension<T> BoxMethods for Box<T> {
    ...
}
```

not:

```tn
public extension ...
```

A named extension is externally importable only when exported.

Having a name alone does not grant external visibility.

---

# 17. Anonymous extensions

Anonymous extensions remain valid:

```tn
extension string {
    function internal_parse(read self): Json {
        ...
    }
}
```

Normative rule:

> An anonymous extension participates only in method resolution in the module in which it is declared.

It has no importable declaration name. Under the proposed migration,
`export extension Receiver { ... }` is rejected with a diagnostic requesting a
named extension. Existing exported anonymous blocks must be migrated as in
§42, never silently made private.

No new `private` keyword is necessary.

---

# 18. Named but non-exported extensions

A named extension may still be module-local:

```tn
extension JsonString for string {
    ...
}
```

The name can be useful for:

```tn
JsonString.parse(text)
```

inside the declaring module.

But external modules cannot import it because it is not exported.

Thus three concepts remain separate:

```text
name
    declaration identity

export
    external visibility

import
    activation in another module
```

---

# 19. Explicit extension activation

The extension set active in a module is:

```text
ActiveExtensions(ModuleId)
    =
    LocallyDeclaredExtensions(ModuleId)
    ∪
    ExplicitlyImportedExtensionDecls(ModuleId)
```

The set is keyed by:

```text
ExtensionDefId
```

not by imported spelling.

---

# 20. Import behavior

Normative table:

| Situation | Participates in method lookup? |
|---|---:|
| extension declared in current module | yes |
| explicit import of named exported extension | yes |
| explicit import with alias | yes, same declaration |
| import only the containing module | no |
| transitive import through another module | no |
| reexport | unsupported |
| wildcard/glob import | unsupported |

Phase 48 reuses Phase 43 identity/export/alias rules but proposes a source-breaking activation migration, as specified in §§41–44. Reexports and wildcards remain rejected.

---

# 21. Alias identity

Aliases preserve declaration identity.

Conceptually:

```tn
import formatting.JsonString as JsonExt
```

does not create a new extension.

Both names refer to the same:

```text
ExtensionDefId
```

Therefore the same extension imported under different aliases must not create duplicate method candidates.

---

# 22. No reexports

Phase 48 does not add extension reexports.

Existing module-system rules remain:

```text
reexport unsupported
```

A module importing an extension does not become a new export origin for it.

---

# 23. No wildcard imports

Phase 48 does not add wildcard/glob imports.

Existing module-system rules remain:

```text
wildcard import unsupported
```

Therefore there is no special rule saying wildcard imports "do not activate extensions":

> the import form itself does not exist.

---

# 24. Explicit qualified call

A named extension may be selected explicitly:

```tn
JsonString.parse(text)
```

This fixes the extension declaration being used.

It does **not** bypass normal checks. A visible exported extension can also
be selected through an imported module, for example
`formatting.StringFormatting.pretty_print(text)`, without activating its
methods for receiver-dot lookup. Non-exported extensions remain inaccessible.

The compiler still validates:

```text
receiver compatibility
read/write/move
extension generic inference
extension predicates
method generic inference
method predicates
arguments
```

---

# 25. Generic definition environment

Generic bodies use the lexical resolution environment of their definition.

Normative rule:

> Generic instantiation preserves the extension/import environment of the defining module. Imports from the caller do not add method candidates to the instantiated generic body.

This applies to:

```text
generic functions
generic methods
generic extension methods
generic default implementations where relevant
```

---

# 26. Why definition-site resolution matters

Without this rule:

```text
same generic definition
+
same concrete substitutions
+
different caller imports
=
different method target
```

would be possible.

Phase 48 rejects that semantic model.

Caller imports must not alter library internals during monomorphization.

---

# 27. Definition environment model

Conceptually:

```text
GenericDefinitionEnvironment =
    DefiningModuleId
    + lexical declarations
    + active extensions
    + visible interfaces
    + visible functions / overload groups
    + other resolution state required by HIR
```

Instantiation receives:

```text
GenericDefinitionEnvironment
+
TypeSubsts
+
ConstSubsts
```

The caller supplies substitutions and arguments.

It does not supply additional extension candidates for the generic body.

---

# 28. Visibility and applicability are separate

Importing an extension into the generic definition's module does not prove that it applies to every generic `T`.

Invalid in general:

```tn
function process<T>(
    read value: T
) {
    value.parse()
}
```

merely because the module imported an extension for `string`.

The compiler must prove:

```text
receiver pattern matches
AND
constraints hold
```

Visibility only makes the declaration eligible for consideration.

It does not prove applicability.

---

# 29. Valid generic example

```tn
interface Named {
    function name(read self): string
}

import formatting.StringFormatting

function print_name<T: Named>(
    read value: T
) {
    let name = value.name()
    name.pretty_print()
}
```

Here:

```text
value.name()
```

is guaranteed by the `Named` constraint.

Its result is known to be:

```text
string
```

The `StringFormatting` extension can therefore be tested against a concrete receiver type.

A competing string extension imported by the caller does not participate inside `print_name`.

---

# 30. Static dispatch

Generic extension calls remain statically resolved.

After semantic resolution:

```tn
value.method(args)
```

must bind to a concrete declaration/instance before backend lowering.

No runtime extension lookup is introduced by Phase 48.

---

# 31. Interface methods and dynamic dispatch

Generic interface methods may be used through static generic constraints.
Phase 27 object safety is unchanged: an interface containing a generic method
cannot be converted to a dynamic interface value (E2506), even if the caller
intends to invoke only another non-generic method. This restriction applies
when forming the interface value, not only at the generic method call.

Phase 48 adds no generic virtual dispatch or unbounded family of vtable slots.

---

# 32. `extension` does not imply `implements`

This remains unchanged.

```tn
interface Printable {
    function print(read self)
}
```

and:

```tn
extension User {
    function print(read self) {
        ...
    }
}
```

do not imply:

```text
User implements Printable
```

Conformance remains explicit.

---

# 33. Library evolution

Explicit extension imports reduce ambient changes but do not eliminate compatibility risks.

| Change | Typical effect |
|---|---|
| add new exported extension not imported by consumer | normally compatible |
| add method to extension not imported by consumer | no effect |
| add method to extension already imported | may create ambiguity |
| remove method from imported extension | breaking |
| rename exported extension | breaking for imports |
| strengthen extension constraint | potentially breaking |
| weaken extension constraint | may introduce new candidate |
| change receiver pattern | potentially breaking |
| change receiver access | potentially breaking |

The specification must not state that adding extension behavior is universally source-compatible.

---

# 34. Resolver model

Phase 48 should conceptually separate inherent methods from extension declarations.

Recommended model:

```text
InherentMethodTable
    Map<(TyId, Symbol), Candidates>

ExtensionRegistry
    Map<ExtensionDefId, ExtensionDecl>

ModuleExtensionScope
    Map<ModuleId, Set<ExtensionDefId>>
```

Lookup:

```text
methods(receiver, module) =
    inherent(receiver)
    +
    applicable(
        ModuleExtensionScope[module],
        receiver
    )
```

This replaces the assumption that extension methods are globally attached to a type independently of module scope.

---

# 35. Candidate ambiguity

If two distinct active extensions produce applicable methods for the same call:

```text
ambiguity
```

Example:

```tn
import json.JsonString
import xml.XmlString

text.parse()
```

If both are valid:

```text
error: ambiguous extension method `parse`
```

No implicit tie-break based on:

```text
import order
lexical proximity
receiver specificity
constraint specificity
package order
access strength
```

Explicit qualification resolves origin:

```tn
JsonString.parse(text)
```

---

# 36. Phase 24 — decisions preserved

Phase 48 must preserve these Phase 24 decisions:

```text
1. `implements` is explicit nominal conformance.
2. `extension` adds behavior only.
3. `extension` does not create conformance.
4. receiver access is contract-significant.
5. method dispatch remains static for this model.
6. overload groups are explicit.
7. ambiguity is diagnosed, never silently resolved.
```

These are not reopened by Phase 48.

---

# 37. Phase 24 — required alignment

Phase 24's conceptual extension storage/lookup must be revised.

An older model equivalent to:

```text
MethodTable = Map<(TyId, Symbol), DefId>
```

is insufficient for module-local extension activation.

Required conceptual replacement:

```text
ExtensionRegistry
    Map<ExtensionDefId, ExtensionDecl>

ModuleExtensionScope
    Map<ModuleId, Set<ExtensionDefId>>
```

The Phase 24 wording should no longer imply:

```text
declaring `extension T` globally registers methods on T for every module
```

Instead:

```text
`extension` declares behavior associated with receiver pattern T.

That declaration participates in method lookup only where it is:
- locally declared, or
- explicitly imported as an extension declaration.
```

Anonymous extension:

```text
automatically active in declaring module only
```

Named exported extension:

```text
active externally only after explicit import
```

---

# 38. Phase 24 — method lookup alignment

The broad lookup model can remain, but "extension methods" must mean **active extension methods**.

Conceptually:

```text
1. inherent/direct AND applicable active extension methods (same tier)
2. methods contributed by explicit `implements`
3. UFCS/free-function candidates where already supported
```

Inherent methods do not acquire priority over active extensions. Distinct
applicable candidates within their shared first tier are ambiguous. Explicit
overload groups retain Phase 24 specificity ranking inside the group only.

Any Phase 24 algorithm that collects all extensions associated with the receiver globally must be updated.

---

# 39. Phase 24 — overload alignment

No change to the explicit-overload principle.

Generic extensions must not create implicit overload groups.

The Phase 24 rule:

```text
same name != overload automatically
```

remains authoritative.

Receiver-pattern or constraint specificity only filters applicability.

It does not create hidden overload ranking outside an explicit overload group.

---

# 40. Phase 43 — decisions preserved

Phase 48 must align with these existing module-system decisions:

```text
1. `export` is the declaration-export keyword.
2. `public` is not introduced for extension export.
3. reexports are unsupported.
4. wildcard/glob imports are unsupported.
5. explicit aliases preserve declaration identity.
```

Phase 48 must not reintroduce rejected module features merely to support extensions.

---

# 41. Phase 43 — required semantic revision

Phase 48 deliberately changes one extension-specific behavior:

```text
importing the module that contains an extension
```

must no longer automatically activate that extension.

Previous conceptual behavior:

```text
import formatting.user

→ exported extensions declared by formatting.user may participate
  in method lookup
```

Revised behavior:

```text
import formatting.user

→ ordinary module/name visibility only
→ does not activate extension declarations merely because they exist there
```

Explicit activation requires importing the extension declaration:

```tn
import formatting.user.UserDebug
```

Then:

```text
UserDebug becomes lexically visible
AND
ExtensionDefId(UserDebug) enters ActiveExtensions(current_module)
```

This is a normative migration.

---

# 42. Phase 43 — migration example

Old style:

```tn
export extension User {
    function debug(read self): string {
        ...
    }
}
```

Consumer:

```tn
import formatting.user

user.debug()
```

Phase 48-compatible export:

```tn
export extension UserDebug for User {
    function debug(read self): string {
        ...
    }
}
```

Consumer:

```tn
import formatting.user.UserDebug

user.debug()
```

The exact path grammar remains governed by Phase 43.

The semantic requirement is that the imported entity is the extension declaration itself.

---

# 43. Phase 43 — why this migration is intentional

Extension imports alter method resolution.

Therefore activation should be explicit at declaration granularity.

Benefits:

```text
method availability is inspectable from explicit imports

new extension declarations do not silently affect existing consumers

generic definition environments capture a precise extension set

ambiguity diagnostics identify concrete imported declarations

extension dependencies become explicit
```

This is more predictable than broad module import side effects.

---

# 44. Changelog requirements

Freezing Phase 48 requires explicit changelog entries.

## Phase 24

Record:

```text
Extension lookup revised from globally type-attached visibility
to module-local activation.

Phase 48 adds generic and named extensions.

Static dispatch, explicit conformance, receiver access, and
explicit overload rules remain unchanged.
```

## Phase 43

Record:

```text
Importing a containing module no longer activates its extensions.

Named exported extensions must be imported explicitly to participate
in method lookup.

No change to the prohibition of reexports and wildcard imports.
```

## Phase 48

Record:

```text
Introduces generic methods, generic `extension`, constraints,
named extensions, explicit extension activation, and
definition-site generic resolution environment.
```

---

# 45. Implementation representation

Suggested semantic declaration:

```text
ExtensionDecl {
    def_id: ExtensionDefId,
    name: Option<Symbol>,
    module: ModuleId,
    exported: bool,
    generics: GenericParams,
    receiver_pattern: TyPattern,
    predicates: Predicates,
    methods: List<MethodDefId>,
}
```

Per-module resolution state:

```text
ModuleResolutionEnv {
    active_extensions: Set<ExtensionDefId>,
    ...
}
```

Generic definitions preserve:

```text
definition_resolution_env: ResolutionEnvId
```

Method resolution receives that environment explicitly.

---

# 46. Import processing

When name resolution processes an explicit import whose target is an exported named extension:

```text
1. resolve declaration
2. bind lexical import name or alias
3. preserve ExtensionDefId
4. add ExtensionDefId to ActiveExtensions(current_module)
```

Alias import changes only lexical spelling.

It does not clone the extension.

---

# 47. Generic HIR requirement

Generic HIR must not resolve method calls against the caller's extension environment.

Two acceptable implementation strategies are:

```text
A. resolve extension candidate origin at definition time as far as possible
```

or:

```text
B. store the definition-site ResolutionEnvId for delayed resolution
   after concrete substitutions become known
```

Required invariant:

```text
caller imports never add new candidates to a generic body
```

---

# 48. Required tests

The Phase 48 test suite must cover:

### Generic method inference

```tn
extension<T> Box<T> {
    function map<U>(...): Box<U> { ... }
}
```

Receiver determines `T`; method arguments determine `U`.

### Const generic extension

```tn
extension<T, const N: usize> Array<T, N> { ... }
```

Receiver determines `N`.

### Block constraint

Candidate unavailable when extension-level predicate fails.

### Method constraint

Only the constrained method is unavailable.

### Receiver pattern

```tn
mat<T, N, N>
```

matches only square matrices.

### No implicit specialization

General and square-matrix extensions declaring the same applicable method produce ambiguity.

### Explicit overload compatibility

Generic methods remain compatible with the existing explicit overload-group mechanism.

### Anonymous locality

Anonymous extension works only in the declaring module.

### Named local extension

Can be qualified locally but not imported externally.

### Named exported extension

Can be explicitly imported and becomes active.

### Containing-module import

Does not activate extensions.

### Alias identity

Alias activates the same `ExtensionDefId`, not a duplicate.

### Reexport

Existing Phase 43 rejection remains.

### Wildcard

Existing Phase 43 rejection remains.

### Definition-site generic environment

Caller extension imports do not alter method resolution inside a generic definition.

### Generic applicability

A visible extension that cannot be proven applicable to `T` does not make the generic body valid.

---

# 49. Diagnostics

Examples:

```text
error: method `contains` is not available for `Array<Foo>`

note: candidate extension requires:
      Foo implements Comparable
```

```text
error: call to `parse` is ambiguous

candidate:
    JsonString.parse(string)

candidate:
    XmlString.parse(string)

help: qualify the extension explicitly
```

```text
error: method `first` is not available for `Array<i32, 0>`

note: `NonEmptyArrayMethods` requires:
      N > 0

note: inferred N = 0
```

```text
error: generic parameter `T` is already declared by the enclosing extension
```

---

# 50. Decisions to freeze

Strong candidates:

```text
1. `extension` remains the only behavior-association construct.

2. `extension<...>` declares generic parameters for a receiver family.

3. Methods may introduce additional type/const generic parameters.

4. Method generic names may not shadow extension generic names.

5. Extension constraints control applicability, not declaration validity.

6. Method constraints affect only that method.

7. Receiver patterns may express equality through repeated generic parameters.

8. More specific receiver patterns do not gain implicit priority.

9. Same-name methods do not form overloads automatically.

10. Existing explicit overload groups remain authoritative.

11. Receiver access remains part of applicability.

12. Named extensions are declaration identities, not runtime values/types.

13. Named extension does not imply export.

14. Only named exported extensions may be imported externally.

15. Anonymous extensions are active only in the declaring module.

16. Explicit extension import activates it in the current module.

17. Alias imports preserve ExtensionDefId.

18. Importing only the containing module does not activate extensions.

19. Transitive imports do not activate extensions.

20. Reexports remain unsupported.

21. Wildcard/glob imports remain unsupported.

22. Generic instantiation preserves definition-site resolution environment.

23. Caller imports never add extension candidates inside generic bodies.

24. Visibility and applicability are independent.

25. Generic extension calls remain statically resolved and monomorphized.
```

---

# 51. Open / deferred topics

Not frozen by Phase 48:

```text
generic virtual/interface-object dispatch
specialization
negative extension constraints
arbitrary comptime execution during method lookup
extension fields/state
reexports
wildcard extension activation
package-wide ambient extensions
implicit cross-module extension discovery
priority annotations between extensions
runtime extension lookup
```

---

# 52. Final design position

Phase 48 preserves the TypedNative vocabulary:

```text
extends
    inheritance/composition

implements
    explicit nominal conformance

extension
    behavior association
```

and evolves `extension` into a generic, constrained mechanism:

```tn
extension<T, const N: usize> Array<T, N> {
    function map<U>(...): Array<U, N> {
        ...
    }
}
```

Conditional availability:

```tn
extension<T, const N: usize> Array<T, N>
where N > 0
{
    function first(read self): read T {
        ...
    }
}
```

Named/exported extension:

```tn
export extension<T> BoxMethods for Box<T> {
    ...
}
```

Explicit external activation:

```tn
import module.BoxMethods
```

The key lookup rule becomes:

```text
extension candidates =
    locally declared extensions
    +
    explicitly imported extension declarations
```

The key generic rule becomes:

```text
generic bodies preserve the resolution environment of their definition
```

not:

```text
generic bodies inherit extension imports from callers
```

---

# 53. Mandatory cross-phase alignment

Phase 48 is not complete until the older specifications agree with it.

## Phase 24 must be revised to reflect

```text
- extension declarations have stable identity;
- extension lookup is module-scoped;
- generic `extension` exists;
- generic methods exist;
- only active extensions participate in lookup;
- explicit overload rules remain unchanged.
```

## Phase 43 must be revised to reflect

```text
- `export` is used for exportable named extensions;
- importing a containing module no longer activates its extensions;
- importing the extension declaration explicitly activates it;
- aliases preserve extension identity;
- reexports remain unsupported;
- wildcard imports remain unsupported.
```

## Roadmap/changelog must state

```text
Phase 48 intentionally changes extension activation semantics
established by the earlier Phase 43 design.

This is a source-level migration and not merely an implementation detail.
```

The project should not leave Phase 24, Phase 43, and Phase 48 describing incompatible extension lookup behavior.


# 54. Revision 2 acceptance additions

- Inherent and active extension candidates share the first Phase 24 tier.
- Explicit overload-group ranking remains unchanged.
- Reject unconstrained block generics and exported anonymous extensions.
- Module-qualified explicit calls do not activate receiver-dot lookup.
- Alias imports deduplicate identity; reexport and wildcard remain rejected.
- Forming a dynamic value of an interface with generic methods reports E2506.
- Reuse T.Implements(I) and test it in method-level where clauses.
- Preserve deferred predicates and definition-site environments in HIR, then
  validate concrete instance obligations before emission.
- Copying resize requires T.Copyable; returned read views retain owner lifetime.
