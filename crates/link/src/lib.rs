//! Native link/run helpers: `clang` invocations, executable runs, `tn fmt` writes.
//!
//! Moved out of `driver/src/pipeline.rs` (Task 10) so the driver is
//! orchestration-only (stage order + early returns + calls). This crate owns
//! every filesystem write and every subprocess spawn on the link/run/format
//! path, the link-failure classification ([`report_link_failure`]: E4904 for a
//! missing required import, otherwise the backend's E0702), and the
//! object-cache key material (`cache::program_fingerprint`,
//! `cache::Backend`); the pipeline still maps the E0703 (child run failure) and
//! E2610 (formatter write failure) `Err` strings back to diagnostics.
//!
//! Adaptations from the pipeline originals (all behavior-preserving):
//! - `Options { target_triple, target_cpu, target_features }` becomes
//!   [`Target`]; [`Target::from_options`] encodes the feature list as a
//!   comma-joined `+feat,-feat` string that [`target_args`] decodes back, so
//!   the emitted `clang` flags are identical.
//! - [`native_simd_lanes`] keeps the verdict table and now also consults the
//!   requested `--target-feature` entries (Phase 34 §5.4 P34.5.10: `native` is
//!   resolved per target). Its parameters are the target CPU, the target
//!   triple, and the comma-joined feature list; call sites pass `&target.cpu`,
//!   `&target.triple`, and `&target.features`.
//! - [`build_c`]/[`build_llvm`] take the explicit output path and return
//!   `Result<(), String>` (the old `Ok(exe)` path was discarded at every call
//!   site). The scratch-file stem is derived from the output path, which
//!   equals the input stem whenever `-o` is absent (see [`output_path`]).
//! - [`run_executable`] captures the child's stdout and returns it; the
//!   pipeline prints it. Child stderr is forwarded to our stderr so `tn run`
//!   output stays visible.
//! - [`format_source`] owns only the `--write` filesystem side (parse + pretty
//!   printing stay at the pipeline call site, which is pure rendering). It
//!   returns the text to print, or an empty string after a `--write`.

use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub mod cache;
pub mod cares_provider;
mod native_pack;
pub mod provider_cache;
pub mod tls_provider;
pub mod toolchain;

// A recognized installation never falls back to checkout or mixed providers.
fn installed_share(prefix: &Path) -> Option<PathBuf> {
    let current = prefix.join("share/typednative");
    let legacy = prefix.join("share/typenative");
    if current.is_dir() {
        Some(current)
    } else if legacy.is_dir() {
        Some(legacy)
    } else {
        prefix.join("phase63.json").is_file().then_some(current)
    }
}

// Path remapping does not affect env! literals. A packaged compiler must
// use its installed providers even after its build directory disappears.
fn checkout_provider(name: &str) -> Option<PathBuf> {
    if option_env!("TN_DISTRIBUTION") == Some("1") {
        None
    } else {
        Some(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../third_party")
                .join(name),
        )
    }
}
mod units;

/// Target selection for `clang` invocations (design §51).
/// A runtime fragment of a standard-library module (Phase 51 section 2.24): C text compiled to its own
/// cached object and linked with the module's system libraries.
#[derive(Clone, Debug)]
pub struct Fragment {
    /// A short name, used for the object file.
    pub name: String,
    pub source: String,
    /// Extra libraries for the target (`-l` names), per target OS decided by the caller.
    pub libs: Vec<String>,
}

#[derive(Clone)]
pub struct Target {
    pub native: Option<toolchain::Native>,
    /// `--target-triple` value; empty means "host default".
    pub triple: String,
    /// `--target-cpu` value; empty means "no `-march` flag".
    pub cpu: String,
    /// Comma-joined `+feat`/`-feat` list (see [`Target::from_options`]).
    pub features: String,
    /// `--link <PATH>` inputs (import libraries, shared objects, archives, objects) handed
    /// to `clang` after the program (Phase 53 section 2.28). Empty by default.
    pub link: Vec<String>,
    /// Keep the debug information in an optimized build (`-g`).
    pub debug: bool,
    /// The program's scope table (Phase 44 §26): name and package-relative directory, `project`
    /// first. The compiler emits it into the program, so it is part of the cache key.
    pub scopes: Vec<(String, String)>,
    /// The package-relative install directory (Phase 44 section 27). Not part of the program
    /// cache key: it changes where a built program is copied, not the program.
    pub install: Option<String>,
    /// Runtime fragments the program references (Phase 51 section 2.24). Their text is part of the
    /// runtime-object key, so the program cache key needs only the names.
    pub fragments: Vec<Fragment>,
}

impl Target {
    /// Builds a `Target` from raw field strings.
    pub fn new(triple: String, cpu: String, features: String) -> Target {
        Target {
            native: None,
            triple,
            cpu,
            features,
            link: Vec::new(),
            debug: false,
            scopes: Vec::new(),
            install: None,
            fragments: Vec::new(),
        }
    }

    /// Adapts the driver's `Options` target fields (`None` = absent).
    pub fn from_options(
        triple: Option<&str>,
        cpu: Option<&str>,
        features: &[(String, bool)],
    ) -> Target {
        Target {
            native: None,
            link: Vec::new(),
            debug: false,
            scopes: Vec::new(),
            install: None,
            fragments: Vec::new(),
            triple: triple.unwrap_or_default().to_string(),
            cpu: cpu.unwrap_or_default().to_string(),
            features: features
                .iter()
                .map(|(name, enabled)| {
                    if *enabled {
                        format!("+{name}")
                    } else {
                        format!("-{name}")
                    }
                })
                .collect::<Vec<_>>()
                .join(","),
        }
    }
}

/// clang flags for the target CPU/features (design §51).
///
/// Every flag this builds comes from [`Target`], whose fields are raw CLI
/// text. Call [`validate_target_options`] before building a command so a
/// malformed `--target-cpu`/`--target-feature` fails early with **E3301** /
/// **E3302** (Phase 33 §7) instead of falling through to a late, confusing
/// `clang` failure (reported as E0702 at link time).
pub fn target_args(t: &Target) -> Vec<String> {
    let mut out = Vec::new();
    // Pass the triple to the `clang` driver as well as embedding it in the IR,
    // so target selection does not silently fall back to the host default.
    if !t.triple.is_empty()
        && t.native
            .as_ref()
            .is_none_or(|n| n.kind == toolchain::Toolchain::Clang)
    {
        out.push(format!("--target={}", t.triple));
    }
    // AArch64/ARM name CPUs with `-mcpu=`; `-march=` there expects an
    // architecture (`armv8-a`), so a CPU like `apple-m1` was rejected by clang
    // (A33-03). x86 keeps `-march=`.
    if !t.cpu.is_empty() {
        let flag = if is_x86_triple(&t.triple) {
            "-march"
        } else {
            "-mcpu"
        };
        out.push(format!("{flag}={}", t.cpu));
    }
    for item in t.features.split(',') {
        let item = item.trim();
        if item.is_empty() {
            continue;
        }
        let (name, enabled) = if let Some(name) = item.strip_prefix('+') {
            (name, true)
        } else if let Some(name) = item.strip_prefix('-') {
            (name, false)
        } else {
            (item, true)
        };
        if is_x86_triple(&t.triple) {
            out.push(format!("-m{}{name}", if enabled { "" } else { "no-" }));
        } else {
            // Non-x86 drivers do not have `-m<feat>`; cc1's target-feature
            // flag is the portable spelling (A33-03).
            out.push("-Xclang".to_string());
            out.push("-target-feature".to_string());
            out.push("-Xclang".to_string());
            out.push(format!("{}{name}", if enabled { "+" } else { "-" }));
        }
    }
    out
}

/// True when the configured triple (or the host default) is x86.
fn is_x86_triple(triple: &str) -> bool {
    let arch = triple.split('-').next().unwrap_or("");
    if arch.is_empty() {
        cfg!(any(target_arch = "x86_64", target_arch = "x86"))
    } else {
        matches!(arch, "x86_64" | "amd64" | "x64" | "i686" | "i586" | "i386")
    }
}

/// A rejected `--target-cpu` / `--target-feature` value (Phase 33 §7).
///
/// `code` is the frozen diagnostic code (**E3301** for the CPU,
/// **E3302** for a feature); `message` names the offending value and the
/// valid form.
pub struct TargetError {
    pub code: &'static str,
    pub message: String,
}

