# English manual and static reference site

Delivered in the existing `codex/borrow-safety-no-gc` worktree on 2026-11-28.
English was explicitly selected by the user. Prior compiler/Phase 57 work is
preserved; no commit, push or remote deployment was performed.

```yaml
spec_ref: "Derived user manual; existing phase specifications remain authoritative; no normative rule changes"
files_changed:
  - path: "manual/01-syntax.md through manual/12-optimizations.md"
    why: "Rewrite reference prose, preserve numbered reference headings, correct obsolete support claims, add FFI and optimization chapters"
  - path: "manual/tutorials/, manual/examples/"
    why: "Seven guided tutorials, complete programs and reviewed expected output; repair two legacy examples' output formatting without rewriting goldens"
  - path: "manual/index.md, manual/README.md, README.md, manual/BUILDING.md"
    why: "HTML and GitHub entry points, source authority, prerequisites, contribution and publication instructions"
  - path: "mkdocs.yml, manual/requirements.txt, manual/assets/, manual/overrides/"
    why: "Pinned documentation-only MkDocs/Material build, responsive theme, local search, code copy and light/dark modes"
  - path: "manual/tools/, crates/driver/tests/manual_examples.rs, manual/examples/verify.ps1"
    why: "Bound source citations, validate generated links, compile/run real examples and bind Markdown programs to fixtures"
  - path: ".github/workflows/manual.yml, .gitignore"
    why: "Track only the new workflow under the previously ignored directory; build PRs and deploy only the actual default branch"
  - path: "docs/plans/manual-reference-site-plan.md, docs/status/manual-site-delivery.md"
    why: "Record scope, implementation and validation evidence"
invariants_preserved:
  - "Markdown, including literal fenced code, remains the editable source; generated HTML is under target/"
  - "Specifications and canonical design retain authority; experiments are not advertised as defaults or speed guarantees"
  - "384 inputs in reports/call-specialization/source-candidate.json retain their exact SHA256 hashes"
  - "No compiler/runtime/stdlib production changes or Cargo dependency changes from this manual task"
  - "Reviewed legacy .expected outputs remain unchanged; comparison normalizes only CRLF, not trailing whitespace"
  - "Real native test builds use test_support::scratch::Scratch and check both build/run exit status"
  - "No invented repository URL; CI derives real repository/SHA, local previews include cited public text sources"
  - "Output cleanup is restricted to a child of repository target/; private/outside-repository citations reject"
spec_gaps_found: []
tests_added:
  - "documented_programs_compile_and_match_reviewed_output: 16 programs, 34 native executions at O0/O2; 32 GC plus 2 no-GC; DLL libraries built at both levels"
  - "complete_markdown_programs_match_their_compiled_source: nine complete fences, including module helpers; literal instructional markers inside fences are ignored"
  - "Eight renderer/checker unit tests: source URLs, escaping, tree links, path boundaries, project prefixes, broken files/fragments, UTF8 source copies and cleanup guard"
commands_run:
  - cmd: "cargo test -p driver --test manual_examples -- --nocapture"
    result: pass
    note: "Final 2/2, 23.32s, actual exit0; reports/manual-examples-final-checked.log and .exit"
  - cmd: "python manual/tools/test_site.py"
    result: pass
    note: "8/8; reports/manual-site-tests.log; documentation virtual environment"
  - cmd: "python -m mkdocs build --strict; python manual/tools/check_site.py target/manual-site"
    result: pass
    note: "Final root and /manual-site/ builds: 22 HTML files (21 content pages plus 404), 2987 local links/assets each, zero errors; reports/manual-build-{root,subpath}.log and manual-links-{root,subpath}.log"
  - cmd: "Raw Markdown link inventory"
    result: pass
    note: "457 relative file links resolve; reports/manual-markdown-links.log. HTML checker additionally checks generated HTML fragments. External network links are not crawled."
  - cmd: "cargo fmt --all -- --check"
    result: pass
    note: "Final formatting check after the scanner fix"
  - cmd: "cargo check --workspace --all-targets"
    result: pass
    note: "reports/manual-workspace-check.log; final scanner also compiled by all-targets Clippy and native test"
  - cmd: "cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: pass
    note: "Actual exit0 in reports/manual-workspace-clippy-final.exit; existing filesystem hard-link/incremental-copy warnings retained"
  - cmd: "python scripts/check_status.py --self-test; python scripts/check_status.py"
    result: pass
    note: "1042 asserted / 74 check-only / 0 pending; banners, index and roadmap agree; manual-status logs"
  - cmd: "Workflow YAML parse and guard assertions"
    result: pass
    note: "PR/push/manual triggers; read-only build including Pages metadata; separate default-branch deploy with Pages/id-token permissions. Not executed on GitHub."
  - cmd: "Browser visual and interaction inspection"
    result: pass
    note: "IAB at localhost8766: desktop and 390x844 mobile, nested menu expansion and tutorial navigation, search ownership and experimental_opt, source text rendering, light/dark themes, focused-button contrast, no observed console errors"
  - cmd: "cargo test --workspace / full corpus / full gap re-verification"
    result: skipped
    note: "Documentation and new focused tests only; frozen production compiler input hashes unchanged. Earlier compiler delivery gates are not presented as new runs."
metrics_exceeded: []
open_risks:
  - "Pages workflow is prepared, not remotely executed or published. No Git remote is configured here; repository Pages settings/environment rules must be configured on GitHub."
  - "Native executions were on Windows; the Windows DLL example is explicitly skipped on other hosts. No cross-platform runtime claim."
  - "Reference fragments are not all standalone programs. Nine complete fenced programs are bound to fixtures; illustrative and negative snippets remain distinct."
  - "Copy button produced its success toast; the integrated clipboard read API returned empty text, so clipboard payload was not independently verified."
  - "Material9.8.2 announces end of support on 2027-05-05; plan a documentation-theme upgrade/migration before that date."
```

The original output verifier removed trailing whitespace and did not reject
failed child processes. Exact checking exposed the ownership example's spacing
and final newline, then the stdlib example's final Drop newline. Both fixtures
were repaired against existing reviewed goldens. Logs of the failing checks are
retained under `reports/manual-examples-{baseline,green}.log`.

Independent static review found the instructional marker collision; it was
reproduced with actual exit101 (`reports/manual-marker-red.log`) before adding
fence-aware scanning. A second review found dark-button hover/focus contrast;
the final CSS explicitly sets dark text on the accent background. Browser
inspection confirmed the settled focused colors (`rgb(21,33,38)` on
`rgb(100,211,187)`). Final independent static review found no remaining concrete
issue; it did not independently execute the site or native tests.

The first sandboxed HTTP preview could not be reached from IAB. A loopback-only
host preview on port8766 resolved that environment limitation; no network
isolation or firewall settings were changed. Final root output is
`target/manual-site-root/`; the project-subpath preview is
`http://127.0.0.1:8766/manual-site/`.

## User-requested commit checkpoint (2026-11-28)

The initial delivery above preceded commits. Before this follow-up, fresh full
nextest passed2428/2428,0skipped,363.091s; workspace check/Clippy/fmt,
frozen-C build and doctests passed. The full ledger remains OPEN3/DRIFT0/
REGRESSION0/ok211, with the same97bdcae1 compiler pin. Eight renderer tests
and a new strict HTML build/link check passed22files/2987links/0errors.
Offline benchmark reconciliation collected no new timing. The initial
skipped-full-suite entry remains historical, not the latest verification state.
The Pages workflow is still unexecuted remotely; no push or publication.
