//! Stream the editor's API index as UTF-8 CSV to the manual builder.
use analysis::stdlib_api::module;
use resolve::stdlib::{canonical_module, MODULES};
use std::io::{self, Write};

fn main() -> io::Result<()> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    let mut names = MODULES.to_vec();
    names.sort_unstable();
    for name in names {
        let canonical = canonical_module(name);
        writeln!(out, "{name},,module,{canonical},,")?;
        if name != canonical {
            continue;
        }
        for entry in module(name).unwrap().exports.values() {
            let mut write = |parent: &str, item: &analysis::stdlib_api::Entry| {
                writeln!(
                    out,
                    "{name},{parent},{:?},{},\"{}\",\"{}\"",
                    item.kind,
                    item.name,
                    item.signature.replace('"', "\"\""),
                    item.documentation
                        .as_deref()
                        .unwrap_or_default()
                        .replace('"', "\"\"")
                )
            };
            write("", entry)?;
            for member in &entry.members {
                write(&entry.name, member)?;
            }
        }
    }
    out.flush()
}
