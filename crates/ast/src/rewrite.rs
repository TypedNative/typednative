//! Mutable rewrites over the AST (Phase 55 §2.2, I2).
//!
//! An item-level `for type` repeats its body once per element of its domain, and
//! every copy must be a complete, independent subtree: a node id identifies
//! exactly one node in the whole compilation, so two copies that shared one
//! would make `resolve` and the checker alias their per-id maps. [`Expansion`]
//! is that deep rewrite: it renumbers every node of the copy and, at the same
//! time, replaces the loop's type name with the element type.
//!
//! Replacing a *type name* by a type is the whole semantics of the item form
//! (§2.2 item 2: "with *name* replaced by the element"), which is why this runs
//! before resolution: the second resolution then sees ordinary declarations and
//! assigns their definitions. A declaration that binds the same name (a generic
//! parameter, or a nested `for type` loop) shadows the loop's name lexically, so
//! the traversal does not rewrite inside it.

use crate::node::{
    Attribute, AttributeArg, Block, ClassDecl, ClassMember, ConstDecl, ConstExpr, ConstValue,
    ContractClause, DistinctDecl, ElseResidual, Expr, ExprKind, ExtendBlock, FieldDecl, FieldInit,
    FnDecl, GenericParam, GlobalDecl, ImplementsDecl, InterfaceDecl, Item, ItemWhenDecl, MatchArm,
    MethodDecl, NodeId, Param, Pat, PatKind, PredicateExpr, StatePredicate, Stmt, StmtKind,
    TemplatePart, TypeRef, TypeRefKind, VariantDecl,
};
use symbol::Symbol;

/// A deep rewrite of one copy of an item-level block's body.
pub struct Expansion<'a> {
    /// The loop's type name.
    name: Symbol,
    /// The element type it is replaced by.
    replacement: &'a TypeRef,
    /// The next free node id. Every node visited takes one, so the copy is
    /// disjoint from the crate it is spliced into and from every other copy.
    next: &'a mut u32,
    /// True while a declaration that binds [`Self::name`] is in scope.
    shadowed: bool,
}

/// Repeats `body` with `name` replaced by `element`, renumbering every node.
pub fn expand_body(body: &mut [Item], name: Symbol, element: &TypeRef, next: &mut u32) {
    let mut expansion = Expansion {
        name,
        replacement: element,
        next,
        shadowed: false,
    };
    expansion.items(body);
}

