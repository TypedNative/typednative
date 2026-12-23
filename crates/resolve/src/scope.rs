//! Module scopes and the resolver (pure move from `lib.rs`).

use std::collections::{HashMap, HashSet};

use ast::*;
use diag::Diagnostic;
use span::{BytePos, SourceId, Span};
use symbol::{sym, Symbol};

use super::modules::{ExportMap, ImportTarget, ModuleId, ModulePath};
use super::table::{DefId, DefKind, DefTable, ModulePackages, Resolution, PRELUDE_TYPES};

/// The top-level lexical environment of one module: its own declarations, its
/// direct import bindings, and the names it exports (Phase 43).
#[derive(Default)]
pub(crate) struct ModuleScope {
    pub(crate) types: HashMap<Symbol, DefId>,
    pub(crate) values: HashMap<Symbol, DefId>,
    /// Phase 48 I2: locally declared named extensions (`extension Name for R`).
    /// Extensions have their own namespace; a name gives declaration identity
    /// but does not put the declaration in the type or value namespace.
    pub(crate) extensions: HashMap<Symbol, DefId>,
    /// Phase 42 Layer A: the module's own `type predicate` declarations, so a
    /// duplicate in one module is E0203 (CR-resolve-11). The global
    /// `Resolution::predicate_defs` remains the lookup `Apply` uses.
    pub(crate) predicates: HashMap<Symbol, DefId>,
    pub(crate) imports: HashMap<Symbol, ImportTarget>,
    pub(crate) exports: ExportMap,
}

pub(crate) struct Resolver {
    pub(crate) defs: DefTable,
    pub(crate) res: Resolution,
    pub(crate) errors: Vec<Diagnostic>,
    pub(crate) value_scopes: Vec<HashMap<Symbol, DefId>>,
    pub(crate) type_scopes: Vec<HashMap<Symbol, DefId>>,
    /// Prelude/language-core names, visible in every module.
    pub(crate) prelude_types: HashMap<Symbol, DefId>,
    pub(crate) prelude_values: HashMap<Symbol, DefId>,
    /// Per-module top-level scopes, indexed by `ModuleId`.
    pub(crate) module_scopes: Vec<ModuleScope>,
    /// The module whose items/imports are currently being resolved.
    pub(crate) current_module: usize,
    /// Maps each known source file to the module it defines.
    pub(crate) source_module: HashMap<SourceId, ModuleId>,
    /// Known module paths, for fully-qualified paths that name a module
    /// directly without an `import` (Phase 43 §51).
    pub(crate) module_lookup: HashMap<ModulePath, ModuleId>,
    /// Logical paths of the modules, indexed by `ModuleId` (diagnostics only).
    pub(crate) module_paths: Vec<ModulePath>,
    /// Source file of each module, indexed by `ModuleId` (Phase 48 I2
    /// activation bookkeeping).
    pub(crate) module_sources: Vec<SourceId>,
    /// Package identity per module (Phase 44 `internal` visibility).
    pub(crate) packages: ModulePackages,
    pub(crate) defined_items: HashSet<NodeId>,
    /// Module-local type aliases `(module, name) -> target` (Phase 03 rev 31).
    pub(crate) type_aliases: HashMap<(usize, Symbol), TypeRef>,
    /// Alias names being expanded, to stop a cycle.
    pub(crate) alias_stack: Vec<Symbol>,
    /// The `meta function` currently having its body resolved (Phase 42).
    pub(crate) current_meta_fn: Option<DefId>,
    /// The selected `--target-triple`, if any (Phase 49 §3.8). It selects the
    /// width of the target-dependent `c_*` C integer aliases seeded into the
    /// prelude; `None`/an empty value means the host profile.
    pub(crate) target_triple: Option<String>,
    pub(crate) src: SourceId,
}

