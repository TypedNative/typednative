# Building and contributing

Edit the Markdown under `manual/`. It is the source for GitHub reading and the
HTML site. Keep code in literal fenced blocks with the `tn` language tag; do not
replace it with screenshots or HTML-only embeds.

## Verify the first project

From a trusted checkout, run `python -B scripts/phase66/first_steps.py --tn /path/to/tn`
with the release SDK and [native tools](tutorials/installation.md#prerequisites).
This runs the examples in a temporary directory. It is separate from the HTML build.

## Verify the course

From the checkout root on Windows, run the lessons against the installed SDK.
The script uses a scratch copy. Review output changes before using `-Update`.

```powershell
$env:TN_MANUAL_TN = (Get-Command tn -CommandType Application).Source
powershell -File manual/tutorial/verify.ps1
```

Keep each lesson's full program and output in sync with `manual/tutorial/examples`.
The six labs use `manual/examples` and the same source markers as the reference.
Keep lesson and lab links in the [learning path](tutorial/README.md) and `mkdocs.yml` in order.

## Build the HTML

Use Python 3.11 or newer and stable Rust with Cargo. Build only trusted
checkouts. MkDocs runs `cargo run --locked -p analysis --example stdlib_reference`
and adds the generated module pages in memory. The first build compiles the
analysis dependencies. To update an API, edit the exported declaration and
the comment directly above it in the embedded library. The editor reads the
same declarations. Rebuild the language server to pick up changes.

From the repository root, create a documentation-only
virtual environment and install the pinned dependencies:

```powershell
python -m venv target/manual-env
target/manual-env/Scripts/python.exe -m pip --isolated install --index-url https://pypi.org/simple -r manual/requirements.txt
target/manual-env/Scripts/python.exe manual/tools/test_site.py
target/manual-env/Scripts/python.exe -m mkdocs build --strict
rustup target add wasm32-unknown-unknown
target/manual-env/Scripts/python.exe -B manual/tools/build_verifier.py target/manual-site
target/manual-env/Scripts/python.exe manual/tools/check_site.py target/manual-site
target/manual-env/Scripts/python.exe -m http.server 8765 --bind 127.0.0.1 --directory target/manual-site
```

Open `http://127.0.0.1:8765/`. On Unix, replace `Scripts/python.exe` with
`bin/python`. The HTML build needs neither Node.js nor an installed `tn`.
The standalone verification page uses Cargo and the WebAssembly target
only at build time. Open `target/manual-site/verify.html` directly for an
offline check. Test the picker with Node 22+, Minisign and
`python -B scripts/phase69/test_verify.py target/manual-site`.
Stop the preview server with Ctrl+C. Serve over HTTP so search works reliably.

HTML is generated in `target/manual-site/`. It contains local search, navigation,
copyable code, responsive layout and light/dark themes. Fonts and scripts are
local; no remote analytics are configured. Syntax colors use a TypeScript lexer
as an approximation, not as a TypedNative syntax validator.

The build may clean its output directory. The hook restricts that directory to
a child of repository `target/`. Keep generated files out of source control.

## Test the programs

With the compiler's native toolchain available:

```sh
cargo test --locked --release -p driver --test manual_examples -- --nocapture
```

On PowerShell, `./manual/examples/verify.ps1` invokes the same test. It checks
native build/run exit status and compares exact stdout, normalizing only CRLF.
Programs with reviewed `.expected` files are tested at O0/O2. The DLL host example
is Windows-only; its shared library is built before execution. Programs explicitly
marked `// manual:no-gc` also run with `--no-gc`.

For a complete program copied into a page, put this comment **before** its fence:

```text
<!-- example: examples/hello.tn -->
```

The example path is relative to `manual/`, including in nested tutorial pages.
The Rust test compares the entire fenced body with the source file. Add the
fixture and independently reviewed expected output together; do not regenerate
goldens to conceal a failing compiler or changed behavior. Reference fragments,
negative examples and command/output blocks do not use this marker.

## Links and source authority

Use relative Markdown links for manual pages and repository sources. Keep
existing numbered reference headings where possible to preserve old fragments.
The HTML hook rewrites real repository citations without changing code fences.

On GitHub Actions, source links use the actual repository and commit SHA.
For a local checkout without a configured repository URL, the build includes
plain-text copies of cited public sources under `assets/sources/`; they are
evidence, not a second normative specification. Text copies have no HTML section
anchors. Optional `MANUAL_REPO_URL` and `MANUAL_SOURCE_REF` select an actual HTTPS
repository and revision. Never guess a repository address.

The HTML checker validates every generated local `href`, `src` and HTML fragment,
including navigation and copied assets. MkDocs link warnings for repository paths
are deferred to this checker because the hook resolves those citations after
Markdown rendering. Both the strict build and checker are required gates.

## GitHub Pages

The repository contains `.github/workflows/manual.yml`. It checks/builds the site
on pull requests and pushes, uploads the generated Pages artifact, and deploys
only on the default branch when the Actions repository variable
`TN_PUBLISH_PAGES` is set to `true`. Leave it unset until Pages is configured. The build job needs read access;
including `pages: read` to obtain site metadata; the deployment job uses
`pages: write`, `id-token: write` and the `github-pages`
environment. Fork pull requests do not deploy.

After pushing the files to a GitHub repository, choose **Settings → Pages → Build
and deployment → Source → GitHub Actions**. Repository permissions/environment
rules may also need configuration. The workflow takes the Pages URL from
`configure-pages`, so project subpaths and custom domains are not hard-coded.

The workflow runs renderer tests and HTML/link checks. Native TypedNative programs
are checked by the Rust workspace test; the Pages-only job does not install the
native compiler toolchain or claim to execute them.

For a local project-subpath check, build with `MANUAL_SITE_URL` set to the intended
site URL and pass its path to `check_site.py --base-path /your-project/`.
No remote publication occurs when running these local commands.

Official references: [MkDocs configuration](https://www.mkdocs.org/user-guide/configuration/),
[Material code blocks](https://squidfunk.github.io/mkdocs-material/reference/code-blocks/),
and [GitHub Pages custom workflows](https://docs.github.com/en/pages/getting-started-with-github-pages/using-custom-workflows-with-github-pages).
