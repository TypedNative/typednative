# Cross-language performance contract

The user authorized the six benchmark groups proposed in chat, including I3/I4
experiments. This project uses standalone C, Rust and TypedNative programs and a
Python standard-library runner. No compiler/runtime changes. Sources stay under
the existing ignored `projects/` convention; generated artifacts use `target/`.

Shared C support exports `perf_case`, `perf_n`, `perf_rounds`, `perf_width`,
`perf_hint` (all return uint64), `perf_now` (nanoseconds),
`perf_opaque(void*)`, `perf_peak` (peak RSS bytes). Input comes from PERF_*
environment variables. All programs print one line of space-separated integer
key/value fields: `checksum=... ns=... allocs=... frees=... rss=...`.
Capture allocation counters before/after the work, before printing. C/Rust
counts represent allocation/reallocation operations, not necessarily malloc
calls; report this limitation. Use a separate external opaque function on
buffers/records each round to prevent folding. No undefined integer overflow.

Cases (N elements, R rounds, W u64 words per record, H hint):

1/2 array sum: setup [i%251], then R passes checksum += each element;
1 uses container indexing, 2 a captured slice.
3/4 array update: same setup, R passes each element +=1; checksum of final
buffer, index/slice respectively. 5 filter: setup same, R passes push even
elements to an initially empty result with exact capacity N, checksum all
output values. Result dropped each round. Input setup is outside timing.

6/7/8 struct direct/optional/result: setup N records W words, word j =
(i+j)%251. R passes read record by value through a function (direct, Option,
Result success), increment word0, write record back. Checksum ALL final words.
W=2/8/32/128 (16/64/256/1024 bytes). No opaque calls per element; expose full
buffer once per round. Checked out-of-range failure path retained.

9/10/11 growing records: R times build empty buffer of N records, each W words
all i%251; checksum all words, drop. Capacity 0/N/N//8 respectively.
W=1/8. Include allocation, initialization and destruction in timed work.

12 allocation churn: R cycles each construct N independently owned buffers of
W u64 words, each word i%251. Hold all buffers until complete, checksum ALL
words, then drop all. W=4/1024, N selected by runner to bound memory.

13/14 parsing: setup byte input containing N repetitions of `123,456,789\n`.
R passes parse unsigned decimal and delimiter (`,`/newline); checksum values.
13 no output storage, 14 append every number to exactly reserved u64 buffer
then checksum it. Reject invalid input; delimiters terminate each number.

15/16 I4 factory/caller storage: R times create record {buffer of N u64 values
i%251, count=N}, via returning owned record / filling existing empty record.
Checksum buffer, drop per iteration. W ignored. This tests current behavior,
does not implement return slots. Expose only the buffer payload; the record address itself must not escape.

17 mixed-reference graph (GC-only TN): R cycles allocate N roots, each root
owns payload W u64 words all i%251 and references a separately allocated leaf
with value i%251. Keep roots for which i%100 < H (H=0/50/100), checksum retained
payload plus leaf, release roots at cycle end. Other roots discarded during
construction. No cycles. C/Rust explicitly destroy roots/leaves; TN classes
use GC. Report differing reclamation strategies, do not pretend no-GC supports
classes. Measure per-cycle durations separately for pause distribution.

18/19/20/21 matched typed sparse ECS insert/query/update/churn. Position
{x=i,y=2*i} for every entity, Velocity {x=3,y=4} for even entities. Each component
set owns sparse, dense-to-entity and dense arrays; sparse uses sentinel N for
missing entries, resized to entity+1 on insertion. H=0 no reserve, H=1 exact
capacities (position N, velocity ceil(N/2), sparse N). Entity ids implicit.
Query plan stores pairs of dense indexes, walking velocity dense-to-entity and
checking position sparse. H=1 reserves ceil(N/2) pairs, H=0 grows naturally.
18: R construct/drop worlds, checksum all position x+y. 19: setup world+plan,
R query passes checksum position x+y+velocity x+y. 20: setup world+plan,
R passes update matched position += velocity, checksum all final position x+y.
21: R build worlds+plans, one update, checksum all position x+y, drop both.
Setup for 19/20 is outside timed section; reserve policy equal in all languages.

Correctness: Python oracle checks all outputs and boundary sizes (including 0,
1, odd populations), with O0 and O2 smoke validation before timing. Distinct
record words detect permutations. A deliberate wrong checksum must be rejected.
Benchmark configurations use bounded deterministic input sizes, no overflow.
Common O2/generic/no LTO is the primary comparison. Native/O3 is a separate
profile if supported consistently. Randomized interleaved fresh processes,
warmups, medians and p95/spread; builds never overlap timings.