impl Resolver {
    pub(crate) fn new(src: SourceId) -> Resolver {
        Resolver {
            defs: DefTable::default(),
            res: Resolution::default(),
            errors: Vec::new(),
            value_scopes: Vec::new(),
            type_scopes: Vec::new(),
            prelude_types: HashMap::new(),
            prelude_values: HashMap::new(),
            module_scopes: vec![ModuleScope::default()],
            current_module: 0,
            source_module: HashMap::new(),
            module_lookup: HashMap::new(),
            module_paths: Vec::new(),
            module_sources: Vec::new(),
            packages: ModulePackages::single(),
            defined_items: HashSet::new(),
            type_aliases: HashMap::new(),
            alias_stack: Vec::new(),
            current_meta_fn: None,
            target_triple: None,
            src,
        }
    }

    pub(crate) fn scope(&self) -> &ModuleScope {
        &self.module_scopes[self.current_module]
    }

    pub(crate) fn scope_mut(&mut self) -> &mut ModuleScope {
        let current = self.current_module;
        &mut self.module_scopes[current]
    }

    pub(crate) fn dummy_span(&self) -> Span {
        Span::new(self.src, BytePos(0), BytePos(0))
    }

    // -- prelude -----------------------------------------------------------

    pub(crate) fn seed_prelude(&mut self) {
        let span = self.dummy_span();
        for name in PRELUDE_TYPES {
            let def = self
                .defs
                .alloc(DefKind::BuiltinType, sym(name), span, span, None, None);
            self.prelude_types.insert(sym(name), def);
        }
        // Phase 49 §3.8/§6.6 (Table 3.8): the target-correct C integer aliases.
        self.seed_c_int_aliases();
        // The registered set (CR-resolve-04): `table::PRELUDE_BUILTIN_VALUES`
        // is the single list, and `prelude::check_seeded_builtin_values`
        // fails the build when a name is seeded without registration.
        for name in crate::table::PRELUDE_BUILTIN_VALUES {
            let def = self
                .defs
                .alloc(DefKind::BuiltinFn, sym(name), span, span, None, None);
            self.prelude_values.insert(sym(name), def);
        }

        let result = self.prelude_types[&sym("Result")];
        let ok = self.defs.alloc(
            DefKind::BuiltinVariant,
            sym("Ok"),
            span,
            span,
            Some(result),
            Some(0),
        );
        let err = self.defs.alloc(
            DefKind::BuiltinVariant,
            sym("Err"),
            span,
            span,
            Some(result),
            Some(1),
        );
        self.prelude_values.insert(sym("Ok"), ok);
        self.prelude_values.insert(sym("Err"), err);

        // `none`: the empty `Optional` value.
        let none = self
            .defs
            .alloc(DefKind::BuiltinVariant, sym("none"), span, span, None, None);
        self.prelude_values.insert(sym("none"), none);

        // `undefined`: the user-facing `Uninitialized` lifecycle state
        // (Phase 45, frozen decision 4) — a value, never an `Optional`.
        let undefined = self.defs.alloc(
            DefKind::BuiltinVariant,
            sym("undefined"),
            span,
            span,
            None,
            None,
        );
        self.prelude_values.insert(sym("undefined"), undefined);
    }

