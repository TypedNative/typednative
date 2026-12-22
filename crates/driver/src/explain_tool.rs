//! `tn explain <CODE>`: the diagnostic-code reference (Phase 00 rev 5).
//!
//! The command reads no source and emits no diagnostic; it prints the written
//! explanation of a code (or the list of codes that have one). An unknown or
//! malformed code is an invocation error (exit 2).

const USAGE: &str = "\
tn explain - explain a diagnostic code

USAGE:
    tn explain <CODE>
    tn explain --list

CODE is a diagnostic code such as E0301 or W0302. The explanation is the
language reference for the rule the code reports. `--list` prints the codes
that have a written explanation.
";

pub fn run(args: &[String]) -> u8 {
    if args.is_empty() {
        eprintln!("error: `tn explain` needs a diagnostic code");
        eprint!("{USAGE}");
        return 2;
    }
    if args.len() == 1 {
        match args[0].as_str() {
            "-h" | "--help" => {
                print!("{USAGE}");
                return 0;
            }
            "--list" => {
                for entry in diag::explain::EXPLANATIONS {
                    println!("{} {}", entry.code, entry.title);
                }
                return 0;
            }
            _ => {}
        }
    }
    if args.len() != 1 {
        eprintln!("error: `tn explain` takes exactly one diagnostic code");
        eprint!("{USAGE}");
        return 2;
    }
    let code = args[0].trim();
    if code.len() != 5
        || !code.as_bytes()[0].is_ascii_alphabetic()
        || !code[1..].bytes().all(|byte| byte.is_ascii_digit())
    {
        eprintln!("error: `{code}` is not a diagnostic code (expected a letter and four digits)");
        return 2;
    }
    let normalized = code.to_ascii_uppercase();
    let Some(explanation) = diag::explain::explanation(&normalized) else {
        eprintln!("error: no explanation for diagnostic code `{normalized}`");
        eprintln!("  = note: `tn explain --list` shows the codes with a written explanation");
        return 2;
    };
    print!("{}", diag::explain::render_plain(explanation));
    0
}
