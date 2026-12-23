//! Offline, lazy TLS.6.3 provider build. No Cargo build script invokes this.
use crate::{target_args, Target};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug)]
pub struct Provider {
    pub compile_args: Vec<String>,
    /// In dependency order: libssl, libcrypto.
    pub archives: Vec<PathBuf>,
    pub libs: Vec<String>,
}

fn discover_root(
    override_dir: Option<PathBuf>,
    checkout: Option<PathBuf>,
    exe: &Path,
) -> Result<PathBuf, String> {
    if let Some(path) = override_dir {
        return canonical_root(&path)
            .map_err(|e| format!("TLS provider TN_TLS_PROVIDER_DIR {}: {e}", path.display()));
    }
    let adjacent = exe
        .parent()
        .ok_or("TLS provider executable has no parent directory")?;
    // An installed compiler must never recover missing files from its build tree.
    let prefix = adjacent.join("..");
    if let Some(share) = crate::installed_share(&prefix) {
        let root = share.join("tls");
        return canonical_root(&root)
            .map_err(|e| format!("installed tls provider {}: {e}", root.display()));
    }
    for candidate in checkout.into_iter().chain([
        adjacent.join("share/typednative/tls"),
        adjacent.join("../share/typednative/tls"),
    ]) {
        if candidate.join("manifest.json").is_file() {
            return canonical_root(&candidate).map_err(|e| format!("TLS provider directory: {e}"));
        }
    }
    Err("TLS provider sources not found; install share/typednative/tls beside the compiler or set TN_TLS_PROVIDER_DIR (offline bundle required)".into())
}

fn canonical_root(path: &Path) -> std::io::Result<PathBuf> {
    let canonical = path.canonicalize()?;
    // Native build tools require ordinary Windows paths, as does the package graph.
    if cfg!(windows) {
        let text = canonical.to_string_lossy();
        if let Some(unc) = text.strip_prefix("\\\\?\\UNC\\") {
            return Ok(PathBuf::from(format!("\\\\{unc}")));
        }
        if let Some(drive) = text.strip_prefix("\\\\?\\") {
            return Ok(PathBuf::from(drive));
        }
    }
    Ok(canonical)
}

pub fn source_root() -> Result<PathBuf, String> {
    discover_root(
        std::env::var_os("TN_TLS_PROVIDER_DIR").map(PathBuf::from),
        crate::checkout_provider("tls"),
        &std::env::current_exe().map_err(|e| e.to_string())?,
    )
}

fn validate_bundle(root: &Path) -> Result<(), String> {
    let manifest = std::fs::read(root.join("manifest.json"))
        .map_err(|e| format!("TLS provider manifest: {e}"))?;
    if span::hash::file_hash(&manifest)
        != span::hash::file_hash(include_bytes!("../../../third_party/tls/manifest.json"))
    {
        return Err("TLS provider manifest differs from the compiler's pinned release".into());
    }
    for line in include_str!("../../../third_party/tls/SHA256SUMS").lines() {
        let (expected, path) = line
            .split_once("  ")
            .ok_or("invalid compiled TLS checksum manifest")?;
        let file = root.join("openssl-3.5.9").join(path);
        let bytes =
            std::fs::read(&file).map_err(|e| format!("TLS provider {}: {e}", file.display()))?;
        let mut sha = span::hash::Sha256::new();
        sha.update(&bytes);
        let actual: String = sha.finish().iter().map(|b| format!("{b:02x}")).collect();
        if actual != expected {
            return Err(format!(
                "TLS provider checksum mismatch: {}",
                file.display()
            ));
        }
    }
    let actual = std::fs::read(root.join("configure-options.txt"))
        .map_err(|e| format!("TLS provider configuration: {e}"))?;
    if span::hash::file_hash(&actual)
        != span::hash::file_hash(include_bytes!(
            "../../../third_party/tls/configure-options.txt"
        ))
    {
        return Err("TLS provider configuration mismatch: configure-options.txt".into());
    }
    Ok(())
}

