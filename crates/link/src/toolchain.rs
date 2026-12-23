//! Native driver policy shared by build, run and doctor.
use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Toolchain {
    #[default]
    Clang,
    Zig,
    Mingw,
}

fn bundled_root(kind: Toolchain) -> Option<PathBuf> {
    let name = match kind {
        Toolchain::Mingw if cfg!(windows) => "windows-gnu",
        Toolchain::Zig if cfg!(all(target_os = "linux", target_env = "gnu")) => "linux-gnu",
        _ => return None,
    };
    let exe = env::current_exe().ok()?;
    let root = exe.parent()?.join("native").join(name);
    root.exists().then_some(root)
}

impl Toolchain {
    pub fn select(option: Option<&str>) -> Result<Self, String> {
        let setting = env::var("TN_TOOLCHAIN").ok();
        if option.is_none() && setting.is_none() {
            let kind = if cfg!(windows) {
                Self::Mingw
            } else {
                Self::Zig
            };
            if let Some(root) = bundled_root(kind) {
                // The I10 marker opts in. Preserve the I4 companion and
                // source checkout defaults unless explicitly selected.
                if root.join("default").is_file() {
                    return Ok(kind);
                }
            }
        }
        match option.or(setting.as_deref()).unwrap_or("clang") {
            "clang" => Ok(Self::Clang),
            "zig" => Ok(Self::Zig),
            "llvm-mingw" => Ok(Self::Mingw),
            other => Err(format!(
                "unknown toolchain '{other}', expected clang, zig or llvm-mingw"
            )),
        }
    }

    pub fn target(self, explicit: Option<&str>) -> Result<Option<String>, String> {
        if self == Self::Clang {
            return Ok(explicit.map(str::to_owned));
        }
        if explicit.is_none()
            && !cfg!(all(
                target_arch = "x86_64",
                any(windows, target_os = "linux")
            ))
        {
            return Err("experimental toolchains require Windows or Linux x86_64".into());
        }
        let host = if cfg!(windows) {
            "x86_64-w64-windows-gnu"
        } else if cfg!(target_env = "musl") {
            "x86_64-unknown-linux-musl"
        } else {
            "x86_64-unknown-linux-gnu"
        };
        let triple = explicit.unwrap_or(host);
        match triple {
            "x86_64-w64-windows-gnu" | "x86_64-unknown-windows-gnu" | "x86_64-pc-windows-gnu" => {}
            "x86_64-unknown-linux-gnu" | "x86_64-pc-linux-gnu"
            | "x86_64-unknown-linux-musl" | "x86_64-pc-linux-musl"
                if self == Self::Zig => {}
            _ => return Err(format!("{self:?} does not support target '{triple}' in this SDK. Use --toolchain clang or select a supported target.")),
        }
        Ok(Some(triple.to_owned()))
    }

    /// Only the standalone Windows SDK pins a sibling LLD. Never guess a
    /// linker from PATH or from the directory of a user-supplied compiler.
    pub fn bundled_linker(self) -> Option<PathBuf> {
        if self != Self::Mingw || env::var_os("TN_LLVM_MINGW").is_some() {
            return None;
        }
        let root = bundled_root(self)?;
        (root.join("default").is_file() && root.join("manifest.json").is_file())
            .then(|| root.join("bin/ld.lld.exe"))
    }

