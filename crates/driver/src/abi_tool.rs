//! `tn abi dump` and `tn abi diff` (Phase 53 section 2.17).
//!
//! A manifest comes from a `.tnabi` file, from a `.tn` source (compiled with
//! `check --emit-abi` in a child process, so the tool and the compiler share one
//! code path) or from the descriptor image inside a built library.

use std::fs;
use std::process::Command;

use ty::public_manifest::{
    diff, fingerprint, parse_manifest, ParsedManifest, Verdict, DESCRIPTOR_MAGIC,
    DESCRIPTOR_VERSION,
};

const USAGE: &str = "\
tn abi — inspect and compare Public ABI manifests (Phase 53)

USAGE:
    tn abi dump <library | .tnabi | source.tn>
    tn abi diff <old> <new>

`dump` prints the manifest. `diff` classifies two manifests of the same family
and target: identical (exit 0), major-changed (exit 0), breaking (exit 1); two
manifests that cannot be compared exit 2.
";

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

/// Reads the descriptor image (`TNPD`, section 2.16 item 1) out of a library.
/// A candidate counts only when its sizes are consistent and its fingerprint
/// matches its own text.
fn descriptor_from_binary(bytes: &[u8]) -> Option<ParsedManifest> {
    let magic = DESCRIPTOR_MAGIC.to_le_bytes();
    let mut from = 0;
    while let Some(found) = bytes[from..].windows(4).position(|w| w == magic) {
        let at = from + found;
        from = at + 1;
        let (Some(version), Some(total)) = (u32_at(bytes, at + 4), u32_at(bytes, at + 8)) else {
            continue;
        };
        if version != DESCRIPTOR_VERSION {
            continue;
        }
        let total = total as usize;
        let Some(image) = bytes.get(at..at + total) else {
            continue;
        };
        let (Some(major), Some(fp), Some(fam), Some(tar), Some(txt)) = (
            u64_at(image, 16),
            u64_at(image, 24),
            u32_at(image, 36),
            u32_at(image, 40),
            u32_at(image, 44),
        ) else {
            continue;
        };
        let (fam, tar, txt) = (fam as usize, tar as usize, txt as usize);
        if 48 + fam + tar + txt != total {
            continue;
        }
        let family = std::str::from_utf8(&image[48..48 + fam]).ok()?.to_string();
        let target = std::str::from_utf8(&image[48 + fam..48 + fam + tar])
            .ok()?
            .to_string();
        let text = std::str::from_utf8(&image[48 + fam + tar..])
            .ok()?
            .to_string();
        if fingerprint(&text) != fp {
            continue;
        }
        return Some(ParsedManifest {
            family,
            major,
            target,
            fingerprint: fp,
            text,
        });
    }
    None
}

fn load(path: &str) -> Result<ParsedManifest, String> {
    if path.ends_with(".tn") {
        let exe = std::env::current_exe().map_err(|e| format!("cannot locate `tn`: {e}"))?;
        let output = Command::new(exe)
            .args(["check", "--emit-abi", path])
            .output()
            .map_err(|e| format!("cannot run `tn check`: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "`{path}` does not check:\n{}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        let text = String::from_utf8_lossy(&output.stdout).to_string();
        return parse_manifest(&text)
            .ok_or_else(|| format!("`{path}` declares no public function"));
    }
    let bytes = fs::read(path).map_err(|e| format!("cannot read `{path}`: {e}"))?;
    if path.ends_with(".tnabi") {
        let text = String::from_utf8(bytes).map_err(|_| format!("`{path}` is not text"))?;
        return parse_manifest(&text)
            .ok_or_else(|| format!("`{path}` is not a valid manifest (header or fingerprint)"));
    }
    descriptor_from_binary(&bytes).ok_or_else(|| format!("`{path}` holds no Public ABI descriptor"))
}

fn render(m: &ParsedManifest) -> String {
    format!(
        "abi-manifest 1\ndescriptor {DESCRIPTOR_VERSION}\nfamily {}\nmajor {}\ntarget {}\nfingerprint {:016x}\n---\n{}",
        m.family, m.major, m.target, m.fingerprint, m.text
    )
}

/// Runs `tn abi` and returns the process exit code.
pub fn run(args: &[String]) -> u8 {
    match args.first().map(String::as_str) {
        Some("dump") if args.len() == 2 => match load(&args[1]) {
            Ok(m) => {
                print!("{}", render(&m));
                0
            }
            Err(message) => {
                eprintln!("error: {message}");
                2
            }
        },
        Some("diff") if args.len() == 3 => {
            let (old, new) = match (load(&args[1]), load(&args[2])) {
                (Ok(o), Ok(n)) => (o, n),
                (Err(m), _) | (_, Err(m)) => {
                    eprintln!("error: {m}");
                    return 2;
                }
            };
            match diff(&old, &new) {
                None => {
                    eprintln!(
                        "error: not comparable: family or target differs ({} {} vs {} {})",
                        old.family, old.target, new.family, new.target
                    );
                    2
                }
                Some((verdict, reasons)) => {
                    let word = match verdict {
                        Verdict::Identical => "identical",
                        Verdict::MajorChanged => "major-changed",
                        Verdict::Breaking => "breaking",
                    };
                    println!("{word}");
                    for reason in reasons {
                        println!("{reason}");
                    }
                    u8::from(verdict == Verdict::Breaking)
                }
            }
        }
        Some("--help") | Some("-h") | Some("help") => {
            print!("{USAGE}");
            0
        }
        _ => {
            eprint!("{USAGE}");
            2
        }
    }
}