fn validate_target(target: &Target) -> Result<(), String> {
    let supported_host =
        std::env::consts::ARCH == "x86_64" && cfg!(any(windows, target_os = "linux"));
    let native_target = target.triple.is_empty()
        || (target.triple.starts_with("x86_64-")
            && if cfg!(windows) {
                target.triple.ends_with("windows-msvc")
            } else {
                target.triple.contains("linux")
            });
    if !supported_host || !native_target {
        return Err(format!("TLS provider Unsupported target `{}` on {}-{}; build with a native Windows x64 MSVC or Linux x64 toolchain", target.triple, std::env::consts::ARCH, std::env::consts::OS));
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Profile {
    Auto,
    Portable,
    Asm,
}

impl Profile {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "auto" => Ok(Self::Auto),
            "portable" => Ok(Self::Portable),
            "asm" => Ok(Self::Asm),
            _ => Err("TN_TLS_PROFILE must be auto, portable or asm".into()),
        }
    }

    fn requested() -> Result<Self, String> {
        match std::env::var("TN_TLS_PROFILE") {
            Ok(value) => Self::parse(&value),
            Err(std::env::VarError::NotPresent) => Ok(Self::Auto),
            Err(_) => Err("TN_TLS_PROFILE must be UTF-8".into()),
        }
    }

    fn select(
        self,
        modern: bool,
        assembler: impl FnOnce() -> Option<Vec<u8>>,
    ) -> Result<Option<Vec<u8>>, String> {
        if self == Self::Portable || (self == Self::Auto && !modern) {
            return Ok(None);
        }
        match assembler() {
            None if self == Self::Asm => Err(
                "TN_TLS_PROFILE=asm needs NASM on Windows or a working assembler on Linux".into(),
            ),
            identity => Ok(identity),
        }
    }

    fn standalone_variants(self, modern: bool) -> &'static [bool] {
        match self {
            Self::Auto if modern => &[true, false],
            Self::Asm => &[true],
            _ => &[false],
        }
    }

    fn check(self, assembly: bool) -> Result<(), String> {
        if self != Self::Auto && (self == Self::Asm) != assembly {
            return Err("TLS provider does not match TN_TLS_PROFILE".into());
        }
        Ok(())
    }
}

#[test]
fn standalone_profile_order_preserves_explicit_requests() {
    assert_eq!(Profile::Auto.standalone_variants(true), &[true, false]);
    assert_eq!(Profile::Auto.standalone_variants(false), &[false]);
    assert_eq!(Profile::Asm.standalone_variants(false), &[true]);
    assert_eq!(Profile::Portable.standalone_variants(true), &[false]);
}

fn modern_cpu(target: &Target) -> bool {
    // Never infer a different CPU's features from the build machine.
    if !matches!(target.cpu.as_str(), "" | "native")
        || target
            .features
            .split(',')
            .any(|f| matches!(f, "-aes" | "-pclmul" | "-pclmulqdq" | "-avx" | "-avx2"))
    {
        return false;
    }
    #[cfg(target_arch = "x86_64")]
    {
        std::is_x86_feature_detected!("aes")
            && std::is_x86_feature_detected!("pclmulqdq")
            && std::is_x86_feature_detected!("avx2")
    }
    #[cfg(not(target_arch = "x86_64"))]
    false
}

fn assembler_identity() -> Option<Vec<u8>> {
    let result = if cfg!(windows) {
        Command::new("nasm").arg("-v").output().ok()?
    } else {
        // Exercise the compiler's assembler without writing a temporary object.
        let cc = tool("CC", "clang");
        if !Command::new(&cc)
            .args(["-x", "assembler", "-c", "-", "-o", "/dev/null"])
            .output()
            .ok()?
            .status
            .success()
        {
            return None;
        }
        Command::new(cc).arg("--version").output().ok()?
    };
    if !result.status.success() {
        return None;
    }
    let mut identity = result.stdout;
    identity.extend(result.stderr);
    Some(identity)
}

