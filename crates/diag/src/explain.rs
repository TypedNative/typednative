//! The diagnostic-code reference behind `tn explain <CODE>` (Phase 00 rev 5)
//! and the LSP `codeDescription` link (Phase 56 rev 49).
//!
//! The table is curated and covers the emitted diagnostic inventory, including
//! codes selected through forwarding helpers and formatted performance notes.
//! An unknown/unlisted code has no fallback entry or editor `codeDescription`.
//! Entries are ordered by code; `all()` is the `tn explain --list` order.

/// One diagnostic-code explanation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Explanation {
    pub code: &'static str,
    pub title: &'static str,
    /// Plain text, paragraphs separated by a blank line.
    pub body: &'static str,
}

/// The codes with a written explanation, in code order.
pub const EXPLANATIONS: &[Explanation] = &[
    Explanation {
        code: "E0001",
        title: "unexpected character",
        body: "The lexer encountered a character that cannot begin a TypedNative token. Remove it or \
               use the intended punctuation; check for typographic quotes and invisible characters \
               copied into source.",
    },
    Explanation {
        code: "E0002",
        title: "syntax error",
        body: "The parser could not build the item or statement at the caret. The message names \
               the token it expected; common causes are a missing `:`, `;`, `)` or `{`, a \
               misspelled keyword, or a statement in an item position.\n\nFix the token named in \
               the message; later errors in the same item are often consequences and may \
               disappear.",
    },
    Explanation {
        code: "E0003",
        title: "unterminated literal or comment",
        body: "A string, template, character literal or block comment reached its end without the \
               required closing delimiter. Close the construct at its opening label before \
               investigating later parser errors.",
    },
    Explanation {
        code: "E0004",
        title: "malformed numeric literal",
        body: "A number has an invalid digit sequence or underscore placement. Put separators \
               between digits and supply the required digits for the decimal fraction, exponent or \
               chosen base.",
    },
    Explanation {
        code: "E0005",
        title: "invalid base-prefixed number",
        body: "A binary, octal or hexadecimal literal has no digits after its prefix or contains a \
               digit outside that base. Supply valid digits or choose the intended base prefix.",
    },
    Explanation {
        code: "E0006",
        title: "chained range operators",
        body: "The range operator `..` is non-associative, so a chain such as `a..b..c` has no \
               defined grouping. Write a single range or construct the intended nested values \
               explicitly.",
    },
    Explanation {
        code: "E0010",
        title: "unsupported consuming iteration",
        body: "`for move` iteration is not implemented. Iterate with supported read/write access, \
               or explicitly transfer an owned value outside the iteration instead of assuming \
               elements are consumed.",
    },
    Explanation {
        code: "E0011",
        title: "unsupported consuming pattern",
        body: "A pattern requests consumption with `move` while the partial-moves feature is disabled. \
               Consuming patterns in `if let`, `while let` and `match` require \
               `semantics.partial_moves` in `package.tn.json`, or `--partial-moves`. Enable the \
               feature and satisfy its ownership checks, or use a non-consuming pattern.",
    },
    Explanation {
        code: "E0012",
        title: "projected move requires partial moves",
        body: "A `let move` binding whose right-hand side is a field or element is a projected \
               move. It is accepted only when the package enables the partial-moves extension \
               (`semantics.partial_moves` in `package.tn.json`, or `--partial-moves`).\n\nBind the \
               whole value instead, or enable the extension and make sure no other live access \
               uses the moved part.",
    },
    Explanation {
        code: "E0013",
        title: "unsupported C-style loop",
        body: "C-style initializer/condition/update `for` syntax is not part of TypedNative. Use \
               `while`, `loop`, or collection/range iteration and express initialization and \
               updates as ordinary statements.",
    },
    Explanation {
        code: "E0014",
        title: "invalid control-flow condition syntax",
        body: "A control-flow construct has an unsupported condition or extraction spelling. \
               Conditions require parentheses; follow the diagnostic's construct-specific syntax \
               instead of omitting delimiters or using a removed form.",
    },
    Explanation {
        code: "E0015",
        title: "source nesting limit exceeded",
        body: "An expression, statement chain or nested block exceeds the parser's nesting limit. \
               Split the construct into smaller functions or intermediate expressions; repeated \
               parentheses still count as nesting.",
    },
    Explanation {
        code: "E0201",
        title: "cannot find value",
        body: "The name is not bound in this scope and is not a prelude value. Common causes are \
               a missing `import`, a typo, a declaration after the point of use in the same \
               function, or a module-level name that needs an explicit import.\n\nIn the editor the \
               quick fix can add the import or qualify the name when the defining module is \
               known.",
    },
    Explanation {
        code: "E0202",
        title: "cannot find type",
        body: "The type name is not in scope: check the spelling, the import and the module path. \
               A generic path with explicit type arguments can also reach this error when the \
               receiver is not a type; a comparison may need parentheses. A `type` alias cycle is \
               reported here too.",
    },
    Explanation {
        code: "E0203",
        title: "duplicate declaration",
        body: "Two declarations with the same name occupy one namespace in the same scope. Rename \
               one of them or remove the duplicate. A local binding shadows a module-level name \
               instead of producing this error.",
    },
    Explanation {
        code: "E0204",
        title: "duplicate field",
        body: "A record or variant declares the same field name more than once. Rename or remove \
               the duplicate; the earlier declaration note identifies the field it conflicts with.",
    },
    Explanation {
        code: "E0205",
        title: "type used as a value",
        body: "An expression names a type where a runtime value is required. Construct an instance \
               or access an appropriate associated member instead of passing the type declaration \
               itself.",
    },
    Explanation {
        code: "E0206",
        title: "unknown field or tuple element",
        body: "The receiver has no field or tuple element with this name/index. Check its actual \
               type and declared members; a tuple projection must identify an existing element.",
    },
    Explanation {
        code: "E0208",
        title: "unknown enum variant",
        body: "The named enum has no variant with the requested name. Use a variant declared by \
               that enum and check whether the expected type at the pattern or constructor is \
               correct.",
    },
    Explanation {
        code: "E0301",
        title: "type mismatch",
        body: "The value's type does not match the type the context requires. E0301 covers an \
               argument, annotation, return, field initializer, operator operand or pattern where \
               no conversion applies.\n\nLossless numeric widening is implicit; narrowing, a sign \
               change at equal width and an integer/float mismatch need an explicit conversion or \
               a different type. The labels name both types.",
    },
    Explanation {
        code: "E0302",
        title: "unknown member or unsupported operation",
        body: "The operand's type does not provide the field, method or operation used here. Check \
               the receiver, the member name and whether an extension is active at this call \
               site; a builtin operation may also require a particular kind of type (a scalar, \
               pointer or `Slice`).",
    },
    Explanation {
        code: "E0303",
        title: "wrong argument count",
        body: "A function, method, constructor or callable signature received the wrong number of \
               arguments. Match its declared parameters or fields, including any explicitly \
               required receiver argument.",
    },
    Explanation {
        code: "E0304",
        title: "value is not callable",
        body: "The expression before the argument list is not a function or supported callable \
               value. Check for a shadowing binding and call a function member or construct the \
               intended type.",
    },
    Explanation {
        code: "E0305",
        title: "assignment to a non-assignable place",
        body: "The left-hand side cannot be assigned. `const`, a `read` binding (including an \
               unmarked parameter and a `for` element), a variant constant and a type name are not \
               places.\n\nBind a mutable owner with `let`, or move the update to the owner of the \
               value.",
    },
    Explanation {
        code: "E0306",
        title: "type cannot be inferred",
        body: "The checker cannot determine a binding, parameter or generic type from the available \
               context. Add an explicit type annotation or concrete type arguments at the reported \
               declaration or call.",
    },
    Explanation {
        code: "E0307",
        title: "invalid builtin call or enum construction",
        body: "A builtin operation received the wrong argument count, operand type or receiver, or \
               an enum constructor uses an unsupported leading-dot payload form. Check the named \
               operation: for example, pin/unpin take one argument and unpin requires Pinned<T>. \
               Supply the required typed operands or qualify the enum variant with its declared \
               payload.",
    },
    Explanation {
        code: "E0309",
        title: "condition is not boolean",
        body: "A control-flow condition has a type other than `bool`. Compare the value explicitly \
               or use supported conditional extraction; numeric and optional values are not \
               implicit boolean tests.",
    },
    Explanation {
        code: "E0310",
        title: "invalid range bounds",
        body: "A range requires compatible numeric bounds. Replace nonnumeric bounds or make the \
               intended numeric type explicit rather than relying on a range over arbitrary \
               objects.",
    },
    Explanation {
        code: "E0311",
        title: "non-exhaustive match",
        body: "The `match` does not cover every value of the scrutinee's type. Add the missing \
               variants, an `else` arm or a `_` pattern; the compiler lists a missing case. An \
               integer match needs `_` or `else` because its domain is not finite.",
    },
    Explanation {
        code: "E0312",
        title: "break or continue outside a loop",
        body: "`break` and `continue` are valid only inside a loop body. Move the statement into \
               the loop it should affect, or return a value / use a flag instead.",
    },
    Explanation {
        code: "E0313",
        title: "value cannot be printed",
        body: "`print` and `println` require a scalar, `bool`, `string` or a value with a \
               supported formatter. A user struct, enum, class handle, slice or function value has \
               no built-in text form.\n\nFormat its fields explicitly or implement the relevant \
               protocol.",
    },
    Explanation {
        code: "E0314",
        title: "value out of range",
        body: "The integer literal or constant is outside the range of its type (for example `300` \
               in a `u8`, or `-1` in an unsigned type). Use a wider type, a fitting value or an \
               explicit checked conversion. `usize` and `isize` follow the target pointer width.",
    },
    Explanation {
        code: "E0315",
        title: "invalid residual handling syntax",
        body: "A `try` expression does not use one of the supported `else` residual-handling forms. \
               Write the required return, binding or fallback explicitly; the parser does not \
               invent an omitted residual action.",
    },
    Explanation {
        code: "E0316",
        title: "optional has no residual payload",
        body: "An optional's failure case is `none`, which carries no error value to bind. Use an \
               unbound fallback or return action; use a `Result` when failure must carry data.",
    },
    Explanation {
        code: "E0317",
        title: "incompatible residual error type",
        body: "A residual return would propagate an error incompatible with the enclosing \
               function's result type. Convert the error explicitly, for example with \
               `Result.map_error`, before propagating it.",
    },
    Explanation {
        code: "E0401",
        title: "unsupported nested variant pattern",
        body: "The pattern inside an enum payload is deeper than the currently supported binding \
               forms. Bind the payload to variables or a supported tuple, then inspect its nested \
               contents separately.",
    },
    Explanation {
        code: "E0501",
        title: "unreachable statement",
        body: "The preceding statement cannot complete normally, so this statement cannot execute. \
               Remove the dead code or move it to a reachable branch before the return, break or \
               non-returning expression.",
    },
    Explanation {
        code: "E0502",
        title: "missing return path",
        body: "A function requiring a returned value can reach the end of a body on some path. \
               Return a value on every reachable path or change the declared result type \
               appropriately.",
    },
    Explanation {
        code: "E0601",
        title: "invalid MIR projection",
        body: "A MIR field, tuple or index projection disagrees with its base type or layout. This \
               indicates a compiler lowering/rewriting defect; report the source and emitted MIR \
               rather than changing valid field semantics.",
    },
    Explanation {
        code: "E0602",
        title: "invalid MIR access marker",
        body: "A MIR access identifier is duplicated, undeclared or otherwise inconsistent with the \
               body's access declarations. This is an internal IR invariant failure; retain a \
               reproducer and report the compiler stage involved.",
    },
    Explanation {
        code: "E0603",
        title: "invalid MIR aggregate construction",
        body: "A MIR tuple, optional or other aggregate constructor has the wrong arity or payload \
               type for its declared result. Report this compiler invariant failure with the source \
               and MIR dump.",
    },
    Explanation {
        code: "E0701",
        title: "unsupported frozen C backend construct",
        body: "The frozen C backend cannot emit this otherwise recognized construct. Use the LLVM \
               backend for current features; the C backend is retained for compatibility checks \
               rather than feature development.",
    },
    Explanation {
        code: "E0702",
        title: "native compilation failed",
        body: "The native compilation/tool invocation failed while turning generated code into a \
               build product. Check the attached tool output, target options and compiler \
               installation with `tn doctor`; earlier language diagnostics should be fixed first.",
    },
    Explanation {
        code: "E0703",
        title: "link or ABI output failure",
        body: "The linker or an associated build-output operation failed. Check the named files, \
               libraries, symbols and tool output; ensure the selected target's toolchain and \
               required native dependencies are available.",
    },
    Explanation {
        code: "E0704",
        title: "unknown box unsupported by C backend",
        body: "A program uses the `unknown` box representation, which the frozen C backend does not \
               implement. Build with LLVM instead of expecting the C backend to support this value \
               representation.",
    },
    Explanation {
        code: "E0801",
        title: "use after move",
        body: "The value was moved earlier on this path, so it is no longer initialized here. \
               Reorder the uses, clone before the move, or borrow with `read`/`write` instead of \
               moving. A conditional move is reported on the path where the value may be gone.",
    },
    Explanation {
        code: "E0803",
        title: "use after a possible move",
        body: "At least one incoming control-flow path has moved this value, so a later use is \
               unsafe even if another path retains it. Reinitialize it on every path or move its \
               use earlier.",
    },
    Explanation {
        code: "E0903",
        title: "invalid partial-drop obligations",
        body: "The MIR drop verifier found inconsistent destruction of partially moved fields or \
               elements. This is a compiler cleanup invariant failure; report a reproducer, \
               including partial-moves options and the relevant MIR.",
    },
    Explanation {
        code: "E1001",
        title: "mutation through a read access",
        body: "The code mutates a value through a `read` binding or a `read` parameter. `read` \
               promises the callee will not modify the value; take `write` access (and the \
               corresponding `let write` binding) or copy the value and modify the copy.",
    },
    Explanation {
        code: "E1004",
        title: "argument access mark disagrees with parameter",
        body: "A `write` or other explicit access mark does not match the selected parameter's \
               access mode. Follow the declaration's read/write/move contract instead of adding a \
               stronger or incompatible argument mark.",
    },
    Explanation {
        code: "E1101",
        title: "read and write access conflict",
        body: "A live access conflicts with a write (or a move) of the same place. The earlier \
               binding or call still uses the value, so the write would change or invalidate \
               it.\n\nEnd the read before the write, borrow disjoint fields, or restructure the code \
               so the two uses do not overlap.",
    },
    Explanation {
        code: "E1102",
        title: "two conflicting write accesses",
        body: "Two live accesses both write the same place. Only one writer may exist at a time. \
               Shorten one loan, split the place along disjoint fields, or sequence the two \
               updates.",
    },
    Explanation {
        code: "E1103",
        title: "move during a live loan",
        body: "The owner is moved while a place or view borrowed from it is still live. Use the \
               borrowed value first, or move the owner after the loan's last use.",
    },
    Explanation {
        code: "E1301",
        title: "iteration lacks mutable collection access",
        body: "A `for write` loop requires mutable access to its collection, but the current \
               binding or receiver only permits reading. Obtain write access from the owner or \
               iterate without mutation.",
    },
    Explanation {
        code: "E1501",
        title: "managed object retains shorter-lived storage",
        body: "A traced object would contain a reference to frame-local or otherwise shorter-lived \
               backing storage. Give the referenced data a sufficient lifetime or stop the managed \
               object from retaining that reference.",
    },
    Explanation {
        code: "E1701",
        title: "escaping closure captures frame storage",
        body: "A closure can outlive its enclosing frame but still refers to that frame's storage. \
               Capture an owned value or restructure the closure so the borrowed storage outlives \
               every use.",
    },
    Explanation {
        code: "E2001",
        title: "strict-memory implicit managed allocation",
        body: "`--strict-memory` reports a value that would silently fall back to managed storage. \
               Bind it in a way that has a deterministic owner (a local owner, a `let move`, or an \
               explicit `managed` request) or run without the strict switch.",
    },
    Explanation {
        code: "E2004",
        title: "collector-managed construct under --no-gc",
        body: "In the no-GC mode a class handle, `managed` value, escaping closure, `unknown` box \
               or class-backed interface value has no deterministic release. Use a struct, an \
               explicit allocator, or scope the value with `region`; the mode rejects constructs \
               that depend on the collector.",
    },
    Explanation {
        code: "E2005",
        title: "collector-backed allocation under --no-gc",
        body: "The expression allocates memory that only the collector would release: a string \
               template, a clone, a slice temporary, an explicit `GcAllocator`, or a library \
               allocation with no release point.\n\nAllocate through an allocator you release \
               explicitly, or make the value a named owner with a drop.",
    },
    Explanation {
        code: "E2101",
        title: "region-owned value escapes",
        body: "A value owned by a region is returned, stored or otherwise retained beyond that \
               region's exit. Keep its consumers within the region or transfer/copy into storage \
               with a sufficient lifetime.",
    },
    Explanation {
        code: "E2201",
        title: "recursive aggregate without indirection",
        body: "A value type contains itself, directly or through a field/element, with no pointer, \
               class handle or other indirection. Break the cycle with `Ptr`/`UniquePtr`, a class \
               or a `Slice`; by-value recursion has no finite layout.",
    },
    Explanation {
        code: "E2203",
        title: "unresolved generic type at code generation",
        body: "Code generation received a type parameter that should already have been concretely \
               instantiated. Check preceding generic diagnostics; if the program type-checks \
               cleanly, report a compiler monomorphization defect.",
    },
    Explanation {
        code: "E2204",
        title: "instantiation limit reached",
        body: "The compiler reached its monomorphization/instantiation ceiling (64 nested \
               instances). The generic recursion is probably unintended; add indirection or reduce \
               the instantiation depth.",
    },
    Explanation {
        code: "E2206",
        title: "generic entry point",
        body: "`main` must be concrete. Remove the type, pack or const parameters from the \
               entry-point declaration; a generic `main` has no instance for the runtime to call.",
    },
    Explanation {
        code: "E2401",
        title: "value is not iterable",
        body: "`for x of operand` requires an iterator (`next`) or a collection with `iter()`. The \
               operand provides neither, or a mutable-view iterator was used with the by-value \
               loop. Use `for x of coll` / `coll.iter()`, or `for write` for a mutable iterator.",
    },
    Explanation {
        code: "E2402",
        title: "no mutable iteration protocol",
        body: "`for write` requires an iterator pair `has_next(read self): bool` and `next(write \
               self): write E`, or `iter_mut(write self)` returning that pair. A by-value-only \
               iterator, a destructuring pattern, or an operand without `iter_mut` is rejected. Use \
               the by-value loop or add the mutable protocol.",
    },
    Explanation {
        code: "E2403",
        title: "conflicting interface implementation targets",
        body: "The same implementation relation supplies incompatible interface targets. Remove or \
               reconcile the conflicting declarations; the note identifies the earlier \
               implementation that established the original target.",
    },
    Explanation {
        code: "E2405",
        title: "interface has no behavioral requirements",
        body: "An interface declares no behavioral requirements where a behavioral interface is \
               required. Add the intended method requirements or use a different construct to \
               express a nonbehavioral classification.",
    },
    Explanation {
        code: "E2406",
        title: "generic bound is not satisfied",
        body: "A concrete type does not implement the interface or structural requirement stated by \
               a generic bound. Supply a satisfying type, implement the requirement, or revise the \
               bound deliberately.",
    },
    Explanation {
        code: "E2407",
        title: "invalid generic implementation receiver",
        body: "An `implements` declaration for a generic type must use that type's own parameters \
               in the required form. Declare the implementation over those parameters rather than \
               unsupported concrete specializations.",
    },
    Explanation {
        code: "E2501",
        title: "missing interface method",
        body: "The type's `implements` block does not provide a required interface method. Add the \
               method with the exact signature, or remove the conformance if the type should not \
               implement the interface.",
    },
    Explanation {
        code: "E2502",
        title: "override strengthens receiver access",
        body: "An overriding method requires stronger access to its receiver than the base contract \
               permits. Match the base receiver access so every call valid through the base remains \
               valid through the override.",
    },
    Explanation {
        code: "E2505",
        title: "implementation signature mismatch",
        body: "A method in an `implements` block or implementation does not match the interface \
               contract (name, parameter types/access, return type or generic shape). Make the \
               signature identical to the contract; the note names the requirement.",
    },
    Explanation {
        code: "E2506",
        title: "interface is not object-safe",
        body: "The interface cannot be used as a value type because it declares an associated \
               (receiver-less) function or another member that has no itable slot. Use the \
               interface only as a bound, or move the associated function out of the interface.",
    },
    Explanation {
        code: "E2507",
        title: "use of a moved subplace",
        body: "A field or element being used has already been moved out of its aggregate. \
               Reinitialize that subplace before use, or arrange the transfer after all reads that \
               need it.",
    },
    Explanation {
        code: "E2508",
        title: "use of a partially moved aggregate",
        body: "Part of the aggregate was moved and the aggregate is now used as a whole (read, \
               copied or dropped). Reassemble the value, use only the remaining fields, or avoid \
               the partial move.",
    },
    Explanation {
        code: "E2509",
        title: "cannot move through a borrowed place",
        body: "The ownership transfer attempts to consume data reached through a read/write loan or \
               another non-owning place. Move from its owner, or copy/clone the value when its type \
               permits it.",
    },
    Explanation {
        code: "E2510",
        title: "borrowed value moved or returned",
        body: "A `read`/`write` binding or view cannot be moved or returned as an owner; it aliases \
               storage owned elsewhere. Return the owner, copy the value, or keep the result \
               borrowed and use it in place.",
    },
    Explanation {
        code: "E2511",
        title: "returned interface points into a dead frame",
        body: "An interface value backed by a struct's frame storage would outlive that storage on \
               return. Keep the interface local or use an ownership/backing form whose data \
               survives the call.",
    },
    Explanation {
        code: "E2601",
        title: "multiple class bases",
        body: "A class declares more than one base class. TypedNative permits one class base; \
               express additional behavioral requirements through interfaces instead of multiple \
               class inheritance.",
    },
    Explanation {
        code: "E2602",
        title: "base type is not a class",
        body: "A class attempts to extend a type that is not a class. Choose a class base or use an \
               interface implementation/ordinary field for the intended relationship.",
    },
    Explanation {
        code: "E2603",
        title: "cyclic class inheritance",
        body: "A class base chain forms a cycle. Remove the cycle; a class cannot extend itself \
               directly or through another class.",
    },
    Explanation {
        code: "E2604",
        title: "override has no virtual base method",
        body: "An `override` declaration has no matching virtual method in the base hierarchy. \
               Correct its name/signature or remove `override` when declaring an unrelated method.",
    },
    Explanation {
        code: "E2605",
        title: "class-only modifier used elsewhere",
        body: "A modifier such as `virtual` or `override` was applied outside a supported class \
               method. Move it to the appropriate class declaration or remove the unsupported \
               modifier.",
    },
    Explanation {
        code: "E2608",
        title: "override signature mismatch",
        body: "An overriding method does not match the base method's required signature. Keep the \
               compatible parameter, result and receiver contract instead of changing the callable \
               shape of a virtual slot.",
    },
    Explanation {
        code: "E2609",
        title: "missing override modifier",
        body: "A method redeclares an inherited virtual method without marking the replacement. Add \
               `override` when replacement is intended, and keep its signature compatible with the \
               inherited declaration.",
    },
    Explanation {
        code: "E2610",
        title: "formatter or output I/O failure",
        body: "The formatter or another requested output operation could not read/write its file. \
               Check the reported path, permissions and locks; this code is an I/O failure, not a \
               class-inheritance error.",
    },
    Explanation {
        code: "E2701",
        title: "no matching overload",
        body: "None of the overload members accepts this call's arguments, type arguments and \
               access requirements. Compare the candidate signatures and make the intended argument \
               types explicit where needed.",
    },
    Explanation {
        code: "E2702",
        title: "ambiguous overload",
        body: "More than one overload member matches this call and no unique winner exists. \
               Disambiguate the arguments or redesign the overload set so the intended signature is \
               uniquely applicable.",
    },
    Explanation {
        code: "E2703",
        title: "invalid overload member",
        body: "A declaration added to an overload set is not a function or otherwise cannot \
               participate as a callable overload. Use function declarations and remove the \
               conflicting nonfunction binding.",
    },
    Explanation {
        code: "E2801",
        title: "no method candidate",
        body: "No method in the inherent/extension/`implements` tiers applies to this receiver, and \
               no visible free function can be rewritten as a UFCS call. Check the method name, \
               the receiver type, the extension's activation and the argument types.",
    },
    Explanation {
        code: "E2803",
        title: "receiver access rejects every overload",
        body: "The candidate methods exist, but none accepts the access available for this \
               receiver. Obtain the required ownership/write access or select a method whose \
               receiver contract matches the call.",
    },
    Explanation {
        code: "E3001",
        title: "SIMD shape mismatch",
        body: "A vector, mask or matrix operation received incompatible lane counts or dimensions. \
               Match the operands' shapes; for `select`, the mask and selected values must have \
               corresponding lanes.",
    },
    Explanation {
        code: "E3002",
        title: "invalid matrix type or operation",
        body: "A matrix type has invalid arity, element type or dimensions, or a matrix-only \
               operation such as transpose received a nonmatrix value. Use numeric elements and \
               positive compile-time integer dimensions in mat<T, R, C>, then apply matrix \
               operations to compatible receivers.",
    },
    Explanation {
        code: "E3003",
        title: "invalid SIMD operation or element conversion",
        body: "A vector/mask operation received the wrong operand kind, or an element conversion is \
               unsupported. For example, select requires a mask and two compatible SIMD values, and \
               mask tests require a mask. Match the operation to its documented operand types and \
               conversion rules.",
    },
    Explanation {
        code: "E3004",
        title: "invalid vector component or swizzle",
        body: "A component/swizzle names an unavailable lane, mixes unsupported forms or violates \
               the write rules. Use valid components of the receiver's vector width and distinct \
               destinations when required for assignment.",
    },
    Explanation {
        code: "E3201",
        title: "invalid alignment value",
        body: "An `@align` value must be a positive power of two and satisfy the placement's layout \
               rules. Use a supported constant alignment rather than zero, a negative value or an \
               arbitrary multiple.",
    },
    Explanation {
        code: "E3202",
        title: "unknown representation attribute",
        body: "The `@repr` argument does not name a supported record, matrix, public or integer \
               representation. Choose the representation appropriate to this declaration rather \
               than an invented layout name.",
    },
    Explanation {
        code: "E3203",
        title: "SIMD field has no stable C representation",
        body: "A `@repr(C)` record contains a SIMD field whose stable C ABI is not defined. Remove \
               that boundary representation or replace the field with an explicitly C-representable \
               data layout.",
    },
    Explanation {
        code: "E3204",
        title: "unknown attribute denied",
        body: "The attribute name is not recognized and unknown attributes are being rejected. \
               Correct its spelling or remove it; do not assume an unrecognized attribute changes \
               compiler behavior.",
    },
    Explanation {
        code: "E3205",
        title: "alignment exceeds supported maximum",
        body: "The requested alignment exceeds the compiler's maximum of 4096 bytes. Choose a \
               supported power-of-two alignment or redesign the allocation/layout requirement \
               instead of relying on an unsupported boundary.",
    },
    Explanation {
        code: "E3206",
        title: "unsupported alignment placement",
        body: "`@align` is attached to a construct that does not support it. Apply alignment only \
               at supported field, class, global or local-static positions and respect that \
               position's layout restrictions.",
    },
    Explanation {
        code: "E3207",
        title: "invalid global allocator declaration",
        body: "`@global_allocator` is not attached to a supported top-level program-storage \
               declaration or has an invalid attribute form. Place it on the intended top-level \
               `let` and follow its allocator contract.",
    },
    Explanation {
        code: "E3208",
        title: "invalid native test declaration",
        body: "An `@test` declaration does not satisfy the native-test function requirements or has \
               invalid test metadata. Follow the reported signature, placement and naming \
               restrictions; helper functions can remain ordinary functions.",
    },
    Explanation {
        code: "E3209",
        title: "misplaced expected-abort marker",
        body: "`expect_abort` must be the first top-level statement of an `@test` function and \
               receive a nonempty string literal. Move the marker there rather than nesting it or \
               computing its message.",
    },
    Explanation {
        code: "E3210",
        title: "invalid deprecation attribute placement",
        body: "`@deprecated` is used on a local binding or another unsupported target. Attach it to \
               a supported top-level/member declaration so uses of that declaration can be \
               diagnosed consistently.",
    },
    Explanation {
        code: "E3211",
        title: "invalid experimental optimization selection",
        body: "`@experimental_opt` has an unsupported target, option or duplicate selection. Put \
               supported option names on function/method declarations; the attribute enables only \
               the documented bounded optimization families.",
    },
    Explanation {
        code: "E3212",
        title: "malformed grouped attributes",
        body: "A `@group_attr` wrapper has an invalid payload, expansion or placement, or exceeds \
               supported nesting. Supply valid nested attributes; a standalone file group must \
               expand to exactly the permitted file-level ABI attribute.",
    },
    Explanation {
        code: "E3213",
        title: "unsupported constant-time source construct",
        body: "`@constant_time` accepts only ordinary module functions with fixed-width integer \
               or boolean values. Use inferred local bindings and one final return with bitwise \
               operations. Calls, indexing and control flow are excluded. This source check \
               cannot guarantee machine-code timing.",
    },
    Explanation {
        code: "E3301",
        title: "invalid target CPU",
        body: "The selected target CPU is unknown or incompatible with the target profile. Choose a \
               CPU accepted by that target; do not reuse a host CPU name for an unrelated \
               architecture.",
    },
    Explanation {
        code: "E3302",
        title: "invalid target feature",
        body: "A requested target feature is unknown, malformed or incompatible with the selected \
               target. Use supported feature names and enable/disable syntax appropriate to that \
               architecture and CPU profile.",
    },
    Explanation {
        code: "E3303",
        title: "invalid fast-math attribute",
        body: "`@fast_math` has arguments or is attached outside the supported function/method \
               scope. Use the argument-free attribute only where its documented floating-point \
               reassociation permissions are intended.",
    },
    Explanation {
        code: "E3501",
        title: "invalid structural iteration domain",
        body: "A `for type` domain does not name a supported type pack such as `Fields`, \
               `Interfaces`, `GenericArguments` or `Elements`. Iterate a documented structural \
               domain rather than a runtime collection.",
    },
    Explanation {
        code: "E3502",
        title: "invalid pack expansion position",
        body: "A `...` expansion appears outside a supported tuple-type or pack slot, or does not \
               refer to an expandable pack. Move it into the structural position that accepts \
               expanded types.",
    },
    Explanation {
        code: "E3504",
        title: "unsupported structural expression",
        body: "The structural expression cannot be evaluated within the supported domain of its \
               `for type` or type-level use. Use a documented structural pack/property and separate \
               runtime computations from type iteration.",
    },
    Explanation {
        code: "E3505",
        title: "structural iteration limit exceeded",
        body: "A structural iteration would expand more than the supported 256 types. Split the \
               generated work into smaller supported units rather than relying on unbounded \
               compile-time unrolling.",
    },
    Explanation {
        code: "E3506",
        title: "wrong generic arguments",
        body: "The declaration received the wrong number or kind of generic arguments, or explicit \
               type arguments were supplied where the call/type does not accept them. Count the \
               parameters (type, const, pack) and check whether inference should be used instead.",
    },
    Explanation {
        code: "E3510",
        title: "removed explicit generic-call syntax",
        body: "The `::<...>` spelling has been removed. Use the supported type-as-receiver form, \
               such as `Type.member(...)`, and the current generic syntax for the declaration being \
               called.",
    },
    Explanation {
        code: "E3511",
        title: "renamed compile-time loop",
        body: "`comptime for` is a removed spelling. Write `for type T of <domain>` for type-pack \
               iteration rather than treating this migration diagnostic as an ordinary runtime loop \
               error.",
    },
    Explanation {
        code: "E3512",
        title: "type used in a runtime value position",
        body: "A structural expression refers to a type as though it were a value. Use an \
               associated operation such as `Type.member(...)` or a supported `Type.Property` \
               query.",
    },
    Explanation {
        code: "E3513",
        title: "unknown structural type member",
        body: "The type receiver does not expose the requested structural member. Check the \
               supported type-property names and receiver kind rather than assuming runtime fields \
               are available as compile-time properties.",
    },
    Explanation {
        code: "E3514",
        title: "renamed extension declaration",
        body: "`extend` is a removed declaration keyword. Replace it with `extension` and retain \
               the appropriate current extension-block form, receiver and methods.",
    },
    Explanation {
        code: "E3601",
        title: "malformed type GUID",
        body: "`@type_guid` requires a single valid string-literal identity. Supply the documented \
               GUID spelling rather than a computed value, missing argument or unsupported \
               attribute argument shape.",
    },
    Explanation {
        code: "E3602",
        title: "duplicate type GUID",
        body: "Two declarations use the same explicit type GUID. Assign distinct stable identities; \
               changing a published identity deliberately may affect consumers that use it to \
               identify the type.",
    },
    Explanation {
        code: "E3603",
        title: "unexpected type-property attribute arguments",
        body: "A type-property marker that takes no arguments was given arguments. Remove those \
               arguments and use the documented marker form instead of inventing parameterized \
               property semantics.",
    },
    Explanation {
        code: "E3604",
        title: "repeated type-property attribute",
        body: "A type-property attribute is repeated on the same declaration. Keep one declaration \
               of that property and remove redundant copies rather than relying on attribute \
               ordering.",
    },
    Explanation {
        code: "E3605",
        title: "removed type-property attribute",
        body: "The attribute spelling has been retired in favor of the replacement named by the \
               diagnostic. Migrate to that property explicitly; the removed spelling does not \
               preserve its old behavior.",
    },
    Explanation {
        code: "E3606",
        title: "invalid type-property attribute target",
        body: "A type-property marker is attached to a construct other than a supported struct, \
               class, enum or distinct declaration. Put the marker on the type it describes.",
    },
    Explanation {
        code: "E3701",
        title: "relocation requires a movable type",
        body: "`relocate` would move a value whose type is not movable. Keep stable-address values \
               in their owning storage or choose an operation that preserves the required address \
               identity.",
    },
    Explanation {
        code: "E3801",
        title: "layout query on an opaque type",
        body: "A size, alignment or related layout query needs a complete type layout, but the type \
               is opaque/incomplete. Query a complete type or operate through its supported \
               pointer/handle boundary.",
    },
    Explanation {
        code: "E3802",
        title: "reflection was not enabled",
        body: "A reflection operation requires the type to carry `@reflect`. Mark the intended type \
               for reflection deliberately instead of expecting every declaration to expose \
               reflection metadata automatically.",
    },
    Explanation {
        code: "E3804",
        title: "reflection has no concrete field layout",
        body: "The reflected receiver lacks the concrete field layout this operation requires. Use \
               a fully instantiated supported record type; opaque, symbolic or otherwise \
               layout-incomplete types cannot supply these field facts.",
    },
    Explanation {
        code: "E3901",
        title: "tuple pattern arity mismatch",
        body: "A tuple destructuring pattern has a different number of elements from the tuple \
               value. Bind exactly its declared elements or restructure the value before \
               destructuring it.",
    },
    Explanation {
        code: "E3902",
        title: "value has no underlying representation operation",
        body: "`underlying()` requires a supported distinct value or fieldless representation enum. \
               Use it only on such a value rather than arbitrary records, payload enums or \
               unrelated runtime values.",
    },
    Explanation {
        code: "E3903",
        title: "zero-sized value has no addressable payload",
        body: "The requested address/pinning operation would expose storage for a zero-sized value. \
               Use a nonzero-sized pointee or redesign the API so it does not depend on a \
               nonexistent payload address.",
    },
    Explanation {
        code: "E4001",
        title: "trusted operation outside trusted code",
        body: "Raw pointers, `place`, `address_of` and the other low-level operations are only \
               allowed in a `trusted` function or an explicitly trusted block. Wrap the operation \
               in a `trusted` function with the invariant documented, or use the safe API.",
    },
    Explanation {
        code: "E4002",
        title: "unchecked operation requires trusted code",
        body: "A raw-pointer or other unchecked operation appears outside a `trusted` boundary. \
               Establish and document its safety preconditions within an explicit trusted \
               function/block instead of performing it in ordinary checked code.",
    },
    Explanation {
        code: "E4003",
        title: "pinning requires a movable input",
        body: "The value form of `pin` must first move its input into pinned storage, so the input \
               type must be movable. Construct stable-address data directly in suitable storage \
               instead.",
    },
    Explanation {
        code: "E4004",
        title: "raw pointer or slice construction mismatch",
        body: "A raw construction/conversion lacks the required typed pointer, element type or \
               compatible layout. Supply the supported `Ptr<T>`/`NonNull<T>` form or the explicit \
               raw-address operation and uphold its trusted preconditions.",
    },
    Explanation {
        code: "E4005",
        title: "fixed-address value cannot be unpinned",
        body: "A `@fixed_address` type cannot lose its stable-address guarantee through `unpin`. \
               Keep the value in fixed-address storage rather than attempting to turn it into an \
               ordinarily movable value.",
    },
    Explanation {
        code: "E4006",
        title: "cannot relocate pinned storage",
        body: "Relocation would change the address of a value that is pinned. Preserve its pinned \
               location, or use a permitted ownership operation that does not move the protected \
               payload.",
    },
    Explanation {
        code: "E4007",
        title: "pointer operation requires a valid nonzero layout",
        body: "The pointer operation needs a representable, nonzero-sized pointee/layout. Choose an \
               eligible type and size instead of treating zero-sized or layout-incomplete data as \
               ordinary addressable elements.",
    },
    Explanation {
        code: "E4008",
        title: "source and destination overlap",
        body: "A memory operation requiring disjoint ranges has overlapping source and destination. \
               Use nonoverlapping storage or the operation whose contract explicitly supports \
               overlap, while preserving alignment and lifetime requirements.",
    },
    Explanation {
        code: "E4009",
        title: "invalid trusted-access attribute target",
        body: "`@trusted_access` is attached to an unsupported declaration kind or malformed \
               target. Use it only on the documented function, method or struct boundary whose \
               access contract it describes.",
    },
    Explanation {
        code: "E4010",
        title: "fixed-address value is consumed",
        body: "An assignment, return, argument or closure capture would move a live \
               `@fixed_address` value. Borrow it through permitted access or construct/use it in \
               stable storage without consuming its payload.",
    },
    Explanation {
        code: "E4011",
        title: "pinning is permanent for this type",
        body: "A `@fixed_after_pin` type cannot be unpinned once the stable-address transition has \
               occurred. Keep its pinned representation and do not assume ordinary movability can \
               be recovered later.",
    },
    Explanation {
        code: "E4012",
        title: "stack address escapes its function",
        body: "An address derived from a local stack value can outlive that function through a \
               return or retained reference. Keep the address local or use backing storage with a \
               sufficient lifetime.",
    },
    Explanation {
        code: "E4013",
        title: "trusted declarations are denied",
        body: "The selected policy rejects trusted declarations in this compilation. Remove the \
               trusted boundary by using checked operations or deliberately change the policy when \
               that boundary is required and reviewed.",
    },
    Explanation {
        code: "E4014",
        title: "trusted declaration budget exceeded",
        body: "The program declares more trusted boundaries than the configured budget permits. \
               Reduce those boundaries or deliberately raise the budget after reviewing the added \
               unchecked responsibilities.",
    },
    Explanation {
        code: "E4015",
        title: "unknown lint name",
        body: "The lint command names an unsupported lint. Choose a documented lint name and \
               command form; this is an invocation/configuration error rather than a defect in the \
               program's type semantics.",
    },
    Explanation {
        code: "E4101",
        title: "range relocation requires movable elements",
        body: "`relocate_range` would move elements whose type requires a stable address. Use \
               movable elements or preserve their original storage instead of bulk-relocating \
               nonmovable payloads.",
    },
    Explanation {
        code: "E4102",
        title: "matrix column index out of bounds",
        body: "The selected matrix column is negative or outside the matrix's column count. Use a \
               valid compile-time column index or the appropriate checked access form for the \
               intended operation.",
    },
    Explanation {
        code: "E4103",
        title: "allocation type has no representable layout",
        body: "`allocate` cannot reserve storage for a type without a supported concrete layout. \
               Instantiate a representable type and satisfy its size/alignment requirements before \
               requesting typed allocation.",
    },
    Explanation {
        code: "E4104",
        title: "operation requires a type set",
        body: "The structural operation expects a `TypeSet`, but its argument is not a type-set \
               value. Pass a supported type set rather than an ordinary runtime value or unrelated \
               type property.",
    },
    Explanation {
        code: "E4110",
        title: "place or access misuse",
        body: "The code uses a place (`-> write T`) where a value is required, or declares a \
               place-returning function without `write` access to what it borrows.\n\nBind the call \
               with `let write`, return a place only from a `-> write T` function whose first \
               parameter has `write` access, or pass a value.",
    },
    Explanation {
        code: "E4201",
        title: "unsatisfied generic bound",
        body: "A type argument or receiver does not satisfy the declaration's `where` clause or \
               interface bound. The note names the failing predicate; use a type that implements \
               it, or relax the bound.",
    },
    Explanation {
        code: "E4202",
        title: "nonexhaustive structural selection",
        body: "An item-level `when` chain must end in `else`. Add the final branch so structural \
               selection defines behavior for every allowed instantiation rather than silently \
               dropping unmatched cases.",
    },
    Explanation {
        code: "E4203",
        title: "invalid type predicate",
        body: "A predicate uses unsupported operands, operators or property kinds. Use documented \
               structural properties/predicate applications and compare compatible operands; \
               target-fact comparisons must obey their string/integer domains.",
    },
    Explanation {
        code: "E4204",
        title: "type predicate dependency cycle",
        body: "Structural predicate evaluation depends cyclically on itself through the reported \
               chain. Break that dependency so each predicate can be decided without assuming its \
               own result.",
    },
    Explanation {
        code: "E4206",
        title: "meta function used at runtime",
        body: "A `meta function` is being invoked from runtime code. Evaluate it in a supported \
               compile-time context or implement a separate runtime function for the operation.",
    },
    Explanation {
        code: "E4207",
        title: "meta evaluation budget exceeded",
        body: "Compile-time evaluation exhausted its permitted work budget, often through excessive \
               recursion or iteration. Simplify or bound the meta computation rather than depending \
               on unrestricted compile-time execution.",
    },
    Explanation {
        code: "E4209",
        title: "undeclared or unavailable build capability",
        body: "A build-time operation reads an input it was not granted or requests an unavailable \
               filesystem capability. Declare supported inputs explicitly; integrated C imports \
               must keep observed headers within granted roots.",
    },
    Explanation {
        code: "E4210",
        title: "item predicate depends on a contributed declaration",
        body: "An item-level `when`/`for type` predicate reads a declaration that the same item \
               block contributes, so the selection is self-referential. Move that declaration \
               outside the block or use a fact that is known before expansion.",
    },
    Explanation {
        code: "E4212",
        title: "network capability unavailable",
        body: "A build/meta operation requests network access, which is unavailable in this \
               execution model. Supply required data as declared local inputs instead of performing \
               an implicit network dependency fetch.",
    },
    Explanation {
        code: "E4213",
        title: "initializer is not a compile-time constant",
        body: "A `const`, global/static initializer or meta-evaluated expression depends on a value \
               the compiler cannot fold. Use literals, `const` values, target facts, type \
               properties and declared `meta function`s; a runtime construction belongs in a \
               `let`/global initializer only where allowed.",
    },
    Explanation {
        code: "E4214",
        title: "structural domain is not an item set",
        body: "An item-oriented structural operation refers to a domain that is not an item set. \
               Use the intended compile-time registry and its supported iteration/count operations.",
    },
    Explanation {
        code: "E4215",
        title: "selected compile-time error",
        body: "A selected `compile_error(\"message\")` deliberately rejects this structural \
               instantiation. Follow its authored constraint or select compatible types/arguments; \
               the diagnostic is the chosen branch's intended result.",
    },
    Explanation {
        code: "E4216",
        title: "misplaced compile-time error declaration",
        body: "`compile_error` appears outside a permitted `when` arm or structural-loop body. Move \
               it into a supported compile-time selection context so its rejection has defined \
               instantiation behavior.",
    },
    Explanation {
        code: "E4301",
        title: "module could not be found",
        body: "Module discovery cannot resolve the logical import path to an available source. \
               Check the source-root mapping, exact path spelling and declared package dependencies \
               instead of substituting a filesystem-relative path.",
    },
    Explanation {
        code: "E4302",
        title: "invalid logical module path",
        body: "An import path does not use the supported identifier-and-dot module syntax. Write \
               the logical module name with valid segments rather than string paths or malformed \
               separators.",
    },
    Explanation {
        code: "E4303",
        title: "module import cycle",
        body: "The module dependency graph contains an import cycle. Break the reported chain, for \
               example by extracting shared declarations into a lower-level module that does not \
               import its consumers.",
    },
    Explanation {
        code: "E4304",
        title: "import binding conflicts with a declaration",
        body: "An imported local name collides with a declaration or incompatible binding in the \
               same module. Rename the declaration or give the import a distinct local alias.",
    },
    Explanation {
        code: "E4305",
        title: "declaration or method is not visible",
        body: "Another module uses a private declaration, or selects an implements method without \
               directly importing its defining module. For a private declaration, use the narrowest \
               permitted visibility (`internal` within a package, `export` for consumers) or an \
               existing public API. For the method variant, the compiler note identifies the module \
               to import directly in the calling file. The editor offers the corresponding \
               visibility or import fix when its edit target is permitted. Named extension-block \
               activation is a separate E4806 diagnostic.",
    },
    Explanation {
        code: "E4306",
        title: "unsupported re-export form",
        body: "A re-export must name one exported declaration without a group, alias or \
               whole-module/generated-C namespace form. Re-export that declaration directly or \
               import the namespace separately at each use.",
    },
    Explanation {
        code: "E4307",
        title: "exported API exposes a private declaration",
        body: "A public signature or declaration refers to a type/name private to its module. \
               Export the referenced declaration deliberately or change the public API to use a \
               publicly visible representation.",
    },
    Explanation {
        code: "E4308",
        title: "module path identity collision",
        body: "Distinct discovered source paths collide under the module identity or \
               case-normalization rules. Give them unambiguous logical paths and preserve exact \
               filename/import casing across platforms.",
    },
    Explanation {
        code: "E4309",
        title: "import alias collision",
        body: "Two import bindings claim the same local alias for different targets. Choose \
               distinct aliases or remove the redundant/conflicting binding so each local module \
               name identifies one target.",
    },
    Explanation {
        code: "E4312",
        title: "invalid module filename or segment",
        body: "A source filename or import segment cannot form a legal logical module name. Rename \
               it to a supported identifier and update imports, preserving the required `.tn` \
               file/module relationship.",
    },
    Explanation {
        code: "E4313",
        title: "reserved standard-library root",
        body: "A user source occupies the reserved `core`, `alloc` or `std` root. Move it under a \
               user-owned logical namespace rather than shadowing a standard-library layer.",
    },
    Explanation {
        code: "E4314",
        title: "executable statement at module level",
        body: "A module contains a top-level executable statement where only declarations are \
               allowed. Move runtime work into a function or an appropriate declared initialization \
               mechanism.",
    },
    Explanation {
        code: "E4315",
        title: "wildcard import is unsupported",
        body: "The import uses a wildcard instead of naming a module or explicit declarations. \
               Import the required declarations directly; automatic import of every exported name \
               is not supported.",
    },
    Explanation {
        code: "E4316",
        title: "filesystem-relative import is unsupported",
        body: "The import uses a filesystem-relative form such as parent traversal. Use the logical \
               module path from a declared source root instead of navigating with relative \
               filesystem syntax.",
    },
    Explanation {
        code: "E4401",
        title: "invalid package manifest",
        body: "`package.tn.json` has an unknown key, a wrong value type, an invalid version/name, \
               or a bad `tests`/`semantics` block. The message names the key; correct it or remove \
               it. A missing manifest is not an error for a standalone file.",
    },
    Explanation {
        code: "E4402",
        title: "invalid package name",
        body: "The manifest's package name does not satisfy package-identifier rules. Choose a \
               valid stable package name and update references consistently rather than using a \
               filesystem path as its identity.",
    },
    Explanation {
        code: "E4403",
        title: "invalid package version",
        body: "The package manifest contains an invalid version or version requirement. Use the \
               supported semantic-version format and requirement syntax appropriate to the reported \
               manifest field.",
    },
    Explanation {
        code: "E4404",
        title: "incompatible compiler requirement",
        body: "The package declares a compiler-version requirement that the running compiler does \
               not satisfy. Use a compatible compiler or intentionally revise that package \
               requirement after checking its supported language behavior.",
    },
    Explanation {
        code: "E4405",
        title: "package dependency resolution failed",
        body: "A declared dependency cannot be resolved to a compatible supported package \
               source/version. Check its requirement and source declaration; package resolution \
               must finish before module imports can use it.",
    },
    Explanation {
        code: "E4406",
        title: "package source unavailable",
        body: "A resolved package source cannot be read or obtained from its declared location. \
               Restore the path/content or correct the dependency source instead of silently \
               substituting another package.",
    },
    Explanation {
        code: "E4407",
        title: "package dependency cycle",
        body: "The package dependency graph contains a cycle. Refactor the reported packages into \
               an acyclic dependency structure; module aliases do not remove a package-level cycle.",
    },
    Explanation {
        code: "E4408",
        title: "lockfile disagrees with resolution",
        body: "Under locked resolution, `tn.lock` is missing, malformed or inconsistent with the \
               manifest/resolved package set. Regenerate the lock deliberately with the intended \
               dependencies before requiring a locked build.",
    },
    Explanation {
        code: "E4409",
        title: "locked package content changed",
        body: "The resolved package bytes do not match the content identity recorded by the \
               lockfile. Restore the expected source or deliberately refresh the lock after \
               reviewing the changed dependency content.",
    },
    Explanation {
        code: "E4410",
        title: "build dependency unavailable",
        body: "A build script/action refers to a build dependency that is absent or unavailable in \
               the selected build graph. Declare the dependency in the correct build role and \
               ensure its provider can be resolved.",
    },
    Explanation {
        code: "E4411",
        title: "build script imports target-only code",
        body: "Host-executed `build.tn` imports program/target code outside its permitted build \
               dependency boundary. Move reusable build logic into a declared host build dependency \
               instead of importing the target program.",
    },
    Explanation {
        code: "E4412",
        title: "undeclared package reference",
        body: "Build configuration refers to a package that is not declared in the relevant \
               dependency set. Add an explicit dependency in the proper role or correct the package \
               reference.",
    },
    Explanation {
        code: "E4413",
        title: "namespace root collision",
        body: "Two visible namespace roots claim the same logical name. Rename or remove the \
               conflicting root declarations so module resolution has one unambiguous provider for \
               that alias.",
    },
    Explanation {
        code: "E4414",
        title: "declared path escapes its package",
        body: "A build input/root path leaves its owning package through lexical traversal or \
               resolved links. Keep declared paths within the permitted package boundary and \
               validate the actual resolved location.",
    },
    Explanation {
        code: "E4416",
        title: "package-internal declaration used outside its package",
        body: "An `internal` declaration is imported, used or re-exported across its owning package \
               boundary. Use an exported API or deliberately export the declaration; an alias does \
               not grant visibility.",
    },
    Explanation {
        code: "E4417",
        title: "public API exposes an internal declaration",
        body: "An exported API mentions a package-internal declaration that external consumers \
               cannot name. Export an appropriate boundary type or keep the containing API \
               package-internal too.",
    },
    Explanation {
        code: "E4418",
        title: "invalid workspace member",
        body: "A workspace member declaration does not identify a valid supported package within \
               the workspace rules. Correct its path/metadata and ensure it resolves to an actual \
               member package.",
    },
    Explanation {
        code: "E4419",
        title: "duplicate workspace member",
        body: "The workspace lists the same package/member identity more than once. Remove \
               duplicate membership or correct colliding member declarations rather than assigning \
               multiple workspace identities to one package.",
    },
    Explanation {
        code: "E4420",
        title: "reserved build namespace root",
        body: "A build declares a root alias reserved for the standard library, such as `std`. \
               Choose a user-owned alias; generated or dependency roots cannot replace reserved \
               library namespaces.",
    },
    Explanation {
        code: "E4421",
        title: "undeclared environment input",
        body: "A build action reads an environment value outside its declared inputs. Declare the \
               required environment capability explicitly so the action's dependencies and cache \
               identity include that value.",
    },
    Explanation {
        code: "E4422",
        title: "undeclared filesystem input",
        body: "A build action reads a filesystem path outside its declared inputs. Add the actual \
               input to the action's declared capabilities rather than depending on hidden files \
               invisible to caching.",
    },
    Explanation {
        code: "E4423",
        title: "build action output collision",
        body: "More than one action declares ownership of the same output path. Give each output \
               exactly one producer and connect consumers through declared dependencies instead of \
               racing producers.",
    },
    Explanation {
        code: "E4424",
        title: "build action dependency cycle",
        body: "The build action graph contains a dependency cycle and has no valid execution order. \
               Break the cycle by separating stages or removing the erroneous producer/consumer \
               dependency.",
    },
    Explanation {
        code: "E4427",
        title: "host and target artifact roles mixed",
        body: "A build operation uses an artifact in an incompatible HOST/TARGET role. Build tools \
               must run on the host; linked program artifacts must match the selected target \
               configuration.",
    },
    Explanation {
        code: "E4428",
        title: "nonhermetic action rejected",
        body: "The build requires hermetic actions, but this action is declared or detected as \
               nonhermetic. Declare all supported inputs and capabilities or deliberately use a \
               policy that permits the reviewed action.",
    },
    Explanation {
        code: "E4429",
        title: "generated namespace collision",
        body: "A generated namespace root conflicts with another root visible to the same target. \
               Assign a distinct logical alias and keep each generated root associated with its \
               intended producer.",
    },
    Explanation {
        code: "E4431",
        title: "visibility modifier on an import",
        body: "`internal` or another unsupported visibility modifier is applied to an import. \
               Imports are local bindings; use the supported one-declaration `export import` form \
               only when re-exporting an exported declaration.",
    },
    Explanation {
        code: "E4432",
        title: "invalid build definition",
        body: "`build.tn` or a build action is malformed: an unknown builder argument, a \
               non-folding condition, a missing output, or an unsupported target shape. The \
               message names the call. A build script is evaluated, not type-checked, so the error \
               is reported at the action.",
    },
    Explanation {
        code: "E4433",
        title: "build action execution failed",
        body: "An external build action or integrated C-import action failed, timed out or failed \
               to produce required output. Inspect its tool diagnostics and declared outputs before \
               retrying or reusing cached products.",
    },
    Explanation {
        code: "E4434",
        title: "dependency action requires opt-in",
        body: "Executing build actions supplied by a dependency is denied by the current policy. \
               Review those actions and explicitly opt in with the supported dependency-action \
               switch when execution is intended.",
    },
    Explanation {
        code: "E4435",
        title: "declared C path is missing",
        body: "A C source/include/library path declared by build configuration does not exist. \
               Correct the package-relative path or supply the missing file/directory before \
               invoking the C toolchain.",
    },
    Explanation {
        code: "E4436",
        title: "declared C path has the wrong kind",
        body: "A build operation expects a directory, file or `.c` source but the declared path has \
               a different kind. Match the operation to a valid input rather than relying on \
               implicit reinterpretation.",
    },
    Explanation {
        code: "E4437",
        title: "C compilation failed",
        body: "The selected C compiler failed to compile a declared C source. Inspect the compiler \
               output, include paths, defines and target flags; a failed object cannot be used as a \
               valid cached build product.",
    },
    Explanation {
        code: "E4438",
        title: "wrong C library kind",
        body: "A C-link declaration supplies an incompatible library kind to the selected linking \
               operation. Use the appropriate static/shared library declaration and artifact rather \
               than treating every native file interchangeably.",
    },
    Explanation {
        code: "E4439",
        title: "global allocator initializer is not foldable storage",
        body: "The selected global allocator is not a program-storage `let` with a usable \
               compile-time initializer. Declare a supported allocator value whose configuration \
               can be established before runtime allocation begins.",
    },
    Explanation {
        code: "E4440",
        title: "invalid scope name",
        body: "A `scope_path` name is empty, malformed, duplicated or reserved, including \
               `project`. Choose a unique supported name without whitespace/path separators for \
               this target's declared scope.",
    },
    Explanation {
        code: "E4441",
        title: "undeclared program scope",
        body: "The program names a scope not declared by its selected build target. Add the \
               intended scope declaration or use one of that target's existing logical scope names.",
    },
    Explanation {
        code: "E4442",
        title: "install directory overlaps a scope",
        body: "The install directory equals, contains or lies inside a program scope directory. \
               Choose disjoint locations so installation cannot overwrite or interfere with \
               scope-owned program data.",
    },
    Explanation {
        code: "E4443",
        title: "installation failed",
        body: "The build could not install its declared output into the requested directory. Check \
               the reported path, permissions, existing files and underlying I/O error before \
               treating the installation as successful.",
    },
    Explanation {
        code: "E4501",
        title: "constant has no initializer",
        body: "A `const` declaration lacks the compile-time value it defines. Supply a valid \
               initializer; a constant is not uninitialized mutable storage that can be assigned \
               later.",
    },
    Explanation {
        code: "E4502",
        title: "global initializer is not constant",
        body: "A global or static initializer must be constructible at compile time. Use literals, \
               `const` values and aggregate constructors whose fields are constant; a function \
               call or runtime allocation is not allowed in program storage.",
    },
    Explanation {
        code: "E4503",
        title: "constant type is not const-eligible",
        body: "The constant's type cannot participate in the supported compile-time value model. \
               Use a const-eligible representation or move the value into an appropriate runtime \
               storage declaration.",
    },
    Explanation {
        code: "E4504",
        title: "constant has no stable address",
        body: "An address-identity operation targets a `const`, which represents a compile-time \
               value rather than stable program storage. Use a suitable global/local storage \
               binding when an address is required.",
    },
    Explanation {
        code: "E4505",
        title: "local may be used before initialization",
        body: "The local can be read on a path where it was not initialized: it was declared \
               `undefined`, conditionally assigned, or partially initialized. Initialize it at the \
               declaration or on every branch before the use.",
    },
    Explanation {
        code: "E4506",
        title: "program-storage access contract violated",
        body: "An operation conflicts with the declared read/write/move access to global or static \
               storage. Match the callee's storage effects and the active access permissions \
               instead of bypassing the storage contract.",
    },
    Explanation {
        code: "E4507",
        title: "resource-state contract not established",
        body: "A `requires` precondition or `ensures` postcondition is not proved for the \
               referenced storage state. Establish the required initialization/lifecycle state on \
               every relevant path before the call or return.",
    },
    Explanation {
        code: "E4508",
        title: "program-storage destruction obligation unmet",
        body: "Owning global/static storage still requires destruction where the program-storage \
               lifetime has no implicit drop order. Move the value to an owner or explicitly \
               complete the required lifecycle before exit.",
    },
    Explanation {
        code: "E4509",
        title: "global moved and later accessed",
        body: "The program moved a value out of a global/static and a later call may still read it. \
               Reinitialize the global before the call, avoid the move, or use a local owner.",
    },
    Explanation {
        code: "E4510",
        title: "invalid local-static declaration",
        body: "A local static uses unsupported destructuring or another invalid static-binding \
               form. Declare the supported named static storage explicitly, with its required \
               initializer and type constraints.",
    },
    Explanation {
        code: "E4511",
        title: "contract subject is not program storage",
        body: "A `requires`/`ensures` subject names something other than a global `let` or the \
               function's supported local static. Point the contract at actual program storage \
               rather than an ordinary local/value.",
    },
    Explanation {
        code: "E4601",
        title: "ambiguous pattern binding",
        body: "A pattern binding has the same name as an enum variant or the optional constructor \
               `some`, so the pattern would bind instead of testing. Use the \
               variant/constructor spelling (`Variant(...)`, `some(value)`) or rename the binding.",
    },
    Explanation {
        code: "E4602",
        title: "unreachable match arm",
        body: "An earlier arm already matches every value that this arm could accept. Remove the \
               unreachable arm or reorder/narrow earlier patterns so the intended case remains \
               selectable.",
    },
    Explanation {
        code: "E4603",
        title: "conditional extraction ignores must-handle variants",
        body: "An `if (let ...)` extraction can reject enum variants marked `@must_handle`. Handle \
               those failure variants explicitly instead of silently treating them as an ordinary \
               unsuccessful test.",
    },
    Explanation {
        code: "E4604",
        title: "multiple extraction targets",
        body: "An enum declares more than one `@extraction_target` variant, so conditional \
               extraction has no single canonical success case. Keep one designated extraction \
               target and match other variants explicitly.",
    },
    Explanation {
        code: "E4605",
        title: "extraction target has no single payload",
        body: "The designated `@extraction_target` does not provide the required single canonical \
               payload. Use the supported payload shape or remove the designation and destructure \
               the enum through an explicit match.",
    },
    Explanation {
        code: "E4606",
        title: "variant-only attribute on another declaration",
        body: "A variant attribute such as extraction/handling metadata appears outside an enum \
               variant. Move it to the intended variant rather than attaching variant semantics to \
               an unrelated declaration.",
    },
    Explanation {
        code: "E4607",
        title: "loop extraction ignores must-handle termination",
        body: "A `while (let ...)` loop can terminate through variants marked `@must_handle`. \
               Inspect and handle those outcomes explicitly instead of discarding a meaningful \
               failure as normal loop completion.",
    },
    Explanation {
        code: "E4608",
        title: "conflicting enum representations",
        body: "An enum declares multiple or incompatible explicit integer representations. Choose \
               one supported discriminant representation and ensure its variants and discriminant \
               values satisfy that representation's rules.",
    },
    Explanation {
        code: "E4611",
        title: "or-pattern bindings disagree",
        body: "Alternatives of an or-pattern bind different names or incompatible types. Make every \
               alternative introduce the same variables with the same types so the arm body has one \
               consistent binding environment.",
    },
    Explanation {
        code: "E4612",
        title: "guard on fallback arm",
        body: "An `else` fallback arm carries a guard even though fallback selection is \
               unconditional. Remove the guard or express the guarded case as an ordinary pattern \
               arm before the fallback.",
    },
    Explanation {
        code: "E4613",
        title: "unsupported string literal pattern",
        body: "A string literal pattern has no supported constant-equality lowering here. Bind the \
               string and use an explicit comparison or guard instead of assuming it is a supported \
               literal match pattern.",
    },
    Explanation {
        code: "E4614",
        title: "dotted optional or Result pattern",
        body: "`Optional` and `Result` patterns use the bare constructors \
               `some`/`none`/`Ok`/`Err`; a leading dot is the user-enum spelling. Remove the dot. \
               The compiler's note names the accepted form.",
    },
    Explanation {
        code: "E4701",
        title: "overlapping parallel write",
        body: "Two iterations of a `parallel for` may write the same memory without \
               synchronisation. Use a reduction, `Atomic`, `Shared`, or partition the data so each \
               iteration owns its region; the note names the conflicting access.",
    },
    Explanation {
        code: "E4702",
        title: "capture is not thread-transferable",
        body: "A spawned body would carry a value across a worker boundary without satisfying \
               `ThreadTransferable`. Transfer an eligible owned value or keep the nontransferable \
               resource on its original thread.",
    },
    Explanation {
        code: "E4703",
        title: "capture is not thread-shareable",
        body: "Parallel work would concurrently read a value that does not satisfy \
               `ThreadShareable`. Use an eligible immutable/shared representation or a supported \
               synchronization policy instead of sharing unsynchronized state.",
    },
    Explanation {
        code: "E4704",
        title: "spawn lacks a structured scope",
        body: "`spawn` appears without the enclosing structured scope that owns and joins its work. \
               Place the spawn within a supported concurrent/parallel scope rather than detaching \
               unowned work.",
    },
    Explanation {
        code: "E4705",
        title: "concurrent scope nested in CPU parallel region",
        body: "A `concurrent` scope is nested where the enclosing CPU parallel region cannot \
               support its suspension behavior. Separate the scopes so concurrency/suspension and \
               CPU-parallel work obey their respective boundaries.",
    },
    Explanation {
        code: "E4706",
        title: "await inside CPU parallel work",
        body: "`await` is used directly within CPU parallel work, where suspension is not \
               permitted. Perform asynchronous/concurrent coordination outside that region and pass \
               ready data into the CPU-parallel computation.",
    },
    Explanation {
        code: "E4707",
        title: "parallel-local view escapes",
        body: "A `local` or reduction view is retained beyond the parallel region that owns its \
               worker-slot storage. Consume it before the region joins and do not return/store its \
               borrowed address.",
    },
    Explanation {
        code: "E4708",
        title: "invalid parallel phase boundary",
        body: "A join; statement is outside a parallel region or nested in a conditional/divergent \
               construct instead of being a direct region statement. Put the lexical phase boundary \
               directly in its parallel region; it cannot act as an arbitrary conditional barrier.",
    },
    Explanation {
        code: "E4709",
        title: "invalid reduction operation",
        body: "A reduction declaration lacks a supported combiner or supplies incompatible \
               reduction operands. Write the required `with <combine>` form and choose a combiner \
               valid for the reduction value type.",
    },
    Explanation {
        code: "E4712",
        title: "unsound cancellation cleanup",
        body: "The MIR verifier found incorrect ownership cleanup on a parallel iteration's \
               cancellation exit. This is a compiler cleanup defect; report a reproducer and \
               cancellation/drop MIR rather than suppressing destruction obligations.",
    },
    Explanation {
        code: "E4713",
        title: "invalid worker capacity",
        body: "The requested `workers` capacity is not a positive supported compile-time constant. \
               Supply a valid constant maximum for participating worker slots instead of a runtime \
               value or nonpositive count.",
    },
    Explanation {
        code: "E4714",
        title: "unsupported whole-value atomic operation",
        body: "An `Atomic<T>` operation is unsupported for this payload shape or type. Use the \
               documented atomic element/field operation or a supported whole-value atomic \
               representation rather than an arbitrary aggregate operation.",
    },
    Explanation {
        code: "E4715",
        title: "protected reference escapes its lock",
        body: "A reference into protected storage outlives the critical section that grants access. \
               Consume the reference while holding the guard or copy an eligible value out before \
               releasing the lock.",
    },
    Explanation {
        code: "E4716",
        title: "parallel dependency edge is missing",
        body: "The region verifier found a read/write dependency not ordered by its region graph. \
               This indicates an internal scheduling-analysis defect; retain the source and \
               parallel explanation showing the unordered conflicting nodes.",
    },
    Explanation {
        code: "E4717",
        title: "parallel region has static width one",
        body: "The parallel explanation reports that dependencies serialize the region; its \
               critical chain names the ordering constraints. Reduce actual data dependencies if \
               independent work is intended; this performance note does not claim a semantic error.",
    },
    Explanation {
        code: "E4718",
        title: "unrecognized shared locking policy",
        body: "`Shared<T, Policy>` names an unsupported locking policy. Select a recognized policy \
               such as `Mutex` or `RwLock` and follow its supported guard/access operations.",
    },
    Explanation {
        code: "E4719",
        title: "residual return in outlined parallel iteration",
        body: "`try ... else return` is not yet supported inside an outlined `parallel for` body \
               because its residual would be lost. Handle the failure within the iteration using a \
               supported explicit path.",
    },
    Explanation {
        code: "E4720",
        title: "suspension or application I/O in CPU work",
        body: "A concrete CPU-parallel operation may suspend or perform application opaque I/O, \
               including effects reached through helpers, closures, dynamic calls or cleanup. \
               Move the operation outside CPU work or use a callable whose inferred effects are empty.",
    },
    Explanation {
        code: "E4721",
        title: "dynamic callable has no effect ceiling",
        body: "A dynamically dispatched interface or virtual slot has no explicit effect ceiling. \
               Declare @effect_ceiling with conservative immediate and optional latent task bounds; \
               every concrete implementation must fit the declared contract.",
    },
    Explanation {
        code: "E4722",
        title: "invalid or exceeded callable effect ceiling",
        body: "An effect ceiling is malformed or the inferred concrete callable exceeds its bounds. \
               Use the supported string arguments and account for transitive calls and cleanup. \
               Allocator protocol implementations must neither suspend nor perform application opaque I/O.",
    },
    Explanation {
        code: "E4801",
        title: "extension parameter cannot be inferred",
        body: "An extension-block generic parameter is not inferable from its receiver pattern. \
               Make the receiver constrain that parameter or move the generic parameter to a \
               supported method-level declaration.",
    },
    Explanation {
        code: "E4802",
        title: "method generic shadows an outer parameter",
        body: "A method declares a generic parameter with the same name as an enclosing generic \
               parameter. Rename it or use the enclosing parameter so substitutions remain \
               unambiguous.",
    },
    Explanation {
        code: "E4803",
        title: "extension receiver or constraints do not apply",
        body: "No eligible extension method satisfies the receiver pattern and structural \
               constraints for this call. Use a matching receiver/instantiation or a method whose \
               extension requirements are actually satisfied.",
    },
    Explanation {
        code: "E4804",
        title: "method where constraint is false",
        body: "The selected method's `where` requirement is not satisfied by this instantiation. \
               Supply types/arguments that meet the constraint or choose an operation without that \
               requirement.",
    },
    Explanation {
        code: "E4805",
        title: "ambiguous inherent and extension method",
        body: "Both an inherent method and an active applicable extension provide the requested \
               method without a permitted unique resolution. Disambiguate the call or revise the \
               conflicting declarations/imports.",
    },
    Explanation {
        code: "E4806",
        title: "extension block is inactive",
        body: "A named extension is not active in the calling module. Explicitly import its \
               exported extension name where permitted; importing an unrelated/re-exporting module \
               does not activate arbitrary packs. Anonymous/private extensions remain local.",
    },
    Explanation {
        code: "E4807",
        title: "exported extension must be named",
        body: "An anonymous extension is marked exported, but other modules need a name to import \
               and activate it. Declare the supported named exported extension form for its \
               receiver.",
    },
    Explanation {
        code: "E4809",
        title: "generic virtual method is unsupported",
        body: "A generic method is declared `virtual` or `override`, but generic virtual dispatch \
               is not implemented. Keep it statically dispatched or provide a concrete nongeneric \
               virtual interface.",
    },
    Explanation {
        code: "E4810",
        title: "generic interface-bound call is deferred",
        body: "A generic interface method is called through a static `T: I` bound outside the \
               implemented support boundary. Use a supported concrete call or nongeneric interface \
               method instead of assuming generic slot dispatch exists.",
    },
    Explanation {
        code: "E4901",
        title: "unknown extern ABI",
        body: "An `extern` declaration names an ABI outside the supported set for that construct. \
               Choose the documented `C`, `native` or applicable public-boundary form rather than \
               an invented calling convention name.",
    },
    Explanation {
        code: "E4902",
        title: "C header record lacks C representation",
        body: "A record selected for C header generation lacks the required `@repr(C)`, including \
               an opaque record where that requirement applies. Mark a valid boundary record \
               deliberately before generating its declaration.",
    },
    Explanation {
        code: "E4903",
        title: "duplicate foreign declaration or linker symbol",
        body: "Two selected records would emit conflicting names in a C header, or two declarations \
               claim the same external linker symbol in one link unit. Rename or narrow the \
               selected boundary declarations so each emitted C name and linker symbol has one \
               compatible definition.",
    },
    Explanation {
        code: "E4904",
        title: "unresolved external symbol at link",
        body: "The linker could not find a symbol the program uses: a C library/object was not \
               linked, a bodyless `extern` import has no provider, or a symbol name/ABI is wrong. \
               Add the library with `link_c_*`/`--link`, or implement the declaration.",
    },
    Explanation {
        code: "E4905",
        title: "type cannot be represented at the C boundary",
        body: "A declaration or nested type has no permitted C representation for this boundary \
               direction. Use supported scalars, pointers or eligible records and inspect the \
               enclosing-declaration notes for the failing component.",
    },
    Explanation {
        code: "E4906",
        title: "aggregate cannot cross C ABI by value",
        body: "The ABI implementation cannot pass this aggregate by value under the supported \
               calling convention rules. Pass a suitable `Ptr<T>` or use a supported scalar \
               boundary rather than assuming C aggregate lowering.",
    },
    Explanation {
        code: "E4907",
        title: "record is not C-representation eligible",
        body: "A `@repr(C)` record contains ownership, fixed-address or relocation properties \
               incompatible with its boundary contract. Replace the offending fields or expose them \
               through an appropriate pointer/handle representation.",
    },
    Explanation {
        code: "E4908",
        title: "opaque type used by value",
        body: "An opaque or incomplete type is used where a complete by-value layout is required. \
               Keep it behind a supported typed pointer instead of constructing, sizing or passing \
               its unknown payload by value.",
    },
    Explanation {
        code: "E4909",
        title: "unsupported foreign-interface target",
        body: "The selected target is outside the currently supported FFI profiles. Use a supported \
               profile or avoid the affected boundary; a valid target name alone does not guarantee \
               foreign ABI support.",
    },
    Explanation {
        code: "E4910",
        title: "invariant-bearing inbound C value",
        body: "Foreign bits would directly materialize a value with invariants the C caller cannot \
               guarantee. Receive a permitted raw representation and validate/convert it explicitly \
               before constructing the checked TypedNative value.",
    },
    Explanation {
        code: "E4911",
        title: "enum representation is not total",
        body: "The enum does not admit every bit pattern of its backing integer, so arbitrary \
               inbound C bits cannot directly become that enum. Receive the integer and perform an \
               explicit validated conversion.",
    },
    Explanation {
        code: "E4912",
        title: "type outside native ABI boundary set",
        body: "An `extern(native)` declaration uses a type outside its narrow supported boundary \
               set. Use supported scalars, typed pointers or verifiable native function pointers \
               instead of assuming internal language types form a stable ABI.",
    },
    Explanation {
        code: "E4913",
        title: "native ABI key metadata missing",
        body: "A referenced native provider lacks the `NativeAbiKey` metadata required for \
               compatibility checking. Rebuild/package the provider with matching native ABI \
               metadata rather than linking an unverifiable artifact.",
    },
    Explanation {
        code: "E4914",
        title: "native ABI key mismatch",
        body: "The consumer and provider disagree on ABI-relevant metadata such as target ABI, \
               epoch, layout or features. Rebuild them for matching configurations; the diagnostic \
               identifies the mismatching fields.",
    },
    Explanation {
        code: "E4915",
        title: "foreign global declaration is invalid",
        body: "An external-storage global violates the foreign-global rules, for example by \
               carrying a TypedNative initializer. Declare the external storage correctly and \
               perform initialization only through a supported owning/provider mechanism.",
    },
    Explanation {
        code: "E4916",
        title: "unsupported C union translation",
        body: "The strict C translator encountered a union it cannot faithfully represent. Exclude \
               or wrap that boundary in a supported C interface rather than treating a union as an \
               ordinary record.",
    },
    Explanation {
        code: "E4917",
        title: "unsupported C bitfield translation",
        body: "A C bitfield depends on layout/packing semantics the strict translator does not \
               support. Provide a supported wrapper or ordinary field representation with explicit \
               accessors instead of silently translating its bits.",
    },
    Explanation {
        code: "E4918",
        title: "unsupported C variadic function",
        body: "The C declaration uses variadic arguments outside the translator's supported \
               function set. Expose a fixed-signature wrapper rather than generating a binding with \
               an unverified variadic calling convention.",
    },
    Explanation {
        code: "E4919",
        title: "unsupported C++ declaration",
        body: "The strict translator received C++ syntax or a declaration requiring C++ ABI \
               semantics. Present a supported C wrapper/header interface instead of expecting C++ \
               classes/templates to translate as C declarations.",
    },
    Explanation {
        code: "E4920",
        title: "unsupported anonymous C struct",
        body: "An anonymous C struct has no supported translated identity/layout form in this \
               interface. Give the boundary an explicit supported named record or expose it through \
               a C wrapper.",
    },
    Explanation {
        code: "E4921",
        title: "macro is not translatable",
        body: "A C macro is function-like or otherwise outside the translator's supported constant \
               forms. Replace its use with a supported constant or fixed-signature C wrapper rather \
               than inventing equivalent expansion semantics.",
    },
    Explanation {
        code: "E4922",
        title: "selected C declaration requires unsupported construct",
        body: "A requested/reachable C declaration depends on an unsupported type or construct. \
               Narrow the selection or wrap the dependency in a supported interface; unreachable \
               unsupported declarations do not justify unsafe generated bindings.",
    },
    Explanation {
        code: "E4923",
        title: "import c could not be resolved",
        body: "The `import c` clause is malformed, or the header was not found in the searched \
               roots (the package, `--c-include`, the sysroot, or a linked library's \
               export/include directory). The message lists the roots; fix the path, the `as` name \
               or the library link.",
    },
    Explanation {
        code: "E4924",
        title: "function item cannot materialize as foreign pointer",
        body: "The function item is not an eligible `extern(C)`/`extern(native)` function-pointer \
               value. Use a declaration with the supported explicit ABI and compatible signature \
               rather than coercing an arbitrary internal function.",
    },
    Explanation {
        code: "E4925",
        title: "reserved external linker symbol",
        body: "A bodyful external definition claims `main` or a compiler/runtime `tn_` symbol. \
               Choose a nonreserved linker name so user code cannot replace the entry point or \
               runtime implementation accidentally.",
    },
    Explanation {
        code: "E5001",
        title: "forbidden standard-library layer dependency",
        body: "A library layer imports a higher or otherwise forbidden layer. Keep `core`, `alloc` \
               and `std` dependencies within the documented layering rules instead of introducing a \
               hidden platform/allocation dependency below its owner.",
    },
    Explanation {
        code: "E5002",
        title: "platform capability leaks into a lower layer",
        body: "A `core`/`alloc` module declares a platform binding or otherwise violates capability \
               closure. Move OS/libc/foreign integration into the appropriate platform layer rather \
               than making lower layers require those capabilities.",
    },
    Explanation {
        code: "E5004",
        title: "standard-library extension is not active",
        body: "A standard-library extension pack is not active at this call site. A pack that \
               extends a type of another module is not activated by importing a library module; \
               import the pack by name where its methods are used.",
    },
    Explanation {
        code: "E5005",
        title: "allocation unavailable on this target",
        body: "The selected freestanding target has no allocator for an operation that allocates, \
               such as `string.clone`. Avoid the allocating operation or supply a supported \
               target/configuration with the required allocator capability.",
    },
    Explanation {
        code: "E5006",
        title: "raw pointer cannot participate in inheritance",
        body: "A raw pointer type is used as an inheritance/implementation receiver where that \
               relation is forbidden. Wrap the pointer in an eligible type or operate through its \
               supported pointer API.",
    },
    Explanation {
        code: "E5101",
        title: "invalid process entry-point signature",
        body: "`main` has parameters other than none or one supported `std.context.ProcessContext`. \
               Use a supported entry signature and obtain process/environment authority through the \
               explicit context contract.",
    },
    Explanation {
        code: "E5301",
        title: "mutable public global is unsupported",
        body: "`extern(public) let` would expose mutable global storage across the public ABI, \
               which is forbidden. Expose state through a public function or interface method \
               instead of a mutable public global.",
    },
    Explanation {
        code: "E5302",
        title: "public function lacks ABI identity",
        body: "An `extern(public)` function has no required `@abi` family/major identity. Add a \
               valid ABI declaration; source-level `export` visibility alone does not define a \
               public binary contract.",
    },
    Explanation {
        code: "E5303",
        title: "malformed public ABI identity",
        body: "An `@abi` declaration has invalid arguments, placement metadata or identity syntax. \
               Supply the documented family string and major version form before relying on \
               manifest generation or compatibility checks.",
    },
    Explanation {
        code: "E5304",
        title: "ABI family does not belong to package",
        body: "A public ABI family's leading segment does not match the declaring package. Use an \
               identity owned by that package instead of publishing another package's family \
               namespace.",
    },
    Explanation {
        code: "E5305",
        title: "duplicate public ABI declaration",
        body: "The same public declaration name is repeated within an ABI family and major. Choose \
               unique boundary names or remove the conflicting declaration so manifest consumers \
               see one signature.",
    },
    Explanation {
        code: "E5306",
        title: "ABI attribute on unsupported target",
        body: "`@abi` appears on a declaration that is not a supported `extern(public)` function or \
               permitted file-level declaration. Move the identity to its documented \
               public-boundary position.",
    },
    Explanation {
        code: "E5307",
        title: "type unsupported at the public ABI",
        body: "The type has no defined public wire representation yet (an interface in a cell, a \
               returned slice, a nested optional, a non-public record and similar shapes). Use a \
               supported scalar/record/slice/cell shape, or keep the type behind a pointer the ABI \
               document allows.",
    },
    Explanation {
        code: "E5308",
        title: "invalid public record layout",
        body: "A `@repr(public)` record violates concrete layout rules, field eligibility or \
               attribute restrictions. Use a nongeneric supported record with eligible fields and \
               the fixed public representation rather than conflicting layout customization.",
    },
    Explanation {
        code: "E5309",
        title: "invalid public interface boundary",
        body: "An interface or interface pointer does not satisfy the public-boundary rules for the \
               requested use. Declare a supported public interface and follow its receiver, \
               ownership and representation requirements.",
    },
    Explanation {
        code: "E5310",
        title: "borrowed public interface would escape",
        body: "A public result returns a borrowed interface whose backing owner may die before the \
               consumer uses it. Return an owning supported interface or keep the borrowed \
               interface within its owner's lifetime.",
    },
    Explanation {
        code: "E5311",
        title: "multiple ABI families or majors in one library",
        body: "A single compiled library declares incompatible ABI family/major identities. Align \
               its public declarations to one family and major, or split independently versioned \
               boundaries into separate libraries.",
    },
    Explanation {
        code: "E5312",
        title: "owning public interface lacks release operation",
        body: "An interface passed by `move` lacks the required `release(write self): void` \
               contract. Provide the supported release method so the receiving library can return \
               ownership exactly once.",
    },
    Explanation {
        code: "E5313",
        title: "invalid dynamic public-library API description",
        body: "A `load<Api>` request or API field does not match the supported name/signature/ABI \
               description. Give each imported API entry its own correctly named `extern(public)` \
               function field and valid library contract.",
    },
    Explanation {
        code: "E5314",
        title: "public ABI baseline is incompatible",
        body: "The current public ABI differs incompatibly from its selected baseline without the \
               required version change. Review the diff, raise the major when appropriate, or \
               deliberately regenerate the baseline for a new contract.",
    },
    Explanation {
        code: "E5315",
        title: "ABI baseline cannot be read or validated",
        body: "The requested ABI baseline is missing, unreadable or malformed. Supply a valid \
               manifest at the selected path before compatibility checking; this is distinct from a \
               valid baseline reporting an ABI difference.",
    },
    Explanation {
        code: "E5402",
        title: "invalid const generic argument",
        body: "A const generic argument is not a supported compile-time nonnegative `usize` value \
               or violates its required domain. Supply a valid constant rather than a \
               negative/runtime value.",
    },
    Explanation {
        code: "E5403",
        title: "invalid fixed-array length",
        body: "A fixed-array length is negative, unrepresentable or not a supported compile-time \
               length. Choose a nonnegative constant length within the representable layout limits \
               for its element type.",
    },
    Explanation {
        code: "E5404",
        title: "array literal length mismatch",
        body: "The number of literal elements differs from the target fixed-array length. Match the \
               declared length or use the appropriate repeated-element constructor with a valid \
               compile-time count.",
    },
    Explanation {
        code: "E5405",
        title: "invalid typed pointer alignment",
        body: "`AlignedPtr<T, N>` requests an alignment that is not a permitted positive power of \
               two or does not meet the typed-pointer contract. Supply a valid constant alignment \
               and preserve it at construction/use.",
    },
    Explanation {
        code: "E5406",
        title: "const parameter must be explicit",
        body: "The compiler cannot infer the required const generic parameter for this use. Supply \
               that parameter explicitly in the supported generic form rather than assuming a \
               runtime argument determines it.",
    },
    Explanation {
        code: "E5407",
        title: "array repetition count is not constant",
        body: "The count in `[value; N]` is not a supported compile-time `usize`. Use a valid \
               constant count or a runtime collection when the size must be determined during \
               execution.",
    },
    Explanation {
        code: "E5408",
        title: "cannot consume a noncopyable indexed element",
        body: "An indexed access attempts to move a noncopyable element without a supported \
               partial-move path. Borrow with `read`/`write`, use the enabled supported \
               partial-move form, or move the whole array.",
    },
    Explanation {
        code: "E5409",
        title: "value cannot be boxed as unknown",
        body: "Converting this type to `unknown` would violate the box's owning bitwise-copy \
               payload contract. Use an eligible value type or an explicit supported \
               handle/representation instead of boxing a noncopyable invariant-bearing payload.",
    },
    Explanation {
        code: "E5410",
        title: "view escapes its owner",
        body: "A `read`/`write` view is returned, stored, captured or otherwise kept after its \
               owner's storage ends. Keep the view inside the owner's scope, return the owner, or \
               copy the value.",
    },
    Explanation {
        code: "E5411",
        title: "array repetition needs a Copyable element",
        body: "`[value; N]` builds N elements from one value, so the element must be `Copyable`. A \
               type with a destructor would be dropped multiple times. Use distinct constructions \
               (`[a, b, c]`) or make the value `Copyable`.",
    },
    Explanation {
        code: "E5501",
        title: "field handle used as a value",
        body: "A `for field` binding is a structural field handle, not its runtime contents. Use \
               its metadata such as `.name`, `.index`, `.Type`, or project the field with \
               `e.(handle)`.",
    },
    Explanation {
        code: "E5502",
        title: "projection operand is not a field handle",
        body: "The operand inside `.(...)` is not a valid structural field handle. Use the handle \
               introduced by the appropriate `for field` loop instead of an ordinary value or type \
               name.",
    },
    Explanation {
        code: "E5503",
        title: "field handle belongs to another receiver",
        body: "A structural field projection applies a handle to a base of the wrong receiver type. \
               Project the type whose fields the loop enumerates, or iterate the fields of the \
               actual base type.",
    },
    Explanation {
        code: "E5504",
        title: "invalid item-handle member",
        body: "An item handle is queried with an unsupported member or predicate. Use the \
               documented item metadata, including `IsFunction`/`IsType` in their supported \
               predicate context, rather than treating it as an arbitrary object.",
    },
    Explanation {
        code: "E5505",
        title: "item handle does not name a callable function",
        body: "A structural item call refers to an item that is not a function or cannot be called \
               in that context. Select a function item and satisfy its supported signature before \
               invoking it.",
    },
    Explanation {
        code: "E5506",
        title: "item set used as a runtime value",
        body: "An item set is a compile-time registry, not a first-class runtime value. Use its \
               supported `.count` or `for item` iteration instead of passing or storing the \
               registry itself.",
    },
    Explanation {
        code: "E5507",
        title: "invalid declaration in item-level block",
        body: "A structural item-level block contains a construct not permitted in that declaration \
               context. Keep supported declarations/structural selections there and move runtime \
               statements into function bodies.",
    },
    Explanation {
        code: "E5508",
        title: "retired build generator form",
        body: "The `build generator` declaration form has been retired. Write supported top-level \
               declarations or use the documented build-input integration rather than expecting a \
               generator to inject arbitrary module structure.",
    },
    Explanation {
        code: "E5509",
        title: "invalid item-set declaration or visibility",
        body: "An item-set registry is malformed, misplaced or used outside its supported \
               visibility/iteration contract. Declare and consume the compile-time set through \
               supported local registry forms rather than treating it as exported runtime data.",
    },
    Explanation {
        code: "E9000",
        title: "internal compiler error",
        body: "The compiler reached an impossible state. This is a bug in TypedNative, not a \
               problem with the program. Please report it with the source that triggered it, the \
               command line and the compiler version; the analysis stops with exit code 101.",
    },
    Explanation {
        code: "E9001",
        title: "invalid internal representation",
        body: "A compiler verifier found malformed MIR, unresolved internal types or another \
               structural IR invariant violation. Report the source, options and relevant IR dump; \
               valid source must not require manual IR repair.",
    },
    Explanation {
        code: "E9002",
        title: "unsupported internal print lowering",
        body: "The frozen C backend reached a print value/type it cannot emit. Use LLVM for current \
               language support; if the supported front end accepted an invalid print shape, report \
               that compiler inconsistency.",
    },
    Explanation {
        code: "E9003",
        title: "missing C backend layout metadata",
        body: "C emission lacks a required field index or concrete layout fact. This is an internal \
               backend invariant failure; preserve the reproducer and use LLVM rather than guessing \
               field offsets.",
    },
    Explanation {
        code: "N0000",
        title: "supporting diagnostic note",
        body: "This note adds context to its parent diagnostic, such as an earlier declaration, \
               call candidate or safety requirement. Interpret its labels together with the \
               parent's specific code; it is not a separate compilation failure.",
    },
    Explanation {
        code: "N2002",
        title: "managed access modifier order normalized",
        body: "The parser accepted a storage/access modifier order that it normalizes to `managed \
               read` or `managed write`. Use the canonical order in source; the note describes \
               normalization rather than a changed access contract.",
    },
    Explanation {
        code: "N2003",
        title: "explicit managed storage selected",
        body: "The declaration explicitly requests managed storage, so storage analysis selects \
               `Heap + Traced`. Remove that explicit choice only if an eligible ownership/lifetime \
               policy supports the intended replacement.",
    },
    Explanation {
        code: "P1900",
        title: "implicit managed storage required",
        body: "Storage analysis cannot prove an eligible untraced ownership/lifetime placement and \
               selects `Heap + Traced`. The reason identifies the escape/alias condition; \
               restructure ownership if avoiding managed storage is a requirement.",
    },
    Explanation {
        code: "W0301",
        title: "ambiguous nested optional fallback",
        body: "A nested optional combined with bare `none` through `??` fits more than one \
               supported interpretation. Add an explicit type or spell the intended optional \
               fallback so the selected result layer is clear.",
    },
    Explanation {
        code: "W0302",
        title: "discarded Result",
        body: "An expression statement evaluates a `Result` and throws the error away. Handle it \
               (`try ... else`, `match`, `?`) or discard it explicitly with `let _ = \
               expression;` if ignoring the error is intended.",
    },
    Explanation {
        code: "W1101",
        title: "unmarked write argument",
        body: "The callee declares a `write` parameter but the argument is not written as `write \
               value`. The mark documents the mutation and is not a permission. Add `write ` at \
               the call site, or pass a copy if the callee should not modify the caller's value.",
    },
    Explanation {
        code: "W2603",
        title: "formatter could not attach comment",
        body: "The formatter could not associate a comment with its normal syntax anchor and \
               preserved it in place. Review that comment's placement before accepting the \
               formatted output; do not assume the comment was discarded.",
    },
    Explanation {
        code: "W3201",
        title: "unknown attribute",
        body: "The attribute name is not compiler-known. The warning suggests the nearest known \
               name. Fix the spelling; an unknown attribute is preserved but has no effect (and is \
               an error under `--deny-unknown-attrs`).",
    },
    Explanation {
        code: "W3202",
        title: "use of a deprecated declaration",
        body: "The declaration is marked `@deprecated`. The program still compiles and runs; the \
               marker documents that the declaration should be replaced. When the marker carries \
               a message, the note names the replacement. Move the use to the supported \
               declaration.",
    },
    Explanation {
        code: "W4301",
        title: "duplicate import",
        body: "The same import is repeated without introducing a distinct needed binding. Remove \
               the redundant declaration so the module's dependency/binding list stays clear; \
               duplicate imports do not grant extra visibility.",
    },
    Explanation {
        code: "W4302",
        title: "import shadows a builtin type name",
        body: "An import binds a local name also used by a builtin type. Choose an alias to avoid \
               confusion between module/value use and type syntax; the warning does not silently \
               replace builtin type identity.",
    },
    Explanation {
        code: "W4435",
        title: "excluded C source was not selected",
        body: "A build configuration excludes a C source that source expansion never selected. \
               Correct the exclusion spelling/path or remove it; the warning helps detect an \
               ineffective build-filter rule.",
    },
    Explanation {
        code: "W4436",
        title: "unrecognized target fact value",
        body: "A target fact is compared with a string the compiler does not recognize for that \
               fact. Check spelling and supported values; it remains an ordinary comparison, \
               allowing deliberate future-target handling.",
    },
    Explanation {
        code: "W5101",
        title: "reusable API takes the bootstrap process context",
        body: "An exported reusable API takes the bootstrap ProcessContext, possibly through a \
               nested type, instead of a narrower context slice. Keep the bootstrap context at the \
               entry boundary and pass only the specific authority/context slice the reusable API \
               needs; the context lint is advisory.",
    },
    Explanation {
        code: "W5314",
        title: "command-line ABI baseline overrides build declaration",
        body: "The command line selects a different ABI baseline than `build.tn` declares. Check \
               that this override is intentional so compatibility is measured against the intended \
               library contract.",
    },
];

