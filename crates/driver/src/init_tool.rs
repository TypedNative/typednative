//! `tn init` (Phase 44 section 22): write a minimal package into a directory.
//!
//! The command reads no source and writes two files (`package.tn.json` and
//! `src/main.tn`, or `src/lib.tn` with `--lib`); it never overwrites.

use std::fs;
use std::path::{Path, PathBuf};

const USAGE: &str = "\
tn init — create a minimal package (Phase 44)

USAGE:
    tn init [--lib] [--name NAME] [DIR]

Writes `package.tn.json` and `src/main.tn` (`src/lib.tn` with `--lib`) into DIR
(default: the current directory, created if absent). It never overwrites: an
existing manifest or source file fails the command before anything is written.
NAME defaults to the directory name, lowercased.
";

const MAIN_SOURCE: &str = "function main(): void {\n    println(\"Hello, TypedNative\");\n}\n";
const LIB_SOURCE: &str = "export function add(a: i32, b: i32): i32 {\n    return a + b;\n}\n";

struct Request {
    lib: bool,
    name: Option<String>,
    dir: PathBuf,
}

fn parse(args: &[String]) -> Result<Option<Request>, String> {
    let mut lib = false;
    let mut name = None;
    let mut dir = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--lib" => lib = true,
            "--name" => match iter.next() {
                Some(value) => name = Some(value.clone()),
                None => return Err("`--name` needs a value".to_string()),
            },
            flag if flag.starts_with('-') => return Err(format!("unknown option `{flag}`")),
            path => {
                if dir.is_some() {
                    return Err("`tn init` takes at most one directory".to_string());
                }
                dir = Some(PathBuf::from(path));
            }
        }
    }
    Ok(Some(Request {
        lib,
        name,
        dir: dir.unwrap_or_else(|| PathBuf::from(".")),
    }))
}

/// The package name derived from a directory's final component (section 22 item 3).
fn derive_name(dir: &Path) -> String {
    let resolved = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let last = resolved
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    last.chars()
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect()
}

fn init(request: &Request) -> Result<Vec<PathBuf>, String> {
    let name = match &request.name {
        Some(name) => name.clone(),
        None => derive_name(&request.dir),
    };
    if !pkg::manifest::valid_package_name(&name) {
        return Err(format!(
            "`{name}` is not a valid package name (lowercase letters, digits, `-` and `_`, \
             starting with a letter or digit); pass `--name`"
        ));
    }
    let manifest = request.dir.join("package.tn.json");
    let source_name = if request.lib { "lib.tn" } else { "main.tn" };
    let source = request.dir.join("src").join(source_name);
    for existing in [&manifest, &source] {
        if existing.exists() {
            return Err(format!(
                "`{}` already exists; `tn init` does not overwrite",
                existing.display()
            ));
        }
    }
    let src_existed = request.dir.join("src").exists();
    let dir_existed = request.dir.exists();
    let mut created: Vec<PathBuf> = Vec::new();
    let result = (|| -> std::io::Result<()> {
        fs::create_dir_all(request.dir.join("src"))?;
        let json = format!("{{ \"name\": \"{name}\", \"version\": \"0.1.0\" }}\n");
        fs::write(&manifest, json)?;
        created.push(manifest.clone());
        fs::write(&source, if request.lib { LIB_SOURCE } else { MAIN_SOURCE })?;
        created.push(source.clone());
        Ok(())
    })();
    match result {
        Ok(()) => Ok(created),
        Err(error) => {
            for file in &created {
                let _ = fs::remove_file(file);
            }
            if !src_existed {
                let _ = fs::remove_dir(request.dir.join("src"));
            }
            if !dir_existed {
                let _ = fs::remove_dir(&request.dir);
            }
            Err(format!("cannot write the package: {error}"))
        }
    }
}

/// Runs `tn init` and returns the process exit code.
pub fn run(args: &[String]) -> u8 {
    let request = match parse(args) {
        Ok(Some(request)) => request,
        Ok(None) => {
            print!("{USAGE}");
            return 0;
        }
        Err(message) => {
            eprintln!("error: {message}");
            eprint!("{USAGE}");
            return 2;
        }
    };
    match init(&request) {
        Ok(files) => {
            for file in files {
                println!("created {}", file.display());
            }
            0
        }
        Err(message) => {
            eprintln!("error: {message}");
            2
        }
    }
}
