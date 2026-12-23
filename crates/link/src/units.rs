//! Native units for large unoptimized executables. Only partition the
//! backend's marked definitions. The original IR remains the fallback.
use super::{cache, target_args, Target};
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    fmt::Write,
    path::{Path, PathBuf},
};

fn references(text: &str) -> impl Iterator<Item = u32> + '_ {
    text.split('!').skip(1).filter_map(|s| {
        let n = s.bytes().take_while(u8::is_ascii_digit).count();
        s[..n].parse().ok()
    })
}

// Keep the full transitive closure, including named metadata and cycles.
// Removed monomorphizations otherwise perturb the object of every unit.
fn metadata(text: &mut String, nodes: &BTreeMap<u32, &str>) {
    // Number in reference order, not allocation order. A type already
    // interned by another unit can otherwise change the order of nodes.
    let mut todo: VecDeque<_> = references(text).collect();
    let mut ids = HashMap::new();
    while let Some(id) = todo.pop_front() {
        let Some(line) = nodes.get(&id) else { continue };
        let ordinal = ids.len() + 1;
        if let std::collections::hash_map::Entry::Vacant(slot) = ids.entry(id) {
            slot.insert(ordinal);
            text.push_str(line);
            todo.extend(references(line));
        }
    }
    reindex(text, &ids);
}

// Make module-local metadata numbering independent of metadata emitted
// for other modules. Preserve quoted names, strings and comments verbatim.
fn reindex(text: &mut String, ids: &HashMap<u32, usize>) {
    let mut out = String::with_capacity(text.len());
    let mut start = 0;
    let mut quoted = false;
    let mut comment = false;
    for (pos, c) in text.bytes().enumerate() {
        match c {
            b'\n' => comment = false,
            b';' if !quoted => comment = true,
            b'"' if !comment => quoted = !quoted,
            b'!' if !comment && !quoted => {
                let rest = &text[pos + 1..];
                let n = rest.bytes().take_while(u8::is_ascii_digit).count();
                if n == 0 {
                    continue;
                }
                let Ok(id) = rest[..n].parse::<u32>() else {
                    return;
                };
                let Some(new) = ids.get(&id) else {
                    return;
                };
                out.push_str(&text[start..=pos]);
                write!(out, "{new}").unwrap();
                start = pos + 1 + n;
            }
            _ => {}
        }
    }
    out.push_str(&text[start..]);
    *text = out;
}

// Generated LLVM uses both raw identifiers and quoted readable names.
// Include address-taken functions and global initializers, not just calls.
fn symbols(text: &str) -> impl Iterator<Item = &str> {
    text.match_indices('@').filter_map(move |(i, _)| {
        let tail = &text[i + 1..];
        let n = if let Some(quoted) = tail.strip_prefix('"') {
            quoted.find('"')? + 2
        } else {
            tail.bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'$' | b'-'))
                .count()
        };
        (n > 0).then(|| &text[i..i + 1 + n])
    })
}

#[derive(Clone, Copy)]
struct Definition<'a> {
    name: &'a str,
    line: &'a str,
    body: &'a str,
    sig: &'a str,
}

