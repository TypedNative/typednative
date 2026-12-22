# Phase 60 — Text Encodings

> **Revision:** 1 · **Spec:** frozen
> **Implementation status:** Done — Phase 60 codec inventory and finalization implemented on LLVM. See [validation](../status/phase-60.md).

Depends on Phases 50, 51 and 59. The [revision 2 design](../design/text-encodings-design.md)
§7 defines the codec contracts, constructors, error behavior, streaming limits, and
the one-shot inventory. Its §8 defines the conformance cases.

Plain codecs are strict and retain an initial U+FEFF. Explicit replacement modes emit
one U+FFFD per malformed subpart and count replacements. A malformed prefix does not
consume its following delimiter. Replacement text is intended for display.

BOM-aware decoding chooses a recognized Unicode encoding before reading the body.
UTF-32LE takes precedence over UTF-16LE. Without a BOM the decoder uses its configured
fallback. Use the declared encoding when the input protocol specifies one.

Windows-1252 maps its five undefined Microsoft/Python bytes to the corresponding C1
controls, preserving byte round trips. Base64URL is canonical and unpadded by default.

Phase 50's step engines make the final call after exhausting input. An already
finished codec is not invoked again. A caller must supply more room after NeedOutput.