/// Validates raw `--target-cpu` / `--target-feature` CLI values (Phase 33
/// E3301/E3302).
///
/// This is deliberately **syntactic**, not a CPU database the compiler cannot
/// keep current:
/// - an explicitly empty `--target-cpu` value is malformed (an absent flag is
///   `None`, never `Some("")`);
/// - a CPU/feature name must start with an ASCII letter or digit and continue
///   with ASCII letters, digits, `.`, `_`, or `-` (covering `native`,
///   `haswell`, `x86-64-v3`, `apple-m1`, `avx2`, `avx512f`, `sse4.2`, …);
/// - a feature entry must name a feature (`+`/`-` alone is empty);
/// - the same feature requested both enabled and disabled is contradictory.
///
/// Anything well-formed but semantically unknown (a typo like `haswe11`, a
/// CPU clang does not know) still passes through to `clang`, which owns the
/// database; its refusal is decoded by [`report_link_failure`] and reported as
/// the same **E3301** / **E3302** (A33-05), not as a generic backend failure.
pub fn validate_target_options(
    cpu: Option<&str>,
    features: &[(String, bool)],
) -> Result<(), TargetError> {
    if let Some(cpu) = cpu {
        if !is_valid_target_name(cpu) {
            let hint = if cpu.is_empty() {
                "an explicitly empty `--target-cpu` value is malformed; omit the flag or pass `native` or a CPU name such as `haswell` or `x86-64-v3`".to_string()
            } else {
                format!(
                    "unknown target CPU `{cpu}`; expected `native` or a CPU name using letters, digits, `.`, `_`, `-` (for example `haswell` or `x86-64-v3`)"
                )
            };
            return Err(TargetError {
                code: "E3301",
                message: hint,
            });
        }
    }
    for (name, _) in features {
        if !is_valid_target_name(name) {
            let hint = if name.is_empty() {
                "empty `--target-feature` name; expected `+<name>` or `-<name>` (for example `+avx2` or `-avx512f`)".to_string()
            } else {
                format!(
                    "unknown target feature `{name}`; a feature is `+<name>` or `-<name>` where `<name>` uses letters, digits, `.`, `_`, `-` (for example `+avx2`)"
                )
            };
            return Err(TargetError {
                code: "E3302",
                message: hint,
            });
        }
    }
    // A repeated feature with the same sign is benign (one `-m` flag has the
    // same effect); opposite signs contradict each other, so reject rather
    // than silently letting the last flag win.
    for (i, (name, enabled)) in features.iter().enumerate() {
        if features[..i].iter().any(|(n, e)| n == name && e != enabled) {
            return Err(TargetError {
                code: "E3302",
                message: format!(
                    "conflicting `--target-feature` entries for `{name}` (requested both enabled and disabled); pass exactly one of `+{name}` or `-{name}`"
                ),
            });
        }
    }
    Ok(())
}

/// True for a well-formed target CPU/feature name: non-empty, starting with
/// an ASCII letter or digit, continuing with ASCII letters, digits, `.`,
/// `_`, or `-`.
fn is_valid_target_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// The target's native SIMD register width in `f32` lanes (Phase 34): 4
/// (SSE/NEON), 8 (AVX2), or 16 (AVX-512).
///
/// `cpu` is the `--target-cpu` value (empty = absent), `triple` is the
/// `--target-triple` value, and `features` is the comma-joined `+feat`/`-feat`
/// list [`Target::from_options`] builds. The width starts from the verdict
/// table (Phase 34 §5.4 P34.5.10: SSE 4, AVX2 8, AVX-512 16, NEON 4) and the
/// requested `--target-feature` entries then refine it: a 512-bit feature
/// raises it to 16, a 256-bit feature to 8, and disabling the widest enabled
/// feature steps it back down (`--target-cpu=skylake-avx512
/// --target-feature=-avx512f` resolves to 8, not 16).
///
/// `--target-cpu=native` asks for **this host's** width, exactly as clang's
/// `-march=native` does, so it is probed (`is_x86_feature_detected!`) instead of
/// assuming AVX2 - an AVX-512 host used to resolve 8 lanes and an SSE-only host
/// 8 as well (A33-08).
///
/// ```ignore
/// // The driver is the caller: it owns the parsed options.
/// let lanes = link::native_simd_lanes(&target.cpu, &target.triple, &target.features);
/// ```
pub fn native_simd_lanes(cpu: &str, triple: &str, features: &str) -> u32 {
    native_simd_lanes_with(cpu, triple, features, host_simd_level())
}

/// [`native_simd_lanes`] with the host's AVX level injected, so the `native`
/// branch is testable without depending on the machine running the tests.
fn native_simd_lanes_with(cpu: &str, triple: &str, features: &str, host_level: u32) -> u32 {
    let triple = triple.to_ascii_lowercase();
    if triple.contains("aarch64") || triple.contains("arm") || triple.contains("neon") {
        return 4;
    }
    // Level 0 = SSE/NEON (4 lanes), 1 = AVX2/AVX (8), 2 = AVX-512 (16).
    let mut level = if cpu.eq_ignore_ascii_case("native") {
        host_level
    } else {
        cpu_simd_level(cpu)
    };
    for item in features.split(',') {
        let item = item.trim();
        let (enabled, name) = match item.strip_prefix('-') {
            Some(name) => (false, name),
            None => (true, item.strip_prefix('+').unwrap_or(item)),
        };
        if let Some(feature) = feature_simd_level(name) {
            if enabled {
                level = level.max(feature);
            } else if level == feature {
                level = feature.saturating_sub(1);
            }
        }
    }
    4u32 << level
}

/// The host's AVX level: 2 (AVX-512F), 1 (AVX2), or 0. Probing is `std`-only
/// (`is_x86_feature_detected!`), so no dependency is added for it; a host that
/// is not x86 keeps the 4-lane baseline (the aarch64/arm triple check above
/// already answers 4).
fn host_simd_level() -> u32 {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        if std::arch::is_x86_feature_detected!("avx512f") {
            return 2;
        }
        if std::arch::is_x86_feature_detected!("avx2") {
            return 1;
        }
    }
    0
}

/// The AVX level implied by a `--target-cpu` name: 2 (AVX-512), 1 (AVX2/AVX),
/// or 0 (the SSE/NEON baseline).
fn cpu_simd_level(cpu: &str) -> u32 {
    if cpu.is_empty() {
        return 0;
    }
    let cpu = cpu.to_ascii_lowercase();
    let has = |names: &[&str]| names.iter().any(|n| cpu.contains(n));
    if has(&[
        "avx512",
        "skylake-avx512",
        "icelake",
        "tigerlake",
        "sapphirerapids",
        "znver4",
        "znver5",
    ]) {
        return 2;
    }
    if has(&[
        "avx2",
        "avx",
        "haswell",
        "broadwell",
        "skylake",
        "cannonlake",
        "alderlake",
        "raptorlake",
        "zen",
        "znver",
    ]) {
        return 1;
    }
    0
}

/// The AVX level a `--target-feature` name implies, or `None` when the feature
/// does not name a register width.
fn feature_simd_level(name: &str) -> Option<u32> {
    let name = name.to_ascii_lowercase();
    if name.contains("avx512") {
        Some(2)
    } else if name == "avx2" || name == "avx" {
        Some(1)
    } else {
        None
    }
}

/// Resolves the executable output path: `-o <PATH>` wins; a package build
/// publishes under its own `target/<debug|release>/`; anything else keeps the
/// `cc`-like default, `<input-stem>.exe` in the current directory.
///
/// `default_dir` is the package's output directory (`target/debug` or
/// `target/release`, chosen by the caller from the optimization level), or
/// `None` for a single-file build.
pub fn output_path(
    input: Option<&str>,
    output: Option<&str>,
    default_dir: Option<&Path>,
) -> String {
    let name = if let Some(path) = output {
        path.to_string()
    } else {
        let stem = input
            .map(|name| {
                Path::new(name)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("out")
            })
            .unwrap_or("out");
        match default_dir {
            Some(dir) => dir
                .join(format!("{stem}.exe"))
                .to_string_lossy()
                .into_owned(),
            None => format!("{stem}.exe"),
        }
    };
    let path = Path::new(&name);
    if path.is_absolute() {
        return name;
    }
    match std::env::current_dir() {
        Ok(dir) => dir.join(&name).to_string_lossy().into_owned(),
        Err(_) => name,
    }
}

