//! Cargo linker for the pinned Windows-to-glibc distribution build.
use std::env;
use std::process::{self, Command};

fn main() {
    let status = Command::new(env::var_os("TN_GATE_ZIG").expect("set TN_GATE_ZIG"))
        .args(["cc", "-target", "x86_64-linux-gnu.2.28"])
        .args(env::args_os().skip(1))
        .status()
        .expect("launch Zig");
    process::exit(status.code().unwrap_or(1));
}
