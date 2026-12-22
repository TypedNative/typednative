//! OpenSSL's unmodified Configure/make lifecycle, isolated from program builds.
use super::*;

pub(super) fn copy_source(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(from).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            copy_source(&entry.path(), &to.join(entry.file_name()))?;
        } else {
            std::fs::copy(entry.path(), to.join(entry.file_name())).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn copy_headers(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(from).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let dest = to.join(entry.file_name());
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            copy_headers(&entry.path(), &dest)?;
        } else if entry.path().extension().is_some_and(|ext| ext == "h") {
            std::fs::copy(entry.path(), dest).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn record_files(root: &Path, path: &Path, lines: &mut String) -> Result<(), String> {
    for entry in std::fs::read_dir(path).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            record_files(root, &entry.path(), lines)?;
        } else {
            let rel = entry
                .path()
                .strip_prefix(root)
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            lines.push_str(&format!(
                "{}\t{rel}\n",
                entry.metadata().map_err(|e| e.to_string())?.len()
            ));
        }
    }
    Ok(())
}

fn valid_bundle(bundle: &Path, names: &[&str]) -> bool {
    let Ok(record) = std::fs::read_to_string(bundle.join("complete")) else {
        return false;
    };
    if !bundle.join("include/openssl/configuration.h").is_file()
        || names.iter().any(|name| !bundle.join(name).is_file())
    {
        return false;
    }
    !record.is_empty()
        && record.lines().all(|line| {
            let Some((len, rel)) = line.split_once('\t') else {
                return false;
            };
            let Ok(len) = len.parse::<u64>() else {
                return false;
            };
            let path = Path::new(rel);
            if !path
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_)))
            {
                return false;
            }
            std::fs::metadata(bundle.join(path)).is_ok_and(|m| m.is_file() && m.len() == len)
        })
}

/// Build once per full source/configuration/toolchain key, with generated headers.
/// `dir` is a persistent cache root. No source, Configure file or generated header
/// is written into the vendor tree. Build/run never accesses the network.
pub fn build(dir: &Path, target: &Target, opt: u8, shared: bool) -> Result<Provider, String> {
    build_prepared(dir, target, opt, shared, &prepare(target, opt, shared)?)
}