/// The explanation for `code`, case-insensitively; `None` when the code has no
/// written explanation.
pub fn explanation(code: &str) -> Option<&'static Explanation> {
    let code = code.trim();
    EXPLANATIONS
        .iter()
        .find(|entry| entry.code.eq_ignore_ascii_case(code))
}

/// The plain-text form printed by `tn explain <CODE>`.
pub fn render_plain(explanation: &Explanation) -> String {
    format!(
        "{}: {}\n\n{}\n",
        explanation.code, explanation.title, explanation.body
    )
}

/// The Markdown form served by `typednative/explain` for the editor's virtual
/// document.
pub fn render_markdown(explanation: &Explanation) -> String {
    format!(
        "# {} - {}\n\n{}\n",
        explanation.code, explanation.title, explanation.body
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_sorted_and_well_formed() {
        let mut previous = "";
        for entry in EXPLANATIONS {
            assert!(
                previous < entry.code,
                "`{}` must follow `{previous}`",
                entry.code
            );
            previous = entry.code;
            assert_eq!(entry.code.len(), 5, "{}", entry.code);
            assert!(entry.code.as_bytes()[0].is_ascii_uppercase());
            assert!(entry.code[1..].bytes().all(|byte| byte.is_ascii_digit()));
            assert!(!entry.title.is_empty(), "{}", entry.code);
            assert!(!entry.body.is_empty(), "{}", entry.code);
        }
    }

    #[test]
    fn the_lookup_is_case_insensitive_and_unknown_is_none() {
        assert_eq!(explanation("E0301").map(|entry| entry.code), Some("E0301"));
        assert_eq!(
            explanation(" e0301 ").map(|entry| entry.code),
            Some("E0301")
        );
        assert!(explanation("E9999").is_none());
        assert!(explanation("").is_none());
    }

    #[test]
    fn both_renderings_name_the_code_and_title() {
        let entry = explanation("E0301").expect("E0301");
        let plain = render_plain(entry);
        assert!(plain.starts_with("E0301: type mismatch\n\n"), "{plain}");
        assert!(plain.ends_with('\n'));
        let markdown = render_markdown(entry);
        assert!(
            markdown.starts_with("# E0301 - type mismatch\n\n"),
            "{markdown}"
        );
    }
}