    pub fn discover(self, triple: &str) -> Result<Native, String> {
        let (name, setting) = match self {
            Self::Clang => ("clang", None),
            Self::Zig => ("zig", Some("TN_ZIG")),
            Self::Mingw => ("x86_64-w64-mingw32-clang", Some("TN_LLVM_MINGW")),
        };
        let mut bundle_id = String::new();
        let mut zig_rt = None;
        let path = if let Some((key, value)) =
            setting.and_then(|key| env::var_os(key).map(|value| (key, value)))
        {
            let path = PathBuf::from(value);
            if !path.is_absolute() || !path.is_file() {
                return Err(format!(
                    "{key} must point to an absolute {name} executable. Run tn doctor"
                ));
            }
            path
        } else {
            if let Some(root) = bundled_root(self) {
                // The compiler version alone does not identify the packaged
                // headers, CRT and linker. Include the inventory in cache keys.
                let manifest = std::fs::read(root.join("manifest.json")).map_err(|e| {
                    format!(
                        "incomplete {self:?} bundle at {}: {e}. Run tn doctor",
                        root.display()
                    )
                })?;
                bundle_id = span::hash::file_hash(&manifest);
                if self == Self::Mingw {
                    root.join("bin/clang-23.exe")
                } else {
                    if triple.ends_with("-linux-gnu") && root.join("tn-rt").is_dir() {
                        zig_rt = Some(root.clone());
                    }
                    root.join("zig")
                }
            } else {
                find(name).ok_or_else(|| format!("{name} not found on PATH. Run tn doctor"))?
            }
        };
        // Cross-recording uses the target SDK's inventory, not the host
        // installation path. Never accept this override in a user build.
        if self == Self::Zig && triple.ends_with("-linux-gnu") && super::native_pack::recording() {
            if let Some(path) = env::var_os("TN_NATIVE_RECORD_ZIG_MANIFEST") {
                let manifest = std::fs::read(path).map_err(|e| format!("Zig SDK manifest: {e}"))?;
                bundle_id = span::hash::file_hash(&manifest);
            }
        }
        let mut args = Vec::new();
        if self == Self::Zig {
            args.extend([
                "cc",
                "-target",
                if triple.contains("windows") {
                    "x86_64-windows-gnu"
                } else if triple.ends_with("-musl") {
                    "x86_64-linux-musl"
                } else {
                    "x86_64-linux-gnu.2.28"
                },
            ]);
            if triple.ends_with("-musl") {
                args.push("-dynamic");
            }
        }
        if self != Self::Clang && triple.contains("windows") {
            args.extend(["-D_WIN32_WINNT=0x0A00", "-DNTDDI_VERSION=0x0A00000C"]);
        }
        let mut native = Native {
            path,
            args,
            kind: self,
            identity: String::new(),
            portable: String::new(),
            zig_rt,
        };
        let version = native
            .command()
            .arg("--version")
            .output()
            .map_err(|err| format!("cannot run {name}: {err}. Run tn doctor"))?;
        if !version.status.success() || version.stdout.is_empty() {
            return Err(format!(
                "{name} --version failed: {}. Run tn doctor",
                String::from_utf8_lossy(&version.stderr)
            ));
        }
        // The prefixed MinGW wrapper chooses the ABI. A generic host clang
        // supplied via TN_LLVM_MINGW must never silently produce MSVC objects.
        if self == Self::Mingw
            && !String::from_utf8_lossy(&version.stdout)
                .lines()
                .any(|line| {
                    line.starts_with("Target: x86_64-") && line.trim_end().ends_with("-windows-gnu")
                })
        {
            return Err(format!("{} is not an x86_64 Windows GNU driver. Check TN_LLVM_MINGW and run tn doctor --toolchain llvm-mingw", native.path.display()));
        }
        native.portable = portable_version(
            &native.path,
            &String::from_utf8_lossy(&version.stdout),
            &bundle_id,
        );
        let meta = native.path.metadata().map_err(|e| e.to_string())?;
        let material = format!(
            "native-v1 {native:?} {triple} {} {:?} {:?}",
            meta.len(),
            meta.modified(),
            version.stdout
        );
        native.identity = span::hash::file_hash(material.as_bytes()) + &bundle_id;
        Ok(native)
    }
}

// Only the SDK's own config moves with the executable. Keep external
// config paths and the complete manifest digest in the native pack key.
fn portable_version(driver: &Path, version: &str, bundle: &str) -> String {
    if bundle.is_empty() || !driver.ends_with("clang-23.exe") {
        return format!("{version}\n{bundle}");
    }
    let mut portable = String::new();
    for line in version.lines() {
        if let Some(config) = line.strip_prefix("Configuration file: ") {
            let path = Path::new(config);
            if path.parent() == driver.parent() {
                if let Some(name @ ("x86_64-w64-windows-gnu.cfg" | "mingw32-common.cfg")) =
                    path.file_name().and_then(|s| s.to_str())
                {
                    portable.push_str(&format!("Configuration file: {name}\n"));
                    continue;
                }
            }
        }
        portable.push_str(line);
        portable.push('\n');
    }
    format!("{portable}\n{bundle}")
}

