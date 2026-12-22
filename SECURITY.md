# Security policy

## Report a vulnerability privately

If a bug could expose private data, break a memory or isolation guarantee,
or allow unintended file access or code execution, keep the details private.
This includes the compiler, runtime, standard library, SDK, editor and build tools.

1. Sign in to GitHub and open [the private reporting form](https://github.com/TypedNative/typednative/security/advisories/new)
   if **Report a vulnerability** is available. See [GitHub's reporting guide](https://docs.github.com/en/code-security/how-tos/report-and-fix-vulnerabilities/report-privately).
2. If the form is unavailable, use an existing private channel with the maintainer.
   Otherwise, where issues are enabled, open a [contact request](https://github.com/TypedNative/typednative/issues/new)
   containing only “How can I contact the maintainer privately?” Wait for a
   verified private route before sending details.
3. Keep technical details out of public issues, pull requests, public forks,
   build logs and shared paste sites. If neither route is available, retain
   the report privately until a contact channel is confirmed.

## What to include

- Affected commit or release, `tn --version`, OS, architecture and relevant flags.
- The affected component, required conditions, expected behavior and impact.
- A minimal, sanitized example and steps to reproduce on a system you control.
  A compiler diagnostic or a check-only example is enough for a suspected
  ownership violation. Avoid running code that may access invalid memory.
- Any workaround you have verified, plus a private way to follow up.

Use synthetic inputs. Remove personal paths, credentials and customer data.
If a real credential was exposed, revoke or rotate it with its issuer first.
The TLS keys in the test fixtures and bundled upstream examples are public
test data. Never use them for deployment.

## Scope and handling

TypedNative is pre-release. The current maintenance target is `main`. Reports
against older revisions are welcome. There is no guaranteed backport window
or response deadline. The maintainer will assess the report, coordinate a fix
and regression test where applicable, and discuss disclosure with the reporter.
Please coordinate before publishing details that could put users at risk.

For ordinary bugs, follow the [contribution guide](CONTRIBUTING.md).
