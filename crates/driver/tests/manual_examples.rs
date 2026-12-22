//! Public manual programs are real compiler tests, not unchecked documentation.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use test_support::scratch::Scratch;

fn collect(root: &Path, extension: &str, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if path.file_name().unwrap() != "target" && path.file_name().unwrap() != "__pycache__" {
                collect(&path, extension, out);
            }
        } else if path.extension().is_some_and(|s| s == extension) {
            out.push(path);
        }
    }
}

fn successful(mut command: Command, context: &str) -> Output {
    let out = command.output().unwrap();
    assert!(
        out.status.success(),
        "{context}: {:?}\nstdout: {}\nstderr: {}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

fn normalized(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec())
        .unwrap()
        .replace("\r\n", "\n")
}

#[test]
fn documented_programs_compile_and_match_reviewed_output() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../manual/examples");
    let scratch = Scratch::new("manual_programs");
    let mut sources = Vec::new();
    collect(&root, "tn", &mut sources);
    for path in &sources {
        let destination = scratch.join(path.strip_prefix(&root).unwrap());
        std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
        std::fs::copy(path, destination).unwrap();
    }
    let mut expected = Vec::new();
    collect(&root, "expected", &mut expected);
    expected.sort();
    assert!(
        expected.len() >= 10,
        "manual program inventory unexpectedly shrank"
    );
    for opt in ["-O0", "-O2"] {
        if cfg!(windows) {
            let mut command = Command::new(env!("CARGO_BIN_EXE_tn"));
            command.current_dir(scratch.path()).args([
                "build",
                opt,
                "--shared",
                "calc_lib.tn",
                "-o",
                "calc_lib.dll",
            ]);
            successful(command, "public ABI manual library");
        }
        for (index, oracle) in expected.iter().enumerate() {
            let relative = oracle.strip_prefix(&root).unwrap().with_extension("tn");
            if relative == Path::new("calc_host.tn") && !cfg!(windows) {
                eprintln!(
                    "calc_host is a Windows-first DLL example; other manual programs remain tested"
                );
                continue;
            }
            let original = root.join(&relative);
            assert!(
                original.is_file(),
                "missing source for {}",
                oracle.display()
            );
            let source = std::fs::read_to_string(&original).unwrap();
            let modes = if source.lines().any(|l| l.trim() == "// manual:no-gc") {
                2
            } else {
                1
            };
            for mode in 0..modes {
                let executable = scratch.join(format!(
                    "manual-{index}-{opt}-{mode}{}",
                    std::env::consts::EXE_SUFFIX
                ));
                let mut command = Command::new(env!("CARGO_BIN_EXE_tn"));
                command
                    .current_dir(scratch.path())
                    .args(["build", opt])
                    .arg(scratch.join(&relative))
                    .arg("-o")
                    .arg(&executable);
                if mode == 1 {
                    command.arg("--no-gc");
                }
                successful(
                    command,
                    &format!("build {} {opt} no_gc={}", relative.display(), mode == 1),
                );
                let mut command = Command::new(executable);
                command.current_dir(scratch.path());
                let actual = successful(
                    command,
                    &format!("run {} {opt} no_gc={}", relative.display(), mode == 1),
                );
                assert_eq!(
                    normalized(&actual.stdout),
                    normalized(&std::fs::read(oracle).unwrap()),
                    "{} {opt} no_gc={}",
                    relative.display(),
                    mode == 1
                );
                eprintln!(
                    "manual ok: {} {opt} no_gc={}",
                    relative.display(),
                    mode == 1
                );
            }
        }
    }
}

#[test]
fn complete_markdown_programs_match_their_compiled_source() {
    let manual = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../manual")
        .canonicalize()
        .unwrap();
    let examples = manual.join("examples").canonicalize().unwrap();
    let mut pages = Vec::new();
    collect(&manual, "md", &mut pages);
    let mut checked = 0;
    for page in pages {
        let text = std::fs::read_to_string(&page).unwrap();
        let lines: Vec<_> = text.lines().collect();
        let mut fence: Option<(char, usize)> = None;
        for (at, line) in lines.iter().enumerate() {
            let trimmed = line.trim_start();
            let delimiter = trimmed.chars().next().unwrap_or(' ');
            let width = if matches!(delimiter, '`' | '~') {
                trimmed.chars().take_while(|&c| c == delimiter).count()
            } else {
                0
            };
            if let Some((open, length)) = fence {
                if delimiter == open && width >= length && trimmed[width..].trim().is_empty() {
                    fence = None;
                }
                continue;
            }
            if width >= 3 {
                fence = Some((delimiter, width));
                continue;
            }
            let Some(name) = line
                .trim()
                .strip_prefix("<!-- example: ")
                .and_then(|s| s.strip_suffix(" -->"))
            else {
                continue;
            };
            let source = manual.join(name).canonicalize().unwrap();
            assert!(
                source.starts_with(&examples),
                "example escapes manual/examples: {name}"
            );
            let mut i = at + 1;
            while i < lines.len() && lines[i].trim().is_empty() {
                i += 1;
            }
            assert_eq!(
                lines.get(i),
                Some(&"```tn"),
                "{}: expected a TypedNative fence",
                page.display()
            );
            i += 1;
            let start = i;
            while i < lines.len() && lines[i] != "```" {
                i += 1;
            }
            assert!(i < lines.len(), "unclosed example in {}", page.display());
            let body = lines[start..i].join("\n");
            assert_eq!(
                body,
                std::fs::read_to_string(&source)
                    .unwrap()
                    .replace("\r\n", "\n")
                    .trim_end_matches('\n'),
                "example drift: {} -> {name}",
                page.display()
            );
            checked += 1;
        }
    }
    assert!(
        checked > 0,
        "the tutorial track must contain compiled source markers"
    );
    eprintln!("manual full-program fences checked: {checked}");
}