/// Process-unique name for one build invocation: the pid, a nanosecond stamp,
/// and a sequence number, so no two invocations (in this process or another)
/// ever pick the same directory or staging file.
pub(crate) fn unique_name() -> String {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{}-{nanos:x}-{seq:x}", std::process::id())
}

/// Runs `build` in a fresh directory under `<target>/tn_build`. The
/// directory is removed when the build succeeds. A failed build keeps it, and so
/// does `TN_KEEP_BUILD`, so the intermediates of a failure can be inspected.
fn in_build_dir(
    target_dir: &Path,
    build: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let dir = target_dir.join("tn_build").join(unique_name());
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create build directory: {e}"))?;
    let result = build(&dir);
    if result.is_ok() && std::env::var_os("TN_KEEP_BUILD").is_none() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    result
}

/// Exclusive hold on a `target/` directory while a build publishes into it.
/// Builds that share a target take turns here, so a publish is never
/// interleaved with another. The lock is a file created exclusively and
/// removed on drop. A waiter that outlasts [`LOCK_TIMEOUT`] fails and names
/// the file, so a lock left by a killed process is visible and removable.
struct TargetLock(PathBuf);

const LOCK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

impl TargetLock {
    fn acquire(target_dir: &Path) -> Result<TargetLock, String> {
        std::fs::create_dir_all(target_dir)
            .map_err(|e| format!("cannot create target directory: {e}"))?;
        let path = target_dir.join(".tn-lock");
        let deadline = std::time::Instant::now() + LOCK_TIMEOUT;
        loop {
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(_) => return Ok(TargetLock(path)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    if std::time::Instant::now() >= deadline {
                        return Err(format!(
                            "timed out waiting for the build lock {}; if no tn build is running, delete it",
                            path.display()
                        ));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                Err(e) => return Err(format!("cannot create build lock: {e}")),
            }
        }
    }
}

impl Drop for TargetLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Moves the built executable to `out`. The final rename is atomic within a
/// volume, so `out` is never seen half-written, and two builds racing to the same
/// output leave one complete executable. The staging name sits beside `out`, so
/// that rename never crosses a volume; `built` may be on another one, in which
/// case it is copied first.
fn publish(built: &Path, out: &Path, target_dir: &Path) -> Result<(), String> {
    let _lock = TargetLock::acquire(target_dir)?;
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    // A package build publishes into its own `target/<debug|release>/`, which
    // may not exist yet.
    std::fs::create_dir_all(parent).map_err(|e| format!("cannot create output directory: {e}"))?;
    let name = out.file_name().and_then(|n| n.to_str()).unwrap_or("out");
    let staged = parent.join(format!(".{name}.{}.tmp", unique_name()));
    if std::fs::rename(built, &staged).is_err() {
        if let Err(e) = std::fs::copy(built, &staged) {
            let _ = std::fs::remove_file(&staged);
            return Err(format!("cannot stage executable: {e}"));
        }
    }
    std::fs::rename(&staged, out).map_err(|e| {
        let _ = std::fs::remove_file(&staged);
        format!("cannot publish executable: {e}")
    })
}

// The runtime always provides math wrappers, even for programs that use only networking.
fn link_runtime_math(cmd: &mut Process, target: &Target) {
    let linux = if target.triple.is_empty() {
        cfg!(target_os = "linux")
    } else {
        target.triple.contains("linux")
    };
    if linux {
        cmd.arg("-lm");
    }
}

/// Compiles generated C to the executable at `out` via `clang`. Intermediates go
/// under `root`, the project root (`pkg::project_root_for`), never under the
/// working directory; the executable is published atomically.
pub fn build_c(
    c_src: &str,
    out: &Path,
    t: &Target,
    opt: u8,
    target_dir: &Path,
) -> Result<(), String> {
    in_build_dir(target_dir, |dir| {
        let stem = out.file_stem().and_then(|s| s.to_str()).unwrap_or("out");
        let c_path = dir.join(format!("{stem}.c"));
        std::fs::write(&c_path, c_src).map_err(|e| format!("cannot write C source: {e}"))?;
        let built = dir.join(out.file_name().unwrap_or(std::ffi::OsStr::new("out")));
        let mut cmd = t.compiler();
        cmd.arg(&c_path).arg(format!("-O{opt}"));
        // Phase 33 §2.9 (P33.2.9): `@fast_math` is the only place contraction is
        // allowed. clang's default is `-ffp-contract=on` (contract *within* a
        // statement), which would let `a * b + c` become an FMA and diverge from
        // the LLVM backend, whose `fadd`/`fmul` carry no `contract` flag
        // (A33-01). Turn it off explicitly.
        cmd.arg("-ffp-contract=off");
        // Phase 34 §4.3 (P34.4.3): no transformation without a `Vectorize`
        // verdict. The C backend has no verdict mechanism, so clang must not
        // autovectorize (A34-05) — the LLVM backend's loop gate (`!llvm.loop`
        // `vectorize.enable`) is the one that honours a verdict.
        cmd.arg("-fno-vectorize").arg("-fno-slp-vectorize");
        for arg in target_args(t) {
            cmd.arg(arg);
        }
        link_runtime_math(&mut cmd, t);
        let output = cmd.arg("-o").arg(&built).output().map_err(|e| {
            format!(
                "failed to run {}: {e}. Check PATH and run `tn doctor`",
                t.label()
            )
        })?;
        if !output.status.success() {
            return Err(clang_failure(
                &format!("{} failed to compile the generated C", t.label()),
                &output.stderr,
            ));
        }
        publish(&built, out, target_dir)
    })
}

/// Formats a clang link/compile failure so the driver can inspect the linker's
/// own diagnostics (Phase 49 §2.9 link-time **E4904** needs the unresolved
/// symbol names). The base message is preserved; the informative stderr tail is
/// appended when present.
fn clang_failure(base: &str, stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let text = text.trim();
    if text.is_empty() {
        base.to_string()
    } else {
        format!("{base}\n{text}")
    }
}

/// Maps a backend link failure to a diagnostic (Phase 49 §2.9).
///
/// A required `extern(ABI)` import with no definition at link is **E4904**;
/// the linker's own undefined-symbol text is scanned for a known import symbol
/// so the diagnostic names the offending symbol at its declaration. Any other
/// link failure keeps the backend's default code (**E0702**) and the
/// captured linker message. `notes` go on the E4904: the declared libraries that export an
/// imported header but are not linked (Phase 49 section 7.9 item 3).
///
/// This lives here, beside [`build_c`]/[`build_llvm`], because it decodes the
/// failure those functions produce (CR-driver-04): the driver no longer owns the
/// rule that decides which link failure is E4904.
pub fn report_link_failure(
    handler: &diag::Handler,
    default_code: &str,
    message: String,
    imports: &[(String, span::Span)],
    notes: &[String],
) {
    let undefined = message.contains("undefined")
        || message.contains("unresolved")
        || message.contains("Undefined symbols");
    if undefined {
        // Whole-token match: a short import name such as `read` must not match
        // a substring of an unrelated linker word (for example `already`).
        if let Some((symbol, sp)) = imports
            .iter()
            .find(|(s, _)| contains_symbol_token(&message, s))
        {
            let mut diagnostic = diag::Diagnostic::error(
                "E4904",
                format!(
                    "required external symbol `{symbol}` was not found at link; \
                     no linked artifact defines it (Phase 49 §2.9)"
                ),
            )
            .with_primary(*sp, "this `extern(ABI)` import has no definition");
            for note in notes {
                diagnostic = diagnostic.with_note(diag::Diagnostic::note(note.clone()));
            }
            handler.emit(diagnostic);
            return;
        }
    }
    // A well-formed but unknown `--target-cpu` / `--target-feature` is only known to
    // be unknown by the toolchain, which owns the CPU database (A33-05). Its refusal
    // is the user's flag, not a compiler failure, so it keeps the frozen codes
    // instead of the generic backend one.
    if let Some(error) = target_option_failure(&message) {
        let mut diagnostic = diag::Diagnostic::error(error.code, error.message).unlocated();
        if let Some(note) = error.note {
            diagnostic = diagnostic.with_note(diag::Diagnostic::note(note));
        }
        handler.emit(diagnostic);
        return;
    }
    // A link failure is about the artifact, not about a source location: the
    // linker text has no span, so the diagnostic is unlocated (P00.6.2). It used
    // to be emitted without a label and without the marker, which tripped the
    // `Handler::emit` invariant in a development build (A00-04).
    handler.emit(diag::Diagnostic::error(default_code, message).unlocated());
}

/// A target-option refusal decoded from the toolchain's output (A33-05).
struct ToolchainTargetError {
    code: &'static str,
    message: String,
    note: Option<String>,
}

/// Decodes clang's "unknown target CPU" (E3301) and "unknown argument: '-m<feature>'"
/// (E3302) refusals. The toolchain keeps owning the database of valid names, so
/// nothing here lists a CPU; the valid-values note clang prints is passed through.
fn target_option_failure(message: &str) -> Option<ToolchainTargetError> {
    if let Some(at) = message.find("unknown target CPU '") {
        let rest = &message[at + "unknown target CPU '".len()..];
        let name = &rest[..rest.find('\'')?];
        let note = message
            .lines()
            .map(str::trim)
            .find(|line| line.contains("valid target CPU values are:"))
            .map(|line| line.trim_start_matches("note:").trim().to_string());
        return Some(ToolchainTargetError {
            code: "E3301",
            message: format!(
                "unknown target CPU `{name}`; the toolchain does not know it (use `native` or a name its CPU list contains)"
            ),
            note,
        });
    }
    if let Some(at) = message.find("unknown argument: '-m") {
        let rest = &message[at + "unknown argument: '-m".len()..];
        let flag = &rest[..rest.find('\'')?];
        let name = flag.strip_prefix("no-").unwrap_or(flag);
        if !name.is_empty() {
            return Some(ToolchainTargetError {
                code: "E3302",
                message: format!(
                    "unknown target feature `{name}`; the toolchain does not know it (for example `+avx2`)"
                ),
                note: None,
            });
        }
    }
    None
}

/// True when `symbol` appears in `message` as a whole identifier token rather
/// than a substring of a longer identifier. Linker output quotes symbols (with
/// `"`, `'`, or backticks) or delimits them with whitespace, so requiring both
/// neighbors to be non-identifier bytes prevents a short import name such as
/// `read` from matching an unrelated word (for example `already`).
fn contains_symbol_token(message: &str, symbol: &str) -> bool {
    if symbol.is_empty() {
        return false;
    }
    let bytes = message.as_bytes();
    let boundary = |byte: Option<u8>| match byte {
        None => true,
        Some(c) => !(c.is_ascii_alphanumeric() || c == b'_'),
    };
    let mut start = 0;
    while let Some(offset) = message[start..].find(symbol) {
        let at = start + offset;
        let before = at.checked_sub(1).map(|i| bytes[i]);
        let after = bytes.get(at + symbol.len()).copied();
        if boundary(before) && boundary(after) {
            return true;
        }
        start = at + symbol.len();
    }
    false
}

/// Compiles generated LLVM IR plus the runtime to the executable at `out`.
/// Intermediates go under `root` (see [`build_c`]); the executable is published
/// atomically.
pub fn build_llvm(
    ll_src: &str,
    rt_src: &str,
    out: &Path,
    t: &Target,
    opt: u8,
    target_dir: &Path,
) -> Result<(), String> {
    build_llvm_prepared(ll_src, rt_src, out, t, opt, target_dir, false, None)
}

/// Like [`build_llvm`] but links a shared library (`.dll`/`.so`/`.dylib`) for
/// Phase 53: the module has no `main`, and the public thunks and the descriptor
/// are the exports.
pub fn build_llvm_shared(
    ll_src: &str,
    rt_src: &str,
    out: &Path,
    t: &Target,
    opt: u8,
    target_dir: &Path,
) -> Result<(), String> {
    build_llvm_prepared(ll_src, rt_src, out, t, opt, target_dir, true, None)
}

/// Directory of the compiled-runtime cache: `TN_RUNTIME_CACHE_DIR` when set and
/// non-empty (tests and CI), otherwise `<incremental cache>-rt/`, beside it.
fn runtime_cache_dir() -> PathBuf {
    std::env::var_os("TN_RUNTIME_CACHE_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            // A sibling of the incremental cache, never inside it: that directory
            // holds only per-program entries, and its tests list it.
            let incr = cache::cache_dir();
            let name = incr
                .file_name()
                .map_or_else(|| "tn_incr".into(), |n| n.to_string_lossy().into_owned());
            incr.with_file_name(format!("{name}-rt"))
        })
}