    /// Phase 49 §3.8/§6.6 (Table 3.8): seed the **target-correct C integer
    /// aliases** (`c_int`, `c_long`, `c_size_t`, `c_char`, …) into the prelude.
    ///
    /// Each alias resolves to the concrete scalar the selected target profile
    /// gives it (Table 3.8), so a `translate-c` binding that spells `c_long`
    /// keeps the correct width on every supported target instead of baking one
    /// profile's width into the generated source. `c_long`/`c_ulong` are the
    /// only aliases that differ between the two v1 profiles (LLP64 vs LP64);
    /// every other C integer type has one width on both.
    fn seed_c_int_aliases(&mut self) {
        // An unsupported target (which the FFI boundary rejects with E4909)
        // still needs a width so the rest of the program resolves; fall back to
        // the host profile rather than leaving the aliases unnameable.
        let profile = pkg::native::TargetAbi::of_triple(self.target_triple.as_deref())
            .or_else(pkg::native::TargetAbi::host);
        let lp64 = matches!(
            profile,
            Some(pkg::native::TargetAbi::LinuxGnu | pkg::native::TargetAbi::LinuxMusl)
        );
        let aliases: &[(&str, &str)] = &[
            ("c_char", "i8"),
            ("c_schar", "i8"),
            ("c_uchar", "u8"),
            ("c_short", "i16"),
            ("c_ushort", "u16"),
            ("c_int", "i32"),
            ("c_uint", "u32"),
            ("c_long", if lp64 { "i64" } else { "i32" }),
            ("c_ulong", if lp64 { "u64" } else { "u32" }),
            ("c_longlong", "i64"),
            ("c_ulonglong", "u64"),
            ("c_size_t", "usize"),
            ("c_ptrdiff_t", "isize"),
        ];
        for (alias, concrete) in aliases {
            if let Some(def) = self.prelude_types.get(&sym(concrete)).copied() {
                self.prelude_types.insert(sym(alias), def);
            }
        }
    }

    pub(crate) fn insert_type(&mut self, name: Symbol, def: DefId, span: Span) {
        let previous = self
            .scope()
            .types
            .get(&name)
            .or_else(|| self.prelude_types.get(&name))
            .copied();
        if let Some(prev) = previous {
            let diag = self.redefinition_diagnostic("type", &name, prev, span);
            self.errors.push(diag);
            return;
        }
        self.scope_mut().types.insert(name, def);
    }

    /// The **E0203** for a module-level name that is already bound. A name
    /// that collides with a built-in or prelude definition says so (A02-09): a
    /// user function named `clamp` is not "defined multiple times" when the
    /// first definition is the built-in `clamp`. The code is unchanged (the
    /// prelude is not redefinable, Phase 02 §5.4/§11.2).
    fn redefinition_diagnostic(
        &self,
        namespace: &str,
        name: &Symbol,
        prev: DefId,
        span: Span,
    ) -> Diagnostic {
        let prev_def = self.defs.get(prev);
        if matches!(
            prev_def.kind,
            DefKind::BuiltinType | DefKind::BuiltinFn | DefKind::BuiltinVariant
        ) {
            return Diagnostic::error(
                "E0203",
                format!("the {namespace} name `{name}` collides with the built-in name `{name}`"),
            )
            .with_primary(span, "built-in names cannot be redefined at module level");
        }
        Diagnostic::error(
            "E0203",
            format!("the {namespace} name `{name}` is defined multiple times"),
        )
        .with_primary(span, "redefined here")
        .with_note(
            Diagnostic::note("previous definition")
                .with_primary(prev_def.span, "first defined here"),
        )
    }

    pub(crate) fn insert_value(&mut self, name: Symbol, def: DefId, span: Span) {
        let previous = self
            .scope()
            .values
            .get(&name)
            .or_else(|| self.prelude_values.get(&name))
            .copied();
        if let Some(prev) = previous {
            let diag = self.redefinition_diagnostic("value", &name, prev, span);
            self.errors.push(diag);
            return;
        }
        self.scope_mut().values.insert(name, def);
    }