impl Expansion<'_> {
    fn id(&mut self) -> NodeId {
        let id = NodeId(*self.next);
        *self.next += 1;
        id
    }

    fn items(&mut self, items: &mut [Item]) {
        for item in items {
            self.item(item);
        }
    }

    /// Runs `f` with the loop's name shadowed when `generics` binds it.
    fn scoped(&mut self, binds: bool, f: impl FnOnce(&mut Self)) {
        let saved = self.shadowed;
        self.shadowed |= binds;
        f(self);
        self.shadowed = saved;
    }

    fn binds(&self, generics: &[GenericParam]) -> bool {
        generics.iter().any(|param| param.name == self.name)
    }

    fn generics(&mut self, generics: &mut [GenericParam]) {
        for param in generics {
            param.id = self.id();
            for bound in &mut param.bounds {
                self.ty(bound);
            }
            if let Some(const_ty) = &mut param.const_ty {
                self.ty(const_ty);
            }
        }
    }

    fn item(&mut self, item: &mut Item) {
        match item {
            Item::Struct(decl) => {
                decl.id = self.id();
                self.attributes(&mut decl.attributes);
                let binds = self.binds(&decl.generics);
                self.scoped(binds, |this| {
                    this.generics(&mut decl.generics);
                    for field in &mut decl.fields {
                        this.field(field);
                    }
                    // S21: a struct's own methods are part of the declaration.
                    for method in &mut decl.methods {
                        this.method(method);
                    }
                });
            }
            Item::Enum(decl) => {
                decl.id = self.id();
                self.attributes(&mut decl.attributes);
                let binds = self.binds(&decl.generics);
                self.scoped(binds, |this| {
                    this.generics(&mut decl.generics);
                    for variant in &mut decl.variants {
                        this.variant(variant);
                    }
                });
            }
            Item::Fn(decl) => {
                decl.id = self.id();
                self.attributes(&mut decl.attributes);
                let binds = self.binds(&decl.generics);
                self.scoped(binds, |this| this.function(decl));
            }
            Item::Class(decl) => {
                decl.id = self.id();
                self.attributes(&mut decl.attributes);
                let binds = self.binds(&decl.generics);
                self.scoped(binds, |this| this.class(decl));
            }
            Item::Interface(decl) => {
                decl.id = self.id();
                let binds = self.binds(&decl.generics);
                self.scoped(binds, |this| this.interface(decl));
            }
            Item::Distinct(decl) => {
                decl.id = self.id();
                self.attributes(&mut decl.attributes);
                self.distinct(decl);
            }
            Item::Extend(decl) => {
                decl.id = self.id();
                let binds = self.binds(&decl.generics);
                self.scoped(binds, |this| this.extend(decl));
            }
            Item::Implements(decl) => {
                decl.id = self.id();
                self.implements(decl);
            }
            Item::Overload(decl) => decl.id = self.id(),
            Item::TypePredicate(decl) => {
                decl.id = self.id();
                let binds = self.binds(&decl.generics);
                self.scoped(binds, |this| {
                    this.generics(&mut decl.generics);
                    this.predicate(&mut decl.formula);
                });
            }
            Item::TypeAlias(decl) => {
                decl.id = self.id();
                self.ty(&mut decl.ty);
            }
            Item::Const(decl) => {
                decl.id = self.id();
                self.attributes(&mut decl.attributes);
                self.constant(decl);
            }
            Item::Global(decl) => {
                decl.id = self.id();
                self.attributes(&mut decl.attributes);
                self.global(decl);
            }
            Item::BuildInput(decl) => decl.id = self.id(),
            Item::BuildGenerator(decl) => {
                decl.id = self.id();
                // A `build generator` is rejected at an item-level block (I4,
                // E5508); the body is rewritten for completeness.
                self.items(&mut decl.body);
            }
            Item::Import(decl) => decl.id = self.id(),
            Item::CImport(decl) => decl.id = self.id(),
            Item::Export(decl) => {
                decl.id = self.id();
                self.item(&mut decl.item);
            }
            Item::Internal(decl) => {
                decl.id = self.id();
                self.item(&mut decl.item);
            }
            Item::ItemWhen(decl) => self.item_when(decl),
            Item::ForType(decl) => {
                decl.id = self.id();
                self.attributes(&mut decl.attrs);
                decl.name_id = self.id();
                for ty in &mut decl.types {
                    self.ty(ty);
                }
                // The loop's own name is not in scope in its domain, only in its
                // body; an inner `for type` that binds the same name shadows it.
                let binds = decl.binding == self.name;
                self.scoped(binds, |this| this.items(&mut decl.body));
            }
        }
    }

    fn item_when(&mut self, decl: &mut ItemWhenDecl) {
        decl.id = self.id();
        self.attributes(&mut decl.attrs);
        for (predicate, items, _) in &mut decl.arms {
            self.predicate(predicate);
            self.items(items);
        }
        if let Some((items, _)) = &mut decl.else_items {
            self.items(items);
        }
    }

    fn function(&mut self, decl: &mut FnDecl) {
        self.generics(&mut decl.generics);
        for param in &mut decl.params {
            self.param(param);
        }
        if let Some(ret) = &mut decl.ret {
            self.ty(ret);
        }
        if let Some(clause) = &mut decl.where_clause {
            self.predicate(clause);
        }
        for contract in &mut decl.contract {
            self.contract(contract);
        }
        self.block(&mut decl.body);
    }

    fn class(&mut self, decl: &mut ClassDecl) {
        self.generics(&mut decl.generics);
        if let Some(base) = &mut decl.base {
            self.ty(base);
        }
        for ty in &mut decl.interfaces {
            self.ty(ty);
        }
        for member in &mut decl.members {
            match member {
                ClassMember::Field(field) => self.field(field),
                ClassMember::Method(method) => self.method(method),
            }
        }
    }

    fn interface(&mut self, decl: &mut InterfaceDecl) {
        self.generics(&mut decl.generics);
        for ty in &mut decl.supers {
            self.ty(ty);
        }
        for method in &mut decl.methods {
            self.method(method);
        }
    }

    fn extend(&mut self, decl: &mut ExtendBlock) {
        self.generics(&mut decl.generics);
        self.ty(&mut decl.target);
        if let Some(clause) = &mut decl.where_clause {
            self.predicate(clause);
        }
        for method in &mut decl.methods {
            self.method(method);
        }
    }

    fn implements(&mut self, decl: &mut ImplementsDecl) {
        self.ty(&mut decl.ty);
        for ty in &mut decl.interfaces {
            self.ty(ty);
        }
        for method in &mut decl.methods {
            self.method(method);
        }
    }

    fn method(&mut self, decl: &mut MethodDecl) {
        decl.id = self.id();
        self.attributes(&mut decl.attributes);
        let binds = self.binds(&decl.generics);
        self.scoped(binds, |this| {
            this.generics(&mut decl.generics);
            for param in &mut decl.params {
                this.param(param);
            }
            if let Some(ret) = &mut decl.ret {
                this.ty(ret);
            }
            if let Some(clause) = &mut decl.where_clause {
                this.predicate(clause);
            }
            if let Some(body) = &mut decl.body {
                this.block(body);
            }
        });
    }

    fn field(&mut self, decl: &mut FieldDecl) {
        decl.id = self.id();
        self.attributes(&mut decl.attributes);
        self.ty(&mut decl.ty);
    }

    fn variant(&mut self, decl: &mut VariantDecl) {
        decl.id = self.id();
        self.attributes(&mut decl.attributes);
        for ty in &mut decl.payload {
            self.ty(ty);
        }
    }

    fn distinct(&mut self, decl: &mut DistinctDecl) {
        self.ty(&mut decl.base);
    }

    fn param(&mut self, param: &mut Param) {
        param.id = self.id();
        self.ty(&mut param.ty);
    }

    fn constant(&mut self, decl: &mut ConstDecl) {
        if let Some(ty) = &mut decl.ty {
            self.ty(ty);
        }
        if let Some(init) = &mut decl.init {
            self.expr(init);
        }
    }

    fn global(&mut self, decl: &mut GlobalDecl) {
        if let Some(ty) = &mut decl.ty {
            self.ty(ty);
        }
        if let Some(init) = &mut decl.init {
            self.expr(init);
        }
    }

    fn contract(&mut self, clause: &mut ContractClause) {
        clause.id = self.id();
        let StatePredicate { name_node, .. } = &mut clause.pred;
        *name_node = self.id();
    }

    fn attributes(&mut self, attributes: &mut [Attribute]) {
        for attribute in attributes {
            attribute.id = self.id();
            for arg in &mut attribute.args {
                match arg {
                    AttributeArg::Positional(value) => self.const_value(value),
                    AttributeArg::Named { value, .. } => self.const_value(value),
                }
            }
        }
    }

    fn const_value(&mut self, value: &mut ConstValue) {
        if let ConstValue::Type(ty) = value {
            self.ty(ty);
        }
    }

    /// Renumbers a type and replaces the loop's name by the element type.
    fn ty(&mut self, ty: &mut TypeRef) {
        ty.id = self.id();
        if !self.shadowed && self.is_loop_name(ty) {
            // The occurrence keeps its own span: a diagnostic about the element
            // should point at the `T` the source wrote.
            ty.kind = self.replacement.kind.clone();
        }
        match &mut ty.kind {
            TypeRefKind::Path { segments } => {
                for segment in segments {
                    for arg in &mut segment.args {
                        self.ty(arg);
                    }
                }
            }
            TypeRefKind::Tuple(elements) => {
                for element in elements {
                    self.ty(element);
                }
            }
            TypeRefKind::Array { elem, len } => {
                self.ty(elem);
                self.const_expr(len);
            }
            TypeRefKind::Slice(elem)
            | TypeRefKind::Optional(elem)
            | TypeRefKind::PackExpansion(elem) => self.ty(elem),
            TypeRefKind::Func { params, ret, .. } => {
                for param in params {
                    self.ty(param);
                }
                self.ty(ret);
            }
            TypeRefKind::Const(value) => self.const_expr(value),
            TypeRefKind::Access { ty, .. } => self.ty(ty),
            TypeRefKind::Error => {}
        }
    }

    /// The element type spelled as an expression: a nominal type is its
    /// constructor name (`T(0)`, `T { .. }`), anything else a type receiver.
    fn element_expr(&mut self, span: span::Span) -> Expr {
        let simple = match &self.replacement.kind {
            TypeRefKind::Path { segments }
                if segments.len() == 1 && segments[0].args.is_empty() =>
            {
                Some(segments[0].name.clone())
            }
            _ => None,
        };
        let kind = match simple {
            Some(name) => ExprKind::Path(name),
            None => {
                let mut ty = self.replacement.clone();
                self.ty(&mut ty);
                ExprKind::TypeRef(Box::new(ty))
            }
        };
        Expr {
            id: self.id(),
            span,
            kind,
        }
    }

    /// The element type's name as a bare symbol, for the positions that hold a
    /// single segment (a struct literal's or a struct pattern's path).
    fn element_name(&self) -> Option<Symbol> {
        match &self.replacement.kind {
            TypeRefKind::Path { segments }
                if segments.len() == 1 && segments[0].args.is_empty() =>
            {
                Some(segments[0].name.clone())
            }
            _ => None,
        }
    }

    fn is_loop_name(&self, ty: &TypeRef) -> bool {
        match &ty.kind {
            TypeRefKind::Path { segments } => {
                segments.len() == 1 && segments[0].args.is_empty() && segments[0].name == self.name
            }
            _ => false,
        }
    }

    fn const_expr(&mut self, value: &mut ConstExpr) {
        value.id = self.id();
        if let Some((operand, _)) = &mut value.meta {
            self.ty(operand);
        }
    }

    fn block(&mut self, block: &mut Block) {
        block.id = self.id();
        for stmt in &mut block.stmts {
            self.stmt(stmt);
        }
    }

    fn stmt(&mut self, stmt: &mut Stmt) {
        stmt.id = self.id();
        match &mut stmt.kind {
            StmtKind::Let {
                ty,
                init,
                attributes,
                pat,
                ..
            } => {
                if let Some(ty) = ty {
                    self.ty(ty);
                }
                if let Some(init) = init {
                    self.expr(init);
                }
                self.attributes(attributes);
                if let Some(pat) = pat {
                    self.pat(pat);
                }
            }
            StmtKind::Expr(expr) => self.expr(expr),
            StmtKind::Item(item) => self.item(item),
            StmtKind::If { cond, then, els } => {
                self.expr(cond);
                self.block(then);
                if let Some(els) = els {
                    self.stmt(els);
                }
            }
            StmtKind::IfLet {
                pat,
                scrutinee,
                then,
                els,
            } => {
                self.pat(pat);
                self.expr(scrutinee);
                self.block(then);
                if let Some(els) = els {
                    self.stmt(els);
                }
            }
            StmtKind::Match { scrutinee, arms } => {
                self.expr(scrutinee);
                self.arms(arms);
            }
            StmtKind::While { cond, body } => {
                self.expr(cond);
                self.block(body);
            }
            StmtKind::WhileLet {
                pat,
                scrutinee,
                body,
            } => {
                self.pat(pat);
                self.expr(scrutinee);
                self.block(body);
            }
            StmtKind::Region { body }
            | StmtKind::Concurrent { body }
            | StmtKind::Spawn { body } => self.block(body),
            StmtKind::Parallel { body, options, .. } => {
                self.block(body);
                for option in [
                    &mut options.workers,
                    &mut options.require,
                    &mut options.grainsize,
                    &mut options.on,
                ]
                .into_iter()
                .flatten()
                {
                    self.expr(option);
                }
            }
            StmtKind::Join | StmtKind::Break | StmtKind::Continue => {}
            StmtKind::For {
                iter, body, pat, ..
            } => {
                self.expr(iter);
                self.block(body);
                if let Some(pat) = pat {
                    self.pat(pat);
                }
            }
            StmtKind::ForType {
                name_id,
                binding,
                types,
                body,
                ..
            } => {
                *name_id = self.id();
                for ty in types {
                    self.ty(ty);
                }
                let binds = *binding == self.name;
                self.scoped(binds, |this| this.block(body));
            }
            StmtKind::ForField {
                name_id, of, body, ..
            } => {
                *name_id = self.id();
                self.ty(of);
                self.block(body);
            }
            StmtKind::ForItem {
                name_id, of, body, ..
            } => {
                *name_id = self.id();
                self.expr(of);
                self.block(body);
            }
            StmtKind::Return(value) => {
                if let Some(value) = value {
                    self.expr(value);
                }
            }
            StmtKind::When { arms, else_block } => {
                for (predicate, block) in arms {
                    self.predicate(predicate);
                    self.block(block);
                }
                if let Some(block) = else_block {
                    self.block(block);
                }
            }
        }
    }

    fn arms(&mut self, arms: &mut [MatchArm]) {
        for MatchArm {
            pat, guard, body, ..
        } in arms
        {
            self.pat(pat);
            if let Some(guard) = guard {
                self.expr(guard);
            }
            self.block(body);
        }
    }

    fn expr(&mut self, expr: &mut Expr) {
        expr.id = self.id();
        // Phase 55 §2.2 item 2: the loop's name denotes the element here too.
        // Outside a type annotation, `T` is spelled as the element's constructor
        // name (`T(0)`, `T { .. }`, `T.Variant`) or as a type receiver
        // (`Box<i32>.typeid()`), which is what the replacement produces.
        if let ExprKind::Path(name) = &expr.kind {
            if !self.shadowed && *name == self.name {
                let replacement = self.element_expr(expr.span);
                *expr = replacement;
                return;
            }
        }
        match &mut expr.kind {
            ExprKind::Literal(_)
            | ExprKind::Path(_)
            | ExprKind::ContextualVariant { .. }
            | ExprKind::Error => {}
            ExprKind::Binary { lhs, rhs, .. } => {
                self.expr(lhs);
                self.expr(rhs);
            }
            ExprKind::Unary { operand, .. }
            | ExprKind::Move(operand)
            | ExprKind::Await(operand) => self.expr(operand),
            ExprKind::ParallelFor { lowered, .. } => self.expr(lowered),
            ExprKind::Call { callee, args } => {
                self.expr(callee);
                for arg in args {
                    self.expr(arg);
                }
            }
            ExprKind::Arg { value, .. } => self.expr(value),
            ExprKind::TypeRef(ty) => self.ty(ty),
            ExprKind::Field { base, .. } => self.expr(base),
            ExprKind::Index { base, index } => {
                self.expr(base);
                self.expr(index);
            }
            ExprKind::Projection { base, handle } => {
                self.expr(base);
                self.expr(handle);
            }
            ExprKind::StructLit { path, fields, .. } => {
                if !self.shadowed && *path == self.name {
                    if let Some(name) = self.element_name() {
                        *path = name;
                    }
                }
                for field in fields {
                    self.field_init(field);
                }
            }
            ExprKind::VariantStructLit { base, fields, .. } => {
                self.expr(base);
                for field in fields {
                    self.field_init(field);
                }
            }
            ExprKind::Template { parts } => {
                for part in parts {
                    if let TemplatePart::Interp(expr) = part {
                        self.expr(expr);
                    }
                }
            }
            ExprKind::Is { scrutinee, ty } => {
                self.expr(scrutinee);
                self.ty(ty);
            }
            ExprKind::TryElse { operand, residual } => {
                self.expr(operand);
                match residual {
                    ElseResidual::Return => {}
                    ElseResidual::Bind { id, body, .. } => {
                        *id = self.id();
                        self.block(body);
                    }
                    ElseResidual::Fallback(value) => self.expr(value),
                }
            }
            ExprKind::Closure { params, ret, body } => {
                for param in params {
                    self.param(param);
                }
                if let Some(ret) = ret {
                    self.ty(ret);
                }
                self.block(body);
            }
            ExprKind::Tuple(items) | ExprKind::Array(items) => {
                for item in items {
                    self.expr(item);
                }
            }
            ExprKind::ArrayRepeat { value, count } => {
                self.expr(value);
                self.expr(count);
            }
            ExprKind::Block(block) => self.block(block),
            ExprKind::If { cond, then, els } => {
                self.expr(cond);
                self.block(then);
                if let Some(els) = els {
                    self.expr(els);
                }
            }
            ExprKind::Match { scrutinee, arms } => {
                self.expr(scrutinee);
                self.arms(arms);
            }
            ExprKind::ResultCtor { value, .. } => self.expr(value),
            ExprKind::Range { start, end, .. } => {
                if let Some(start) = start {
                    self.expr(start);
                }
                if let Some(end) = end {
                    self.expr(end);
                }
            }
            ExprKind::Assign { target, value, .. } => {
                self.expr(target);
                self.expr(value);
            }
        }
    }

    fn field_init(&mut self, field: &mut FieldInit) {
        if let Some(value) = &mut field.value {
            self.expr(value);
        }
    }

    fn pat(&mut self, pat: &mut Pat) {
        pat.id = self.id();
        match &mut pat.kind {
            PatKind::Wild | PatKind::None | PatKind::Binding { .. } | PatKind::Literal(_) => {}
            PatKind::Result { sub, .. } => self.pat(sub),
            PatKind::Tuple(subs) | PatKind::Or(subs) => {
                for sub in subs {
                    self.pat(sub);
                }
            }
            PatKind::Struct { path, fields, .. } => {
                if !self.shadowed && *path == self.name {
                    if let Some(name) = self.element_name() {
                        *path = name;
                    }
                }
                for (_, sub) in fields {
                    if let Some(sub) = sub {
                        self.pat(sub);
                    }
                }
            }
            PatKind::Enum { args, .. } => {
                for sub in args {
                    self.pat(sub);
                }
            }
            PatKind::Range { .. } => {}
        }
    }

    fn predicate(&mut self, predicate: &mut PredicateExpr) {
        match predicate {
            PredicateExpr::Property { ty, .. } | PredicateExpr::Compare { ty, .. } => self.ty(ty),
            PredicateExpr::Satisfies { ty, iface, .. } => {
                self.ty(ty);
                self.ty(iface);
            }
            PredicateExpr::ConstCompare { left, right, .. } => {
                self.ty(left);
                self.ty(right);
            }
            PredicateExpr::Apply { args, .. } => {
                for arg in args {
                    self.ty(arg);
                }
            }
            PredicateExpr::Literal { .. } | PredicateExpr::Target { .. } => {}
            PredicateExpr::Not(inner, _) | PredicateExpr::Paren(inner, _) => self.predicate(inner),
            PredicateExpr::And(a, b, _) | PredicateExpr::Or(a, b, _) => {
                self.predicate(a);
                self.predicate(b);
            }
        }
    }
}
