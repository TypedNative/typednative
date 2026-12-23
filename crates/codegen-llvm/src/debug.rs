//! LLVM backend debug info (phase-08 §5.8): minimal DWARF line tables —
//! one `DICompileUnit` (`FullDebug`, so variables are valid for DWARF), a `DISubprogram` per MIR body,
//! per-block `DILocation`s from the frozen anchor order (call span →
//! storage-read span → function definition span), and the `!dbg`
//! attachment pass. Activation is unconditional; synthetic functions
//! (runtime `main`, generated glue) carry no debug info.

use super::*;

/// Escapes a string for a quoted DI metadata field.
fn dbg_escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

/// The `bbN:` block index of a label line, if it is one.
fn bb_label(content: &str) -> Option<usize> {
    let rest = content.strip_suffix(':')?.strip_prefix("bb")?;
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    rest.parse().ok()
}

impl Generator<'_> {
    fn alloc_dbg_node(&mut self) -> u64 {
        let id = self.dbg_next;
        self.dbg_next += 1;
        id
    }

    /// The `DIFile` node id for a source file (created on first use).
    fn dbg_file(&mut self, src: span::SourceId) -> u64 {
        if let Some(&id) = self.dbg_files.get(&src) {
            return id;
        }
        let raw = self.source_map.file(src).name().to_string();
        let (dir, file) = match raw.rsplit_once(&['/', '\\'][..]) {
            Some((d, f)) => (d.to_string(), f.to_string()),
            None => (".".to_string(), raw),
        };
        let id = self.alloc_dbg_node();
        self.dbg_nodes.push(format!(
            "!{id} = !DIFile(filename: \"{}\", directory: \"{}\")",
            dbg_escape(&file),
            dbg_escape(&dir)
        ));
        self.dbg_files.insert(src, id);
        id
    }

    /// Creates the compile unit (once) and this body's `DISubprogram`.
    fn dbg_sp_for(&mut self, name: &str, linkage: &str, def_span: span::Span) -> u64 {
        let file = self.dbg_file(def_span.src);
        let line = self.source_map.lookup(def_span.src, def_span.lo).line;
        let cu = match self.dbg_cu {
            Some(cu) => cu,
            None => {
                let cu = self.alloc_dbg_node();
                self.dbg_nodes.push(format!(
                    "!{cu} = distinct !DICompileUnit(language: DW_LANG_C99, file: !{file}, \
                     producer: \"TypedNative\", isOptimized: false, runtimeVersion: 0, \
                     emissionKind: FullDebug, splitDebugInlining: false, \
                     nameTableKind: None)"
                ));
                self.dbg_cu = Some(cu);
                cu
            }
        };
        let subrt = match self.dbg_subroutine {
            Some(id) => id,
            None => {
                let id = self.alloc_dbg_node();
                self.dbg_nodes
                    .push(format!("!{id} = !DISubroutineType(types: !{{null}})"));
                self.dbg_subroutine = Some(id);
                id
            }
        };
        let sp = self.alloc_dbg_node();
        self.dbg_nodes.push(format!(
            "!{sp} = distinct !DISubprogram(name: \"{}\", linkageName: \"{}\", \
             scope: !{file}, file: !{file}, line: {line}, scopeLine: {line}, \
             type: !{subrt}, spFlags: DISPFlagDefinition, unit: !{cu})",
            // CodeView displays the subprogram name instead of its linkage name.
            if self.readable_pdb && linkage.starts_with("tn_f") {
                format!("tn::{}", dbg_escape(name))
            } else {
                dbg_escape(name)
            },
            dbg_escape(linkage)
        ));
        sp
    }

    /// The debug type of a supported value; unsupported representations are omitted.
    fn dbg_scalar_type(&mut self, ty: TyId) -> Option<u64> {
        self.dbg_type(ty, 0)
    }

    /// The size and alignment of `ty` for a debug description. Unlike `layout_of` it records no
    /// diagnostic: a type that is not concrete yet (a generic parameter) is simply left out.
    fn dbg_layout(&self, ty: TyId) -> (u32, u32) {
        ty::emission_size_align(self.tables, self.cx, ty).unwrap_or((0, 0))
    }

    /// A composite description (rev 73): `members` are `(name, type node, byte offset,
    /// byte size)`. The node ids are allocated here, so every member is a
    /// `DIDerivedType` of the composite.
    fn dbg_composite(
        &mut self,
        name: &str,
        size_bytes: u32,
        align_bytes: u32,
        members: Vec<(String, u64, u32, u32)>,
    ) -> u64 {
        let mut refs = Vec::new();
        for (member, ty, offset, size) in members {
            let id = self.alloc_dbg_node();
            self.dbg_nodes.push(format!(
                "!{id} = !DIDerivedType(tag: DW_TAG_member, name: \"{}\", baseType: !{ty}, \
                 size: {}, offset: {})",
                dbg_escape(&member),
                size * 8,
                offset * 8
            ));
            refs.push(format!("!{id}"));
        }
        let elements = self.alloc_dbg_node();
        self.dbg_nodes
            .push(format!("!{elements} = !{{{}}}", refs.join(", ")));
        let id = self.alloc_dbg_node();
        self.dbg_nodes.push(format!(
            "!{id} = !DICompositeType(tag: DW_TAG_structure_type, name: \"{}\", size: {}, align: {}, \
             elements: !{elements})",
            dbg_escape(name),
            size_bytes * 8,
            align_bytes * 8
        ));
        id
    }

    /// The debug type of `ty`: a scalar, a `string` (pointer and length) or a struct of
    /// describable fields (rev 73). `None` for anything else.
    fn dbg_type(&mut self, ty: TyId, depth: u32) -> Option<u64> {
        let ty = self.cx.resolve(ty);
        if let Some(&id) = self.dbg_types.get(&ty) {
            return Some(id);
        }
        if depth > 4 {
            return None;
        }
        match self.cx.kind(ty).clone() {
            TyKind::Str => {
                let byte = self.alloc_dbg_node();
                self.dbg_nodes.push(format!(
                    "!{byte} = !DIBasicType(name: \"u8\", size: 8, encoding: DW_ATE_unsigned)"
                ));
                let ptr = self.alloc_dbg_node();
                self.dbg_nodes.push(format!(
                    "!{ptr} = !DIDerivedType(tag: DW_TAG_pointer_type, baseType: !{byte}, \
                     size: 64)"
                ));
                let len = self.alloc_dbg_node();
                self.dbg_nodes.push(format!(
                    "!{len} = !DIBasicType(name: \"usize\", size: 64, encoding: DW_ATE_unsigned)"
                ));
                let id = self.dbg_composite(
                    "string",
                    16,
                    self.dbg_layout(ty).1,
                    vec![("ptr".into(), ptr, 0, 8), ("len".into(), len, 8, 8)],
                );
                self.dbg_types.insert(ty, id);
                return Some(id);
            }
            TyKind::Interface(def, _) => {
                // `{ ptr, ptr }`: the receiver and the interface table.
                let void_ptr = self.alloc_dbg_node();
                self.dbg_nodes.push(format!(
                    "!{void_ptr} = !DIDerivedType(tag: DW_TAG_pointer_type, baseType: null, size: 64)"
                ));
                let name = self.defs.get(def).name.to_string();
                let id = self.dbg_composite(
                    &name,
                    16,
                    self.dbg_layout(ty).1,
                    vec![
                        ("data".into(), void_ptr, 0, 8),
                        ("vtable".into(), void_ptr, 8, 8),
                    ],
                );
                self.dbg_types.insert(ty, id);
                return Some(id);
            }
            TyKind::Range(inner, _) | TyKind::RangeTo(inner, _) | TyKind::RangeFrom(inner) => {
                // `{ T, T }`: the two bounds (a half-open or open range keeps both words).
                let bound = self.dbg_type(inner, depth + 1)?;
                let (size, align) = self.dbg_layout(inner);
                let second = size.next_multiple_of(align.max(1));
                let total = self.dbg_layout(ty).0;
                if (second + size).next_multiple_of(self.dbg_layout(ty).1.max(1)) != total {
                    return None;
                }
                let name = self.cx.display(ty);
                let id = self.dbg_composite(
                    &name,
                    total,
                    self.dbg_layout(ty).1,
                    vec![
                        ("start".into(), bound, 0, size),
                        ("end".into(), bound, second, size),
                    ],
                );
                self.dbg_types.insert(ty, id);
                return Some(id);
            }
            TyKind::Result(ok, err) => {
                // `{ i1, ok, err }`: the flag is 1 for `Ok`; a unit payload is one byte.
                let flag = self.alloc_dbg_node();
                self.dbg_nodes.push(format!(
                    "!{flag} = !DIBasicType(name: \"bool\", size: 8, encoding: DW_ATE_boolean)"
                ));
                let mut members = vec![("is_ok".to_string(), flag, 0u32, 1u32)];
                let mut offset = 1u32;
                for (name, payload) in [("ok", ok), ("err", err)] {
                    let unit = matches!(
                        self.cx.kind(self.cx.resolve(payload)),
                        TyKind::Unit | TyKind::Never
                    );
                    let (size, align) = if unit {
                        (1, 1)
                    } else {
                        self.dbg_layout(payload)
                    };
                    offset = offset.next_multiple_of(align.max(1));
                    if !unit {
                        let node = self.dbg_type(payload, depth + 1)?;
                        members.push((name.to_string(), node, offset, size));
                    }
                    offset += size;
                }
                let total = self.dbg_layout(ty).0;
                if offset.next_multiple_of(self.dbg_layout(ty).1.max(1)) != total {
                    return None;
                }
                let name = self.cx.display(ty);
                let id = self.dbg_composite(&name, total, self.dbg_layout(ty).1, members);
                self.dbg_types.insert(ty, id);
                return Some(id);
            }
            TyKind::Enum(def, substs) => {
                let variants = self.tables.enum_variants.get(&def)?.clone();
                // The tag: an enumeration type over the discriminants.
                let repr = ty::enum_repr(self.tables, def);
                let (tag_bits, base) = match repr {
                    Some(repr) => (self.dbg_layout(repr).0 * 8, self.dbg_type(repr, depth + 1)?),
                    None => {
                        let int = self.alloc_dbg_node();
                        self.dbg_nodes.push(format!(
                            "!{int} = !DIBasicType(name: \"i32\", size: 32, encoding: DW_ATE_signed)"
                        ));
                        (32, int)
                    }
                };
                let mut enumerators = Vec::new();
                for variant in &variants {
                    let id = self.alloc_dbg_node();
                    self.dbg_nodes.push(format!(
                        "!{id} = !DIEnumerator(name: \"{}\", value: {})",
                        dbg_escape(&self.defs.get(*variant).name),
                        ty::enum_discriminant(self.defs, self.tables, *variant)
                    ));
                    enumerators.push(format!("!{id}"));
                }
                let list = self.alloc_dbg_node();
                self.dbg_nodes
                    .push(format!("!{list} = !{{{}}}", enumerators.join(", ")));
                let tag = self.alloc_dbg_node();
                let name = self.defs.get(def).name.to_string();
                self.dbg_nodes.push(format!(
                    "!{tag} = !DICompositeType(tag: DW_TAG_enumeration_type, name: \"{}\", \
                     baseType: !{base}, size: {tag_bits}, elements: !{list})",
                    dbg_escape(&name)
                ));
                if repr.is_some() {
                    self.dbg_types.insert(ty, tag);
                    return Some(tag);
                }
                // A payload enum: the tag, then each variant's payload fields as
                // `Variant.n` at their offsets (the variants overlap in memory).
                let layout = ty::enum_layout(self.tables, self.cx, def, &substs);
                let payloads = ty::enum_payload_tys(self.tables, self.cx, def, &substs);
                let mut members = vec![("tag".to_string(), tag, 0u32, 4u32)];
                for (index, variant) in variants.iter().enumerate() {
                    let offsets = layout.variants.get(index).map(|v| v.field_offsets.clone());
                    let fields = payloads.get(index).cloned().unwrap_or_default();
                    for (field, field_ty) in fields.iter().enumerate() {
                        let at = offsets.as_ref().and_then(|o| o.get(field)).copied()?;
                        let size = self.dbg_layout(*field_ty).0;
                        if let Some(node) = self.dbg_type(*field_ty, depth + 1) {
                            members.push((
                                format!("{}.{field}", self.defs.get(*variant).name),
                                node,
                                layout.payload_base + at,
                                size,
                            ));
                        }
                    }
                }
                let id = self.dbg_composite(&name, layout.size, self.dbg_layout(ty).1, members);
                self.dbg_types.insert(ty, id);
                return Some(id);
            }
            TyKind::Optional(inner) => {
                // `{ i1, T }`: the flag takes one byte and the payload follows at its alignment.
                let payload = self.dbg_type(inner, depth + 1)?;
                let flag = self.alloc_dbg_node();
                self.dbg_nodes.push(format!(
                    "!{flag} = !DIBasicType(name: \"bool\", size: 8, encoding: DW_ATE_boolean)"
                ));
                let (size, align) = self.dbg_layout(inner);
                let value_at = 1u32.next_multiple_of(align.max(1));
                let total = self.dbg_layout(ty).0;
                if (value_at + size).next_multiple_of(self.dbg_layout(ty).1.max(1)) != total {
                    return None;
                }
                let name = self.cx.display(ty);
                let id = self.dbg_composite(
                    &name,
                    total,
                    self.dbg_layout(ty).1,
                    vec![
                        ("has_value".into(), flag, 0, 1),
                        ("value".into(), payload, value_at, size),
                    ],
                );
                self.dbg_types.insert(ty, id);
                return Some(id);
            }
            TyKind::Class(def, _) => {
                // A class value is a handle: a pointer to the object, whose first word is
                // the vtable pointer and whose fields follow, base fields first.
                let fields = ty::type_fields_of(self.cx, self.tables, self.struct_instances, ty);
                let mut offset = 8u32;
                let mut members = Vec::new();
                for (name, field) in fields {
                    let (size, align) = self.dbg_layout(field);
                    offset = offset.next_multiple_of(align.max(1));
                    if let Some(node) = self.dbg_type(field, depth + 1) {
                        members.push((name.to_string(), node, offset, size));
                    }
                    offset += size;
                }
                let (total, align) = ty::class_object_size_align(self.tables, self.cx, def);
                if offset.next_multiple_of(align.max(1)) != total {
                    return None;
                }
                let name = self.defs.get(def).name.to_string();
                let object = self.dbg_composite(&name, total, align, members);
                let id = self.alloc_dbg_node();
                self.dbg_nodes.push(format!(
                    "!{id} = !DIDerivedType(tag: DW_TAG_pointer_type, baseType: !{object}, \
                     size: 64)"
                ));
                self.dbg_types.insert(ty, id);
                return Some(id);
            }
            TyKind::Slice(elem) | TyKind::OwnedSlice(elem) => {
                let element = self.dbg_type(elem, depth + 1)?;
                let ptr = self.alloc_dbg_node();
                self.dbg_nodes.push(format!(
                    "!{ptr} = !DIDerivedType(tag: DW_TAG_pointer_type, baseType: !{element}, \
                     size: 64)"
                ));
                let len = self.alloc_dbg_node();
                self.dbg_nodes.push(format!(
                    "!{len} = !DIBasicType(name: \"usize\", size: 64, encoding: DW_ATE_unsigned)"
                ));
                let name = self.cx.display(ty);
                let id = self.dbg_composite(
                    &name,
                    16,
                    self.dbg_layout(ty).1,
                    vec![("ptr".into(), ptr, 0, 8), ("len".into(), len, 8, 8)],
                );
                self.dbg_types.insert(ty, id);
                return Some(id);
            }
            TyKind::Array(elem, n) => {
                let count = ty::const_generic::as_usize(&n)?.max(0) as u32;
                let element = self.dbg_type(elem, depth + 1)?;
                let total = self.dbg_layout(ty).0;
                let range = self.alloc_dbg_node();
                self.dbg_nodes
                    .push(format!("!{range} = !DISubrange(count: {count})"));
                let elements = self.alloc_dbg_node();
                self.dbg_nodes.push(format!("!{elements} = !{{!{range}}}"));
                let id = self.alloc_dbg_node();
                self.dbg_nodes.push(format!(
                    "!{id} = !DICompositeType(tag: DW_TAG_array_type, baseType: !{element}, \
                     size: {}, elements: !{elements})",
                    total * 8
                ));
                self.dbg_types.insert(ty, id);
                return Some(id);
            }
            TyKind::Tuple(elems) if !elems.is_empty() => {
                let total = self.dbg_layout(ty).0;
                let mut offset = 0u32;
                let mut members = Vec::new();
                for (index, field) in elems.iter().enumerate() {
                    let (size, align) = self.dbg_layout(*field);
                    offset = offset.next_multiple_of(align.max(1));
                    if let Some(node) = self.dbg_type(*field, depth + 1) {
                        members.push((index.to_string(), node, offset, size));
                    }
                    offset += size;
                }
                if members.len() != elems.len()
                    || offset.next_multiple_of(self.dbg_layout(ty).1.max(1)) != total
                {
                    return None;
                }
                let name = self.cx.display(ty);
                let id = self.dbg_composite(&name, total, self.dbg_layout(ty).1, members);
                self.dbg_types.insert(ty, id);
                return Some(id);
            }
            TyKind::Struct(def, _) => {
                let fields = ty::type_fields_of(self.cx, self.tables, self.struct_instances, ty);
                let field_types: Vec<_> = fields.iter().map(|(_, field)| *field).collect();
                let packed = self.tables.struct_packed.contains(&def);
                let (total, align) = self.dbg_layout(ty);
                let mut members = Vec::new();
                for (index, (name, field)) in fields.into_iter().enumerate() {
                    let offset = ty::layout::struct_field_offset(
                        self.tables,
                        self.cx,
                        &field_types,
                        packed,
                        index,
                    )?;
                    let (size, _) = self.dbg_layout(field);
                    if offset.checked_add(size)? > total {
                        return None;
                    }
                    if let Some(node) = self.dbg_type(field, depth + 1) {
                        members.push((name.to_string(), node, offset, size));
                    }
                }
                if members.is_empty() {
                    return None;
                }
                let name = self.defs.get(def).name.to_string();
                let id = self.dbg_composite(&name, total, align, members);
                self.dbg_types.insert(ty, id);
                return Some(id);
            }
            _ => {}
        }
        let (encoding, bits) = match self.cx.kind(ty) {
            TyKind::Bool => ("DW_ATE_boolean", 8),
            TyKind::Char => ("DW_ATE_UTF", 32),
            TyKind::Int(_) => ("DW_ATE_signed", self.dbg_layout(ty).0 * 8),
            TyKind::Uint(_) => ("DW_ATE_unsigned", self.dbg_layout(ty).0 * 8),
            TyKind::Float(_) => ("DW_ATE_float", self.dbg_layout(ty).0 * 8),
            _ => return None,
        };
        let name = self.cx.display(ty);
        let id = self.alloc_dbg_node();
        self.dbg_nodes.push(format!(
            "!{id} = !DIBasicType(name: \"{}\", size: {bits}, encoding: {encoding})",
            dbg_escape(&name)
        ));
        self.dbg_types.insert(ty, id);
        Some(id)
    }

    /// The `DILocation` id for a span under `sp` (deduplicated).
    fn dbg_loc(&mut self, sp: u64, target: span::Span) -> u64 {
        let lc = self.source_map.lookup(target.src, target.lo);
        // LLVM's `DILocation` column is limited to 65535 (`value for 'column'
        // too large, limit is 65535`), so a source column past it is clamped.
        // The line still identifies the statement; only the column is coarse.
        let column = lc.col.min(65_535);
        let key = (sp, lc.line, column);
        if let Some(&id) = self.dbg_locs.get(&key) {
            return id;
        }
        let id = self.alloc_dbg_node();
        self.dbg_nodes.push(format!(
            "!{id} = !DILocation(line: {}, column: {}, scope: !{sp})",
            lc.line, column
        ));
        self.dbg_locs.insert(key, id);
        id
    }

    /// Records the debug anchors for one emitted body (phase-08 §5.8).
    /// Regular bodies anchor at their definition span; closure bodies
    /// (`owner == DefId(u32::MAX)`, no definition identity) anchor at
    /// their first local's span, which comes from the closure source.
    pub(crate) fn record_dbg_region(&mut self, body: &MirBody) {
        let def_span = if (body.owner.0 as usize) < self.defs.len() {
            self.defs.get(body.owner).span
        } else if let Some(local) = body.locals.first() {
            local.span
        } else {
            return;
        };
        // The debugger shows the source name; the mangled name stays the linkage name
        // (rev 72). A lifted closure has no definition and keeps its codegen name.
        let display = if (body.owner.0 as usize) < self.defs.len() {
            self.defs.get(body.owner).name.to_string()
        } else {
            body.name.clone()
        };
        let sp = self.dbg_sp_for(&display, &body.name, def_span);
        let block_locs = body
            .blocks
            .iter()
            .enumerate()
            .map(|(index, _)| self.dbg_loc(sp, dbg_anchor(body, index, def_span)))
            .collect();
        // Rev 72: a `Stmt::Loc` marker gives the instructions after it their source
        // line, so a breakpoint or a step lands on a statement and not on the first
        // line of its block. The entry block starts at the function's own line.
        let mut block_locs: Vec<u64> = block_locs;
        if let Some(entry) = block_locs.get_mut(body.entry as usize) {
            *entry = self.dbg_loc(sp, def_span);
        }
        // Rev 73: every lexical scope that holds a statement is a `DILexicalBlock`, nested as
        // the marker's scope chain says, so a variable of an inner block shadows an outer
        // one of the same name and goes out of view with its block.
        let file = self.dbg_file(def_span.src);
        let mut scope_nodes: std::collections::HashMap<u32, u64> = std::collections::HashMap::new();
        let mut stmt_locs = Vec::with_capacity(body.blocks.len());
        for block in &body.blocks {
            let mut locs = Vec::with_capacity(block.stmts.len());
            for stmt in &block.stmts {
                locs.push(match stmt {
                    Stmt::Loc(span, chain) if span.src == def_span.src => {
                        let lc = self.source_map.lookup(span.src, span.lo);
                        let mut parent = sp;
                        for scope in chain {
                            parent = match scope_nodes.get(scope) {
                                Some(&node) => node,
                                None => {
                                    let node = self.alloc_dbg_node();
                                    self.dbg_nodes.push(format!(
                                        "!{node} = distinct !DILexicalBlock(scope: !{parent}, \
                                         file: !{file}, line: {}, column: {})",
                                        lc.line,
                                        lc.col.min(65_535)
                                    ));
                                    scope_nodes.insert(*scope, node);
                                    node
                                }
                            };
                        }
                        Some(self.dbg_loc(parent, *span))
                    }
                    _ => None,
                });
            }
            stmt_locs.push(locs);
        }
        // Rev 72: each named local with a scalar type is a debugger variable.
        let mut vars = Vec::new();
        for (index, decl) in body.locals.iter().enumerate() {
            let local = index as LocalId;
            if decl.name.starts_with('$')
                || decl.span.lo == decl.span.hi
                || decl.span.src != def_span.src
            {
                continue;
            }
            let Some(ty) = self.dbg_scalar_type(decl.ty) else {
                continue;
            };
            let line = self.source_map.lookup(decl.span.src, decl.span.lo).line;
            let arg = if index < body.arg_count {
                format!("arg: {}, ", index + 1)
            } else {
                String::new()
            };
            let scope = scope_nodes.get(&decl.scope).copied().unwrap_or(sp);
            let node = self.alloc_dbg_node();
            self.dbg_nodes.push(format!(
                "!{node} = !DILocalVariable(name: \"{}\", {arg}scope: !{scope}, file: !{file}, \
                 line: {line}, type: !{ty})",
                dbg_escape(&decl.name)
            ));
            let loc = self.dbg_loc(scope, decl.span);
            vars.push((local, node, loc, self.indirect.contains(&local)));
        }
        self.dbg_regions.push(DbgRegion {
            name: body.name.clone(),
            sp: Some(sp),
            block_locs,
            stmt_locs,
            vars,
        });
    }

    /// The generated entry has no source statements or locals. Its artificial line-zero
    /// scope lets LLVM preserve user locations when it inlines user main into this wrapper.
    pub(crate) fn record_dbg_entry_wrapper(&mut self, mir: &Mir) {
        if self.shared || mir.entry_body(self.defs).is_none() {
            return;
        }
        let (Some(cu), Some(subroutine)) = (self.dbg_cu, self.dbg_subroutine) else {
            return;
        };
        let file = self.alloc_dbg_node();
        self.dbg_nodes.push(format!(
            "!{file} = !DIFile(filename: \"<typednative-entry>\", directory: \".\")"
        ));
        let sp = self.alloc_dbg_node();
        self.dbg_nodes.push(format!(
            "!{sp} = distinct !DISubprogram(name: \"<TypedNative entry>\", linkageName: \"main\", \
             scope: !{file}, file: !{file}, line: 0, scopeLine: 0, type: !{subroutine}, \
             flags: DIFlagArtificial, spFlags: DISPFlagDefinition, unit: !{cu})"
        ));
        let location = self.alloc_dbg_node();
        self.dbg_nodes.push(format!(
            "!{location} = !DILocation(line: 0, column: 0, scope: !{sp})"
        ));
        self.dbg_regions.push(DbgRegion {
            name: "main".into(),
            sp: Some(sp),
            block_locs: vec![location],
            stmt_locs: Vec::new(),
            vars: Vec::new(),
        });
    }

    /// Phase-08 §5.8. Attribute insertion has shifted definition offsets.
    /// Match the emitted symbols in one forward pass instead of searching
    /// the module again for each function.
    pub(crate) fn apply_debug_info(&mut self) {
        let regions = std::mem::take(&mut self.dbg_regions);
        if regions.is_empty() {
            return;
        }
        let (body, declares) = attach_debug_info(&self.body, &regions);
        self.body = body;
        if declares {
            self.intrinsic_decls
                .insert("declare void @llvm.dbg.declare(metadata, metadata, metadata)".to_string());
        }
    }
}

