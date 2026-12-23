//! Probe the host toolchain outside the project. Never run the linked program.
use diag::json_string;
use std::{env, fs, path::PathBuf};

const HELP: &str = "tn doctor [--json] [--verbose] [--toolchain clang|zig|llvm-mingw]\nChecks Clang, native headers and linking. LLDB is optional.\nNo packages are installed. Exit 0 ready, 1 unavailable, 2 invalid usage.";

fn probe(native: &link::toolchain::Native) -> Result<(), String> {
    let dir = env::temp_dir().join(format!("tn-doctor-{}", std::process::id()));
    fs::create_dir(&dir).map_err(|e| format!("Cannot create a temporary directory: {e}"))?;
    let result = (|| {
        fs::write(
            dir.join("probe.c"),
            "#include <stdio.h>\nint main(void){return puts(\"tn\")<0;}\n",
        )
        .map_err(|e| e.to_string())?;
        let mut link = native.command();
        if native.link_runtimes(&mut link, 0)? {
            let compile = native
                .command()
                .current_dir(&dir)
                .args(["-c", "probe.c", "-o", "probe.o"])
                .output()
                .map_err(|e| e.to_string())?;
            if !compile.status.success() {
                return Err(format!(
                    "Native compilation failed ({}): {}",
                    compile.status,
                    String::from_utf8_lossy(&compile.stderr).trim()
                ));
            }
            link.arg("probe.o");
        } else {
            link.arg("probe.c");
        }
        let output = link
            .current_dir(&dir)
            .args(["-o", "probe.exe"])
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
    let mut args = args.iter();
    let mut selection = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            name if name == "--toolchain" || name.starts_with("--toolchain=") => {
                let Some(value) = name
                    .strip_prefix("--toolchain=")
                    .or_else(|| args.next().map(String::as_str))
                else {
                    eprintln!("--toolchain requires a value");
                    return 2;
                };
                if selection.replace(value).is_some() {
                    eprintln!("duplicate --toolchain");
                    return 2;
                }
            }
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
    let kind = match link::toolchain::Toolchain::select(selection) {
        Ok(kind) => kind,
        Err(err) => {
            eprintln!("{err}");
            return 2;
        }
    };
    let name = match kind {
        link::toolchain::Toolchain::Clang => "clang",
        link::toolchain::Toolchain::Zig => "zig",
        link::toolchain::Toolchain::Mingw => "llvm-mingw",
    };
    let native = kind
        .target(None)
        .and_then(|target| kind.discover(target.as_deref().unwrap_or_default()));
    let clang = native.as_ref().ok().map(|n| n.path.clone());
    let debugger = link::toolchain::find("lldb-dap");
    let result = native.and_then(|n| probe(&n));
    let ok = result.is_ok();
    let help = if ok {
        ""
    } else if kind != link::toolchain::Toolchain::Clang {
        "Check the selected toolchain on PATH or set TN_ZIG or TN_LLVM_MINGW to its absolute executable path."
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
            r#"{{"version":"{version}","host":"{host}","toolchain":"{name}","ok":{ok},"clang":{},"lldb_dap":{},"error":{},"help":{}}}"#,
            path(clang),
            path(debugger),
            result
                .err()
                .map_or_else(|| "null".into(), |s| json_string(&s)),
            json_string(help)
        );
    } else {
        println!("tn {version} ({host})");
        println!("Toolchain: {name}");
        for (name, tool) in [
            ("Native compiler", clang),
            ("lldb-dap (optional)", debugger),
        ] {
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