    /// Binds a declaration's generic parameters into the current type scope.
    /// A parameter whose definition was already allocated by
    /// `define_generics` (a hoisted nominal declaration, Phase 50 I4) is
    /// reused so every reference sees one `Param` identity. Returns the
    /// parameter definitions in declaration order.
    pub(crate) fn bind_generics(&mut self, generics: &mut [GenericParam]) -> Vec<DefId> {
        let mut out = Vec::with_capacity(generics.len());
        let mut seen: HashMap<Symbol, Span> = HashMap::new();
        for generic in generics.iter_mut() {
            let def = match self.res.node_def.get(&generic.id).copied() {
                Some(def) if self.defs.get(def).kind == DefKind::GenericParam => def,
                _ => {
                    let def = self.defs.alloc(
                        DefKind::GenericParam,
                        generic.name.clone(),
                        generic.span,
                        generic.span,
                        None,
                        None,
                    );
                    self.res.node_def.insert(generic.id, def);
                    def
                }
            };
            if generic.is_pack {
                self.res.pack_params.insert(def);
            }
            if generic.const_ty.is_some() {
                self.res.const_params.insert(def);
            }
            // Phase 02 §6 (**E0203**): a generic-parameter list is **one** scope,
            // so a name repeated inside it (`<T, T>`) is a duplicate definition.
            if let Some(previous) = seen.get(&generic.name).copied() {
                self.errors.push(
                    Diagnostic::error(
                        "E0203",
                        format!("the type parameter `{}` is bound twice", generic.name),
                    )
                    .with_primary(generic.span, "duplicate parameter")
                    .with_note(
                        Diagnostic::note("previous definition")
                            .with_primary(previous, "first bound here"),
                    ),
                );
            } else {
                seen.insert(generic.name.clone(), generic.span);
            }
            self.type_scopes
                .last_mut()
                .unwrap()
                .insert(generic.name.clone(), def);
            out.push(def);
        }
        // Bind every parameter before resolving any bound, so a bound may
        // reference a sibling parameter declared later (`<R: Reader<E>, E>`).
        for generic in generics.iter_mut() {
            for bound in &mut generic.bounds {
                self.resolve_type(bound);
            }
        }
        out
    }

    /// Allocates the generic parameter definitions of a nominal declaration
    /// without binding them into any scope (Phase 50 I4). Hoisting calls this
    /// so an `implements` block can bind the receiver's parameters by name
    /// before the declaration's own item is resolved; `bind_generics` then
    /// reuses the same definitions.
    pub(crate) fn define_generics(&mut self, generics: &[GenericParam]) -> Vec<DefId> {
        let mut out = Vec::with_capacity(generics.len());
        for generic in generics {
            let def = self.defs.alloc(
                DefKind::GenericParam,
                generic.name.clone(),
                generic.span,
                generic.span,
                None,
                None,
            );
            self.res.node_def.insert(generic.id, def);
            if generic.is_pack {
                self.res.pack_params.insert(def);
            }
            if generic.const_ty.is_some() {
                self.res.const_params.insert(def);
            }
            out.push(def);
        }
        out
    }

    pub(crate) fn define_local(
        &mut self,
        name: &Symbol,
        span: Span,
        name_span: Span,
        is_param: bool,
    ) -> DefId {
        let kind = if is_param {
            DefKind::Param
        } else {
            DefKind::Local
        };
        self.define_binding(name, span, name_span, kind)
    }

    /// Records one resolved use for the editor's use index (LSP F0a).
    pub(crate) fn record_use(
        &mut self,
        def: DefId,
        node: ast::NodeId,
        span: Span,
        exact: bool,
        kind: crate::UseKind,
    ) {
        self.record_use_with(def, node, span, exact, kind, false);
    }

    /// Records a use whose binding may be an explicit import alias
    /// (`import a.b.Name as N;`). The alias map is keyed by the importing
    /// source and the local spelling (Phase 02 rev 9).
    pub(crate) fn record_use_for_name(
        &mut self,
        def: DefId,
        node: ast::NodeId,
        span: Span,
        exact: bool,
        kind: crate::UseKind,
        name: &Symbol,
    ) {
        let via_alias = self
            .res
            .explicit_aliases
            .get(&(span.src, name.clone()))
            .copied()
            == Some(def);
        self.record_use_with(def, node, span, exact, kind, via_alias);
    }