fn attach_debug_info(source: &str, regions: &[DbgRegion]) -> (String, bool) {
    let by_name: HashMap<_, _> = regions
        .iter()
        .filter_map(|r| Some((r.name.as_str(), (r, r.sp?))))
        .collect();
    let mut out = String::with_capacity(source.len() + source.len() / 3);
    let mut declares = false;
    let mut lines = source.split_inclusive('\n');
    while let Some(line) = lines.next() {
        let region = line
            .strip_prefix("define ")
            .and_then(|def| def.split_once('@'))
            .and_then(|(_, symbol)| symbol.split_once('('))
            .and_then(|(name, _)| by_name.get(name));
        let Some(&(region, sp)) = region else {
            out.push_str(line);
            continue;
        };
        if let Some(at) = line.rfind(" {") {
            out.push_str(&line[..at]);
            let _ = write!(out, " !dbg !{sp}");
            out.push_str(&line[at..]);
        } else {
            out.push_str(line);
        }
        declares |= write_debug_body(&mut out, &mut lines, region);
    }
    (out, declares)
}

fn write_debug_body(
    out: &mut String,
    lines: &mut std::str::SplitInclusive<'_, char>,
    region: &DbgRegion,
) -> bool {
    let mut allocas = std::collections::HashSet::new();
    let mut alloca_end = None;
    let mut current = 0;
    let mut location = None;
    for line in lines {
        let content = line.trim_end_matches('\n');
        if content == "}" {
            out.push_str(line);
            break;
        }
        if let Some(marker) = content.strip_prefix("  ; @") {
            location = marker
                .strip_prefix("stmt ")
                .and_then(|n| n.parse::<usize>().ok())
                .and_then(|n| region.stmt_locs.get(current).and_then(|b| b.get(n)))
                .copied()
                .flatten()
                .or(location);
            continue;
        }
        if let Some(block) = bb_label(content) {
            current = block;
            location = region.block_locs.get(current).copied();
        }
        if !content.starts_with("  ") {
            out.push_str(line);
            continue;
        }
        out.push_str(content);
        if let Some(loc) = location.or_else(|| region.block_locs.get(current).copied()) {
            let _ = write!(out, ", !dbg !{loc}");
        }
        out.push_str(&line[content.len()..]);
        if current == 0 && !region.vars.is_empty() && content.contains(" = alloca ") {
            if let Some(name) = content.trim_start().split(' ').next() {
                allocas.insert(name);
            }
            alloca_end = Some(out.len());
        }
    }
    let Some(at) = alloca_end else { return false };
    let mut declares = String::new();
    for (local, variable, loc, indirect) in &region.vars {
        if allocas.contains(format!("%l{local}").as_str()) {
            let expression = if *indirect { "DW_OP_deref" } else { "" };
            let _ = writeln!(
                declares,
                "  call void @llvm.dbg.declare(metadata ptr %l{local}, \
                 metadata !{variable}, metadata !DIExpression({expression})), \
                 !dbg !{loc}"
            );
        }
    }
    // Only this function's tail moves, once, before the next one is appended.
    out.insert_str(at, &declares);
    !declares.is_empty()
}