fn bundle_assembly(dir: &Path) -> Result<bool, String> {
    let config = std::fs::read_to_string(dir.join("include/openssl/configuration.h"))
        .map_err(|e| format!("TLS provider configuration header: {e}"))?;
    Ok(!config.contains("OPENSSL_NO_ASM"))
}

fn configure_options(assembly: bool) -> impl Iterator<Item = &'static str> {
    include_str!("../../../third_party/tls/configure-options.txt")
        .lines()
        .filter(move |line| !line.is_empty() && (!assembly || *line != "no-asm"))
}

#[test]
fn profile_selection_and_configure_options() {
    assert!(Profile::parse("other").is_err());
    assert_eq!(Profile::parse("auto").unwrap(), Profile::Auto);
    assert_eq!(Profile::Portable.select(true, || panic!()).unwrap(), None);
    assert_eq!(Profile::Auto.select(false, || panic!()).unwrap(), None);
    assert_eq!(Profile::Auto.select(true, || None).unwrap(), None);
    assert_eq!(
        Profile::Auto.select(true, || Some(vec![1])).unwrap(),
        Some(vec![1])
    );
    assert!(Profile::Asm.select(true, || None).is_err());
    assert!(Profile::Asm.check(false).is_err());
    assert!(Profile::Portable.check(true).is_err());
    for assembly in [false, true] {
        Profile::Auto.check(assembly).unwrap();
        assert_eq!(
            configure_options(assembly).any(|s| s == "no-asm"),
            !assembly
        );
    }
    assert!(configure_options(false)
        .filter(|s| *s != "no-asm")
        .eq(configure_options(true)));
    let restricted = Target::new(String::new(), String::new(), "-aes".into());
    assert!(!modern_cpu(&restricted));
}

fn windows(target: &Target) -> bool {
    if target.triple.is_empty() {
        cfg!(windows)
    } else {
        target.triple.contains("windows")
    }
}

fn inputs(root: &Path, path: &Path, bytes: &mut Vec<u8>) -> Result<(), String> {
    let mut entries = std::fs::read_dir(path)
        .map_err(|e| format!("TLS provider inputs {}: {e}", path.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            inputs(root, &entry.path(), bytes)?;
        } else {
            bytes.extend_from_slice(
                entry
                    .path()
                    .strip_prefix(root)
                    .map_err(|e| e.to_string())?
                    .to_string_lossy()
                    .as_bytes(),
            );
            bytes.push(0);
            bytes.extend_from_slice(&std::fs::read(entry.path()).map_err(|e| e.to_string())?);
            bytes.push(0);
        }
    }
    Ok(())
}

/// Also belongs in the final executable's key: provider edits invalidate it even on a codegen hit.
/// One validated snapshot for the program key, native cache and TLS bridge.
/// Scoped to a build: no path or environment state survives into another build.
pub struct Plan {
    assembly: bool,
    key: String,
    config: String,
    root: PathBuf,
    prebuilt: Option<PathBuf>,
}

fn configuration(target: &Target, opt: u8, shared: bool) -> String {
    format!(
        "{}-{}:{:?}:{opt}:{shared}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        target_args(target)
    )
}

impl Plan {
    pub(crate) fn bridge_key(
        &self,
        t: &Target,
        opt: u8,
        shared: bool,
        provider: &Provider,
    ) -> Result<String, String> {
        if crate::native_pack::recording() {
            let name = pack_name(t, opt, shared, &self.config, self.assembly);
            return crate::native_pack::record(
                &name,
                provider.archives[0].parent().ok_or("missing TLS bundle")?,
            );
        }
        Ok(self.key.clone())
    }

    pub fn key(&self) -> &str {
        &self.key
    }
}