/// `clang --version`, read once per process: part of the runtime object's key, so
/// a different compiler never reuses another one's object.
fn clang_identity() -> &'static str {
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ID.get_or_init(|| {
        Process::new("clang")
            .arg("--version")
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    })
}

/// The compiled C runtime (`tn_runtime.c`) as an object file.
///
/// The runtime text is identical for most programs, so compiling it inside every
/// `clang` link call repeated the same work per program. The object is keyed by
/// the runtime text, the optimization level, every flag that reaches its
/// compilation and the compiler identity, and stored atomically (staged, then
/// renamed), so concurrent builds are safe and a cache failure only costs the
/// compile. The final link is unchanged: the same flags, with the object in place
/// of the source.
fn runtime_object(
    dir: &Path,
    rt_src: &str,
    t: &Target,
    opt: u8,
    shared: bool,
) -> Result<PathBuf, String> {
    compiled_object(dir, "tn_runtime", rt_src, t, opt, shared)
}

/// The object of one C text (the runtime, or a fragment of a standard-library module): cached by its
/// text and the build flags, staged under `<stem>.c`/`<stem>.o` in `dir`.
fn compiled_object(
    dir: &Path,
    stem: &str,
    rt_src: &str,
    t: &Target,
    opt: u8,
    shared: bool,
) -> Result<PathBuf, String> {
    compiled_object_with_args(dir, stem, rt_src, t, opt, shared, &[])
}

fn compiled_object_with_args(
    dir: &Path,
    stem: &str,
    rt_src: &str,
    t: &Target,
    opt: u8,
    shared: bool,
    extra_args: &[String],
) -> Result<PathBuf, String> {
    let windows = if t.triple.is_empty() {
        cfg!(windows)
    } else {
        t.triple.contains("windows")
    };
    let pic = shared && !windows;
    let mut args = target_args(t);
    args.extend_from_slice(extra_args);
    let sdk_runtime = native_pack::recording()
        && stem == "tn_runtime"
        && t.native.as_ref().is_some_and(|n| match n.kind {
            toolchain::Toolchain::Zig => {
                t.triple.ends_with("-linux-gnu")
                    && std::env::var_os("TN_NATIVE_RECORD_ZIG_MANIFEST").is_some()
            }
            toolchain::Toolchain::Mingw => t.triple.ends_with("-windows-gnu"),
            _ => false,
        });
    let mut material = Vec::new();
    for part in [
        rt_src,
        &format!("-O{opt}"),
        &format!("pic={pic}"),
        &args.join("\u{1}"),
        t.native_identity(),
    ] {
        material.extend_from_slice(part.as_bytes());
        material.push(0);
    }
    if sdk_runtime {
        material.extend_from_slice(b"sdk-g0-relative");
    }
    let key = span::hash::file_hash(&material);
    // `TN_RUNTIME_CACHE=0` compiles the runtime for this build only (measurement,
    // and a way out if a cache entry is ever suspected).
    let use_cache = std::env::var("TN_RUNTIME_CACHE").map_or(true, |v| v != "0");
    let cache_dir = runtime_cache_dir();
    let variant = if use_cache && native_pack::enabled() {
        // Both provider bridges carry the exact archive/header digest in a
        // -D flag. Their installation-specific include directory may move.
        let flags: Vec<_> = extra_args.iter().filter(|a| !a.starts_with("-I")).collect();
        let name = native_pack::key(
            t,
            "object",
            opt,
            shared,
            &format!(
                "{stem} {:?} {}",
                flags,
                span::hash::file_hash(rt_src.as_bytes())
            ),
        );
        if let Some((path, _)) = native_pack::lookup(&name)? {
            return Ok(path);
        }
        Some(name)
    } else {
        None
    };
    let publish = |path: PathBuf| -> Result<PathBuf, String> {
        if let Some(name) = &variant {
            if native_pack::recording() {
                native_pack::record(name, &path)?;
            }
        }
        Ok(path)
    };
    if use_cache {
        if let Some(entry) = valid_cached_runtime(&cache_dir, &key.to_string()) {
            return publish(entry);
        }
    }
    let runtime_path = dir.join(format!("{stem}.c"));
    std::fs::write(&runtime_path, rt_src).map_err(|e| format!("cannot write runtime: {e}"))?;
    let object = dir.join(format!("{stem}.o"));
    let mut cmd = t.compiler();
    if sdk_runtime {
        // Keep local build paths out of debug metadata and UBSan locations.
        cmd.current_dir(dir).args(["-g0", "-c", "tn_runtime.c"]);
    } else {
        cmd.arg("-c").arg(&runtime_path);
    }
    cmd.arg(format!("-O{opt}"))
        .arg("-ffp-contract=off")
        .arg("-fno-slp-vectorize");
    if pic {
        cmd.arg("-fPIC");
    }
    for arg in &args {
        cmd.arg(arg);
    }
    let output = cmd.arg("-o").arg(&object).output().map_err(|e| {
        format!(
            "failed to run {}: {e}. Check PATH and run `tn doctor`",
            t.label()
        )
    })?;
    if !output.status.success() {
        return Err(clang_failure(
            &format!("{} failed to compile the generated LLVM IR", t.label()),
            &output.stderr,
        ));
    }
    // Best effort: publish for the next build; on any failure use the local copy.
    if use_cache && std::fs::create_dir_all(&cache_dir).is_ok() {
        if let Some(published) = publish_runtime(&object, &cache_dir, &key.to_string()) {
            return publish(published);
        }
    }
    if native_pack::recording() {
        return Err("recording requires a writable runtime cache".into());
    }
    Ok(object)
}