fn declare_imports(text: &mut String, defs: &[Definition<'_>]) {
    let used: HashSet<_> = symbols(text).collect();
    let mut imports = String::new();
    for d in defs {
        if used.contains(d.name) {
            writeln!(imports, "declare {}", d.sig).unwrap();
        }
    }
    text.push_str(&imports);
}

// Large application-only libraries can grow by a few definitions when an
// edit makes another API reachable. Keep small disconnected components
// with the sole application unit. Edges in either direction must stay in
// the same component. Shared and pinned definitions retain their owners.
fn app_components(
    library: &[Definition<'_>],
    edges: &[Vec<usize>],
    shared: &HashSet<usize>,
) -> HashSet<usize> {
    let size = |i: usize| library[i].body.len() + library[i].line.len();
    let total: usize = (0..library.len())
        .filter(|i| !shared.contains(i))
        .map(size)
        .sum();
    if total < 1024 * 1024 {
        return HashSet::new();
    }
    let mut neighbors = vec![Vec::new(); library.len()];
    for (i, targets) in edges.iter().enumerate() {
        if shared.contains(&i) {
            continue;
        }
        for &j in targets {
            if !shared.contains(&j) {
                neighbors[i].push(j);
                neighbors[j].push(i);
            }
        }
    }
    let mut visited = vec![false; library.len()];
    let mut app = HashSet::new();
    let mut moved = 0;
    for start in 0..library.len() {
        if shared.contains(&start) || visited[start] {
            continue;
        }
        let mut work = vec![start];
        let mut component = Vec::new();
        let mut bytes = 0;
        while let Some(i) = work.pop() {
            if std::mem::replace(&mut visited[i], true) {
                continue;
            }
            bytes += size(i);
            component.push(i);
            work.extend(neighbors[i].iter().copied());
        }
        if bytes <= 128 * 1024 {
            moved += bytes;
            app.extend(component);
        }
    }
    // Bound extra work for ordinary edits in highly fragmented libraries.
    if moved > 512 * 1024 {
        app.clear();
    }
    app
}

fn split(ir: &str) -> Option<Vec<String>> {
    let mut modules = HashMap::new();
    for (i, marker) in ir.match_indices("\n; tn-unit ") {
        let rest = &ir[i + marker.len()..];
        let (id, name) = rest.split_once('\n')?.0.split_once(' ')?;
        modules.insert(name, id);
    }
    if modules.is_empty() {
        return None;
    }
    let mut support = String::with_capacity(ir.len());
    let mut users = BTreeMap::<&str, String>::new();
    let mut common = String::new();
    let mut library = Vec::new();
    let mut declarations = Vec::new();
    let mut intrinsics = Vec::new();
    let mut internals = HashSet::new();
    let mut nodes = BTreeMap::new();
    let mut rest = ir;
    while !rest.is_empty() {
        let n = rest.find('\n')? + 1;
        let line = &rest[..n];
        rest = &rest[n..];
        if line.starts_with("; tn-unit ") || line.trim().is_empty() {
            continue;
        }
        if let Some(header) = line.strip_prefix("define ") {
            let name = line.get(line.find('@')?..line.find('(')?)?;
            let end = rest.find("\n}\n")? + 3;
            let body = &rest[..end];
            rest = &rest[end..];
            if name == "@tn_bounds_check" && header.starts_with("internal ") {
                common.push_str(line);
                common.push_str(body);
                support.push_str(line);
                support.push_str(body);
                continue;
            }
            let sig = header
                .trim_end()
                .strip_suffix('{')?
                .split(" !dbg ")
                .next()?
                .trim_end();
            if let Some(id) = modules
                .get(name)
                .filter(|_| header.starts_with("dso_local "))
            {
                let d = Definition {
                    name,
                    line,
                    body,
                    sig,
                };
                if *id == "lib" {
                    library.push(d);
                } else {
                    let user = users.entry(id).or_default();
                    user.push_str(line);
                    user.push_str(body);
                    declarations.push((*id, d));
                }
            } else {
                support.push_str(line);
                support.push_str(body);
                if header.starts_with("internal ") {
                    internals.insert(name);
                } else {
                    writeln!(common, "declare {sig}").ok()?;
                }
            }
        } else if line.starts_with("declare ") && line.contains(" @llvm.") {
            // Arithmetic edits can introduce a new checked operation. Keep
            // intrinsic declarations local to units that reference them.
            let sig = line.strip_prefix("declare ")?.trim_end();
            let name = sig[sig.find('@')?..].split_once('(')?.0;
            if !name.starts_with("@llvm.") {
                return None;
            }
            intrinsics.push(Definition {
                name,
                line,
                body: "",
                sig,
            });
        } else if line.starts_with('@') {
            let (name, rhs) = line.split_once(" = ")?;
            if rhs.starts_with("private unnamed_addr constant ") || rhs.starts_with("external ") {
                support.push_str(line);
                common.push_str(line);
            } else {
                let rhs = rhs
                    .strip_prefix("internal ")
                    .or_else(|| rhs.strip_prefix("private "))?;
                if !name.starts_with("@tn_") {
                    return None;
                }
                let (kind, value) = rhs.split_once(' ')?;
                if !matches!(kind, "constant" | "global") {
                    return None;
                }
                let close = match value.as_bytes().first()? {
                    b'{' => '}',
                    b'[' => ']',
                    _ => return None,
                };
                let ty = &value[..=value.find(close)?];
                write!(support, "{name} = hidden {rhs}").ok()?;
                writeln!(common, "{name} = external hidden {kind} {ty}").ok()?;
            }
        } else if let Some(id) = line
            .strip_prefix('!')
            .and_then(|s| s.split_once(" = "))
            .and_then(|(id, _)| id.parse::<u32>().ok())
        {
            nodes.insert(id, line);
        } else {
            if !line.starts_with([';', '%', '!'])
                && !["target ", "source_filename ", "declare ", "attributes "]
                    .iter()
                    .any(|p| line.starts_with(p))
            {
                return None;
            }
            support.push_str(line);
            common.push_str(line);
        }
    }
    if users.is_empty() || users.len() > 16 {
        return None;
    }
    // The support object owns private helpers. A definition referring to
    // one cannot cross the object boundary. Discover the transitive set
    // needed by support (including these pinned bodies) with a worklist.
    let index: HashMap<_, _> = library
        .iter()
        .enumerate()
        .map(|(i, d)| (d.name, i))
        .collect();
    let mut edges = vec![Vec::new(); library.len()];
    let mut pinned = HashSet::new();
    for (i, d) in library.iter().enumerate() {
        for name in symbols(d.body) {
            if internals.contains(name) {
                pinned.insert(i);
            }
            if let Some(&callee) = index.get(name) {
                edges[i].push(callee);
            }
        }
    }
    let mut todo: Vec<_> = symbols(&support)
        .filter_map(|s| index.get(s).copied())
        .collect();
    todo.extend(pinned.iter().copied());
    let mut shared = HashSet::new();
    while let Some(i) = todo.pop() {
        if shared.insert(i) {
            todo.extend(edges[i].iter().copied());
        }
    }
    let app = if users.len() == 1 {
        app_components(&library, &edges, &shared)
    } else {
        HashSet::new()
    };
    let mut groups = [String::new(), String::new()];
    let mut imports: [Vec<Definition>; 2] = Default::default();
    let mut external = Vec::new();
    for (i, d) in library.into_iter().enumerate() {
        if pinned.contains(&i) {
            support.push_str(d.line);
            support.push_str(d.body);
            writeln!(common, "declare {}", d.sig).ok()?;
            continue;
        }
        if app.contains(&i) {
            let user = users.values_mut().next()?;
            user.push_str(d.line);
            user.push_str(d.body);
            continue;
        }
        let group = usize::from(!shared.contains(&i));
        groups[group].push_str(d.line);
        groups[group].push_str(d.body);
        imports[1 - group].push(d);
    }
    for (_, d) in &declarations {
        external.push(*d);
    }
    external.extend(imports.iter().flatten().copied());

    external.extend(intrinsics.iter().copied());
    declare_imports(&mut support, &external);
    metadata(&mut support, &nodes);
    let mut result = vec![support];
    for (body, mut deps) in groups.into_iter().zip(imports) {
        if body.is_empty() {
            continue;
        }
        let mut text = common.clone();
        text.push_str(&body);
        deps.extend(declarations.iter().map(|(_, d)| *d));
        deps.extend(intrinsics.iter().copied());
        declare_imports(&mut text, &deps);
        metadata(&mut text, &nodes);
        result.push(text);
    }
    for (id, user) in users {
        // The application needs only referenced library declarations and
        // constants. Keep initializers with symbol references intact, along
        // with their dependencies, even when the reference is indirect.
        let mut text = String::with_capacity(common.len() + user.len());
        let mut leaves = Vec::new();
        for line in common.split_inclusive('\n') {
            if let Some((name, rhs)) = line.split_once(" = private unnamed_addr constant ") {
                if name.starts_with('@') && !rhs.contains('@') {
                    leaves.push((name, line));
                    continue;
                }
            }
            text.push_str(line);
        }
        for (owner, d) in &declarations {
            if *owner != id {
                writeln!(text, "declare {}", d.sig).ok()?;
            }
        }
        text.push_str(&user);
        declare_imports(&mut text, &external[declarations.len()..]);
        let used: HashSet<_> = symbols(&text).collect();
        let constants: String = leaves
            .into_iter()
            .filter(|(name, _)| used.contains(name))
            .map(|(_, line)| line)
            .collect();
        text.push_str(&constants);
        metadata(&mut text, &nodes);
        result.push(text);
    }
    Some(result)
}

pub(super) fn objects(ir: &str, dir: &Path, t: &Target) -> Option<Vec<PathBuf>> {
    let units = split(ir)?;
    let mut args = target_args(t);
    args.extend(
        [
            "-O0",
            "-g",
            "-ffp-contract=off",
            "-fno-slp-vectorize",
            "-Wno-override-module",
        ]
        .map(String::from),
    );
    if t.native_identity().is_empty() {
        return None;
    }
    let trace = std::env::var_os("TN_INCR_LOG").is_some();
    // The last unit belongs to the application. Start its compilation
    // while checking the (usually warm) runtime and library objects.
    // Join even on fallback so no job outlives the scratch directory.
    let (app, rest) = units.split_last()?;
    std::thread::scope(|scope| {
        let job = std::thread::Builder::new()
            .spawn_scoped(scope, || object(rest.len(), app, dir, &args, trace, t))
            .ok();
        let mut objects = rest
            .iter()
            .enumerate()
            .map(|(i, text)| object(i, text, dir, &args, trace, t))
            .collect::<Option<Vec<_>>>()?;
        objects.push(match job {
            Some(job) => job.join().ok()??,
            None => object(rest.len(), app, dir, &args, trace, t)?,
        });
        Some(objects)
    })
}

fn object(
    i: usize,
    text: &str,
    dir: &Path,
    args: &[String],
    trace: bool,
    t: &Target,
) -> Option<PathBuf> {
    let path = dir.join(format!("unit{i}.ll"));
    let obj = path.with_extension("o");
    let mut h = span::hash::Sha256::new();
    h.update(&(i as u64).to_le_bytes());
    h.update(format!("unit-v1 {:?} {:?}", args, t.native_identity()).as_bytes());
    h.update(text.as_bytes());
    let key = format!("native-{}", span::hash::hex(&h.finish()));
    let reusable = std::env::var("TN_NATIVE_CACHE").as_deref() != Ok("0");
    if reusable {
        if let Some(entry) = cache::policy::pin(&key, &obj) {
            if trace {
                eprintln!("native hit {i} {key}");
            }
            return Some(entry);
        }
    }
    if trace {
        eprintln!("native miss {i} {key}");
    }
    std::fs::write(&path, text).ok()?;
    let result = t
        .compiler()
        .arg("-c")
        .arg(&path)
        .args(args)
        .arg("-o")
        .arg(&obj)
        .output()
        .ok()?;
    if !result.status.success() {
        if trace {
            eprintln!(
                "native fallback: {}",
                String::from_utf8_lossy(&result.stderr)
            );
        }
        return None;
    }
    if reusable {
        let _ = cache::policy::publish(&key, &obj);
    }
    Some(obj)
}

#[cfg(test)]
mod tests {
    use super::split;

    #[test]
    fn library_cycle_and_private_helper_stay_separate_from_app_dependencies() {
        let ir = r#"source_filename = "app"
define internal void @helper() {
 ret void
}
define dso_local void @pinned() {
 call void @helper()
 call void @"tn::a"()
 ret void
}
define dso_local void @"tn::a"() {
 call void @b()
 ret void
}
define dso_local void @b() {
 call void @"tn::a"()
 ret void
}
define dso_local void @leaf() {
 call void @b()
 ret void
}
define dso_local void @app() {
 call void @leaf()
 ret void
}
; tn-unit lib @pinned
; tn-unit lib @"tn::a"
; tn-unit lib @b
; tn-unit lib @leaf
; tn-unit 0 @app
"#;
        let units = split(ir).unwrap();
        assert_eq!(units.len(), 4);
        assert!(units[0].contains("define dso_local void @pinned"));
        assert!(units[1].contains("define dso_local void @b"));
        assert!(units[1].contains("define dso_local void @\"tn::a\""));
        assert!(units[2].contains("declare dso_local void @b"));
        assert!(units[2].contains("define dso_local void @leaf"));
        let extra=ir.replace("call void @leaf()", "call void @extra()").replace("; tn-unit 0", "define dso_local void @extra() {\n call void @leaf()\n ret void\n}\n; tn-unit lib @extra\n; tn-unit 0");
        let changed = split(&extra).unwrap();
        assert_eq!(&units[..2], &changed[..2]);
        assert_ne!(units[2], changed[2]);
        assert_ne!(units[3], changed[3]);
        let addr = ir.replace(
            "call void @helper()",
            "%fn = select i1 true, ptr @leaf, ptr null\n call void @helper()",
        );
        let moved = split(&addr).unwrap();
        assert_eq!(moved.len(), 3);
        assert!(moved[1].contains("define dso_local void @leaf"));
    }

    #[test]
    fn adding_a_small_dependency_keeps_the_large_library_unit_identical() {
        let padding = "x".repeat(1024 * 1024);
        let ir = format!(
            r#"source_filename = "app"
define dso_local void @big() {{
 ; {padding}
 ret void
}}
define dso_local void @app() {{
 call void @big()
 ret void
}}
; tn-unit lib @big
; tn-unit 0 @app
"#
        );
        let extra=ir.replace(" call void @big()"," call void @big()\n call void @small()")
            .replace("; tn-unit 0","define dso_local void @small() {\n call void @leaf()\n ret void\n}\ndefine dso_local void @leaf() {\n ret void\n}\n; tn-unit lib @small\n; tn-unit lib @leaf\n; tn-unit 0");
        let original = split(&ir).unwrap();
        let changed = split(&extra).unwrap();
        assert_eq!(original.len(), 3);
        assert_eq!(changed.len(), 3);
        assert!(original[..2] == changed[..2]);
        assert!(changed[2].contains("define dso_local void @small"));
        assert!(changed[2].contains("define dso_local void @leaf"));
        assert!(!changed[2].contains("declare dso_local void @leaf"));
    }

    #[test]
    fn application_keeps_only_live_leaf_constants_and_library_imports() {
        let ir = r#"@used = private unnamed_addr constant i8 1
@unused = private unnamed_addr constant i8 2
@indirect = private unnamed_addr constant ptr @used
define dso_local void @library() {
 ret void
}
define dso_local ptr @app() {
 ret ptr @indirect
}
; tn-unit lib @library
; tn-unit 0 @app
"#;
        let units = split(ir).unwrap();
        let app = units.last().unwrap();
        assert!(app.contains("@used =") && app.contains("@indirect ="));
        assert!(!app.contains("@unused") && !app.contains("@library"));
        assert!(units[0].contains("@unused"));
    }
    #[test]
    fn unused_intrinsic_does_not_change_sibling_units() {
        let base="define dso_local void @a() {\n ret void\n}\ndefine dso_local void @b() {\n ret void\n}\n; tn-unit 0 @a\n; tn-unit 1 @b\n";
        let changed = format!(
            "declare {{ i32, i1 }} @llvm.smul.with.overflow.i32(i32, i32)\n{}",
            base.replacen(
                " ret void",
                " %v = call { i32, i1 } @llvm.smul.with.overflow.i32(i32 2, i32 3)\n ret void",
                1
            )
        );
        let a = split(base).unwrap();
        let b = split(&changed).unwrap();
        assert_eq!(a[0], b[0]);
        assert_eq!(a[2], b[2]);
        assert!(b[1].contains("declare { i32, i1 } @llvm.smul.with.overflow.i32"));
    }

    #[test]
    fn edit_replaces_one_object_and_keeps_live_metadata() {
        let text="source_filename = \"test\"\ndefine dso_local i32 @a() !dbg !1 {\n ret i32 1\n}\ndefine dso_local i32 @b() {\n ret i32 3\n}\n!1 = !{!2}\n!2 = !{!1}\n!3 = !{}\n; tn-unit 0 @a\n; tn-unit 1 @b\n";
        let first = split(text).unwrap();
        let next = split(&text.replace("ret i32 1", "ret i32 2")).unwrap();
        assert_eq!(first.len(), 3);
        assert_eq!(first[0], next[0]);
        assert_ne!(first[1], next[1]);
        assert_eq!(first[2], next[2]);
        assert!(first[1].contains("!2 = !{!1}"));
        assert!(!first[1].contains("!3 ="));
        assert!(first[1].contains("declare dso_local i32 @b()"));
        assert!(split(&format!("module asm \"foo\"\n{text}")).is_none());
    }
}

#[cfg(test)]
#[test]
fn metadata_numbers_are_unit_local_but_quoted_text_is_preserved() {
    let mut text = "; !78\n!78 = !{!84, !\"file!78\"}\n!84 = !{!78}\n".to_string();
    reindex(&mut text, &HashMap::from([(78, 1), (84, 2)]));
    assert_eq!(text, "; !78\n!1 = !{!2, !\"file!78\"}\n!2 = !{!1}\n");
}