pub fn fingerprint(target: &Target, opt: u8, shared: bool) -> Result<String, String> {
    Ok(prepare(target, opt, shared)?.key)
}

fn pack_name(t: &Target, opt: u8, shared: bool, config: &str, assembly: bool) -> String {
    crate::native_pack::key(
        t,
        if assembly { "tls-asm" } else { "tls-portable" },
        opt,
        shared,
        config,
    )
}

pub fn prepare(target: &Target, opt: u8, shared: bool) -> Result<Plan, String> {
    let profile = Profile::requested()?;
    for &assembly in profile.standalone_variants(modern_cpu(target)) {
        let kind = if assembly { "tls-asm" } else { "tls-portable" };
        let Some((dir, pin)) = crate::native_pack::provider(
            target,
            shared,
            kind,
            include_str!("../../../third_party/tls/SHA256SUMS"),
            assembly && profile == Profile::Auto,
        )?
        else {
            continue;
        };
        if std::env::var_os("TN_TLS_PREBUILT_DIR").is_some() {
            return Err("custom TLS prebuilds require --toolchain clang".into());
        }
        if bundle_assembly(&dir)? != assembly {
            return Err("standalone OpenSSL profile mismatch".into());
        }
        return Ok(Plan {
            assembly,
            config: format!("{pin}\n{}", configuration(target, opt, shared)),
            key: pin,
            root: dir.clone(),
            prebuilt: Some(dir),
        });
    }
    validate_target(target)?;
    let root = source_root()?;
    validate_bundle(&root)?;
    let mut bytes = Vec::new();
    inputs(&root, &root, &mut bytes)?;
    bytes.extend_from_slice(include_bytes!("tls_provider.rs"));
    bytes.extend_from_slice(include_bytes!("tls_provider/openssl.rs"));
    let config = configuration(target, opt, shared);
    let source_id = span::hash::file_hash(&bytes);
    let config = format!("{source_id}\n{config}");
    if let Some(dir) = std::env::var_os("TN_TLS_PREBUILT_DIR") {
        let dir = canonical_root(Path::new(&dir)).map_err(|e| format!("TLS prebuilt: {e}"))?;
        let pin = std::env::var("TN_TLS_PREBUILT_SHA256")
            .map_err(|_| "TN_TLS_PREBUILT_SHA256 is required for a prebuilt TLS provider")?;
        prebuilt::verify(&dir, &config, &pin)?;
        let assembly = bundle_assembly(&dir)?;
        Profile::requested()?.check(assembly)?;
        return Ok(Plan {
            assembly,
            key: pin,
            config,
            root,
            prebuilt: Some(dir),
        });
    }
    if crate::native_pack::enabled() {
        let profile = Profile::requested()?;
        for assembly in [true, false] {
            if profile.check(assembly).is_err()
                || (assembly && profile == Profile::Auto && !modern_cpu(target))
            {
                continue;
            }
            let name = pack_name(target, opt, shared, &config, assembly);
            if let Some((dir, key)) = crate::native_pack::lookup(&name)? {
                if bundle_assembly(&dir)? != assembly {
                    return Err("native package TLS profile mismatch".into());
                }
                return Ok(Plan {
                    assembly,
                    key,
                    config,
                    root,
                    prebuilt: Some(dir),
                });
            }
        }
    }
    let mut bytes = config.as_bytes().to_vec();
    let assembler = Profile::requested()?.select(modern_cpu(target), assembler_identity)?;
    let assembly = assembler.is_some();
    if let Some(identity) = assembler {
        bytes.extend_from_slice(b"\0asm\0");
        bytes.extend_from_slice(&identity);
    } else {
        bytes.extend_from_slice(b"\0portable");
    }
    bytes.push(0);
    for arg in target_args(target).into_iter().chain([
        root.to_string_lossy().into_owned(),
        format!(
            "opt={opt};shared={shared};host={}-{}",
            std::env::consts::OS,
            std::env::consts::ARCH
        ),
        target.native_identity().to_string(),
        tool_identities()?.to_string(),
    ]) {
        bytes.extend_from_slice(arg.as_bytes());
        bytes.push(0);
    }
    for name in [
        "PATH",
        "INCLUDE",
        "LIB",
        "CFLAGS",
        "CPPFLAGS",
        "CXXFLAGS",
        "LDFLAGS",
        "LD",
        "MAKEFLAGS",
        "CL",
        "_CL_",
        "LINK",
        "_LINK_",
        "LIBPATH",
        "SDKROOT",
        "MACOSX_DEPLOYMENT_TARGET",
        "TN_TLS_PERL",
        "TN_TLS_MAKE",
        "TN_TLS_AR",
        "TN_TLS_CC",
        "VCToolsInstallDir",
        "CC",
        "AR",
        "RANLIB",
        "PERL",
        "MAKE",
        "OPENSSL_LOCAL_CONFIG_DIR",
        "PERL5LIB",
    ] {
        bytes.extend_from_slice(name.as_bytes());
        bytes.push(0);
        bytes.extend_from_slice(
            std::env::var_os(name)
                .unwrap_or_default()
                .to_string_lossy()
                .as_bytes(),
        );
        bytes.push(0);
    }
    Ok(Plan {
        assembly,
        key: span::hash::file_hash(&bytes),
        config,
        root,
        prebuilt: None,
    })
}

