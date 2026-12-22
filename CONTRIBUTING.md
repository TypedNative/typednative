# Contributing to TypedNative

Small reproductions, corrections to the manual and regression tests are useful
contributions. Read the [quick start](README.md) to set up a native build.
For a suspected vulnerability, follow [SECURITY.md](SECURITY.md) before
posting anything publicly.

## Choose a channel

Use [Discussions](https://github.com/TypedNative/typednative/discussions)
for installation help and open design questions. Choose an
[issue form](https://github.com/TypedNative/typednative/issues/new/choose)
for bugs, documentation fixes and concrete proposals. Keep security reports
out of both channels.

## Report a bug

Search [existing issues](https://github.com/TypedNative/typednative/issues)
first. When filing a report, include these details.

- The smallest standalone `.tn` file or package that demonstrates the issue.
- The exact command, expected result and actual output, including diagnostic codes.
- `git rev-parse --short HEAD`, `tn --version`, OS, CPU architecture and
  `clang --version`. Include the backend, optimization level and GC mode.
- Whether the problem reproduces on a clean checkout. For a regression, include
  the last known working revision if you have it.

Redact personal paths and secrets. Avoid attaching a whole workspace, caches
or private inputs. For a feature proposal, show a small example of the code
you want to write and explain where the current API falls short.

## Make a change

1. Start a branch from current `main`. Keep the change focused on one behavior.
2. Locate the component in the [workspace map](docs/PROJECT_STRUCTURE.md).
   Read the [engineering rules](docs/ENGINEERING.md), the relevant
   [phase specification](docs/plans/README.md) and [design decisions](docs/design/README.md).
   Discuss changes to frozen rules before implementation.
3. Add a regression that demonstrates the failure and a valid neighboring case.
   For unsafe inputs, prefer a rejection test that stops before execution.
4. Update user-facing examples and documentation. For a phase status change,
   keep the phase banner, registry and [roadmap](docs/IMPLEMENTATION_PLAN.md)
   consistent.

## Check your work

Run from the repository root. On Windows use the x64 developer shell and
run `./scripts/build-env.ps1` to keep intermediate files under `target/`.
Use Python 3.12+ for the release scripts.

```sh
git diff --check
git diff --cached --check
python -B scripts/check_status.py --self-test
python -B scripts/check_status.py
python -B scripts/phase65/privacy.py
```

The privacy check reads the Git index. Stage only the intended files and run
it again before committing. Review findings locally. Keep generated artifacts,
unrelated formatting and machine-specific settings out of the patch.

Choose tests that exercise the change.

| Area | Check |
| --- | --- |
| Compiler or runtime | Run the affected crate or integration tests, then use the [workspace test instructions](scripts/phase64/README.md) for broad changes. |
| Native execution | Compare `-O0` and `-O2`, with and without `--no-gc` where supported. Record the platforms tested. |
| Manual | Follow the [site checks](manual/BUILDING.md) and run `cargo test --locked --release -p driver --test manual_examples`. |
| SDK or vendored code | Run `python -B scripts/phase65/notices.py` and [distribution checks](scripts/phase64/README.md). Review license changes before regenerating notices. |
| Editor | Follow the [VS Code development guide](editors/vscode/README.md). |

## Submit a pull request

Describe the user-visible change, link any issue, and list the exact checks
you ran and those you could not run. Include before/after measurements for
performance claims using the same inputs and environment. Explain compatibility
impacts and any remaining limitations.

Submit original contributions under the project's [MIT OR Apache-2.0](README.md#license)
terms. For third-party material, document its origin, license and applicable
notices in the [inventory](THIRD_PARTY_NOTICES.md).
