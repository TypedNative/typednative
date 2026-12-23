//! Offline, lazy c-ares build for explicit DNS. Never invoked by a Cargo build script.
use crate::{target_args, Target};
use std::path::{Path, PathBuf};
use std::process::Command;

const VERSION_DIR: &str = "c-ares-1.34.9";
const SUMS: &str = include_str!("../../../third_party/cares/SHA256SUMS");

#[derive(Debug)]
pub struct Provider {
    pub(crate) key: String,
    pub compile_args: Vec<String>,
    pub archives: Vec<PathBuf>,
    pub libs: Vec<String>,
}

fn canonical(path: &Path) -> Result<PathBuf, String> {
    let path = path
        .canonicalize()
        .map_err(|e| format!("c-ares provider {}: {e}", path.display()))?;
    // clang and the Windows SDK tools expect ordinary drive/UNC paths.
    let text = path.to_string_lossy();
    if cfg!(windows) {
        if let Some(unc) = text.strip_prefix("\\\\?\\UNC\\") {
            return Ok(PathBuf::from(format!("\\\\{unc}")));
        }
        if let Some(drive) = text.strip_prefix("\\\\?\\") {
            return Ok(PathBuf::from(drive));
        }
    }
    Ok(path)
}

pub fn source_root() -> Result<PathBuf, String> {
    if let Some(root) = std::env::var_os("TN_CARES_PROVIDER_DIR") {
        return canonical(Path::new(&root));
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let parent = exe.parent().ok_or("c-ares executable has no parent")?;
    // An installed compiler must never recover missing files from its build tree.
    let prefix = parent.join("..");
    if let Some(share) = crate::installed_share(&prefix) {
        let root = share.join("cares");
        return canonical(&root)
            .map_err(|e| format!("installed cares provider {}: {e}", root.display()));
    }
    let checkout = crate::checkout_provider("cares");
    for root in checkout.into_iter().chain([
        parent.join("share/typednative/cares"),
        parent.join("../share/typednative/cares"),
    ]) {
        if root.join("manifest.json").is_file() {
            return canonical(&root);
        }
    }
    Err("c-ares provider sources not found; install share/typednative/cares or set TN_CARES_PROVIDER_DIR (offline bundle required)".into())
}

fn sha(bytes: &[u8]) -> String {
    let mut h = span::hash::Sha256::new();
    h.update(bytes);
    h.finish().iter().map(|b| format!("{b:02x}")).collect()
}

fn validate_bundle(root: &Path) -> Result<(), String> {
    let expected: std::collections::HashSet<_> = SUMS
        .lines()
        .filter_map(|line| line.split_once("  ").map(|(_, rel)| rel))
        .chain(std::iter::once("SHA256SUMS"))
        .collect();
    reject_unlisted_inputs(root, root, &expected)?;
    for line in SUMS.lines() {
        let (expected, rel) = line
            .split_once("  ")
            .ok_or("invalid compiled c-ares checksum list")?;
        let path = root.join(rel);
        let bytes =
            std::fs::read(&path).map_err(|e| format!("c-ares provider {}: {e}", path.display()))?;
        if sha(&bytes) != expected {
            return Err(format!(
                "c-ares provider checksum mismatch: {}",
                path.display()
            ));
        }
    }
    if std::fs::read(root.join("SHA256SUMS")).map_err(|e| e.to_string())? != SUMS.as_bytes() {
        return Err("c-ares provider checksum manifest mismatch".into());
    }
    Ok(())
}

fn reject_unlisted_inputs(
    root: &Path,
    dir: &Path,
    expected: &std::collections::HashSet<&str>,
) -> Result<(), String> {
    for entry in
        std::fs::read_dir(dir).map_err(|e| format!("c-ares provider {}: {e}", dir.display()))?
    {
        let entry = entry.map_err(|e| e.to_string())?;
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        let path = entry.path();
        if kind.is_dir() {
            reject_unlisted_inputs(root, &path, expected)?;
        } else {
            let rel = path
                .strip_prefix(root)
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            if !kind.is_file() || !expected.contains(rel.as_str()) {
                return Err(format!(
                    "unlisted c-ares provider input: {}",
                    path.display()
                ));
            }
        }
    }
    Ok(())
}

fn validate_target(t: &Target) -> Result<(), String> {
    let native = t.triple.is_empty()
        || (t.triple.starts_with("x86_64-")
            && if cfg!(windows) {
                t.triple.ends_with("windows-msvc")
            } else {
                t.triple.ends_with("linux-gnu")
            });
    if !native
        || std::env::consts::ARCH != "x86_64"
        || !cfg!(any(windows, all(target_os = "linux", target_env = "gnu")))
    {
        return Err(format!("c-ares provider Unsupported target `{}`; use native Windows x64 MSVC or Linux x64 glibc", t.triple));
    }
    Ok(())
}

fn ar() -> &'static str {
    if cfg!(windows) {
        "llvm-ar"
    } else {
        "ar"
    }
}