fn tool_identities() -> Result<&'static str, String> {
    static IDS: std::sync::OnceLock<Result<String, String>> = std::sync::OnceLock::new();
    IDS.get_or_init(|| {
        let mut identities = String::new();
        for (tool, args) in [
            (tool("PERL", "perl"), vec!["-v"]),
            (
                make_tool()?,
                if cfg!(windows) {
                    vec!["/?"]
                } else {
                    vec!["--version"]
                },
            ),
            (
                tool("CC", if cfg!(windows) { "clang-cl" } else { "clang" }),
                vec!["--version"],
            ),
            (
                tool("AR", if cfg!(windows) { "llvm-lib" } else { "ar" }),
                if cfg!(windows) {
                    vec!["/?"]
                } else {
                    vec!["--version"]
                },
            ),
        ] {
            let out = Command::new(&tool)
                .args(args)
                .output()
                .map_err(|e| format!("TLS provider {}: {e}", tool.display()))?;
            if !out.status.success() {
                return Err(format!("TLS provider cannot identify {}", tool.display()));
            }
            identities.push_str(&tool.to_string_lossy());
            identities.push_str(&String::from_utf8_lossy(&out.stdout));
            identities.push_str(&String::from_utf8_lossy(&out.stderr));
        }
        Ok(identities)
    })
    .as_ref()
    .map(String::as_str)
    .map_err(Clone::clone)
}

fn tool(name: &str, default: &str) -> PathBuf {
    std::env::var_os(format!("TN_TLS_{name}"))
        .or_else(|| std::env::var_os(name))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(default))
}

fn make_tool() -> Result<PathBuf, String> {
    let make = tool("MAKE", if cfg!(windows) { "nmake" } else { "make" });
    if !cfg!(windows)
        || make != Path::new("nmake")
        || Command::new(&make).arg("/?").output().is_ok()
    {
        return Ok(make);
    }
    if let Some(vc) = std::env::var_os("VCToolsInstallDir") {
        return Ok(Path::new(&vc).join("bin/Hostx64/x64/nmake.exe"));
    }
    let program_files = std::env::var_os("ProgramFiles(x86)")
        .ok_or("TLS provider needs nmake (set TN_TLS_MAKE)")?;
    let out = Command::new(
        Path::new(&program_files).join("Microsoft Visual Studio/Installer/vswhere.exe"),
    )
    .args(["-latest", "-products", "*", "-property", "installationPath"])
    .output()
    .map_err(|e| format!("TLS provider needs nmake (set TN_TLS_MAKE): {e}"))?;
    if !out.status.success() {
        return Err("TLS provider cannot locate Visual Studio nmake (set TN_TLS_MAKE)".into());
    }
    let vs = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    let version =
        std::fs::read_to_string(vs.join("VC/Auxiliary/Build/Microsoft.VCToolsVersion.default.txt"))
            .map_err(|e| format!("TLS provider Visual Studio version: {e}"))?;
    Ok(vs
        .join("VC/Tools/MSVC")
        .join(version.trim())
        .join("bin/Hostx64/x64/nmake.exe"))
}

