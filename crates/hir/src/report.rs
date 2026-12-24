//! HIR reporting: textual dump and expression types (pure move from `lib.rs`).

use ty::TyId;

use crate::data::{Expr, Hir, Stmt};

/// Renders a compact, deterministic textual dump of HIR (for `--emit-hir`).
pub fn dump(hir: &Hir) -> String {
    let mut out = String::new();
    for function in &hir.functions {
        out.push_str(&format!("function {}\n", function.def.0));
        for local in &function.body.locals {
            out.push_str(&format!(
                "  local {} {}: {}\n",
                local.id, local.name, local.ty.0
            ));
        }
        dump_stmts(&function.body.stmts, 1, &mut out);
    }
    out
}

fn indent(level: usize) -> String {
    "    ".repeat(level)
}

fn dump_stmts(stmts: &[Stmt], level: usize, out: &mut String) {
    for stmt in stmts {
        out.push_str(&indent(level));
        match stmt {
            Stmt::Let { local, init } => {
                out.push_str(&format!(
                    "let {} = {}\n",
                    local,
                    init.as_ref().map(expr_kind).unwrap_or("_")
                ));
            }
            // Phase 47 §24: the region's lexical phase boundary.
            Stmt::Join => out.push_str("join;\n"),
            // Phase 47 §4: the structured async scope, and the resolved spawn.
            Stmt::Concurrent { body } => {
                out.push_str("concurrent\n");
                dump_stmts(body, level + 1, out);
            }
            Stmt::Spawn { body, .. } => {
                out.push_str("spawn\n");
                dump_stmts(body, level + 1, out);
            }
            Stmt::Assign { .. } => out.push_str("assign\n"),
            Stmt::Expr(expr) => out.push_str(&format!("{}\n", expr_kind(expr))),
            Stmt::If { then, els, .. } => {
                out.push_str("if\n");
                dump_stmts(then, level + 1, out);
                if !els.is_empty() {
                    out.push_str(&indent(level));
                    out.push_str("else\n");
                    dump_stmts(els, level + 1, out);
                }
            }
            Stmt::Loop { body, kind } => {
                out.push_str(&format!("loop {:?}\n", kind));
                dump_stmts(body, level + 1, out);
            }
            Stmt::Block(body) => {
                out.push_str("block\n");
                dump_stmts(body, level + 1, out);
            }
            Stmt::Region { body, .. } => {
                out.push_str("region\n");
                dump_stmts(body, level + 1, out);
            }
            Stmt::Parallel { body, .. } => {
                out.push_str("parallel\n");
                dump_stmts(body, level + 1, out);
            }
            Stmt::ForTypePack { body, .. } => {
                out.push_str("comptime-for-pack\n");
                dump_stmts(body, level + 1, out);
            }
            Stmt::ForTypeFields { body, .. } => {
                out.push_str("comptime-for-fields\n");
                dump_stmts(body, level + 1, out);
            }
            Stmt::InstanceExpansion { instance, body, .. } => {
                out.push_str(&format!("instance {instance}\n"));
                dump_stmts(body, level + 1, out);
            }
            Stmt::ForTypeInterfaces { body, .. } => {
                out.push_str("comptime-for-interfaces\n");
                dump_stmts(body, level + 1, out);
            }
            Stmt::ForTypeGenericArgs { body, .. } => {
                out.push_str("comptime-for-generic-args\n");
                dump_stmts(body, level + 1, out);
            }
            Stmt::ForTypeElements { body, .. } => {
                out.push_str("comptime-for-elements\n");
                dump_stmts(body, level + 1, out);
            }
            Stmt::Break => out.push_str("break\n"),
            Stmt::Continue => out.push_str("continue\n"),
            Stmt::Return(_) => out.push_str("return\n"),
            Stmt::When { arms, else_block } => {
                out.push_str("when\n");
                for (_, body) in arms {
                    dump_stmts(body, level + 1, out);
                }
                if !else_block.is_empty() {
                    out.push_str(&indent(level));
                    out.push_str("else\n");
                    dump_stmts(else_block, level + 1, out);
                }
            }
        }
    }
}

