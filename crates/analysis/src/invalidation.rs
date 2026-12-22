//! In-memory invalidation inside one verified declaration lineage.
//! One vertex per declaration, including its instances and lifted closures.
//! Local bindings can renumber DefIds, so graph identity is the source name
//! and declaration ordinal, never an arena index or emitted symbol.
use crate::frontend::FrontendData;
use ast::{ClassMember, Item};
use mir::{Mir, Rvalue, Stmt};
use resolve::{DefId, DefKind};
use span::{SourceMap, Span};
use std::collections::{hash_map::DefaultHasher, HashMap, HashSet};
use std::hash::{Hash, Hasher};

pub(crate) fn spans(data: &FrontendData) -> HashMap<DefId, Span> {
    let mut result = HashMap::new();
    let mut add = |node, span| {
        if let Some(def) = data.resolution.def_of(node) {
            result.insert(def, span);
        }
    };
    for item in &data.flat_ast.items {
        let methods = match item.unexport() {
            Item::Fn(f) => {
                add(f.id, f.span);
                continue;
            }
            Item::Class(c) => {
                for member in &c.members {
                    if let ClassMember::Method(m) = member {
                        add(m.id, m.span);
                    }
                }
                continue;
            }
            Item::Struct(s) => &s.methods,
            Item::Extend(e) => &e.methods,
            Item::Interface(i) => &i.methods,
            Item::Implements(i) => &i.methods,
            _ => continue,
        };
        for method in methods {
            add(method.id, method.span);
        }
    }
    result
}

fn text(sm: &SourceMap, s: Span) -> Option<&str> {
    sm.try_file(s.src)?
        .text()
        .get(s.lo.0 as usize..s.hi.0 as usize)
        .filter(|s| !s.is_empty())
}

// Spans embedded in reused IR must still point into the same source.
// Never transplant IR on the strength of a graph fingerprint alone.
pub(crate) fn replayable(
    old: &crate::Semantic,
    new: &crate::Frontend,
    dirty: &HashSet<span::SourceId>,
) -> HashSet<DefId> {
    let (Some(a), Some(b)) = (old.data(), new.data.as_ref()) else {
        return HashSet::new();
    };
    let before = spans(a);
    let mut valid = HashSet::new();
    for (id, s) in spans(b) {
        if before.get(&id) != Some(&s)
            || a.check.tables.fn_sigs.get(&id) != b.check.tables.fn_sigs.get(&id)
        {
            continue;
        }
        let same = !dirty.contains(&s.src)
            || text(&new.sources, s).is_some_and(|t| Some(t) == text(&old.frontend.sources, s));
        if same {
            valid.insert(id);
        }
    }
    valid
}

#[derive(Default)]
pub(crate) struct Graph {
    fingerprints: HashMap<String, u64>,
    callers: HashMap<String, HashSet<String>>,
    uncertain: HashSet<String>,
}

impl Graph {
    fn invalidate(&self, old: &Self, conservative: bool) -> HashSet<String> {
        let mut dirty: HashSet<_> = self
            .fingerprints
            .keys()
            .chain(old.fingerprints.keys())
            .filter(|k| self.fingerprints.get(*k) != old.fingerprints.get(*k))
            .cloned()
            .collect();
        // An indirect call may change targets even when its own IR is identical.
        if conservative {
            dirty.extend(self.uncertain.union(&old.uncertain).cloned());
        }
        let mut queue: Vec<_> = dirty.iter().cloned().collect();
        while let Some(id) = queue.pop() {
            for graph in [old, self] {
                for caller in graph.callers.get(&id).into_iter().flatten() {
                    if dirty.insert(caller.clone()) {
                        queue.push(caller.clone());
                    }
                }
            }
        }
        dirty
    }

