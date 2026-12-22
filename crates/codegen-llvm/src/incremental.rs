//! Per-worker cache of pre-attribute, pre-debug LLVM definitions.
//! Only bodies replayed by the frontend may cross a revision boundary.
use super::*;
use std::collections::{BTreeSet, HashSet};

#[derive(Default)]
pub struct EmissionCache {
    context: Option<Context>,
    entries: HashMap<String, Entry>,
    pub hits: usize,
    pub bytes: usize,
}

struct Context {
    triple: Option<String>,
    attrs: String,
    no_gc: bool,
    header: String,
    globals: HashMap<resolve::DefId, String>,
    calls: HashMap<resolve::DefId, Vec<hir::HirAccess>>,
    glue: HashMap<TyId, String>,
    names: HashMap<(resolve::DefId, Vec<TyId>, ty::const_generic::ConstSubsts), String>,
    tables: HashMap<(resolve::DefId, resolve::DefId), String>,
    instances: HashMap<(resolve::DefId, resolve::DefId, String), String>,
}

// A first incremental check can materialize additional specializations.
// Validate the lookups used by each definition, including negative ones.
#[derive(Default)]
pub(super) struct Dependencies {
    pub calls: std::cell::RefCell<HashSet<resolve::DefId>>,
    pub drops: HashSet<TyId>,
    pub instances: HashSet<(resolve::DefId, resolve::DefId, String)>,
    pub dynamic: bool,
}

impl Dependencies {
    fn valid(&self, prior: &Context, gen: &Generator<'_>) -> bool {
        self.calls
            .borrow()
            .iter()
            .all(|d| prior.calls.get(d) == gen.fn_access.get(d))
            && self
                .drops
                .iter()
                .all(|t| prior.glue.get(t) == gen.destructor_glue.get(t))
            && self
                .instances
                .iter()
                .all(|k| prior.instances.get(k) == gen.itable_names_inst.get(k))
    }
}

struct Entry {
    deps: Dependencies,
    mir: MirBody,
    gates: Vec<(BlockId, bool)>,
    ir: String,
    globals: Vec<String>,
    strings: std::ops::Range<u32>,
    loops: std::ops::Range<u32>,
    nodes: Vec<String>,
    intrinsics: BTreeSet<String>,
    facts: Option<BodyFacts>,
    indirect: HashSet<LocalId>,
    temp: u32,
}

impl EmissionCache {
    // Must run for every analysis, including check-only requests.
    pub fn retain_replayed(&mut self, names: &HashSet<String>) {
        self.hits = 0;
        self.bytes = 0;
        self.entries.retain(|name, _| names.contains(name));
        if self.entries.is_empty() {
            self.context = None;
        }
    }

    pub(super) fn emit<'a>(
        &mut self,
        gen: &mut Generator<'_>,
        bodies: impl Iterator<Item = &'a MirBody>,
    ) {
        let context = Context {
            triple: gen.triple.clone(),
            attrs: gen.target_attrs.clone(),
            no_gc: gen.no_gc,
            header: gen.header.clone(),
            globals: gen.global_syms.clone(),
            calls: gen.fn_access.clone(),
            glue: gen.destructor_glue.clone(),
            names: gen.struct_names.clone(),
            tables: gen.itable_names.clone(),
            instances: gen.itable_names_inst.clone(),
        };
        let previous = self.context.replace(context);
        let old_context = previous.as_ref().filter(|old| {
            old.triple == gen.triple
                && old.attrs == gen.target_attrs
                && old.no_gc == gen.no_gc
                && old.header == gen.header
                && old.names == gen.struct_names
                && old.tables == gen.itable_names
                && old.globals == gen.global_syms
        });
        let mut old = std::mem::take(&mut self.entries);
        let mut budget = 128usize << 20;
        for b in bodies {
            let gates: Vec<_> = (0..b.blocks.len() as BlockId)
                .filter_map(|id| gen.loop_gating.get(&(b.owner, id)).map(|v| (id, *v)))
                .collect();
            let entry = if let Some(e) = old.remove(&b.name).filter(|e| {
                old_context.is_some_and(|old| e.deps.valid(old, gen))
                    && e.mir == *b
                    && e.gates == gates
                    && (e.strings.is_empty() || e.strings.start == gen.string_counter)
                    && (e.loops.is_empty() || e.loops.start == gen.next_loop_meta)
            }) {
                self.hits += 1;
                self.bytes += e.ir.len();
                e.replay(gen, b);
                e
            } else {
                let start = gen.body.len();
                let globals = gen.globals.len();
                let strings = gen.string_counter;
                let loops = gen.next_loop_meta;
                let nodes = gen.loop_meta.len();
                let facts = gen.body_facts.len();
                // Isolate the complete declaration set, including intrinsics
                // already required by another function in this revision.
                let previous = std::mem::take(&mut gen.intrinsic_decls);
                gen.ir_dependencies = Some(Dependencies::default());
                gen.emit_body(b);
                let deps = gen.ir_dependencies.take().unwrap();
                let intrinsics = std::mem::replace(&mut gen.intrinsic_decls, previous);
                gen.intrinsic_decls.extend(intrinsics.iter().cloned());
                if gen.body.len() - start > budget || deps.dynamic || b.closure.is_some() {
                    continue;
                }
                let mut fact = gen.body_facts.get(facts).cloned();
                if let Some(f) = &mut fact {
                    f.define_at -= start;
                }
                Entry {
                    deps,
                    mir: b.clone(),
                    gates,
                    ir: gen.body[start..].to_owned(),
                    globals: gen.globals[globals..].to_vec(),
                    strings: strings..gen.string_counter,
                    loops: loops..gen.next_loop_meta,
                    nodes: gen.loop_meta[nodes..].to_vec(),
                    intrinsics,
                    facts: fact,
                    indirect: gen.indirect.clone(),
                    temp: gen.temp,
                }
            };
            if entry.ir.len() <= budget {
                budget -= entry.ir.len();
                self.entries.insert(b.name.clone(), entry);
            }
        }
        if std::env::var_os("TN_INCR_LOG").is_some() {
            eprintln!(
                "llvm reuse bodies={} bytes={} cached={}",
                self.hits,
                self.bytes,
                self.entries.len()
            );
        }
    }
}

impl Entry {
    fn replay(&self, gen: &mut Generator<'_>, b: &MirBody) {
        if let Some(mut facts) = self.facts.clone() {
            facts.define_at += gen.body.len();
            gen.body_facts.push(facts);
        }
        gen.body.push_str(&self.ir);
        gen.globals.extend_from_slice(&self.globals);
        gen.loop_meta.extend_from_slice(&self.nodes);
        gen.string_counter += self.strings.end - self.strings.start;
        gen.next_loop_meta += self.loops.end - self.loops.start;
        gen.intrinsic_decls.extend(self.intrinsics.iter().cloned());
        gen.temp = self.temp;
        gen.current_span = gen.defs.try_get(b.owner).map(|d| d.span);
        if b.async_task.is_none() {
            gen.indirect.clone_from(&self.indirect);
            gen.record_dbg_region(b);
        }
    }
}