fn expr_kind(expr: &Expr) -> &'static str {
    match expr {
        Expr::ArrayLen(_, _) | Expr::Const(_, _) => "const",
        Expr::Local(..) => "local",
        Expr::Global(..) => "global",
        Expr::Static(..) => "static",
        Expr::Binary { .. } => "binary",
        Expr::Unary { .. } => "unary",
        Expr::Field { .. } => "field",
        Expr::Index { .. } => "index",
        Expr::SliceTail { .. } => "slice-tail",
        Expr::SliceRange { .. } => "slice-range",
        Expr::Call { .. } => "call",
        Expr::StructCtor { .. } => "struct-ctor",
        Expr::VecCtor { .. } => "vec-ctor",
        Expr::VecSwizzle { .. } => "vec-swizzle",
        Expr::VecBinOp { .. } => "vec-binop",
        Expr::VecReduceAdd { .. } => "vec-reduce-add",
        Expr::FloatSqrt { .. } => "float-sqrt",
        Expr::MatCtor { .. } => "mat-ctor",
        Expr::MatColumn { .. } => "mat-column",
        Expr::MathUnary { .. } => "math-unary",
        Expr::MathBinary { .. } => "math-binary",
        Expr::SimdCompare { .. } => "simd-compare",
        Expr::SimdSelect { .. } => "simd-select",
        Expr::SimdReduce { .. } => "simd-reduce",
        Expr::MaskTest { .. } => "mask-test",
        Expr::SimdLoad { .. } => "simd-load",
        Expr::SimdStore { .. } => "simd-store",
        Expr::Gather { .. } => "gather",
        Expr::Scatter { .. } => "scatter",
        Expr::AddressOf { .. } => "address-of",
        Expr::Place { .. } => "place",
        Expr::CompileError { .. } => "compile_error",
        Expr::Loaned { .. } => "loaned",
        Expr::LayoutOf { .. } => "layout-of",
        Expr::TypeIdOf { .. } => "typeid-of",
        Expr::TypeNameOf { .. } => "type-name-of",
        Expr::PackAccess { .. } => "pack-access",
        Expr::TypeMeta { .. } => "type-meta",
        Expr::TypeInfo { .. } => "type-info",
        Expr::PublicRequired { .. } => "public-required",
        Expr::Reflection { .. } => "reflection",
        Expr::Distinct { .. } => "distinct",
        Expr::RawRead { .. } => "raw-read",
        Expr::RawWrite { .. } => "raw-write",
        Expr::IndexUnchecked { .. } => "index-unchecked",
        Expr::PtrFromAddress { .. } => "ptr-from-address",
        Expr::PtrAddress { .. } => "ptr-address",
        Expr::TryCast { .. } => "try-cast",
        Expr::WrappingCast { .. } => "wrapping-cast",
        Expr::SaturatingCast { .. } => "saturating-cast",
        Expr::RoundCast { .. } => "round-cast",
        Expr::PtrRead { .. } => "ptr-read",
        Expr::PtrWrite { .. } => "ptr-write",
        Expr::PtrOffset { .. } => "ptr-offset",
        Expr::Pin { .. } => "pin",
        Expr::Relocate { .. } => "relocate",
        Expr::MemCopy { .. } => "mem-copy",
        Expr::DropRange { .. } => "drop-range",
        Expr::SliceFromParts { .. } => "slice-from-parts",
        Expr::ColumnAlloc { .. } => "column-alloc",
        Expr::IndexSet { .. } => "index-set",
        Expr::ColumnPush { .. } => "column-push",
        Expr::StringClone { .. } => "string-clone",
        Expr::Convert { .. } => "convert",
        Expr::Saturating { .. } => "saturating",
        Expr::Wrapping { .. } => "wrapping",
        // Phase 47 §35.2: the recognized cancellation checkpoint.
        Expr::CancelCheck { .. } => "cancel-check",
        Expr::Array { .. } => "array",
        Expr::ArrayRepeat { .. } => "array",
        Expr::Tuple { .. } => "tuple",
        Expr::TupleField { .. } => "tuple-field",
        Expr::InterfaceCtor { .. } => "interface-ctor",
        Expr::MaybeCtor { .. } => "optional-ctor",
        Expr::ResultCtor { .. } => "result-ctor",
        Expr::EnumCtor { .. } => "enum-ctor",
        Expr::Format { .. } => "format",
        Expr::HasVariant { .. } => "has-variant",
        Expr::Payload { .. } => "payload",
        Expr::Len { .. } => "len",
        Expr::ReadElement { .. } => "read-element",
        Expr::Range { .. } => "range",
        Expr::Is { .. } => "is",
        Expr::TryElse { .. } => "try-else",
        Expr::Closure { .. } => "closure",
        Expr::ParallelFor { .. } => "parallel for",
        Expr::ParallelSlot { .. } => "parallel slot",
        Expr::ParallelWorkers { .. } => "parallel workers",
        Expr::FnRef { .. } => "fn-ref",
        Expr::EnvLoad { .. } => "env-load",
        Expr::EnvStore { .. } => "env-store",
        Expr::Await { .. } => "await",
        Expr::Move { .. } => "move",
        Expr::Assign { .. } => "assign",
        Expr::Block { .. } => "block",
        Expr::Error(_) => "error",
        Expr::Atomic { .. } => "atomic",
        Expr::CriticalSection { .. } => "critical-section",
        Expr::UnknownBox { .. } => "unknown-box",
        Expr::UnknownPayload { .. } => "unknown-payload",
    }
}