/// A44-15: the entry's size is part of its name (`<key>.<bytes>.o`), so an entry cut short
/// by an interrupted writer, a full disk or an external tool no longer matches its own name
/// and is never linked: it is removed and the runtime is compiled again. The name used to be
/// `<key>.o`, and a truncated file at that path made every later link fail with undefined
/// runtime symbols until the directory was deleted by hand.
fn valid_cached_runtime(cache_dir: &Path, key: &str) -> Option<PathBuf> {
    let prefix = format!("{key}.");
    for entry in std::fs::read_dir(cache_dir).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(len) = name
            .strip_prefix(&prefix)
            .and_then(|rest| rest.strip_suffix(".o"))
            .and_then(|digits| digits.parse::<u64>().ok())
        else {
            continue;
        };
        let path = entry.path();
        if len > 0 && std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() == len) {
            return Some(path);
        }
        // A size that disagrees with the name: a damaged entry, never reused.
        let _ = std::fs::remove_file(&path);
    }
    None
}

/// Stores `object` as `<key>.<bytes>.o`: staged under a unique name, flushed to the disk
/// and only then renamed into place, so a reader sees a complete entry or none (the rename
/// is atomic; the flush keeps a crash from leaving the new name over unwritten data).
fn publish_runtime(object: &Path, cache_dir: &Path, key: &str) -> Option<PathBuf> {
    let staged = cache_dir.join(format!(".{key}.{}.tmp", unique_name()));
    let published = (|| -> std::io::Result<PathBuf> {
        let mut from = std::fs::File::open(object)?;
        let mut to = std::fs::File::create(&staged)?;
        let len = std::io::copy(&mut from, &mut to)?;
        to.sync_all()?;
        drop(to);
        let cached = cache_dir.join(format!("{key}.{len}.o"));
        std::fs::rename(&staged, &cached)?;
        Ok(cached)
    })()
    .ok();
    if published.is_none() {
        let _ = std::fs::remove_file(&staged);
    }
    published
}

impl tls_provider::Provider {
    // Share the verified OpenSSL bundle across callers. Only TLS needs libssl.
    fn link_archives(&self, tls: bool) -> &[PathBuf] {
        if tls {
            &self.archives
        } else {
            &self.archives[1..]
        }
    }
}

#[test]
fn openssl_archive_selection_preserves_static_link_order() {
    for ext in ["lib", "a"] {
        let ssl = PathBuf::from(format!("libssl.{ext}"));
        let crypto = PathBuf::from(format!("libcrypto.{ext}"));
        let provider = tls_provider::Provider {
            compile_args: vec![],
            archives: vec![ssl.clone(), crypto.clone()],
            libs: vec![],
        };
        assert_eq!(provider.link_archives(false), std::slice::from_ref(&crypto));
        assert_eq!(provider.link_archives(true), &[ssl, crypto]);
    }
}

/// Only a cold miss takes the lock. A competing process may finish while
/// this one waits, so revalidate before removing or building anything.
/// The caller holds the returned file through the atomic directory rename.
/// Never unlink the lock file: queued processes must keep the same inode.
fn tls_build_guard(
    cache: &Path,
    key: &str,
    valid: impl Fn() -> bool,
) -> Result<Option<std::fs::File>, String> {
    if valid() {
        return Ok(None);
    }
    let path = cache.join(format!("{key}.lock"));
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&path)
        .map_err(|e| format!("cannot open TLS build lock {}: {e}", path.display()))?;
    file.lock()
        .map_err(|e| format!("cannot lock TLS build {}: {e}", path.display()))?;
    Ok((!valid()).then_some(file))
}

#[test]
fn tls_build_lock_is_per_key_and_released_on_drop() {
    let scratch = test_support::scratch::Scratch::new("tls-build-lock");
    let root = scratch.path();
    let first = tls_build_guard(root, "first", || false).unwrap().unwrap();
    let _other = tls_build_guard(root, "second", || false).unwrap().unwrap();
    let waiter = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(root.join("first.lock"))
        .unwrap();
    assert!(matches!(
        waiter.try_lock(),
        Err(std::fs::TryLockError::WouldBlock)
    ));
    drop(first);
    waiter.try_lock().unwrap();
}

#[test]
fn tls_build_waiter_rechecks_publication_and_recovers_from_failure() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let scratch = test_support::scratch::Scratch::new("tls-build-recheck");
    let root = scratch.path();
    for published in [true, false] {
        let ready = AtomicBool::new(false);
        let (tx, rx) = std::sync::mpsc::sync_channel(0);
        let first = tls_build_guard(root, "same", || false).unwrap().unwrap();
        std::thread::scope(|scope| {
            let next = scope.spawn(|| {
                let initial = std::cell::Cell::new(true);
                let guard = tls_build_guard(root, "same", || {
                    if initial.replace(false) {
                        tx.send(()).unwrap();
                        return false;
                    }
                    ready.load(Ordering::Acquire)
                })
                .unwrap();
                guard.is_some()
            });
            rx.recv().unwrap();
            ready.store(published, Ordering::Release);
            drop(first);
            assert_eq!(next.join().unwrap(), !published);
        });
    }
    assert!(tls_build_guard(root, "warm", || true).unwrap().is_none());
    assert!(!root.join("warm.lock").exists());
}

