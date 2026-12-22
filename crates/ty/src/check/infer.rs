//! Inference canonicalization (CR-ty-14, H1). Extracted verbatim from
//! `check/mod.rs`.
use super::*;

impl<'a> Checker<'a> {
    /// Rebuilds every type identity that inference may have left carrying a
    /// stale nested inference variable, then deduplicates the struct/enum and
    /// generic-function instance registries (Phase 22 rev 2, G05).
    ///
    /// Inference only rewrites the top level of a type; a nested generic
    /// argument such as `Box<T>` built while `T` was still an integer-literal
    /// variable keeps a non-canonical representation even after that variable
    /// is bound. Canonicalizing once here Ã¢â‚¬â€ before the instance sweep that
    /// follows `finish` Ã¢â‚¬â€ guarantees one `TyId`, one layout, one name, and one
    /// trace/drop glue per concrete substitution across the whole compilation.
    pub(crate) fn canonicalize_inferred_types(&mut self) {
        // The retained `for field` layers are canonicalized with the base, so a
        // body checked per field cannot keep a stale inference variable
        // (phase 55 §2.1 item 7).
        let mut types = std::mem::take(&mut self.types);
        types.canonicalize_all(|ty| canonicalize_type(&mut self.cx, ty));
        self.types = types;
        for args in self.call_substs.values_mut() {
            for sub in args.types.iter_mut() {
                *sub = canonicalize_type(&mut self.cx, *sub);
            }
        }
        // Phase 48 I1-C: default-method calls carry their inferred receiver and
        // method generic substitutions; canonicalize them so the MIR instance
        // key matches the canonicalized `instances` entry.
        for (_, recv, substs) in self.default_calls.values_mut() {
            *recv = canonicalize_type(&mut self.cx, *recv);
            for sub in substs.iter_mut() {
                *sub = canonicalize_type(&mut self.cx, *sub);
            }
        }
        for ty in self.tables.global_tys.values_mut() {
            *ty = canonicalize_type(&mut self.cx, *ty);
        }
        for ty in self.tables.const_tys.values_mut() {
            *ty = canonicalize_type(&mut self.cx, *ty);
        }
        for ty in self.tables.pattern_payload_tys.values_mut() {
            *ty = canonicalize_type(&mut self.cx, *ty);
        }
        for proto in self.for_protocols.values_mut() {
            proto.elem = canonicalize_type(&mut self.cx, proto.elem);
            proto.opt = canonicalize_type(&mut self.cx, proto.opt);
            for t in proto.substs.iter_mut() {
                *t = canonicalize_type(&mut self.cx, *t);
            }
        }
        for proto in self.for_mut_protocols.values_mut() {
            proto.elem = canonicalize_type(&mut self.cx, proto.elem);
            proto.iterator = canonicalize_type(&mut self.cx, proto.iterator);
            for t in proto.substs.iter_mut().chain(proto.iter_substs.iter_mut()) {
                *t = canonicalize_type(&mut self.cx, *t);
            }
        }
        for (_, substs) in self.for_index_protocols.values_mut() {
            for t in substs.iter_mut() {
                *t = canonicalize_type(&mut self.cx, *t);
            }
        }
        // Generic function instances: dedup after canonicalization (two
        // non-canonical substitution vectors can collapse onto one).
        let instances = std::mem::take(&mut self.instances);
        let mut seen_fns: Vec<(DefId, GenericArgs)> = Vec::new();
        for (def, args) in instances {
            let args = GenericArgs {
                types: args
                    .types
                    .iter()
                    .map(|t| canonicalize_type(&mut self.cx, *t))
                    .collect(),
                consts: args.consts,
            };
            if seen_fns.iter().any(|(d, s)| *d == def && *s == args) {
                continue;
            }
            seen_fns.push((def, args.clone()));
            self.instances.push((def, args));
        }
        // Struct/enum instance registry: canonicalize each entry, re-key its
        // payloads, and drop entries that collapse onto an earlier instance.
        let old = std::mem::take(&mut self.struct_instances);
        crate::tables::invalidate_instance_index(&mut self.tables);
        let mut old_payloads = std::mem::take(&mut self.tables.enum_payloads);
        // Phase 54 Ã‚Â§2.3 item 5: the dedup key carries the const substitutions, so
        // two instances that differ only in a const argument (`Fixed<2>` vs
        // `Fixed<3>`) both survive Ã¢â‚¬â€ a `Vec<TyId>` alone collapses them and the
        // second aggregate is never emitted (an unsized type at codegen).
        let mut seen: Vec<(DefId, Vec<TyId>, crate::const_generic::ConstSubsts)> = Vec::new();
        for inst in old {
            let orig_key = (inst.def, inst.substs.clone(), inst.consts.clone());
            let substs: Vec<TyId> = inst
                .substs
                .iter()
                .map(|t| canonicalize_type(&mut self.cx, *t))
                .collect();
            let fields: Vec<TyId> = inst
                .fields
                .iter()
                .map(|t| canonicalize_type(&mut self.cx, *t))
                .collect();
            let key = (inst.def, substs.clone(), inst.consts.clone());
            if let Some(payloads) = old_payloads.remove(&orig_key) {
                let payloads: Vec<Vec<TyId>> = payloads
                    .iter()
                    .map(|row| {
                        row.iter()
                            .map(|t| canonicalize_type(&mut self.cx, *t))
                            .collect()
                    })
                    .collect();
                self.tables
                    .enum_payloads
                    .entry(key.clone())
                    .or_insert(payloads);
            }
            if seen.contains(&key) {
                continue;
            }
            seen.push(key);
            self.struct_instances.push(StructInstance {
                def: inst.def,
                substs,
                consts: inst.consts.clone(),
                fields,
            });
        }
        // Payload entries with no matching surviving instance still get a
        // canonical key (defensive; normally none remain).
        for ((def, substs, constants), payloads) in old_payloads {
            let substs: Vec<TyId> = substs
                .iter()
                .map(|t| canonicalize_type(&mut self.cx, *t))
                .collect();
            let payloads: Vec<Vec<TyId>> = payloads
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|t| canonicalize_type(&mut self.cx, *t))
                        .collect()
                })
                .collect();
            self.tables
                .enum_payloads
                .entry((def, substs, constants))
                .or_insert(payloads);
        }
        // Rebuild the layout-facing concrete-field mirror from the surviving
        // struct instances so `size_align` uses the canonical substituted field
        // types (G19). Enum instances carry no fields here (their substituted
        // payloads live in `enum_payloads`).
        self.tables.struct_instance_fields.clear();
        for inst in &self.struct_instances {
            if self.tables.enum_variants.contains_key(&inst.def) {
                continue;
            }
            self.tables.struct_instance_fields.insert(
                (inst.def, inst.substs.clone(), inst.consts.clone()),
                inst.fields.clone(),
            );
        }
    }
}
