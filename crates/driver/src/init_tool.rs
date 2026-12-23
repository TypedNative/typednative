//! `tn init` (Phase 44 section 22): write a minimal package into a directory.
//!
//! Plan every file before creating anything. Keep only the manifest and required sources with --minimal.

use std::fs;
use std::path::{Path, PathBuf};

const USAGE: &str = "\
tn init — create a package with a starter test

USAGE:
    tn init [--lib | --template ID] [--minimal] [--name NAME] [DIR]
    tn init --list-templates

List the built-in starters as tab-separated ID, title and description.
Use --template app (default) or lib, or choose a runnable example.

Writes `package.tn.json` and `src/main.tn` (`src/lib.tn` with `--lib`) into DIR
(default: the current directory, created if absent). It never overwrites: an
existing manifest or source file fails the command before anything is written.
Use --minimal to omit tests, README.md and .gitignore.
NAME defaults to the directory name, lowercased.
";

const MAIN_SOURCE: &str = "function main(): void {\n    println(\"Hello, TypedNative\");\n}\n";
const LIB_SOURCE: &str = "export function add(a: i32, b: i32): i32 {\n    return a + b;\n}\n";

struct Template {
    id: &'static str,
    title: &'static str,
    description: &'static str,
    source: &'static str,
    logic: Option<&'static str>,
    test: &'static str,
}

macro_rules! example {
    ($id:literal, $title:literal, $description:literal) => {
        Template {
            id: $id,
            title: $title,
            description: $description,
            source: include_str!(concat!("../../../manual/projects/", $id, "/src/main.tn")),
            logic: Some(include_str!(concat!(
                "../../../manual/projects/",
                $id,
                "/src/logic.tn"
            ))),
            test: include_str!(concat!(
                "../../../manual/projects/",
                $id,
                "/src/main_test.tn"
            )),
        }
    };
}

const TEMPLATES: &[Template] = &[
    Template {
        id: "app",
        title: "Application",
        description: "Print a greeting from a standalone program.",
        source: MAIN_SOURCE,
        logic: None,
        test: "import core.testing;\n\n@test\nfunction addition(): void {\n    testing.assert_eq(1 + 2, 3);\n}\n",
    },
    Template {
        id: "lib",
        title: "Library",
        description: "Export an addition function and test it.",
        source: LIB_SOURCE,
        logic: None,
        test: "import core.testing;\nimport lib;\n\n@test\nfunction addition(): void {\n    testing.assert_eq(lib.add(1, 2), 3);\n}\n",
    },
    example!("cli", "Command line", "Count arguments supplied to a program."),
    example!("json", "JSON configuration", "Read a port from typed JSON with a fallback."),
    example!("vectors", "Vector motion", "Update a 3D position using velocity and time."),
];

struct Request {
    template: &'static Template,
    minimal: bool,
    name: Option<String>,
    dir: PathBuf,
}

fn parse(args: &[String]) -> Result<Option<Request>, String> {
    let mut selected = None;
    let mut minimal = false;
    let mut name = None;
    let mut dir = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--minimal" => minimal = true,
            "--lib" | "--template" => {
                if selected.is_some() {
                    return Err("choose only one of `--lib` or `--template ID`".into());
                }
                selected = Some(if arg == "--lib" {
                    "lib"
                } else {
                    iter.next().ok_or("`--template` needs an ID")?.as_str()
                });
            }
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
    let id = selected.unwrap_or("app");
    let template = TEMPLATES
        .iter()
        .find(|t| t.id == id)
        .ok_or_else(|| format!("unknown template `{id}`. Run `tn init --list-templates`"))?;
    Ok(Some(Request {
        minimal,
        template,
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
    let source_name = if request.template.id == "lib" {
        "lib.tn"
    } else {
        "main.tn"
    };
    let source = request.dir.join("src").join(source_name);
    // A single-file Test Explorer run resolves imports beside the test.
    // Keep example tests next to their logic and use the default src scan.
    let inline_test = request.template.logic.is_some();
    let tests = if request.minimal || inline_test {
        ""
    } else {
        r#", "tests": { "root_dir": "tests" }"#
    };
    let json = format!("{{ \"name\": \"{name}\", \"version\": \"0.1.0\"{tests} }}\n");
    let mut files = vec![
        (manifest, json),
        (source, request.template.source.to_owned()),
    ];
    if let Some(logic) = request.template.logic {
        files.push((request.dir.join("src/logic.tn"), logic.to_owned()));
    }
    let mut dirs = vec![request.dir.clone(), request.dir.join("src")];
    if !request.minimal {
        let test_dir = if inline_test {
            request.dir.join("src")
        } else {
            let dir = request.dir.join("tests");
            dirs.push(dir.clone());
            dir
        };
        files.push((test_dir.join("main_test.tn"), request.template.test.into()));
        let command = if request.template.id == "lib" {
            "tn check"
        } else {
            "tn run"
        };
        for (path, content) in [
            (
                "README.md",
                format!(
                    "# {name}\n\n{}\n\n```sh\n{command}\ntn test\n```\n",
                    request.template.description
                ),
            ),
            (".gitignore", "/target/\n".into()),
        ] {
            let path = request.dir.join(path);
            if !path
                .try_exists()
                .map_err(|e| format!("cannot inspect `{}`: {e}", path.display()))?
            {
                files.push((path, content));
            }
        }
    }
    for (path, _) in &files {
        if path
            .try_exists()
            .map_err(|e| format!("cannot inspect `{}`: {e}", path.display()))?
        {
            return Err(format!(
                "`{}` already exists; `tn init` does not overwrite",
                path.display()
            ));
        }
    }
    let mut created = Vec::new();
    let mut new_dirs = Vec::new();
    let result = (|| -> std::io::Result<()> {
        use std::io::Write;
        for dir in dirs {
            if !dir.try_exists()? {
                fs::create_dir_all(&dir)?;
                new_dirs.push(dir);
            } else if !dir.is_dir() || (dir != request.dir && dir.is_symlink()) {
                return Err(std::io::Error::other(format!(
                    "expected a local directory: {}",
                    dir.display()
                )));
            }
        }
        for (path, contents) in files {
            let mut file = fs::File::create_new(&path)?;
            created.push(path);
            file.write_all(contents.as_bytes())?;
        }
        Ok(())
    })();
    if let Err(error) = result {
        for path in created.iter().rev() {
            let _ = fs::remove_file(path);
        }
        for dir in new_dirs.iter().rev() {
            let _ = fs::remove_dir(dir);
        }
        return Err(format!("cannot write the package: {error}"));
    }
    Ok(created)
}

/// Runs `tn init` and returns the process exit code.
pub fn run(args: &[String]) -> u8 {
    if args == ["--list-templates"] {
        for t in TEMPLATES {
            println!("{}\t{}\t{}", t.id, t.title, t.description);
        }
        return 0;
    }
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
            let next = if request.template.id == "lib" {
                "tn check"
            } else {
                "tn run"
            };
            println!("Next, in `{}`: {next}", request.dir.display());
            if !request.minimal {
                println!("Run tests with `tn test`");
            }
            0
        }
        Err(message) => {
            eprintln!("error: {message}");
            2
        }
    }
}