fn tool_identity(tool: &str) -> Result<Vec<u8>, String> {
    let out = Command::new(tool)
        .arg("--version")
        .output()
        .map_err(|e| format!("c-ares provider {tool}: {e}"))?;
    if !out.status.success() {
        return Err(format!("c-ares provider {tool} --version failed"));
    }
    Ok([out.stdout, out.stderr].concat())
}

/// Included in both the program key and the fragment object's compilation flags.
pub fn fingerprint(t: &Target, opt: u8, shared: bool) -> Result<String, String> {
    resolve(t, opt, shared).map(|(key, _)| key)
}

fn resolve(t: &Target, opt: u8, shared: bool) -> Result<(String, Option<PathBuf>), String> {
    if let Some((dir, pin)) = crate::native_pack::provider(t, shared, "cares", SUMS, false)? {
        return Ok((pin, Some(dir)));
    }
    validate_target(t)?;
    let root = source_root()?;
    validate_bundle(&root)?;
    let mut material = SUMS.as_bytes().to_vec();
    material.extend_from_slice(include_bytes!("cares_provider.rs"));
    if crate::native_pack::enabled() {
        let name = crate::native_pack::key(t, "cares", opt, shared, &sha(&material));
        if let Some((dir, pin)) = crate::native_pack::lookup(&name)? {
            return Ok((pin, Some(dir)));
        }
    }
    for arg in target_args(t).into_iter().chain([
        t.native_identity().to_string(),
        root.to_string_lossy().into_owned(),
        format!(
            "opt={opt};shared={shared};host={}-{}",
            std::env::consts::OS,
            std::env::consts::ARCH
        ),
    ]) {
        material.extend_from_slice(arg.as_bytes());
        material.push(0);
    }
    for tool in ["clang", ar()] {
        material.extend_from_slice(&tool_identity(tool)?);
        material.push(0);
    }
    for name in [
        "PATH",
        "INCLUDE",
        "LIB",
        "LIBPATH",
        "SDKROOT",
        "VCToolsInstallDir",
        "CL",
        "_CL_",
        "LINK",
        "_LINK_",
    ] {
        material.extend_from_slice(name.as_bytes());
        material.push(0);
        material.extend_from_slice(
            std::env::var_os(name)
                .unwrap_or_default()
                .to_string_lossy()
                .as_bytes(),
        );
        material.push(0);
    }
    Ok((sha(&material), None))
}