    fn record_use_with(
        &mut self,
        def: DefId,
        node: ast::NodeId,
        span: Span,
        exact: bool,
        kind: crate::UseKind,
        via_alias: bool,
    ) {
        self.res.uses.push(crate::UseSite {
            def,
            node,
            span,
            exact,
            kind,
            via_alias,
        });
    }

    /// Allocates a value binding of the given kind and inserts it into the
    /// current value scope.
    pub(crate) fn define_binding(
        &mut self,
        name: &Symbol,
        span: Span,
        name_span: Span,
        kind: DefKind,
    ) -> DefId {
        let def = self
            .defs
            .alloc(kind, name.clone(), span, name_span, None, None);
        self.value_scopes
            .last_mut()
            .unwrap()
            .insert(name.clone(), def);
        def
    }

    /// Binds one parameter of a parameter list, which Phase 02 §6 treats as
    /// **one** scope: a name repeated inside the list is a duplicate definition
    /// (**E0203**, with a note on the previous definition). Shadowing between
    /// scopes, and a repeated `let` in a block, stay allowed — this is only
    /// *within* one list. `seen` is that list's own map.
    pub(crate) fn bind_param(
        &mut self,
        seen: &mut HashMap<Symbol, Span>,
        name: &Symbol,
        span: Span,
        name_span: Span,
    ) -> DefId {
        if let Some(previous) = seen.get(name).copied() {
            self.errors.push(
                Diagnostic::error("E0203", format!("the parameter `{name}` is bound twice"))
                    .with_primary(name_span, "duplicate parameter")
                    .with_note(
                        Diagnostic::note("previous definition")
                            .with_primary(previous, "first bound here"),
                    ),
            );
        } else {
            seen.insert(name.clone(), name_span);
        }
        let def = self
            .defs
            .alloc(DefKind::Param, name.clone(), span, name_span, None, None);
        self.value_scopes
            .last_mut()
            .unwrap()
            .insert(name.clone(), def);
        def
    }

    // -- types -------------------------------------------------------------

    pub(crate) fn lookup_type(&self, name: &Symbol) -> Option<DefId> {
        for scope in self.type_scopes.iter().rev() {
            if let Some(&def) = scope.get(name) {
                return Some(def);
            }
        }
        let module = self.scope();
        if let Some(&def) = module.types.get(name) {
            return Some(def);
        }
        if let Some(ImportTarget::Def(def)) = module.imports.get(name) {
            return Some(*def);
        }
        self.prelude_types.get(name).copied()
    }

    pub(crate) fn lookup_value(&self, name: &Symbol) -> Option<DefId> {
        for scope in self.value_scopes.iter().rev() {
            if let Some(&def) = scope.get(name) {
                return Some(def);
            }
        }
        let module = self.scope();
        if let Some(&def) = module.values.get(name) {
            return Some(def);
        }
        if let Some(ImportTarget::Def(def)) = module.imports.get(name) {
            return Some(*def);
        }
        self.prelude_values.get(name).copied()
    }

    /// Phase 48 I2: a bare extension name visible in the current module — its
    /// own named extension or an explicitly imported one (including aliases).
    /// Extension names live in their own namespace, so this is consulted after
    /// the value and type namespaces.
    pub(crate) fn lookup_extension(&self, name: &Symbol) -> Option<DefId> {
        if let Some(&def) = self.scope().extensions.get(name) {
            return Some(def);
        }
        if let Some(ImportTarget::Def(def)) = self.scope().imports.get(name) {
            if self.defs.get(*def).kind == DefKind::Extension {
                return Some(*def);
            }
        }
        None
    }

    /// The module a direct import name is bound to, if any (for `m.Item`).
    pub(crate) fn imported_module(&self, name: &Symbol) -> Option<ModuleId> {
        match self.scope().imports.get(name) {
            Some(ImportTarget::Module(id)) => Some(*id),
            _ => None,
        }
    }

