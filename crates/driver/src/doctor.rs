//! Probe the host toolchain outside the project. Never run the linked program.
use diag::json_string;
use std::{env, fs, path::PathBuf, process::Command};

const HELP: &str = "tn doctor [--json] [--verbose]\nChecks Clang, native headers and linking. LLDB is optional.\nNo packages are installed. Exit 0 ready, 1 unavailable, 2 invalid usage.";

fn find(name: &str) -> Option<PathBuf> {
    let exe = format!("{name}{}", env::consts::EXE_SUFFIX);
    env::split_paths(&env::var_os("PATH")?)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(&exe))
        .find(|file| file.is_file())
}

fn probe(clang: &std::path::Path) -> Result<(), String> {
    let dir = env::temp_dir().join(format!("tn-doctor-{}", std::process::id()));
    fs::create_dir(&dir).map_err(|e| format!("Cannot create a temporary directory: {e}"))?;
    let result = (|| {
        fs::write(
            dir.join("probe.c"),
            "#include <stdio.h>\nint main(void){return puts(\"tn\")<0;}\n",
        )
        .map_err(|e| e.to_string())?;
        let output = Command::new(clang)
            .current_dir(&dir)
            .args(["probe.c", "-o", "probe.exe"])
            .output()
            .map_err(|e| e.to_string())?;
        if output.status.success() && dir.join("probe.exe").is_file() {
            Ok(())
        } else {
            Err(format!(
                "Native compilation failed ({}): {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            ))
        }
    })();
    fs::remove_dir_all(&dir).map_err(|e| format!("Cannot remove probe directory: {e}"))?;
    result
}

pub fn run(args: &[String]) -> u8 {
    let (mut json, mut verbose) = (false, false);
    for arg in args {
        match arg.as_str() {
            "--json" => json = true,
            "--verbose" => verbose = true,
            "-h" | "--help" => {
                println!("{HELP}");
                return 0;
            }
            _ => {
                eprintln!("Unknown option: {arg}\n{HELP}");
                return 2;
            }
        }
    }
    let version = env!("CARGO_PKG_VERSION");
    let host = format!("{}-{}", env::consts::ARCH, env::consts::OS);
    let clang = find("clang");
    let debugger = find("lldb-dap");
    let result = clang
        .as_deref()
        .ok_or_else(|| "clang not found on PATH".to_owned())
        .and_then(probe);
    let ok = result.is_ok();
    let help = if ok {
        ""
    } else if cfg!(windows) {
        "Install LLVM with Clang, MSVC C++ tools and Windows SDK. Add LLVM/bin to PATH and use an x64 Developer PowerShell."
    } else {
        "Put Clang on PATH and install native development headers and a linker (Ubuntu: sudo apt install clang build-essential)."
    };
    if json {
        let path = |p: Option<PathBuf>| {
            p.map_or_else(|| "null".into(), |p| json_string(&p.to_string_lossy()))
        };
        println!(
            r#"{{"version":"{version}","host":"{host}","ok":{ok},"clang":{},"lldb_dap":{},"error":{},"help":{}}}"#,
            path(clang),
            path(debugger),
            result
                .err()
                .map_or_else(|| "null".into(), |s| json_string(&s)),
            json_string(help)
        );
    } else {
        println!("tn {version} ({host})");
        for (name, tool) in [("Clang", clang), ("lldb-dap (optional)", debugger)] {
            let detail = match tool {
                None => "not found".to_owned(),
                Some(p) if verbose => p.display().to_string(),
                Some(_) => "found".to_owned(),
            };
            println!("{name}: {detail}");
        }
        match result {
            Ok(()) => println!("Native compile and link: OK"),
            Err(error) => println!("{error}\n{help}"),
        }
    }
    u8::from(!ok)
}