/// The frozen per-block anchor: the block's first call-expression span,
/// else its first recorded storage-read span, else the function's
/// definition span.
fn dbg_anchor(body: &MirBody, index: usize, def_span: span::Span) -> span::Span {
    let block = &body.blocks[index];
    for stmt in &block.stmts {
        if let Stmt::Assign(_, Rvalue::Call { span, .. }) = stmt {
            return *span;
        }
    }
    let mut reads: Vec<(usize, usize, span::Span)> = body
        .read_spans
        .iter()
        .filter(|((block, _), _)| *block == index as u32)
        .flat_map(|((_, stmt), spans)| {
            spans
                .iter()
                .enumerate()
                .map(move |(i, (_, span))| (*stmt as usize, i, *span))
        })
        .collect();
    reads.sort_by_key(|(stmt, i, _)| (*stmt, *i));
    reads.first().map_or(def_span, |(_, _, span)| *span)
}

/// Rev 73: renames each user function's `tn_f<def>` symbol to `tn::<source name>` (with the
/// codegen suffix when two functions share a name), in the whole module and in the
/// `linkageName` of its subprogram. A debugger shows the linker's public name in a call
/// stack, so this is what makes a frame read `tn::main` instead of `tn_f124`.
pub(crate) fn readable_symbols(ir: &str, mir: &Mir, defs: &resolve::DefTable) -> String {
    let mut by_name: std::collections::HashMap<String, Vec<&str>> =
        std::collections::HashMap::new();
    for body in &mir.bodies {
        if (body.owner.0 as usize) < defs.len()
            && body.closure.is_none()
            && body.name.starts_with("tn_f")
        {
            by_name
                .entry(defs.get(body.owner).name.to_string())
                .or_default()
                .push(&body.name);
        }
    }
    let mut renames: std::collections::HashMap<&str, String> = std::collections::HashMap::new();
    for (name, symbols) in &by_name {
        for symbol in symbols {
            let readable = if symbols.len() == 1 {
                format!("tn::{name}")
            } else {
                format!("tn::{name}@{}", &symbol[4..])
            };
            renames.insert(symbol, readable);
        }
    }
    let mut out = String::with_capacity(ir.len() + 1024);
    let bytes = ir.as_bytes();
    // Copy the untouched spans in bulk. Large coroutine bodies contain
    // megabytes of instructions between references to MIR symbols.
    let mut copied = 0;
    for (index, _) in ir.match_indices("tn_f") {
        if index == 0 || index < copied {
            continue;
        }
        let before = bytes[index - 1];
        if !matches!(before, b'@' | b'"') {
            continue;
        }
        let mut end = index + 4;
        while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
            end += 1;
        }
        if let Some(readable) = renames.get(&ir[index..end]) {
            out.push_str(&ir[copied..index]);
            if before == b'@' {
                out.push('"');
            }
            out.push_str(readable);
            if before == b'@' {
                out.push('"');
            }
            copied = end;
        }
    }
    out.push_str(&ir[copied..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_locations_follow_exact_symbols_and_reset_between_blocks() {
        let region = DbgRegion {
            name: "tn_f1".into(),
            sp: Some(11),
            block_locs: vec![12, 13],
            stmt_locs: vec![vec![Some(14)]],
            vars: vec![(0, 15, 12, true), (1, 16, 12, false)],
        };
        let prefix = "define void @tn_f10() {
  ret void
}
";
        let input = format!(
            "{prefix}define i32 @tn_f1() nounwind {{
bb0:
  %l0 = alloca i32
  ; @stmt 0
  br label %bb1
bb1:
  ret i32 0
}}
"
        );
        let (ir, declares) = attach_debug_info(&input, &[region]);
        assert!(declares);
        assert_eq!(ir,format!("{prefix}define i32 @tn_f1() nounwind !dbg !11 {{
bb0:
  %l0 = alloca i32, !dbg !12
  call void @llvm.dbg.declare(metadata ptr %l0, metadata !15, metadata !DIExpression(DW_OP_deref)), !dbg !12
  br label %bb1, !dbg !14
bb1:
  ret i32 0, !dbg !13
}}
"));
        assert_eq!(attach_debug_info(&input, &[]), (input, false));
    }
}