fn run(mut cmd: Command) -> Result<(), String> {
    let output = cmd
        .output()
        .map_err(|e| format!("TLS provider {cmd:?}: {e}"))?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!(
        "TLS provider {cmd:?} failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    ))
}

mod openssl;
pub(crate) mod prebuilt;
pub use openssl::build;
pub(crate) use openssl::build_prepared;
pub use prebuilt::export;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_discovery_supports_installed_and_overridden_bundles() {
        let scratch = test_support::scratch::Scratch::new("tls-discovery");
        let exe = scratch.path().join("bin/tn");
        let installed = scratch.path().join("share/typednative/tls");
        std::fs::create_dir_all(&installed).unwrap();
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(installed.join("manifest.json"), "{}").unwrap();
        let absent = scratch.path().join("missing-checkout");
        assert_eq!(
            discover_root(None, Some(absent.clone()), &exe).unwrap(),
            canonical_root(&installed).unwrap()
        );
        let checkout = scratch.path().join("checkout");
        std::fs::create_dir_all(&checkout).unwrap();
        std::fs::write(checkout.join("manifest.json"), "{}").unwrap();
        assert_eq!(
            discover_root(None, Some(checkout.clone()), &exe).unwrap(),
            canonical_root(&installed).unwrap()
        );
        assert_eq!(
            discover_root(Some(checkout.clone()), Some(checkout.clone()), &exe).unwrap(),
            canonical_root(&checkout).unwrap()
        );
        assert!(discover_root(Some(absent), Some(checkout.clone()), &exe).is_err());
        assert!(validate_bundle(&installed)
            .unwrap_err()
            .contains("manifest differs"));
        std::fs::write(
            installed.join("manifest.json"),
            include_bytes!("../../../third_party/tls/manifest.json"),
        )
        .unwrap();
        assert!(validate_bundle(&installed)
            .unwrap_err()
            .contains("TLS provider"));
    }

    #[test]
    fn cross_os_or_unsupported_architecture_is_an_explicit_error() {
        for triple in [
            "aarch64-unknown-linux-gnu",
            if cfg!(windows) {
                "x86_64-unknown-linux-gnu"
            } else {
                "x86_64-pc-windows-msvc"
            },
        ] {
            let target = Target::new(triple.into(), String::new(), String::new());
            assert!(validate_target(&target)
                .unwrap_err()
                .contains("Unsupported target"));
        }
    }

    #[test]
    fn dependency_fingerprint_observes_file_bytes_names_and_headers() {
        let scratch = test_support::scratch::Scratch::new("tls-input-key");
        let root = scratch.path();
        let key = || {
            let mut bytes = Vec::new();
            inputs(root, root, &mut bytes).unwrap();
            span::hash::file_hash(&bytes)
        };
        std::fs::write(root.join("provider.c"), "original").unwrap();
        let original = key();
        std::fs::write(root.join("provider.c"), "changed").unwrap();
        assert_ne!(original, key());
        std::fs::write(root.join("provider.c"), "original").unwrap();
        assert_eq!(original, key());
        std::fs::write(root.join("config.h"), "TLS13").unwrap();
        let configured = key();
        assert_ne!(original, configured);
        std::fs::rename(root.join("config.h"), root.join("different.h")).unwrap();
        assert_ne!(configured, key());
    }
}
