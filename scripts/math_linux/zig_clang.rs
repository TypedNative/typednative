// Local cross-build adapter for the Linux math matrix. TypedNative invokes
// clang by name, including for native toolchain probes.
use std::env;
use std::process::{self, Command};

fn main() {
    let mut args = env::args_os().skip(1).collect::<Vec<_>>();
    // The runtime cache keys on clang --version. Include the cross compiler
    // and its implicit flags so a sanitized object cannot leak into this link.
    if args.len() == 1 && args[0] == "--version" {
        let version = Command::new(env::var_os("TN_VM_ZIG").unwrap())
            .arg("version")
            .output()
            .expect("query Zig version");
        assert!(version.status.success());
        println!(
            "TN Zig {} x86_64-linux-gnu.2.28 -fno-sanitize=undefined",
            String::from_utf8_lossy(&version.stdout).trim()
        );
    }
    let mut command = if let Some(i) = args
        .iter()
        .position(|a| a == "--target=x86_64-unknown-linux-gnu")
    {
        args[i] = "--target=x86_64-linux-gnu.2.28".into();
        let mut cc = Command::new(env::var_os("TN_VM_ZIG").unwrap());
        // As in linux-probe.ps1. Zig 0.15.2's debug sanitizer pulls in a
        // private fma that loses exact cancellation at the f64 maximum.
        cc.args(["cc", "-fno-sanitize=undefined"]);
        if !args.iter().any(|a| a == "-c" || a == "-E" || a == "-S") {
            cc.arg("-Wl,--strip-debug");
        }
        cc
    } else {
        Command::new(env::var_os("TN_VM_HOST_CLANG").unwrap())
    };
    let status = command.args(args).status().expect("launch C toolchain");
    process::exit(status.code().unwrap_or(1));
}