/// Static type recorded on any expression node.
pub fn expr_type(expr: &Expr) -> TyId {
    match expr {
        Expr::ArrayLen(_, ty)
        | Expr::Const(_, ty)
        | Expr::Local(_, ty, _)
        | Expr::Global(_, ty, _)
        | Expr::Static(_, ty, _)
        | Expr::Binary { ty, .. }
        | Expr::Atomic { ty, .. }
        | Expr::CriticalSection { ty, .. }
        | Expr::Unary { ty, .. }
        | Expr::Field { ty, .. }
        | Expr::Index { ty, .. }
        | Expr::SliceTail { ty, .. }
        | Expr::SliceRange { ty, .. }
        | Expr::Call { ty, .. }
        | Expr::StructCtor { ty, .. }
        | Expr::VecCtor { ty, .. }
        | Expr::VecSwizzle { ty, .. }
        | Expr::VecBinOp { ty, .. }
        | Expr::VecReduceAdd { ty, .. }
        | Expr::FloatSqrt { ty, .. }
        | Expr::MatCtor { ty, .. }
        | Expr::MatColumn { ty, .. }
        | Expr::MathUnary { ty, .. }
        | Expr::MathBinary { ty, .. }
        | Expr::SimdCompare { ty, .. }
        | Expr::SimdSelect { ty, .. }
        | Expr::SimdReduce { ty, .. }
        | Expr::MaskTest { ty, .. }
        | Expr::SimdLoad { ty, .. }
        | Expr::SimdStore { ty, .. }
        | Expr::Gather { ty, .. }
        | Expr::Scatter { ty, .. }
        | Expr::AddressOf { ty, .. }
        | Expr::Place { ty, .. }
        | Expr::CompileError { ty, .. }
        | Expr::Loaned { ty, .. }
        | Expr::LayoutOf { ty, .. }
        | Expr::TypeIdOf { ty, .. }
        | Expr::TypeNameOf { ty, .. }
        | Expr::PackAccess { ty }
        | Expr::TypeMeta { ty, .. }
        | Expr::TypeInfo { ty, .. }
        | Expr::PublicRequired { ty, .. }
        | Expr::Reflection { ty, .. }
        | Expr::Distinct { ty, .. }
        | Expr::RawRead { ty, .. }
        | Expr::RawWrite { ty, .. }
        | Expr::IndexUnchecked { ty, .. }
        | Expr::PtrFromAddress { ty, .. }
        | Expr::PtrAddress { ty, .. }
        | Expr::TryCast { ty, .. }
        | Expr::WrappingCast { ty, .. }
        | Expr::SaturatingCast { ty, .. }
        | Expr::RoundCast { ty, .. }
        | Expr::PtrRead { ty, .. }
        | Expr::PtrWrite { ty, .. }
        | Expr::PtrOffset { ty, .. }
        | Expr::Pin { ty, .. }
        | Expr::Relocate { ty, .. }
        | Expr::MemCopy { ty, .. }
        | Expr::DropRange { ty, .. }
        | Expr::SliceFromParts { ty, .. }
        | Expr::ColumnAlloc { ty, .. }
        | Expr::IndexSet { ty, .. }
        | Expr::ColumnPush { ty, .. }
        | Expr::StringClone { ty, .. }
        | Expr::Convert { ty, .. }
        | Expr::Saturating { ty, .. }
        | Expr::Wrapping { ty, .. }
        | Expr::CancelCheck { ty, .. }
        | Expr::Array { ty, .. }
        | Expr::ArrayRepeat { ty, .. }
        | Expr::Tuple { ty, .. }
        | Expr::TupleField { ty, .. }
        | Expr::InterfaceCtor { ty, .. }
        | Expr::MaybeCtor { ty, .. }
        | Expr::ResultCtor { ty, .. }
        | Expr::EnumCtor { ty, .. }
        | Expr::Format { ty, .. }
        | Expr::HasVariant { ty, .. }
        | Expr::Payload { ty, .. }
        | Expr::UnknownBox { ty, .. }
        | Expr::UnknownPayload { ty, .. }
        | Expr::Len { ty, .. }
        | Expr::ReadElement { ty, .. }
        | Expr::Range { ty, .. }
        | Expr::Is { ty, .. }
        | Expr::TryElse { ty, .. }
        | Expr::Closure { ty, .. }
        | Expr::ParallelFor { ty, .. }
        | Expr::ParallelSlot { ty, .. }
        | Expr::ParallelWorkers { ty, .. }
        | Expr::FnRef { ty, .. }
        | Expr::EnvLoad { ty, .. }
        | Expr::EnvStore { ty, .. }
        | Expr::Await { ty, .. }
        | Expr::Move { ty, .. }
        | Expr::Assign { ty, .. }
        | Expr::Block { ty, .. }
        | Expr::Error(ty) => *ty,
    }
}
