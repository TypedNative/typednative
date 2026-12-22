# Experimental attribute selection validation

The benchmarks compare the unchanged source with the compiler before attribute
support and the compiler with support. CLI binaries use the dev/debug profile;
this is frontend/MIR/LLVM emission cost, not native ECS throughput.

`compare.py` preserves the initial candidate and its repeated control cohort.
`compare_delivery.py` uses the final candidate after removing per-attribute-list
hash-seed initialization from experimental option validation. A two-name registry
uses an empty Vec and allocates only on explicit requests. No further optimizer,
runtime or application change is included.

```powershell
python projects/performance/experimental_attrs/compare_delivery.py prepare projects/performance/experimental_attrs/target/delivery
python projects/performance/experimental_attrs/compare_delivery.py measure projects/performance/experimental_attrs/target/delivery
python projects/performance/experimental_attrs/verify.py projects/performance/experimental_attrs/target/delivery
```

Directories already exist in this delivery; use a new output directory to repeat.
Preparation emits/optimizes16 modules (8 old/new pairs) across f32/f64, GC/noGC
and global feature0/1. It verifies expected vector arithmetic and records raw IR
compatibility after CLI line-ending normalization. Timings use8 alternating
ABBA/BAAB blocks per case,32 observations,64 per cohort, with no concurrent agent
build/test activity. The small and imported ECS inputs are unchanged and hashed;
all observations, hashes, summaries and unfavorable blocks are retained.

The final code is a syntax/selection feature. It does not create new optimizer
families or establish native speedup. Attribute-selected behavior, safety
fallback, generic/method identity, cache scopes and native-test source filtering
are tested separately in the driver integration tests and directive corpus.
