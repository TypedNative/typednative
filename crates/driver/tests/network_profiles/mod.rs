//! Shared by the network integration tests. CI sets one optimization level
//! per job. Without a filter, keep the existing short or exhaustive suite.
fn selected() -> Option<&'static str> {
    let opt = std::env::var_os("TN_NET_OPT")?;
    match opt.to_str() {
        Some("-O0") => Some("-O0"),
        Some("-O2") => Some("-O2"),
        _ => panic!("expected TN_NET_OPT=-O0 or -O2, got {opt:?}"),
    }
}

/// Fixtures that already test both levels should run only once per CI job.
#[allow(dead_code)]
pub fn optimizations() -> &'static [&'static str] {
    match selected() {
        Some("-O0") => &["-O0"],
        Some(_) => &["-O2"],
        None => &["-O0", "-O2"],
    }
}

/// Retain each test's default when invoked outside the matrix.
#[allow(dead_code)]
pub fn flags(no_gc: bool, default: &'static str) -> &'static [&'static str] {
    match (selected().unwrap_or(default), no_gc) {
        ("-O0", false) => &["-O0"],
        ("-O0", true) => &["-O0", "--no-gc"],
        ("-O2", false) => &["-O2"],
        ("-O2", true) => &["-O2", "--no-gc"],
        _ => panic!("invalid optimization level"),
    }
}

/// Linking without network imports and spelling variants are smoke tests locally.
#[allow(dead_code)]
pub fn link_modes() -> &'static [bool] {
    match selected() {
        Some(_) => &[false, true],
        None => &[false],
    }
}