    /// The module named by a fully-qualified prefix. Unlike an import binding,
    /// a fully-qualified path names the module directly, so no import of the
    /// prefix is required (Phase 43 §51).
    pub(crate) fn module_for_prefix(&self, prefix: &[Symbol]) -> Option<ModuleId> {
        let path = ModulePath::new(prefix.iter().cloned());
        self.module_lookup.get(&path).copied()
    }

    /// Resolves `name` against a directly imported module's exports. Reports
    /// **E4305** when the name is owned but not exported, and **E0201/E0202**
    /// when it is absent. Visibility is non-transitive: only `module`'s own
    /// exported declarations are consulted, never its imports.
    pub(crate) fn module_item(
        &mut self,
        module: ModuleId,
        name: &Symbol,
        span: Span,
        want_type: bool,
    ) -> Option<DefId> {
        let scope = &self.module_scopes[module.0 as usize];
        if let Some(def) = scope.exports.get(name) {
            return Some(def);
        }
        // Phase 48 I2: a named extension is importable only when exported
        // (checked above). A non-exported extension named through the module is
        // **E4806**; it is usable qualified only in its declaring module. Only
        // value/qualification contexts consult extensions — never type paths.
        let non_exported_ext = if want_type {
            None
        } else {
            scope.extensions.get(name).copied()
        };
        if let Some(def) = non_exported_ext {
            let definition = self.defs.get(def);
            let ext_name = definition.name.clone();
            let definition_span = definition.span;
            self.errors.push(
                Diagnostic::error(
                    "E4806",
                    format!(
                        "extension `{ext_name}` is not accessible in module `{}`",
                        self.module_path(module)
                    ),
                )
                .with_primary(span, "extension is not exported by its module")
                .with_note(
                    Diagnostic::note(format!(
                        "`{ext_name}` is not exported; a non-exported extension is usable \
                         qualified only in its declaring module"
                    ))
                    .with_primary(definition_span, "declared here"),
                ),
            );
            return Some(def);
        }
        let owned = scope
            .types
            .get(name)
            .or_else(|| scope.values.get(name))
            .copied();
        if let Some(def) = owned {
            if self.res.internal.contains(&def) {
                let caller = self.packages.of(self.current_module);
                let owner = self.packages.of(module.0 as usize);
                if caller == owner {
                    return Some(def);
                }
                let definition = self.defs.get(def);
                let name = definition.name.clone();
                let definition_span = definition.span;
                let owner_name = self.packages.name(owner);
                self.errors.push(
                    Diagnostic::error(
                        "E4416",
                        format!("`{name}` is `internal` to package `{owner_name}`"),
                    )
                    .with_primary(span, "used outside its package")
                    .with_note(
                        Diagnostic::note("declared here")
                            .with_primary(definition_span, "`internal` declaration"),
                    ),
                );
                return None;
            }
            let definition = self.defs.get(def);
            self.errors.push(
                Diagnostic::error(
                    "E4305",
                    format!(
                        "`{}` is not exported by module `{}`",
                        name,
                        self.module_path(module)
                    ),
                )
                .with_primary(span, "not visible outside its module")
                .with_note(
                    Diagnostic::note("defined here").with_primary(definition.span, "not exported"),
                ),
            );
            // A43-07: the declaration exists, so bind it anyway. Returning
            // None left the import unbound and the use produced a second,
            // cascading "cannot find value" (E0201) for one mistake; the
            // compilation still stops on E4305.
            return Some(def);
        }
        let (code, message) = if want_type {
            ("E0202", format!("cannot find type `{name}`"))
        } else {
            ("E0201", format!("cannot find value `{name}` in this scope"))
        };
        self.errors
            .push(Diagnostic::error(code, message).with_primary(span, "not found in this scope"));
        None
    }

    pub(crate) fn module_path(&self, module: ModuleId) -> String {
        match self.module_paths.get(module.0 as usize) {
            Some(path) => path.to_string(),
            None => format!("<module {}>", module.0),
        }
    }

    // -- expressions -------------------------------------------------------
}
