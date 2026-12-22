# Design-to-Specification Authoring Guide

Use this guide for new feature Designs and the feature Plans derived from them. The goal is a normative Specification that independent authors can write without inventing important language decisions. This guide does not retroactively change frozen phase documents; changes to those follow `AGENTS.md`.

## Artifacts and authority

| Artifact | Purpose |
|---|---|
| Design | Record intended semantics, decisions, rationale, invariants, limits, and open questions. |
| Feature Plan | Inventory every rule to specify, its source, dependencies, interactions, edge cases, and blockers. |
| Specification | Define observable acceptance, rejection, behavior, and bounded implementation freedom. |
| Implementation | Choose algorithms, internal structures, passes, runtime mechanisms, and tests that satisfy the Specification. |

`docs/IMPLEMENTATION_PLAN.md` is the repository-wide roadmap and invariant map, not a feature Plan. Frozen `docs/plans/*` documents are implementation-grade Specifications and win over Design prose. A feature Plan cannot override them. New artifacts normally use `docs/design/<feature>-design.md` and `docs/plans/<feature>-plan.md`; follow an established feature-family naming convention if one exists. Register adopted artifacts in `docs/design/README.md`. Neither a filename nor a phase number makes an artifact normative.

Read the relevant phase documents and Design sections before drafting. Use the conflict order in `docs/design/README.md` as a fallback, but identify the *specific decision or rule* retained, amended, or superseded, with source and revision. A newer document does not silently replace every older rule. If a frozen phase must change, first record the spec change in `docs/plans/CHANGELOG.md`, bump its `Revision` and `Implementation status` banners, and synchronize the phase index and roadmap as required by `AGENTS.md`.

## Design requirements

A Design may use a feature-appropriate structure, but must make these items easy to find:

1. Scope, non-goals, terminology, and applicable prior rules.
2. Decisions with stable local IDs, status, rationale, and relevant alternatives. Distinguish examples and proposals from accepted decisions.
3. Intended observable behavior, semantic invariants, and limits of permitted divergence.
4. Interactions with existing features and exact earlier rules retained or proposed for change.
5. Open questions and deliberate deferrals, each with impact and a resolution or safe-deferral criterion.

Do not select an internal compiler strategy merely to fill a semantic gap. Do not delegate an observable language choice to the implementer without explicitly classifying and bounding that freedom.

## Feature Plan requirements

A feature Plan maps the contract to be written; it is neither a second Specification nor only a schedule of engineering tasks. Include the following sections when applicable. If omitting one could conceal a gap, mark it **Not applicable** with a short reason.

1. **Scope, non-goals, dependencies, and terminology:** include affected phases and documents.
2. **Imported Design decisions:** list IDs, exact source sections, status, and prospective rules.
3. **Decision Matrix:** classify every material choice using the states below.
4. **Rule inventory:** cover syntax and ambiguity; name lookup; types, inference, conversions, generics, and constraints; ownership and lifetime; evaluation order and effects; initialization and destruction; compile-time and runtime behavior; ABI and FFI where relevant.
5. **Invalid cases and diagnostics:** state the failure condition, stage, and entity to identify. Distinguish errors, warnings, permitted divergence, and forbidden behavior. Freeze exact wording only if it is a compatibility contract.
6. **Cross-feature compatibility:** for each affected feature, cite the prior rule, say whether it is retained or changed, identify its owning document, and describe any migration.
7. **Semantic invariants and implementation freedom:** separate language semantics and public ABI from this compiler's internal requirements and illustrative lowering. Specify only ordering and information needed to preserve observable behavior.
8. **Cases and counterexamples:** provide accepted, rejected, and boundary cases for important rules. Probe cycles, identity, aliasing, order, failures, targets, and optimization when relevant.
9. **Traceability and readiness:** map Design decision -> Plan requirement -> prospective Specification rule -> conformance scenario. Record blocked sections and the readiness result.

### Decision Matrix

Each row needs an ID, exact question or decision, classification, source, affected rules, and reason. Add an owner and resolution criterion for open items.

| State | Meaning and treatment |
|---|---|
| `CLOSED` | One semantic outcome is required; carry it into a normative rule. |
| `CONSTRAINED` | Several outcomes are permitted; define their set and observable limits. |
| `IMPLEMENTATION-DEFINED` | Implementations may make different observable choices and must document them; use only if divergence for valid programs is acceptable. |
| `UNSPECIFIED` | Programs cannot rely on which permitted outcome occurs; enumerate permitted outcomes or bounds. This is not missing information. |
| `OPEN` | A necessary decision is unmade; state the question, alternatives, impacts, affected features, blocked rules, owner, and closure criterion. |
| `DEFERRED` | Future work is excluded; explain why the current feature remains semantically complete. |
| `INTERNAL` | Equivalent implementations may differ without changing defined observable behavior; keep the choice out of the language Specification. |

An `OPEN` item blocks only the dependent rules, not automatically the entire feature. A public spelling, file-discovery convention, or ABI choice may block a rule even when a cache algorithm can safely be deferred. Do not call an `INTERNAL` choice `IMPLEMENTATION-DEFINED`.

### Specification readiness checklist

Mark each item pass, **Not applicable** with reason, or blocked:

- [ ] Every prospective normative rule traces to an accepted Design decision, documented logical consequence, or subsequently resolved decision.
- [ ] No `OPEN` item blocks the portion of the Specification to be written.
- [ ] Every `DEFERRED` item has a clear current acceptance, rejection, or out-of-scope boundary.
- [ ] Applicable syntax, lookup, type rules, observable semantics, and boundary behavior are determined.
- [ ] Applicable evaluation order, effects, ownership, initialization, destruction, and compile-time/runtime boundaries are determined.
- [ ] Relevant invalid conditions have a failure stage and diagnostic subject.
- [ ] Interactions with existing rules are checked and conflicts resolved at the level of specific decisions.
- [ ] Permitted semantic divergence is classified and bounded; internal choices are not frozen without a compatibility reason.
- [ ] Important rules have positive, negative, and boundary cases plus a documented counterexample attempt.
- [ ] Two independent authors can derive semantically compatible normative rules without silently selecting between important alternatives.

End with **READY**, **PARTIALLY READY**, or **BLOCKED**. For partial readiness, name the exact sections that may proceed and those blocked by open decisions. Do not write normative rules for blocked sections.

### Independent-interpretation review

Read the Plan as (1) a literal Specification author, (2) an author choosing any interpretation not expressly prohibited, and (3) an implementer choosing the simplest permitted mechanism. If these readings allow incompatible behavior for the same valid program, record the counterexample, classify the gap, and return the decision to the proper layer. Do not resolve it silently.

## Normative language and implementation freedom

Use `MUST`, `MUST NOT`, `SHOULD`, `SHOULD NOT`, and `MAY` only with clear scope. Distinguish a rule for conforming implementations from a recommendation for this compiler. Conceptual lowering can explain semantics; AST layout, pass order, intermediate representation, optimizer algorithm, and caching strategy are not language rules unless exposed by the language or ABI.

If two reasonable authors can derive incompatible Specifications from one Plan, it is underdefined. If it prohibits semantically equivalent implementations without a compatibility, safety, predictability, or tooling benefit, it is overdefined.