pub fn find(name: &str) -> Option<PathBuf> {
    let exe = format!("{name}{}", env::consts::EXE_SUFFIX);
    env::split_paths(&env::var_os("PATH")?)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(&exe))
        .find(|file| file.is_file())
}

#[derive(Clone, Debug)]
pub struct Native {
    pub path: PathBuf,
    pub(crate) args: Vec<&'static str>,
    pub(crate) kind: Toolchain,
    pub(crate) identity: String,
    pub(crate) portable: String,
    pub(crate) zig_rt: Option<PathBuf>,
}

impl Native {
    /// Only for linking objects and already lowered LLVM IR. C compilation
    /// must retain Zig's normal instrumentation, including debug UBSan.
    pub fn link_runtimes(&self, cmd: &mut Command, opt: u8) -> Result<bool, String> {
        let Some(root) = &self.zig_rt else {
            return Ok(false);
        };
        let compiler = if opt == 0 {
            "debug-libcompiler_rt.a"
        } else {
            "release-libcompiler_rt.a"
        };
        // Ask Zig to skip synthesizing the runtimes we supply below.
        cmd.args(["-rtlib=none", "-fno-sanitize=undefined"]);
        if opt == 0 {
            cmd.arg(super::native_pack::zig_runtime(
                root,
                "debug-libubsan_rt.a",
            )?);
        }
        cmd.arg(super::native_pack::zig_runtime(root, compiler)?);
        Ok(true)
    }

    pub fn command(&self) -> Command {
        let mut cmd = Command::new(&self.path);
        cmd.args(&self.args);
        cmd
    }
}

impl super::Target {
    pub fn native_identity(&self) -> &str {
        self.native
            .as_ref()
            .map_or_else(|| super::clang_identity(), |n| n.identity.as_str())
    }

    pub(crate) fn label(&self) -> String {
        match &self.native {
            Some(n) if n.kind != Toolchain::Clang => format!("{:?} ({})", n.kind, n.path.display()),
            _ => "clang".to_string(),
        }
    }

    pub(crate) fn compiler(&self) -> Command {
        self.native
            .as_ref()
            .map_or_else(|| Command::new("clang"), Native::command)
    }
}

#[cfg(test)]
mod tests {
    use super::Toolchain;

    #[test]
    fn relocation_only_normalizes_bundled_mingw_configs() {
        let key = |root: &str, config: &str, pin: &str| {
            super::portable_version(
                &std::path::Path::new(root).join("clang-23.exe"),
                &format!("Configuration file: {config}/x86_64-w64-windows-gnu.cfg"),
                pin,
            )
        };
        assert_eq!(key("a", "a", "pin"), key("b", "b", "pin"));
        assert_ne!(key("a", "a", "pin"), key("b", "b", "changed"));
        assert_ne!(key("a", "custom", "pin"), key("b", "b", "pin"));
        assert_ne!(key("a", "a", ""), key("b", "b", ""));
    }

    #[test]
    fn linux_abis_are_explicit_and_zig_only_for_experimental_drivers() {
        for triple in [
            "x86_64-unknown-linux-gnu",
            "x86_64-pc-linux-gnu",
            "x86_64-unknown-linux-musl",
            "x86_64-pc-linux-musl",
        ] {
            let target = Some(triple);
            assert_eq!(Toolchain::Zig.target(target).unwrap().as_deref(), target);
            assert_eq!(Toolchain::Clang.target(target).unwrap().as_deref(), target);
            assert!(Toolchain::Mingw.target(target).is_err());
        }
        for triple in [
            "aarch64-unknown-linux-musl",
            "x86_64-unknown-linux-musleabi",
        ] {
            assert!(Toolchain::Zig.target(Some(triple)).is_err());
        }
    }
}
