//! Executable-only reachability over the backend's own single-line definitions.
//! Keep externally visible user code, thunks, globals and all their references.
//! Only compiler-private symbols and known stdlib MIR definitions are eligible.
use std::collections::{HashMap, HashSet};

fn symbol(s: &str) -> &str {
    let n = s
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'$' | b'-'))
        .count();
    &s[..n]
}

pub(super) fn prune(ir: &mut String, library: &HashSet<&str>) {
    if ir.contains("@\"") || ir.contains("module asm") || ir.contains(" asm ") {
        return;
    }
    let mut defs = Vec::new();
    // A private descriptor can reference a callback that references the
    // descriptor. Only uses outside the cycle make the pair reachable.
    for (at, _) in ir.match_indices("\n@") {
        let start = at + 1;
        let Some((line, _)) = ir[start..].split_once('\n') else {
            return;
        };
        let Some((id, rhs)) = line[1..].split_once(" = ") else {
            continue;
        };
        let generated = id.starts_with("tn_it_")
            || id.starts_with("tn_desc_")
            || (id.starts_with("tn_f") && id.contains("_async_"));
        if generated
            && (rhs.starts_with("internal global ") || rhs.starts_with("private constant "))
        {
            defs.push((id, start..start + line.len() + 1));
        }
    }
    let mut prefix = 0;
    for (start, _) in ir.match_indices("\ndefine ") {
        let start = start + 1;
        let Some((header, _)) = ir[start..].split_once('\n') else {
            return;
        };
        if !header.ends_with('{') || start < prefix {
            return;
        }
        let Some((_, suffix)) = header.split_once('@') else {
            return;
        };
        let name = symbol(suffix);
        if name.is_empty() || !suffix[name.len()..].starts_with('(') {
            return;
        }
        let Some(len) = ir[start..].find("\n}\n") else {
            return;
        };
        prefix = start + len + 3;
        if header.starts_with("define internal ")
            || (name.starts_with("tn_f") && library.contains(name)
                || name.rsplit_once("_async_").is_some_and(|(base, suffix)| {
                    matches!(suffix, "resume" | "destroy") && library.contains(base)
                }))
        {
            defs.push((name, start..prefix));
        }
    }
    defs.sort_unstable_by_key(|(_, range)| range.start);
    let mut indices = HashMap::with_capacity(defs.len());
    let mut ranges = Vec::with_capacity(defs.len());
    let mut end = 0;
    for (name, range) in defs {
        if range.start < end || indices.insert(name, ranges.len()).is_some() {
            return;
        }
        end = range.end;
        ranges.push(range);
    }
    let defs = ranges;
    let mut live = vec![false; defs.len()];
    let mut queue = Vec::new();
    let visit = |text: &str, live: &mut [bool], queue: &mut Vec<usize>| {
        for suffix in text.split('@').skip(1) {
            if let Some(&id) = indices.get(symbol(suffix)) {
                if !live[id] {
                    live[id] = true;
                    queue.push(id);
                }
            }
        }
    };
    let mut cursor = 0;
    for range in &defs {
        visit(&ir[cursor..range.start], &mut live, &mut queue);
        cursor = range.end;
    }
    visit(&ir[cursor..], &mut live, &mut queue);
    while let Some(id) = queue.pop() {
        visit(&ir[defs[id].clone()], &mut live, &mut queue);
    }
    if live.iter().all(|x| *x) {
        return;
    }
    let removed: usize = defs
        .iter()
        .zip(&live)
        .filter(|(_, l)| !**l)
        .map(|(r, _)| r.len())
        .sum();
    let mut out = String::with_capacity(ir.len() - removed);
    cursor = 0;
    for (range, keep) in defs.into_iter().zip(live) {
        if !keep {
            out.push_str(&ir[cursor..range.start]);
            cursor = range.end;
        }
    }
    out.push_str(&ir[cursor..]);
    *ir = out;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_live_async_descriptors_retain_their_callbacks() {
        let mut ir = String::from("; module\n");
        for name in ["tn_f1", "tn_f2"] {
            ir.push_str(&format!("@{name}_async_spec = private constant ptr @{name}_async_resume\ndefine i64 @{name}_async_resume() {{\n  ret i64 0\n}}\n"));
        }
        ir.push_str("define ptr @main() {\n  ret ptr @tn_f1_async_spec\n}\n");
        prune(&mut ir, &HashSet::from(["tn_f1", "tn_f2"]));
        assert!(ir.contains("define i64 @tn_f1_async_resume"));
        assert!(ir.contains("@tn_f1_async_spec ="));
        assert!(!ir.contains("@tn_f2"));
    }

    #[test]
    fn global_addresses_and_calls_root_transitive_helpers_but_not_dead_cycles() {
        let mut ir = String::from("@table = constant ptr @tn_f12\n");
        for (name, callee) in [
            ("tn_f1", "tn_f2"),
            ("tn_f2", "tn_f1"),
            ("tn_f12", "tn_f3"),
            ("tn_f3", "tn_f12"),
            ("main", "tn_f4"),
            ("tn_f4", "tn_f4"),
        ] {
            ir.push_str(&format!(
                "define void @{name}() {{\n  call void @{callee}()\n  ret void\n}}\n"
            ));
        }
        let candidates = HashSet::from(["tn_f1", "tn_f2", "tn_f12", "tn_f3", "tn_f4"]);
        let mut quoted = format!("{ir}@alias = constant ptr @\"tn_f1\"\n");
        let original = quoted.clone();
        prune(&mut quoted, &candidates);
        assert_eq!(quoted, original);
        prune(&mut ir, &candidates);
        assert!(!ir.contains("@tn_f1(") && !ir.contains("@tn_f2("));
        for name in ["tn_f12", "tn_f3", "main", "tn_f4"] {
            assert!(ir.contains(&format!("define void @{name}(")));
        }
    }
}
