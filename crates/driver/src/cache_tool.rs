//! Management of the current package's incremental compiler cache.
use link::cache;

const USAGE: &str = "Usage: tn cache stats | tn cache clean [--dry-run]";

pub(crate) fn run(args: &[String]) -> u8 {
    let (label, clean) = match args {
        [op] if op == "stats" => ("Current", false),
        [op] if op == "clean" => ("Removed", true),
        [op, flag] if op == "clean" && flag == "--dry-run" => ("Would remove", false),
        [flag] if flag == "--help" || flag == "-h" => {
            println!("{USAGE}");
            return 0;
        }
        _ => {
            eprintln!("{USAGE}");
            return 2;
        }
    };
    cache::anchor_to_target(&pkg::target_dir_for(None));
    let dir = cache::cache_dir();
    let result = if clean {
        cache::clean()
    } else {
        cache::stats()
    };
    match result {
        Ok(s) => {
            println!("Incremental cache: {}", dir.display());
            println!("{label}: {} entries, {} files", s.entries, s.files);
            println!("Native objects: {}", s.native_objects);
            println!("Stored: {} bytes", s.stored_bytes);
            println!("Limit: {} bytes", s.limit_bytes);
            println!("Logical: {} bytes", s.logical_bytes);
            println!(
                "Deduplicated: {} bytes",
                s.logical_bytes.saturating_sub(s.unique_bytes)
            );
            println!(
                "Compression savings: {} bytes",
                s.unique_bytes.saturating_sub(s.stored_bytes)
            );
            0
        }
        Err(err) => {
            eprintln!("tn cache: {}: {err}", dir.display());
            1
        }
    }
}
