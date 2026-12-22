# Async output access and allocator effect boundaries

2026-12-03. Owner-approved resolutions; **adopted by Phase47 revision83 and Phase50 revision118**. Supplements the approved async-suspension-design revision2, whose acceptance remains in progress.

## Output access

Approved source contract: Task<T> is an ordinary owned task and await produces T. Existing Phase41 place returns distinguish `write T` from an owned T through callable metadata; that distinction is absent after the value becomes Task<T>. Preserving it only on the original call would fail task moves, wrappers, generic calls and interface results.

Reproduction in target/async-await/implementation-source/async_return_place.tn: async borrow(write v:Value):write Value returns v; let write r=await borrow(write v); r.n+=1; original v.n stays41 rather than42. The explicit trusted place variant in async_return_place_explicit.tn reaches LLVM with ptr/value mismatch. The implicit `return v` source is itself invalid under Phase41: corrected checking must reject it with E0301, while the trusted explicit-place source must mutate the original owner. Returned Slice views already pass; they do not resolve this place category.

Approved resolution: carry the output access category in canonical task type identity. `Task<T>` continues to denote an owned value output; `Task<write T>` denotes a place output, with pointer representation and external-owner loan preservation. Await retains this category through specialization and bindings. Read view results similarly preserve their existing ownership contract. Require the normal return-place proof; reject a place into a destroyed frame. This extends the type grammar/representation explicitly and needs normative adoption before implementation.

Rejected alternative: reject async place-result declarations explicitly while retaining borrowed Slice/view values, and defer first-class output-access typing. This is smaller but narrows the approved delivery contract and cannot be called full support for all existing return categories.

## Allocator effects

DESIGN-3.10/3.11 require explicit dynamic ceilings and forbid suspending/opaque-I/O CPU work. Phase47 rev82 implements that boundary. Standard Allocator currently receives a conservative broad ceiling because arbitrary user implementation bodies have not been constrained. Consequently Array allocation/deallocation through its erased allocator is broad even when the usual runtime backend is CPU memory allocation.

Concrete acceptance failures: nested parallel failure aggregation and destruction (tests/parallel/parallel_region_nested_failure.tn, parallel_failure_flatten.tn) use Array-backed failure payloads and erased allocator calls inside outer CPU work. These remain E4720; pure pfail native bookkeeping itself has been declared and tested effect-free. Weakening the compiler's unknown/dynamic rule would hide user allocator I/O.

Approved resolution: make the allocator protocol explicitly non-suspending and free of application opaque I/O (`@effect_ceiling("none")`) so implicit allocation/deallocation is valid in CPU work; audit implementations and reject an implementation exceeding this bound. Internal memory/synchronization syscalls retain the CPU-memory classification. Application file/socket/stdio I/O in an allocator implementation would be rejected by this protocol contract. This is a normative library restriction and requires a Phase50 amendment.

Rejected alternative: preserve the broad allocator contract. CPU work using erased allocation then remains rejected until allocator effect ceilings become part of allocator type identity and survive storage in containers. That is a larger effect-polymorphic container/allocator change; it preserves arbitrary allocator I/O outside CPU work.

## Source rule requiring this report

Repository AGENTS.md: "If sources conflict or terminology is unresolved, do not invent a rule; report the conflict." The approved design requires both correct return ownership and static CPU effects, but does not choose these two representation/protocol boundaries. Intermediate runtime/matrix results do not settle them. The owner selected both recommended resolutions on2026-12-03. Phase47 revision83 and Phase50 revision118 adopt them; implementation and acceptance remain in progress. No owner decision remains pending for these two contracts.