pub(crate) fn build_prepared(
    dir: &Path,
    target: &Target,
    opt: u8,
    shared: bool,
    plan: &Plan,
) -> Result<Provider, String> {
    if !plan
        .config
        .ends_with(&format!("\n{}", configuration(target, opt, shared)))
    {
        return Err("TLS build plan configuration mismatch".into());
    }
    let assembly = plan.assembly;
    let key = &plan.key;
    let root = &plan.root;
    let source = root.join("openssl-3.5.9");
    let cache = dir.join("tls-provider");
    std::fs::create_dir_all(&cache).map_err(|e| format!("TLS provider cache: {e}"))?;
    let cache = canonical_root(&cache).map_err(|e| e.to_string())?;
    let bundle = plan.prebuilt.clone().unwrap_or_else(|| cache.join(key));
    let names = if windows(target) {
        ["libssl.lib", "libcrypto.lib"]
    } else {
        ["libssl.a", "libcrypto.a"]
    };
    if plan.prebuilt.is_some() {
        if !valid_bundle(&bundle, &names) {
            return Err("incomplete TLS prebuilt provider".into());
        }
    } else if let Some(_guard) =
        crate::tls_build_guard(&cache, key, || valid_bundle(&bundle, &names))?
    {
        // All deletion is restricted to this hash-named cache entry.
        if bundle.exists() {
            let resolved = canonical_root(&bundle).map_err(|e| e.to_string())?;
            if resolved.parent() != Some(cache.as_path()) {
                return Err("TLS cache entry escaped its cache root".into());
            }
            std::fs::remove_dir_all(&resolved).map_err(|e| format!("damaged TLS cache: {e}"))?;
        }
        crate::in_build_dir(&cache, |build| {
            let work = build.join("work");
            let publish = build.join("publish");
            std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
            std::fs::create_dir_all(&publish).map_err(|e| e.to_string())?;
            // Configure relativizes source paths. A distant Windows cache can
            // exceed Win32 path limits even when both absolute paths are short.
            let local_source = build.join("src");
            copy_source(&source, &local_source)?;
            let perl = tool("PERL", "perl");
            let make = make_tool()?;
            let cc = tool("CC", if windows(target) { "clang-cl" } else { "clang" });
            let ar = tool("AR", if windows(target) { "llvm-lib" } else { "ar" });
            let mut configure = Command::new(&perl);
            configure
                .current_dir(&work)
                .arg(local_source.join("Configure"))
                .arg(if windows(target) {
                    "VC-WIN64A"
                } else {
                    "linux-x86_64"
                })
                .args(configure_options(assembly))
                .arg(format!("CC={}", cc.display()))
                .arg(format!("AR={}", ar.display()));
            let mut flags = target_args(target);
            flags.push(format!("-O{opt}"));
            if windows(target) {
                flags = flags
                    .into_iter()
                    .map(|arg| format!("/clang:{arg}"))
                    .collect();
            } else if shared {
                flags.push("-fPIC".into());
            }
            configure.args(flags).env_remove("OPENSSL_LOCAL_CONFIG_DIR");
            run(configure)?;
            let mut compile = Command::new(&make);
            compile.current_dir(&work);
            if windows(target) {
                compile.arg("/NOLOGO");
            } else {
                compile.args(["-j8"]);
            }
            compile.arg("build_libs");
            if let Some(parent) = make.parent().filter(|p| !p.as_os_str().is_empty()) {
                let mut paths = vec![parent.to_path_buf()];
                paths.extend(std::env::split_paths(
                    &std::env::var_os("PATH").unwrap_or_default(),
                ));
                compile.env(
                    "PATH",
                    std::env::join_paths(paths).map_err(|e| e.to_string())?,
                );
            }
            run(compile)?;
            if bundle_assembly(&work)? != assembly {
                return Err("OpenSSL built with an unexpected assembly profile".into());
            }
            copy_headers(&local_source.join("include"), &publish.join("include"))?;
            copy_headers(&work.join("include"), &publish.join("include"))?;
            for name in &names {
                std::fs::copy(work.join(name), publish.join(name))
                    .map_err(|e| format!("TLS provider {name}: {e}"))?;
            }
            let mut record = String::new();
            record_files(&publish, &publish, &mut record)?;
            std::fs::write(publish.join("complete"), record).map_err(|e| e.to_string())?;
            match std::fs::rename(&publish, &bundle) {
                Ok(()) => Ok(()),
                Err(_) if valid_bundle(&bundle, &names) => Ok(()),
                Err(e) => Err(format!("cannot publish TLS provider: {e}")),
            }
        })?;
    }
    Ok(Provider {
        compile_args: vec![format!("-I{}", bundle.join("include").display())],
        archives: names.iter().map(|name| bundle.join(name)).collect(),
        libs: if windows(target) {
            ["ws2_32", "crypt32", "advapi32", "user32", "bcrypt"]
                .map(String::from)
                .to_vec()
        } else {
            vec!["pthread".into(), "dl".into()]
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incomplete_or_truncated_archive_and_generated_header_are_not_cache_hits() {
        let scratch = test_support::scratch::Scratch::new("tls-cache-bundle");
        let root = scratch.path();
        let names = ["libssl.a", "libcrypto.a"];
        std::fs::create_dir_all(root.join("include/openssl")).unwrap();
        for name in ["libssl.a", "libcrypto.a", "include/openssl/configuration.h"] {
            std::fs::write(root.join(name), b"complete input").unwrap();
        }
        assert!(!valid_bundle(root, &names));
        let mut record = String::new();
        record_files(root, root, &mut record).unwrap();
        std::fs::write(root.join("complete"), &record).unwrap();
        assert!(valid_bundle(root, &names));
        std::fs::write(root.join("libssl.a"), b"cut").unwrap();
        assert!(!valid_bundle(root, &names));
        std::fs::write(root.join("libssl.a"), b"complete input").unwrap();
        std::fs::write(root.join("include/openssl/configuration.h"), b"cut").unwrap();
        assert!(!valid_bundle(root, &names));
    }
}