/// Builds using the TLS snapshot already hashed by the driver.
#[allow(clippy::too_many_arguments)]
pub fn build_llvm_prepared(
    ll_src: &str,
    rt_src: &str,
    out: &Path,
    t: &Target,
    opt: u8,
    target_dir: &Path,
    shared: bool,
    tls_plan: Option<&tls_provider::Plan>,
) -> Result<(), String> {
    in_build_dir(target_dir, |dir| {
        let stem = out.file_stem().and_then(|s| s.to_str()).unwrap_or("out");
        let intermediate = if ll_src.len() >= 64 * 1024 {
            cache::compression::intermediates(dir)
        } else {
            dir.to_owned()
        };
        let ll_path = intermediate.join(format!("{stem}.ll"));
        // A partitioned link consumes object files only. Materialize the
        // whole module lazily if partitioning or linking fails.
        let write_module =
            || std::fs::write(&ll_path, ll_src).map_err(|e| format!("cannot write LLVM IR: {e}"));
        let runtime_object = runtime_object(dir, rt_src, t, opt, shared)?;
        let tls = t.fragments.iter().any(|fragment| fragment.name == "tls");
        let crypto = t.fragments.iter().any(|fragment| fragment.name == "crypto");
        let provider = if tls || crypto {
            let cache = runtime_cache_dir();
            let local;
            let plan = match tls_plan {
                Some(plan) => plan,
                None => {
                    local = tls_provider::prepare(t, opt, shared)?;
                    &local
                }
            };
            let provider = tls_provider::build_prepared(&cache, t, opt, shared, plan)?;
            let key = plan.bridge_key(t, opt, shared, &provider)?;
            Some((provider, key))
        } else {
            None
        };
        let cares = if t
            .fragments
            .iter()
            .any(|fragment| fragment.name == "net_dns_cares")
        {
            Some(cares_provider::build(&runtime_cache_dir(), t, opt, shared)?)
        } else {
            None
        };
        let mut fragment_objects = Vec::new();
        let mut fragment_libs: Vec<String> = Vec::new();
        for fragment in &t.fragments {
            let mut extra = Vec::new();
            if fragment.name == "net_dns_cares" {
                if let Some(provider) = &cares {
                    extra.extend_from_slice(&provider.compile_args);
                    extra.push(format!("-DTN_CARES_PROVIDER_FINGERPRINT={}", provider.key));
                }
            }
            if fragment.name == "tls" || fragment.name == "crypto" {
                if let Some((provider, key)) = &provider {
                    extra.extend_from_slice(&provider.compile_args);
                    extra.push(format!("-DTN_TLS_PROVIDER_FINGERPRINT={}", key));
                }
            }
            fragment_objects.push(compiled_object_with_args(
                dir,
                &format!("tn_fragment_{}", fragment.name),
                &fragment.source,
                t,
                opt,
                shared,
                &extra,
            )?);
            for lib in &fragment.libs {
                if !fragment_libs.contains(lib) {
                    fragment_libs.push(lib.clone());
                }
            }
        }
        let built = dir.join(out.file_name().unwrap_or(std::ffi::OsStr::new("out")));
        let mut cmd = t.compiler();
        let units = if opt == 0
            && !shared
            && t.link.is_empty()
            && ll_src.len() >= 1024 * 1024
            && std::env::var("TN_NATIVE_UNITS").as_deref() != Ok("0")
        {
            units::objects(ll_src, &intermediate, t)
        } else {
            None
        };
        if let Some(objects) = &units {
            cmd.args(objects);
        } else {
            write_module()?;
            cmd.arg(&ll_path);
        }
        cmd.arg(&runtime_object)
            .args(&fragment_objects)
            .arg("-Wno-override-module")
            .arg(format!("-O{opt}"))
            // Phase 33 §2.9 (P33.2.9): no contraction outside `@fast_math`, the
            // same policy the C path pins (A33-01). The emitted IR carries no
            // `contract` flags, so this only makes the guarantee explicit.
            .arg("-ffp-contract=off")
            // Phase 34 §4.3 (P34.4.3): the *loop* vectorizer is gated by the
            // emitted `!llvm.loop` metadata (`vectorize.enable`), but the SLP
            // vectorizer is not loop-scoped and has no verdict, so it must not
            // run (A34-05).
            .arg("-fno-slp-vectorize");
        // Rev 72: an unoptimized build is the one a debugger attaches to, so it links
        // the line tables and variables the backend emits (a PDB on Windows). An
        // optimized build keeps its smaller, debug-info-free executable.
        if opt == 0 || t.debug {
            cmd.arg("-g");
            if t.triple.ends_with("windows-gnu")
                && t.native
                    .as_ref()
                    .is_some_and(|n| n.kind == toolchain::Toolchain::Mingw)
            {
                // LLDB prefers embedded CRT DWARF over the program's CodeView.
                // Remove that competing debug directory and emit a sibling PDB.
                cmd.arg("-Wl,--strip-debug")
                    .arg("-Xlinker")
                    .arg(format!("--pdb={}", built.with_extension("pdb").display()));
            }
        }
        if shared {
            cmd.arg("-shared");
        }
        for arg in target_args(t) {
            cmd.arg(arg);
        }
        // Section 2.28: a Windows shared library also leaves its import library beside it,
        // so a host can link the members it imports at link time.
        let implib = dir.join(format!("{stem}.lib"));
        let windows = if t.triple.is_empty() {
            cfg!(windows)
        } else {
            t.triple.contains("windows")
        };
        if shared
            && ((t.triple.is_empty() && cfg!(target_os = "linux")) || t.triple.contains("linux"))
        {
            // Without DT_SONAME a C host records the link-time path (including
            // directories), bypassing its $ORIGIN search path after staging.
            if let Some(name) = out.file_name() {
                cmd.args(["-Xlinker", "-soname", "-Xlinker"]).arg(name);
            }
        }
        if shared && windows {
            cmd.arg(format!("-Wl,-implib:{}", implib.display()));
        }
        for input in &t.link {
            cmd.arg(input);
        }
        if let Some((provider, _)) = &provider {
            cmd.args(provider.link_archives(tls));
            for lib in &provider.libs {
                cmd.arg(format!("-l{lib}"));
            }
        }
        if let Some(provider) = &cares {
            cmd.args(&provider.archives);
            for lib in &provider.libs {
                cmd.arg(format!("-l{lib}"));
            }
        }
        for lib in &fragment_libs {
            cmd.arg(format!("-l{lib}"));
        }
        link_runtime_math(&mut cmd, t);
        // Keep Zig's defaults for custom inputs, CPUs and shared objects.
        if !shared && t.link.is_empty() && t.cpu.is_empty() && t.features.is_empty() {
            if let Some(native) = &t.native {
                native.link_runtimes(&mut cmd, opt)?;
            }
        }
        let mut output = cmd.arg("-o").arg(&built).output().map_err(|e| {
            format!(
                "failed to run {}: {e}. Check PATH and run `tn doctor`",
                t.label()
            )
        })?;
        if let Some(objects) = units.filter(|_| !output.status.success()) {
            write_module()?;
            output = t
                .compiler()
                .arg(&ll_path)
                .args(
                    cmd.get_args()
                        .skip(objects.len() + t.native.as_ref().map_or(0, |n| n.args.len())),
                )
                .output()
                .map_err(|e| e.to_string())?;
        }
        if !output.status.success() {
            return Err(clang_failure(
                &format!("{} failed to compile the generated LLVM IR", t.label()),
                &output.stderr,
            ));
        }
        publish(&built, out, target_dir)?;
        // The debug symbols travel with the executable they describe (rev 72).
        let symbols = built.with_extension("pdb");
        if (opt == 0 || t.debug) && symbols.exists() {
            publish_companion(&symbols, &out.with_extension("pdb"));
        }
        if shared && windows && implib.exists() {
            publish_companion(&implib, &out.with_extension("lib"));
        }
        Ok(())
    })
}

// The scratch directory is normally discarded immediately. Move large
// symbol files on the same volume, retaining the old copy fallback.
fn publish_companion(src: &Path, dest: &Path) {
    if std::env::var_os("TN_KEEP_BUILD").is_some() || std::fs::rename(src, dest).is_err() {
        let _ = std::fs::copy(src, dest);
    }
}

/// Runs the executable at `exe`, returning its stdout on success.
///
/// `env` entries are set on the child, so a request the executable has to honor
/// at startup (e.g. `--parallel=deterministic` asking the runtime for the
/// single-slot schedule) is not left to the ambient environment (A47-03).
pub fn run_executable(exe: &Path, env: &[(&str, &str)]) -> Result<String, String> {
    let mut command = Process::new(exe);
    for (name, value) in env {
        command.env(name, value);
    }
    // `output()` would give the child a closed standard input; a program that reads it
    // (`std.stdio`, Phase 51 rev 21) must see the caller's.
    let output = command
        .stdin(std::process::Stdio::inherit())
        .output()
        .map_err(|e| format!("failed to run `{}`: {e}", exe.display()))?;
    if !output.stderr.is_empty() {
        eprint!("{}", String::from_utf8_lossy(&output.stderr));
    }
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(format!("`{}` exited with a non-zero status", exe.display()))
    }
}

