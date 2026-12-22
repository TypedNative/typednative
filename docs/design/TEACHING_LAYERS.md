# Teaching layers (S12)

> **Status:** Accepted (2026-10-24, owner). Documentation only; no compiler change.
> **Origin:** `docs/design/SURFACE_DECISIONS.md`, decision S12 (moved here from its section 4).
> **Scope:** the order in which the user-facing documentation and tutorials introduce the language. Semantics stay in `docs/plans/`.

The language is taught in four layers. A first tutorial stops after layer 1; layers 2 and 3 are introduced only when a program needs them.

- **Layer 0, entry:** `let`, `function`, `struct`, control flow, `T?`, `Result`, templates, arrays. Memory is automatic.
- **Layer 1, access control:** `read`/`write`/`move`, `Drop`, the E11xx diagnostics.
- **Layer 2, structure:** storage (`managed`, `region`), `class`, `interface`, `extension`.
- **Layer 3, low level:** SIMD, representation attributes, `trusted`, FFI and the compile-time layers.