    pub(crate) fn update(
        &mut self,
        mir: &Mir,
        data: &FrontendData,
        sm: &SourceMap,
        candidates: &mut HashSet<String>,
    ) -> HashSet<String> {
        let mut next = Self::default();
        let mut counts = HashMap::new();
        let mut keys = HashMap::new();
        let spans = spans(data);
        for d in data
            .defs
            .iter()
            .filter(|d| matches!(d.kind, DefKind::Fn | DefKind::Method))
        {
            let Some(file) = sm.try_file(d.span.src) else {
                continue;
            };
            let n = counts.entry(file.name()).or_insert(0usize);
            keys.insert(d.id, format!("{}#{n}:{}", file.name(), d.name));
            *n += 1;
        }
        let symbols: HashMap<_, _> = mir
            .bodies
            .iter()
            .map(|b| (b.name.as_str(), b.owner))
            .collect();
        let closures: HashMap<_, _> = mir
            .bodies
            .iter()
            .filter_map(|b| Some((b.closure?, b.owner)))
            .collect();
        let mut types = HashMap::new();
        let mut hashes = HashMap::<DefId, DefaultHasher>::new();
        for b in &mir.bodies {
            diag::cancel::checkpoint();
            let Some(key) = keys.get(&b.owner) else {
                continue;
            };
            let h = hashes.entry(b.owner).or_insert_with(|| {
                let mut h = DefaultHasher::new();
                if let Some(source) = spans.get(&b.owner).and_then(|s| text(sm, *s)) {
                    source.hash(&mut h);
                } else {
                    next.uncertain.insert(key.clone());
                }
                h
            });
            b.key.hash(h);
            b.arg_count.hash(h);
            b.has_env.hash(h);
            b.entry.hash(h);
            for ty in std::iter::once(b.ret)
                .chain(b.async_task)
                .chain(b.capture_tys.iter().copied())
                .chain(b.locals.iter().map(|l| l.ty))
            {
                types
                    .entry(ty)
                    .or_insert_with(|| mir::type_key(&data.check.cx, &data.defs, ty))
                    .hash(h);
            }
            for l in &b.locals {
                std::mem::discriminant(&l.access).hash(h);
                l.scope.hash(h);
            }
            for block in &b.blocks {
                std::mem::discriminant(&block.term).hash(h);
                for stmt in &block.stmts {
                    std::mem::discriminant(stmt).hash(h);
                    let Stmt::Assign(dst, rv) = stmt else {
                        continue;
                    };
                    dst.hash(h);
                    std::mem::discriminant(rv).hash(h);
                    let target = match rv {
                        Rvalue::Call { def, .. } => Some(*def),
                        Rvalue::ClosureCtor { id, .. } => closures.get(id).copied(),
                        Rvalue::FnAddr { name, .. } => symbols.get(name.as_str()).copied(),
                        Rvalue::InterfaceCall { .. }
                        | Rvalue::VirtualCall { .. }
                        | Rvalue::CallClosure { .. }
                        | Rvalue::ParallelFor { .. } => None,
                        _ => continue,
                    };
                    if let Some(callee) = target.and_then(|id| keys.get(&id)) {
                        callee.hash(h);
                        next.callers
                            .entry(callee.clone())
                            .or_default()
                            .insert(key.clone());
                    } else {
                        next.uncertain.insert(key.clone());
                    }
                }
            }
        }
        for (owner, h) in hashes {
            next.fingerprints.insert(keys[&owner].clone(), h.finish());
        }
        // Phase caches independently validate concrete calls and external contracts.
        let changed = next.invalidate(self, false);
        let eligible: HashSet<_> = mir
            .bodies
            .iter()
            .filter(|b| keys.get(&b.owner).is_some_and(|k| !changed.contains(k)))
            .map(|b| b.name.as_str())
            .collect();
        candidates.retain(|n| eligible.contains(n.as_str()));
        let dirty = next.invalidate(self, true);
        *self = next;
        mir.bodies
            .iter()
            .filter(|b| keys.get(&b.owner).is_some_and(|key| !dirty.contains(key)))
            .map(|b| b.name.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_edge_sets_cycles_removed_and_indirect_targets() {
        let mut old = Graph::default();
        let mut next = Graph::default();
        for g in [&mut old, &mut next] {
            for id in ["a", "b", "c", "leaf", "other", "dynamic"] {
                g.fingerprints.insert(id.into(), 1);
            }
            g.callers.insert("b".into(), HashSet::from(["c".into()]));
            g.callers.insert("c".into(), HashSet::from(["b".into()]));
        }
        old.fingerprints.insert("gone".into(), 1);
        old.callers
            .insert("gone".into(), HashSet::from(["a".into()]));
        next.fingerprints.insert("leaf".into(), 2);
        next.callers
            .insert("leaf".into(), HashSet::from(["b".into()]));
        next.uncertain.insert("dynamic".into());
        assert_eq!(
            next.invalidate(&old, false),
            HashSet::from(["a", "b", "c", "gone", "leaf"].map(String::from))
        );
        assert_eq!(
            next.invalidate(&old, true),
            HashSet::from(["a", "b", "c", "dynamic", "gone", "leaf"].map(String::from))
        );
    }
}