fn run(cmd: &mut Command) -> Result<(), String> {
    let out = cmd
        .output()
        .map_err(|e| format!("c-ares provider {cmd:?}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "c-ares provider {cmd:?} failed:\n{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(())
}

fn header_names() -> Vec<&'static str> {
    SUMS.lines()
        .filter_map(|line| {
            let (_, rel) = line.split_once("  ")?;
            rel.strip_prefix("c-ares-1.34.9/include/")
                .filter(|name| name.ends_with(".h"))
        })
        .collect()
}

fn output_record(bundle: &Path) -> Result<String, String> {
    let names = std::iter::once("libcares.a".to_string()).chain(
        header_names()
            .into_iter()
            .map(|name| format!("include/{name}")),
    );
    let mut record = String::new();
    for name in names {
        let bytes = std::fs::read(bundle.join(&name)).map_err(|e| e.to_string())?;
        if bytes.is_empty() {
            return Err("empty c-ares cache output".into());
        }
        record.push_str(&format!("{}  {name}\n", sha(&bytes)));
    }
    Ok(record)
}

fn valid_cache(bundle: &Path) -> bool {
    output_record(bundle).is_ok_and(|record| {
        std::fs::read_to_string(bundle.join("complete")).is_ok_and(|saved| saved == record)
    })
}

/// Compile upstream's complete library source list directly with the existing toolchain.
/// A per-key lock protects publication/repair; vendor inputs are never modified.
pub fn build(dir: &Path, t: &Target, opt: u8, shared: bool) -> Result<Provider, String> {
    let (key, packed) = resolve(t, opt, shared)?;
    if let Some(bundle) = packed {
        return Ok(provider(bundle, key));
    }
    let root = source_root()?;
    let cache = dir.join("cares-provider");
    std::fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
    let cache = canonical(&cache)?;
    let lock_dir = cache.join(format!("lock-{key}"));
    let _lock = crate::TargetLock::acquire(&lock_dir)?;
    let bundle = cache.join(&key);
    if !valid_cache(&bundle) {
        if bundle.exists() {
            let resolved = canonical(&bundle)?;
            if resolved.parent() != Some(cache.as_path()) {
                return Err("c-ares cache entry escaped its cache root".into());
            }
            std::fs::remove_dir_all(&resolved).map_err(|e| e.to_string())?;
        }
        crate::in_build_dir(&cache, |work| {
            let publish = work.join("publish");
            let include = publish.join("include");
            std::fs::create_dir_all(&include).map_err(|e| e.to_string())?;
            let source = root.join(VERSION_DIR);
            for name in header_names() {
                std::fs::copy(source.join("include").join(name), include.join(name))
                    .map_err(|e| e.to_string())?;
            }
            if !cfg!(windows) {
                std::fs::copy(root.join("ares_config-linux.h"), work.join("ares_config.h"))
                    .map_err(|e| e.to_string())?;
            }
            let mut flags = target_args(t);
            flags.extend([
                format!("-O{opt}"),
                "-std=c99".into(),
                "-DCARES_STATICLIB".into(),
                "-DCARES_BUILDING_LIBRARY".into(),
                format!("-I{}", include.display()),
                format!("-I{}", source.join("src/lib").display()),
                format!("-I{}", source.join("src/lib/include").display()),
            ]);
            if cfg!(windows) {
                flags.push("-D_WIN32_WINNT=0x0602".into());
            } else {
                flags.extend([
                    "-DHAVE_CONFIG_H".into(),
                    format!("-I{}", work.display()),
                    "-pthread".into(),
                ]);
                if shared {
                    flags.push("-fPIC".into());
                }
            }
            let mut objects = Vec::new();
            for (i, name) in include_str!("../../../third_party/cares/sources.txt")
                .lines()
                .enumerate()
            {
                let object = work.join(format!("cares-{i}.o"));
                run(Command::new("clang")
                    .args(&flags)
                    .arg("-c")
                    .arg(source.join("src/lib").join(name))
                    .arg("-o")
                    .arg(&object))?;
                objects.push(object);
            }
            run(Command::new(ar())
                .arg("crs")
                .arg(publish.join("libcares.a"))
                .args(&objects))?;
            std::fs::write(publish.join("complete"), output_record(&publish)?)
                .map_err(|e| e.to_string())?;
            std::fs::rename(&publish, &bundle)
                .map_err(|e| format!("cannot publish c-ares provider: {e}"))
        })?;
    }
    let key = if crate::native_pack::recording() {
        let mut material = SUMS.as_bytes().to_vec();
        material.extend_from_slice(include_bytes!("cares_provider.rs"));
        let name = crate::native_pack::key(t, "cares", opt, shared, &sha(&material));
        crate::native_pack::record(&name, &bundle)?
    } else {
        key
    };
    Ok(provider(bundle, key))
}

fn provider(bundle: PathBuf, key: String) -> Provider {
    Provider {
        key,
        compile_args: vec![
            "-DCARES_STATICLIB".into(),
            format!("-I{}", bundle.join("include").display()),
        ],
        archives: vec![bundle.join("libcares.a")],
        libs: if cfg!(windows) {
            vec!["ws2_32".into(), "iphlpapi".into(), "advapi32".into()]
        } else {
            vec!["pthread".into()]
        },
    }
}
