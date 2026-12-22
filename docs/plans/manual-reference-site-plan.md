# English manual: reference, tutorials and static HTML

User request: rewrite manual/ as the user-facing reference and learning site,
publishable on GitHub Pages, retaining fenced Markdown code as the editable source.
English explicitly confirmed. Preserve the current pending compiler/Phase57 work.

## Structure and constraints

- Markdown is canonical; generated HTML lives in target/manual-site, never a
  second hand-maintained copy. MkDocs1.6.1/Material9.8.2 are documentation-only
  dependencies in an isolated environment; no compiler dependency changes.
- Keep01–10 source filenames and existing section anchors for old GitHub links.
  Rewrite reference prose/status, add C/native FFI and optimization references.
- Add a guided tutorial path, complete source fixtures and reviewed output oracles.
  Full-program Markdown markers bind examples to source; fragments are not
  falsely described as independently executed programs.
- Ship accessible responsive HTML, local search, section navigation, code copy,
  light/dark themes, and .html routes supporting GitHub project subpaths.
- Resolve repository source citations from actual GitHub environment/configuration;
  never invent a repository URL. Local previews provide safe source text copies.
- Keep normative authority in docs/plans; status comes from current records,
  not historical manual claims or blanket phase-banner interpretations.
- Prepare a Pages workflow without committing, pushing or deploying remotely.

## Work

- [x] Rewrite reference chapters and add practical tutorials/landing pages.
- [x] Add static-site configuration, source-link handling, theme and root README.
- [x] Gate complete examples with test_support::Scratch, process exit status and
  reviewed stdout at O0/O2; retain focused no-GC coverage where explicitly valid.
- [x] Add Markdown/source and built HTML link/anchor checks, including project
  subpaths and code-fence preservation.
- [x] Build actual HTML; browser-check navigation/search/code copy, desktop and
  mobile readability, theme and external source references.
- [x] Document build/publish/contribution commands and current validation limits;
  prepare GitHub Pages configuration and scoped ignore exceptions.

Do not normalize a compiler defect into a language rule, silently update golden
output or infer that every historical "verified" fragment is verified today.
Run only relevant documentation/example checks; source-language/spec behavior is
not changed by this rewrite. Record actual failures and platform limitations.

Delivery and exact validation scope: [manual-site-delivery.md](../status/manual-site-delivery.md).
