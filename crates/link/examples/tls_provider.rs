//! Build the same provider used by `tn build`, for standalone native bridge tests.
fn main() -> Result<(), String> {
    let dir = std::env::args_os()
        .nth(1)
        .ok_or("usage: tls_provider CACHE_DIR")?;
    let target = link::Target::new(String::new(), String::new(), String::new());
    if let Some(dest) = std::env::args_os().nth(2) {
        let opt = std::env::args()
            .nth(3)
            .unwrap_or_else(|| "0".into())
            .parse::<u8>()
            .map_err(|e| e.to_string())?;
        let pin = link::tls_provider::export(
            std::path::Path::new(&dir),
            &target,
            opt,
            false,
            std::path::Path::new(&dest),
        )?;
        println!("TN_TLS_PREBUILT_SHA256={pin}");
        return Ok(());
    }
    let provider = link::tls_provider::build(std::path::Path::new(&dir), &target, 0, false)?;
    for arg in provider.compile_args {
        println!("compile_arg={arg}");
    }
    for archive in provider.archives {
        println!("archive={}", archive.display());
    }
    for lib in provider.libs {
        println!("lib={lib}");
    }
    Ok(())
}