/// The `--write` filesystem side of `tn fmt`: with `write`, rewrites the input
/// file in place and returns an empty string; otherwise returns the formatted
/// text for the caller to print.
pub fn format_source(formatted: &str, input: Option<&str>, write: bool) -> Result<String, String> {
    if write {
        if let Some(path) = input {
            std::fs::write(path, formatted).map_err(|e| format!("cannot write `{path}`: {e}"))?;
        }
        Ok(String::new())
    } else {
        Ok(formatted.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn native_builds_link_the_runtime_math_symbols() {
        if !Process::new("clang")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
        {
            return;
        }
        let scratch = test_support::scratch::Scratch::new("link-runtime-math");
        let dir = scratch.path();
        let target = Target::from_options(None, None, &[]);
        let runtime = "#include <math.h>\ndouble tn_probe_sin(double x) { return sin(x); }\n";
        let c = format!("{runtime}int main(void) {{ return tn_probe_sin(0.0) != 0.0; }}");
        let ir = "define i32 @main() { ret i32 0 }";
        build_c(&c, &dir.join("c-probe"), &target, 0, dir).unwrap();
        build_llvm(ir, runtime, &dir.join("llvm-probe"), &target, 0, dir).unwrap();
    }

    /// The compiled runtime is built once per key and reused: the second call
    /// returns the cached object without writing a source, and a different
    /// optimization level is a different object.
    #[test]
    fn a_package_output_directory_replaces_the_working_directory_default() {
        let cwd = std::env::current_dir().unwrap();
        let dir = cwd.join("pkg-target").join("release");
        let out = output_path(Some("src/main.tn"), None, Some(dir.as_path()));
        assert_eq!(Path::new(&out), dir.join("main.exe"));
        // `-o` wins over the default directory.
        let out = output_path(Some("src/main.tn"), Some("custom.exe"), Some(dir.as_path()));
        assert!(out.ends_with("custom.exe"), "{out}");
        // A single-file build keeps the `cc`-like working-directory default.
        let out = output_path(Some("solo.tn"), None, None);
        assert!(out.ends_with("solo.exe"), "{out}");
        assert!(Path::new(&out).is_absolute(), "{out}");
    }

    #[test]
    fn the_runtime_object_is_compiled_once_per_key() {
        let probe = Process::new("clang").arg("--version").output();
        if !probe.is_ok_and(|o| o.status.success()) {
            return;
        }
        let scratch = test_support::scratch::Scratch::new("link-runtime-object");
        let cache = scratch.path().join("cache");
        std::env::set_var("TN_RUNTIME_CACHE_DIR", &cache);
        let t = Target::from_options(None, None, &[]);
        let src = "int tn_probe_symbol(void) { return 7; }
";
        let first_dir = scratch.path().join("a");
        let second_dir = scratch.path().join("b");
        std::fs::create_dir_all(&first_dir).unwrap();
        std::fs::create_dir_all(&second_dir).unwrap();
        let first = runtime_object(&first_dir, src, &t, 0, false).unwrap();
        let second = runtime_object(&second_dir, src, &t, 0, false).unwrap();
        assert_eq!(first, second);
        assert!(first.starts_with(&cache));
        assert!(
            !second_dir.join("tn_runtime.c").exists(),
            "a cache hit compiles nothing"
        );
        let other = runtime_object(&second_dir, src, &t, 2, false).unwrap();
        assert_ne!(first, other);
        // A44-15: an entry cut short in the cache (an interrupted writer) is never linked. It
        // is dropped, the runtime is compiled again, and the new entry carries its real size.
        // (One test: `TN_RUNTIME_CACHE_DIR` is process-wide, so a second test would race it.)
        let good_len = std::fs::metadata(&first).unwrap().len();
        assert!(good_len > 8, "{first:?}");
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(&first)
            .unwrap();
        file.set_len(good_len / 2).unwrap();
        drop(file);
        let third_dir = scratch.path().join("c");
        std::fs::create_dir_all(&third_dir).unwrap();
        let rebuilt = runtime_object(&third_dir, src, &t, 0, false).unwrap();
        assert!(
            third_dir.join("tn_runtime.c").exists(),
            "the damaged entry is rebuilt"
        );
        assert_eq!(std::fs::metadata(&rebuilt).unwrap().len(), good_len);
        assert!(rebuilt.starts_with(&cache));
        std::env::remove_var("TN_RUNTIME_CACHE_DIR");
    }

    #[test]
    fn target_args_empty_target_has_no_flags() {
        let t = Target::from_options(None, None, &[]);
        assert!(target_args(&t).is_empty());
    }

    #[test]
    fn target_args_roundtrips_options_fields() {
        let features = vec![("avx2".to_string(), true), ("fma".to_string(), false)];
        let t = Target::from_options(Some("x86_64-unknown-linux-gnu"), Some("native"), &features);
        assert_eq!(
            target_args(&t),
            vec![
                "--target=x86_64-unknown-linux-gnu".to_string(),
                "-march=native".to_string(),
                "-mavx2".to_string(),
                "-mno-fma".to_string(),
            ]
        );
    }

    #[test]
    fn target_args_uses_mcpu_and_target_features_on_aarch64() {
        // A33-03: `-march=apple-m1` is rejected by clang (it wants an
        // architecture); AArch64 names CPUs with `-mcpu=`. Its features have
        // no `-m<feat>` spelling either, so they go through cc1's
        // `-target-feature`.
        let features = vec![("neon".to_string(), true), ("sve".to_string(), false)];
        let t = Target::from_options(
            Some("aarch64-unknown-linux-gnu"),
            Some("apple-m1"),
            &features,
        );
        assert_eq!(
            target_args(&t),
            vec![
                "--target=aarch64-unknown-linux-gnu".to_string(),
                "-mcpu=apple-m1".to_string(),
                "-Xclang".to_string(),
                "-target-feature".to_string(),
                "-Xclang".to_string(),
                "+neon".to_string(),
                "-Xclang".to_string(),
                "-target-feature".to_string(),
                "-Xclang".to_string(),
                "-sve".to_string(),
            ]
        );
    }

    #[test]
    fn native_simd_lanes_matches_pipeline_verdicts() {
        // Host default.
        assert_eq!(native_simd_lanes("", "", ""), 4);
        // ARM triples stay at 4 lanes.
        assert_eq!(native_simd_lanes("", "aarch64-unknown-linux-gnu", ""), 4);
        // AVX2 CPUs widen to 8, AVX-512 to 16.
        assert_eq!(native_simd_lanes("avx2", "", ""), 8);
        assert_eq!(native_simd_lanes("haswell", "", ""), 8);
        assert_eq!(native_simd_lanes("skylake-avx512", "", ""), 16);
        assert_eq!(native_simd_lanes("znver4", "", ""), 16);
    }

    /// A33-08: `--target-cpu=native` asks for **this host's** width, so it must
    /// be probed. Driving the injected host level pins every branch without
    /// depending on the machine that runs the suite; the public function is
    /// then checked against the real probe.
    #[test]
    fn clang_unknown_cpu_is_e3301_and_keeps_its_valid_values_note() {
        let output = "error: unknown target CPU 'nosuchcpu'
                      note: valid target CPU values are: nocona, haswell, x86-64-v3
                      error: unknown target CPU 'nosuchcpu'
";
        let error = target_option_failure(output).expect("recognised");
        assert_eq!(error.code, "E3301");
        assert!(error.message.contains("`nosuchcpu`"), "{}", error.message);
        let note = error.note.expect("the valid-values note is passed through");
        assert!(note.starts_with("valid target CPU values are:"), "{note}");
        assert!(note.contains("haswell"));
    }

    #[test]
    fn clang_unknown_feature_flag_is_e3302_for_both_signs() {
        for flag in ["-mnosuchfeat", "-mno-nosuchfeat"] {
            let output = format!(
                "clang: error: unknown argument: '{flag}'
"
            );
            let error = target_option_failure(&output).expect("recognised");
            assert_eq!(error.code, "E3302");
            assert!(error.message.contains("`nosuchfeat`"), "{}", error.message);
        }
    }

    #[test]
    fn other_toolchain_failures_are_not_target_option_errors() {
        assert!(target_option_failure("clang: error: linker command failed").is_none());
        assert!(target_option_failure("error: expected ';' after top level declarator").is_none());
    }

    #[test]
    fn native_simd_lanes_probes_the_host_for_native() {
        // No AVX2 on the host: the SSE baseline.
        assert_eq!(native_simd_lanes_with("native", "", "", 0), 4);
        // AVX2 host.
        assert_eq!(native_simd_lanes_with("native", "", "", 1), 8);
        // AVX-512 host: the old hardcoded 8 was wrong here.
        assert_eq!(native_simd_lanes_with("native", "", "", 2), 16);
        // Case-insensitive spelling, and a feature still refines the width.
        assert_eq!(native_simd_lanes_with("NATIVE", "", "", 1), 8);
        assert_eq!(native_simd_lanes_with("native", "", "-avx2", 1), 4);
        assert_eq!(native_simd_lanes_with("native", "", "+avx512f", 0), 16);
        // The public entry point uses the probe for this host.
        assert_eq!(
            native_simd_lanes("native", "", ""),
            4u32 << host_simd_level()
        );
        // An ARM triple keeps 4 lanes whatever the host reports.
        assert_eq!(
            native_simd_lanes_with("native", "aarch64-unknown-linux-gnu", "", 2),
            4
        );
    }

    #[test]
    fn native_simd_lanes_consults_target_features() {
        // A requested `--target-feature` widens the width with no CPU/triple
        // (A34-09): `+avx2` -> 8, `+avx512f` -> 16.
        assert_eq!(native_simd_lanes("", "", "+avx2"), 8);
        assert_eq!(native_simd_lanes("", "", "+avx512f"), 16);
        // A 512-bit feature wins over a 256-bit one, in either order.
        assert_eq!(native_simd_lanes("", "", "+avx2,+avx512f"), 16);
        assert_eq!(native_simd_lanes("", "", "+avx512f,+avx2"), 16);
        // Disabling the widest enabled feature steps back down.
        assert_eq!(native_simd_lanes("skylake-avx512", "", "-avx512f"), 8);
        assert_eq!(native_simd_lanes("haswell", "", "-avx2"), 4);
        // A feature unrelated to register width leaves the width unchanged.
        assert_eq!(native_simd_lanes("haswell", "", "+fma,-avx512f"), 8);
    }

    #[test]
    fn validate_target_options_accepts_well_formed_values() {
        // Absent CPU, `native`, dotted/dashed CPUs, and dotted features all
        // pass; a same-sign repeat is benign.
        assert!(validate_target_options(None, &[]).is_ok());
        assert!(validate_target_options(Some("native"), &[]).is_ok());
        assert!(validate_target_options(Some("haswell"), &[]).is_ok());
        assert!(validate_target_options(Some("x86-64-v3"), &[]).is_ok());
        assert!(validate_target_options(Some("apple-m1"), &[]).is_ok());
        let features = vec![
            ("avx2".to_string(), true),
            ("avx512f".to_string(), false),
            ("sse4.2".to_string(), true),
        ];
        assert!(validate_target_options(Some("znver4"), &features).is_ok());
        // A bare (sign-less) name stays accepted: the CLI historically maps
        // it to `+name`, and rejecting it would break working invocations.
        assert!(validate_target_options(None, &[("avx2".to_string(), true)]).is_ok());
        let repeated = vec![("avx2".to_string(), true), ("avx2".to_string(), true)];
        assert!(validate_target_options(None, &repeated).is_ok());
    }

    #[test]
    fn validate_target_options_rejects_bad_cpu_with_e3301() {
        // Explicitly empty.
        let err = validate_target_options(Some(""), &[]).unwrap_err();
        assert_eq!(err.code, "E3301");
        assert!(err.message.contains("empty"), "{}", err.message);
        // Illegal characters / shape.
        for bad in [
            "has well",
            "haswell!!",
            "-haswell",
            "x=y",
            "+avx2",
            ".znver4",
        ] {
            let err = validate_target_options(Some(bad), &[]).unwrap_err();
            assert_eq!(err.code, "E3301", "{bad}");
            assert!(err.message.contains(bad), "{}", err.message);
        }
    }

    #[test]
    fn validate_target_options_rejects_bad_feature_with_e3302() {
        // Empty name (`--target-feature=+`).
        let err = validate_target_options(None, &[("".to_string(), true)]).unwrap_err();
        assert_eq!(err.code, "E3302");
        assert!(err.message.contains("empty"), "{}", err.message);
        // Illegal characters.
        for bad in ["av x2", "avx2!!", "a/b", "+avx2"] {
            let specs = vec![(bad.to_string(), true)];
            let err = validate_target_options(None, &specs).unwrap_err();
            assert_eq!(err.code, "E3302", "{bad}");
            assert!(err.message.contains(bad), "{}", err.message);
        }
        // Conflicting duplicate: both `+f` and `-f`.
        let specs = vec![("avx2".to_string(), true), ("avx2".to_string(), false)];
        let err = validate_target_options(None, &specs).unwrap_err();
        assert_eq!(err.code, "E3302");
        assert!(err.message.contains("avx2"), "{}", err.message);
        assert!(err.message.contains("conflicting"), "{}", err.message);
        // Order-independent: `-f` first, then `+f`.
        let specs = vec![("fma".to_string(), false), ("fma".to_string(), true)];
        let err = validate_target_options(None, &specs).unwrap_err();
        assert_eq!(err.code, "E3302");
    }

    #[test]
    fn run_executable_reports_missing_binary() {
        let err = run_executable(Path::new("nonexistent-tn-link-test-exe"), &[]).unwrap_err();
        assert!(err.contains("failed to run"), "{err}");
    }

    /// Phase 49 §2.9 E4904 matching: an import symbol must match the linker
    /// output as a whole identifier token, never as a substring of another
    /// word, so a short name such as `read` cannot claim an unrelated failure.
    #[test]
    fn e4904_symbol_match_requires_a_whole_token() {
        assert!(contains_symbol_token(
            "undefined reference to `read'",
            "read"
        ));
        assert!(contains_symbol_token(
            "error LNK2019: unresolved external symbol read referenced in function main",
            "read"
        ));
        assert!(contains_symbol_token(
            "Undefined symbols:\n  \"read\"",
            "read"
        ));
        assert!(!contains_symbol_token(
            "the thread is already running",
            "read"
        ));
        assert!(!contains_symbol_token("readable output", "read"));
        assert!(!contains_symbol_token("", "read"));
        assert!(!contains_symbol_token("anything", ""));
    }

    /// A required import that the linker could not resolve is E4904 at its
    /// declaration; an unrelated failure keeps the backend's default code.
    #[test]
    fn link_failure_classification_names_the_unresolved_import() {
        let handler = diag::Handler::new();
        let span = span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0));
        let imports = vec![("tn_absent".to_string(), span)];
        report_link_failure(
            &handler,
            "E0702",
            "Undefined symbols:\n  \"tn_absent\"".to_string(),
            &imports,
            &["header `h.h` is exported by library `lib`, which is not linked".to_string()],
        );
        let diagnostics = handler.diagnostics();
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, "E4904");
        assert!(diagnostics[0].message.contains("tn_absent"));
        assert_eq!(
            diagnostics[0].children.len(),
            1,
            "the note rides on the E4904"
        );

        let handler = diag::Handler::new();
        report_link_failure(&handler, "E0702", "clang failed".to_string(), &imports, &[]);
        let diagnostics = handler.diagnostics();
        assert_eq!(diagnostics[0].code, "E0702");
        // A link failure has no source location, so it must be marked unlocated
        // (the `Handler::emit` invariant rejects a labelled-less error
        // otherwise).
        assert!(diagnostics[0].unlocated);
    }

    #[test]
    fn format_source_returns_text_unless_writing() {
        let out = format_source("fn main(): void {}\n", Some("x.tn"), false).unwrap();
        assert_eq!(out, "fn main(): void {}\n");
    }

    #[test]
    fn format_source_write_rewrites_the_input() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(std::path::Path::parent)
            .expect("repo root")
            .join("target")
            .join("tn_tests")
            .join(format!("tn_link_fmt_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("fmt.tn");
        std::fs::write(&path, "unformatted").unwrap();
        let out = format_source("formatted\n", Some(&path.to_string_lossy()), true).unwrap();
        assert!(out.is_empty());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "formatted\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
