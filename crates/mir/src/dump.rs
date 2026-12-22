//! MIR textual dump (pure move from `lib.rs`).
//!
//! The form is the canonical one phase-06 §5.8 specifies: `fn <name>(<args>):`
//! with `%local` names and **structural** type spellings. No `DefId`/`TyId`
//! allocation index appears, so an edit elsewhere does not rewrite every line
//! and a `.expected` sidecar can be a snapshot oracle (CR-mir-07).

use hir::Const;
use resolve::{DefId, DefTable};
use ty::{TyCtx, TyId};

use crate::data::{Mir, Operand, Rvalue, Stmt, StorageRef, Terminator};
use crate::ident::{def_path, type_key};

/// The stable-spelling context for one dump.
struct Ctx<'a> {
    cx: &'a TyCtx,
    defs: &'a DefTable,
}

impl Ctx<'_> {
    fn ty(&self, ty: TyId) -> String {
        type_key(self.cx, self.defs, ty)
    }

    fn def(&self, def: DefId) -> String {
        def_path(self.defs, def)
    }
}

/// Renders a deterministic, canonical textual dump of MIR (for `--emit-mir`).
pub fn dump(mir: &Mir, cx: &TyCtx, defs: &DefTable) -> String {
    let ctx = Ctx { cx, defs };
    let mut out = String::new();
    for body in &mir.bodies {
        let owner = match body.key.substs_fp {
            _ if body.closure.is_some() => body.name.clone(),
            0 => ctx.def(body.owner),
            fp => format!("{}#{fp:016x}", ctx.def(body.owner)),
        };
        let args: Vec<String> = body
            .locals
            .iter()
            .take(body.arg_count)
            .map(|local| format!("{}: {}", local.name, ctx.ty(local.ty)))
            .collect();
        out.push_str(&format!("fn {owner}({}):\n", args.join(", ")));
        for local in &body.locals {
            out.push_str(&format!(
                "  local %{} {}: {}\n",
                local.id,
                local.name,
                ctx.ty(local.ty)
            ));
        }
        for access in &body.access {
            out.push_str(&format!(
                "  access %{}: base %{} ({:?})\n",
                access.local, access.base, access.kind
            ));
        }
        for (index, block) in body.blocks.iter().enumerate() {
            out.push_str(&format!("  bb{index}:\n"));
            for stmt in &block.stmts {
                out.push_str(&format!("    {}\n", stmt_text(stmt, &ctx)));
            }
            out.push_str(&format!("    {}\n", term_text(&block.term)));
        }
    }
    out
}

fn operand_text(operand: &Operand) -> String {
    match operand {
        Operand::Copy(local) => format!("%{local}"),
        Operand::Move(local) => format!("move %{local}"),
        Operand::Const(Const::Int(v), _) => format!("{v}"),
        Operand::Const(Const::Bool(v), _) => format!("{v}"),
        Operand::Const(Const::Str(s), _) => format!("\"{s}\""),
        Operand::Const(Const::Char(c), _) => format!("'{c}'"),
        Operand::Const(Const::Float(v), _) => format!("{v}"),
        Operand::Const(Const::Unit, _) => "()".to_string(),
        Operand::Const(Const::Undef, _) => "undefined".to_string(),
    }
}

fn stmt_text(stmt: &Stmt, ctx: &Ctx) -> String {
    match stmt {
        Stmt::AsyncScopeExit(op) => format!("async_scope_exit {}", operand_text(op)),
        Stmt::AsyncSpawn(op) => format!("async_spawn {}", operand_text(op)),
        Stmt::Assign(local, rvalue) => format!("%{local} = {}", rvalue_text(rvalue, ctx)),
        Stmt::StoreField { base, field, value } => {
            format!("%{base}.{} = {}", ctx.def(*field), operand_text(value))
        }
        Stmt::StoreTupleField { base, index, value } => {
            format!("%{base}.{index} = {}", operand_text(value))
        }
        Stmt::StoreEnv {
            index,
            by_ref,
            value,
        } => format!(
            "env[{index}]{} = {}",
            if *by_ref { " (by-ref)" } else { "" },
            operand_text(value)
        ),
        Stmt::GlobalStore { def, value } => {
            format!("g{} = {}", ctx.def(*def), operand_text(value))
        }
        Stmt::StaticStore { id, value } => format!("{} = {}", id.name, operand_text(value)),
        Stmt::StorageLive(local) => format!("StorageLive(%{local})"),
        Stmt::StorageDead(local) => format!("StorageDead(%{local})"),
        Stmt::Drop(local) => format!("Drop(%{local})"),
        Stmt::DropOld(local) => format!("DropOld(%{local})"),
        Stmt::DropIfFlag { local, flag, .. } => format!("DropIfFlag(%{local}, flag %{flag})"),
        Stmt::ReadAccess(local, id) => format!("ReadAccess(%{local}, #{id})"),
        Stmt::WriteAccess(local, id) => format!("WriteAccess(%{local}, #{id})"),
        Stmt::EndAccess(id) => format!("EndAccess(#{id})"),
        Stmt::Alloc { local, .. } => format!("Alloc(%{local})"),
        Stmt::ResolveStorage(local, kind) => format!("ResolveStorage(%{local}, {kind:?})"),
        Stmt::RegionEnter => "RegionEnter".to_string(),
        Stmt::RegionExit => "RegionExit".to_string(),
        // Phase 47 §5: the region's executor request rides the region marker, so
        // `--emit-mir` shows what the region asked for.
        Stmt::ParallelEnter { iteration, request } => format!(
            "ParallelEnter(iteration = {iteration}, workers = {:?}, grainsize = {:?}, require = {})",
            request.workers, request.grainsize, request.require
        ),
        Stmt::ParallelExit => "ParallelExit".to_string(),
        Stmt::ScopeEnd(local) => format!("scope_end(%{local})"),
        Stmt::ParallelNode { canonical_id } => format!("ParallelNode(N{canonical_id})"),
        // Phase 47 §24: the region's lexical phase boundary (`join;`).
        Stmt::ParallelPhase => "ParallelPhase".to_string(),
        // Phase 47 §35.2: the recognized cancellation checkpoint.
        Stmt::CancelCheck => "CancelCheck".to_string(),
        // Phase 47 §4.1: the resolved surface spawn.
        Stmt::Spawn { kind } => format!("Spawn({kind:?})"),
        Stmt::Loc(..) => "loc".to_string(),
        Stmt::BeginLoan(id) => format!("begin_loan({id})"),
        Stmt::Nop => "nop".to_string(),
    }
}

fn rvalue_text(rvalue: &Rvalue, ctx: &Ctx) -> String {
    match rvalue {
        Rvalue::AsyncPoll { task } => format!("async_poll {}", operand_text(task)),
        Rvalue::AsyncTake { task, .. } => format!("async_take {}", operand_text(task)),
        Rvalue::AsyncRun { task, .. } => format!("async_run {}", operand_text(task)),
        Rvalue::CaptureTake { index, .. } => format!("capture_take({index})"),
        Rvalue::AsyncScopeEnter => "async_scope_enter".into(),
        Rvalue::Use(op) => operand_text(op),
        Rvalue::GlobalLoad { def, .. } => format!("global({})", ctx.def(*def)),
        Rvalue::GlobalAddr { def, .. } => format!("global_addr({})", ctx.def(*def)),
        Rvalue::PlaceFromPtr { ptr, .. } => {
            format!("place_from_ptr({})", operand_text(ptr))
        }
        Rvalue::StaticLoad { id, .. } => format!("static({})", ctx.def(id.def)),
        Rvalue::Binary(op, a, b) => format!("{op:?}({}, {})", operand_text(a), operand_text(b)),
        Rvalue::Unary(op, a) => format!("{op:?}({})", operand_text(a)),
        Rvalue::Field(op, field, _) => {
            format!("Field({}, {})", operand_text(op), ctx.def(*field))
        }
        Rvalue::MoveField { base, path, .. } => {
            let fields: Vec<String> = path.iter().map(|f| ctx.def(*f)).collect();
            format!("MoveField({}, [{}])", operand_text(base), fields.join(", "))
        }
        Rvalue::MovePayload { base, index, .. } => {
            format!("MovePayload({}, {index})", operand_text(base))
        }
        Rvalue::MoveIndex { base, index, .. } => {
            format!("MoveIndex({}, {index})", operand_text(base))
        }
        Rvalue::Index(a, b, _) => format!("Index({}, {})", operand_text(a), operand_text(b)),
        Rvalue::Call { def, args, .. } => {
            let parts: Vec<String> = args.iter().map(operand_text).collect();
            format!("Call({}, [{}])", ctx.def(*def), parts.join(", "))
        }
        Rvalue::Print(op) => format!("Print({})", operand_text(op)),
        Rvalue::Println(op) => format!("Println({})", operand_text(op)),
        Rvalue::StructCtor { def, args, .. } => {
            let parts: Vec<String> = args.iter().map(operand_text).collect();
            format!("Struct({}, [{}])", ctx.def(*def), parts.join(", "))
        }
        Rvalue::ArrayCtor { elems, .. } => {
            let parts: Vec<String> = elems.iter().map(operand_text).collect();
            format!("Array([{}])", parts.join(", "))
        }
        Rvalue::ArrayRepeat { value, count, .. } => {
            format!("ArrayRepeat({}, {count})", operand_text(value))
        }
        Rvalue::TupleCtor { elems, .. } => {
            let parts: Vec<String> = elems.iter().map(operand_text).collect();
            format!("Tuple([{}])", parts.join(", "))
        }
        Rvalue::VectorCtor { args, splat, .. } => {
            let parts: Vec<String> = args.iter().map(operand_text).collect();
            format!("VecCtor(splat={splat}, [{}])", parts.join(", "))
        }
        Rvalue::VectorBinOp {
            op,
            lhs,
            rhs,
            splat,
            ..
        } => {
            format!(
                "VecBinOp({op:?}, {}, {}, {splat:?})",
                operand_text(lhs),
                operand_text(rhs)
            )
        }
        Rvalue::VectorSwizzle { value, lanes, .. } => {
            format!("VecSwizzle({}, {lanes:?})", operand_text(value))
        }
        Rvalue::VectorReduceAdd { value, .. } => {
            format!("VecReduceAdd({})", operand_text(value))
        }
        Rvalue::FloatSqrt { value, .. } => format!("Fsqrt({})", operand_text(value)),
        Rvalue::IntWrap { value, .. } => format!("IntWrap({})", operand_text(value)),
        Rvalue::FloatToInt { value, .. } => format!("FloatToInt({})", operand_text(value)),
        Rvalue::FloatResize { value, .. } => format!("FloatResize({})", operand_text(value)),
        Rvalue::IntToFloat { value, .. } => format!("IntToFloat({})", operand_text(value)),
        Rvalue::InterfaceData { value, .. } => format!("InterfaceData({})", operand_text(value)),
        Rvalue::MatrixCtor { cols, .. } => {
            let parts: Vec<String> = cols.iter().map(operand_text).collect();
            format!("MatCtor([{}])", parts.join(", "))
        }
        Rvalue::MatrixColumn { value, index, .. } => {
            format!("MatColumn({}, {index})", operand_text(value))
        }
        Rvalue::MathUnary { op, value, .. } => {
            format!("Math.{}({})", op.mnemonic(), operand_text(value))
        }
        Rvalue::MathBinary { op, lhs, rhs, .. } => {
            format!(
                "Math.{}({}, {})",
                op.mnemonic(),
                operand_text(lhs),
                operand_text(rhs)
            )
        }
        Rvalue::SimdCompare { op, lhs, rhs, .. } => {
            format!(
                "SimdCmp({op:?}, {}, {})",
                operand_text(lhs),
                operand_text(rhs)
            )
        }
        Rvalue::SimdSelect { mask, a, b, .. } => {
            format!(
                "SimdSelect({}, {}, {})",
                operand_text(mask),
                operand_text(a),
                operand_text(b)
            )
        }
        Rvalue::SimdReduce { op, value, .. } => {
            format!("SimdReduce({op:?}, {})", operand_text(value))
        }
        Rvalue::MaskTest { op, value, .. } => {
            format!("MaskTest({op:?}, {})", operand_text(value))
        }
        Rvalue::SimdLoad { slice, index, .. } => {
            format!("SimdLoad({}, {})", operand_text(slice), operand_text(index))
        }
        Rvalue::SimdStore {
            slice,
            index,
            value,
            ..
        } => {
            format!(
                "SimdStore({}, {}, {})",
                operand_text(slice),
                operand_text(index),
                operand_text(value)
            )
        }
        Rvalue::AddressOf(op) => format!("AddressOf({})", operand_text(op)),
        Rvalue::PlaceAddr { base, path } => format!(
            "PlaceAddr({}, [{}])",
            operand_text(base),
            path.iter()
                .map(|(f, _)| ctx.def(*f))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Rvalue::IndexAddr {
            base,
            index,
            unchecked,
        } => format!(
            "index_addr{}({}, {})",
            if *unchecked { "_unchecked" } else { "" },
            operand_text(base),
            operand_text(index)
        ),
        Rvalue::StorageAddr { target } => {
            let symbol = match target {
                StorageRef::Global(g) => g.symbol(),
                StorageRef::Static(id) => id.name.clone(),
            };
            format!("StorageAddr({symbol})")
        }
        Rvalue::Gather { slice, indices, .. } => {
            format!("Gather({}, {})", operand_text(slice), operand_text(indices))
        }
        Rvalue::Scatter {
            slice,
            indices,
            values,
            ..
        } => {
            format!(
                "Scatter({}, {}, {})",
                operand_text(slice),
                operand_text(indices),
                operand_text(values)
            )
        }
        Rvalue::LayoutOf { of, is_align } => {
            format!(
                "{}({})",
                if *is_align { "align_of" } else { "size_of" },
                ctx.ty(*of)
            )
        }
        Rvalue::TypeIdOf { of } => format!("typeid_of({})", ctx.ty(*of)),
        Rvalue::TypeNameOf { of } => format!("type_name_of({})", ctx.ty(*of)),
        Rvalue::TypeMeta {
            of,
            field,
            index,
            arg_index,
            name,
        } => {
            format!(
                "typemeta{}({}, {}, {}, {:?})",
                field,
                ctx.ty(*of),
                index,
                arg_index,
                name
            )
        }
        Rvalue::TypeInfo { of, .. } => format!("typeinfo({})", ctx.ty(*of)),
        Rvalue::Reflection { of, .. } => format!("reflection({})", ctx.ty(*of)),
        Rvalue::IndexUnchecked(base, index, _) => {
            format!(
                "IndexUnchecked({}, {})",
                operand_text(base),
                operand_text(index)
            )
        }
        Rvalue::RawRead { of, addr } => {
            format!("raw_read({}, {})", ctx.ty(*of), operand_text(addr))
        }
        Rvalue::RawWrite { of, addr, value } => format!(
            "raw_write({}, {}, {})",
            ctx.ty(*of),
            operand_text(addr),
            operand_text(value)
        ),
        Rvalue::IntToPtr { addr } => format!("int_to_ptr({})", operand_text(addr)),
        Rvalue::PtrToInt { value } => format!("ptr_to_int({})", operand_text(value)),
        Rvalue::PtrRead { value, .. } => format!("ptr_read({})", operand_text(value)),
        Rvalue::Atomic {
            op,
            place,
            value,
            order,
            ..
        } => format!(
            "atomic_{:?}({}, {:?}{})",
            op,
            operand_text(place),
            order,
            value
                .as_ref()
                .map(|value| format!(", {}", operand_text(value)))
                .unwrap_or_default()
        ),
        Rvalue::CriticalSection {
            base,
            closure,
            write,
            policy,
            ..
        } => format!(
            "critical_section({}, {}{}{})",
            operand_text(base),
            operand_text(closure),
            if *write { ", write" } else { ", read" },
            match policy {
                hir::SyncPolicy::Mutex => "",
                hir::SyncPolicy::RwLock => ", rwlock",
            }
        ),
        Rvalue::PtrWrite { value, stored, .. } => {
            format!(
                "ptr_write({}, {})",
                operand_text(value),
                operand_text(stored)
            )
        }
        Rvalue::ParallelFor {
            count,
            closure,
            grainsize,
        } => format!(
            "parallel_for({}, {}, grainsize={grainsize})",
            operand_text(count),
            operand_text(closure)
        ),
        Rvalue::ParallelSlot { .. } => "parallel_slot()".to_string(),
        Rvalue::CancelPoll { .. } => "cancel_poll()".to_string(),
        Rvalue::ParallelWorkers {
            count, grainsize, ..
        } => format!(
            "parallel_workers({}, grainsize={grainsize})",
            operand_text(count)
        ),
        Rvalue::PtrOffset { value, index, .. } => {
            format!(
                "ptr_offset({}, {})",
                operand_text(value),
                operand_text(index)
            )
        }
        Rvalue::Pin { of, value } => format!("pin({}, {})", ctx.ty(*of), operand_text(value)),
        Rvalue::Relocate { of, value } => {
            format!("relocate({}, {})", ctx.ty(*of), operand_text(value))
        }
        Rvalue::DropRange { of, addr, count } => format!(
            "drop_range({}, {}, {})",
            ctx.ty(*of),
            operand_text(addr),
            operand_text(count)
        ),
        Rvalue::MemCopy {
            dst,
            src,
            count,
            moving,
            ..
        } => format!(
            "{}_copy({}, {}, {})",
            if *moving { "memmove" } else { "memcpy" },
            operand_text(dst),
            operand_text(src),
            operand_text(count)
        ),
        Rvalue::SliceFromParts { ptr, len, .. } => format!(
            "slice_from_parts({}, {})",
            operand_text(ptr),
            operand_text(len)
        ),
        Rvalue::SliceTail { base, start } => {
            format!(
                "slice_tail({}, {})",
                operand_text(base),
                operand_text(start)
            )
        }
        Rvalue::SliceRange { base, start, end } => {
            let s = start
                .as_ref()
                .map(operand_text)
                .unwrap_or_else(|| "0".to_string());
            let e = end
                .as_ref()
                .map(operand_text)
                .unwrap_or_else(|| "len".to_string());
            format!("slice_range({}, {}, {})", operand_text(base), s, e)
        }
        Rvalue::ColumnAlloc { of, count, .. } => {
            format!("column_alloc({}, {})", ctx.ty(*of), operand_text(count))
        }
        Rvalue::ColumnPush { base, value, .. } => format!(
            "column_push({}, {})",
            operand_text(base),
            operand_text(value)
        ),
        Rvalue::IndexSet {
            base,
            index,
            value,
            unchecked,
        } => format!(
            "index_set{}({}, {}, {})",
            if *unchecked { "_unchecked" } else { "" },
            operand_text(base),
            operand_text(index),
            operand_text(value)
        ),
        Rvalue::Convert { value, ty } => {
            format!("Convert({} -> {})", operand_text(value), ctx.ty(*ty))
        }
        Rvalue::Saturating { sub, lhs, rhs, .. } => {
            format!(
                "Sat{}({}, {})",
                if *sub { "Sub" } else { "Add" },
                operand_text(lhs),
                operand_text(rhs)
            )
        }
        Rvalue::Wrapping { mul, lhs, rhs, .. } => {
            format!(
                "Wrap{}({}, {})",
                if *mul { "Mul" } else { "Add" },
                operand_text(lhs),
                operand_text(rhs)
            )
        }
        Rvalue::TupleField { value, index, .. } => {
            format!("TupleField({}, {index})", operand_text(value))
        }
        Rvalue::MaybeCtor { some, value, .. } => {
            format!("Maybe({some}, {:?})", value.as_ref().map(operand_text))
        }
        Rvalue::ResultCtor { is_ok, value, .. } => {
            format!("Result({is_ok}, {})", operand_text(value))
        }
        Rvalue::EnumCtor { variant, args, .. } => {
            let parts: Vec<String> = args.iter().map(operand_text).collect();
            format!("Enum({}, [{}])", ctx.def(*variant), parts.join(", "))
        }
        Rvalue::Format(parts, _) => {
            let parts: Vec<String> = parts.iter().map(operand_text).collect();
            format!("Format([{}])", parts.join(", "))
        }
        Rvalue::HasVariant { value, variant, .. } => {
            format!("HasVariant({}, {variant:?})", operand_text(value))
        }
        Rvalue::Payload {
            value,
            index,
            by_ref: true,
            ..
        } => {
            format!("PayloadRef({}, {index})", operand_text(value))
        }
        Rvalue::Payload { value, index, .. } => {
            format!("Payload({}, {index})", operand_text(value))
        }
        Rvalue::Len(op, _) => format!("Len({})", operand_text(op)),
        Rvalue::StringClone(op) => format!("StringClone({})", operand_text(op)),
        Rvalue::ReadElement { value, index, .. } => {
            format!(
                "ReadElement({}, {})",
                operand_text(value),
                operand_text(index)
            )
        }
        Rvalue::Range { .. } => "Range".to_string(),
        Rvalue::Is { value, .. } => format!("Is({})", operand_text(value)),
        Rvalue::UnknownCtor { value, .. } => format!("UnknownCtor({})", operand_text(value)),
        Rvalue::UnknownPayload { value, .. } => {
            format!("UnknownPayload({})", operand_text(value))
        }
        Rvalue::ClosureCtor { id, captures, .. } => {
            let parts: Vec<String> = captures.iter().map(operand_text).collect();
            format!("ClosureCtor({id}, [{}])", parts.join(", "))
        }
        Rvalue::EnvLoad { index, by_ref, .. } => {
            format!("EnvLoad({index}{})", if *by_ref { ", by-ref" } else { "" })
        }
        Rvalue::EnvAddr { index, .. } => format!("EnvAddr({index})"),
        Rvalue::FnAddr { name, .. } => format!("FnAddr({name})"),
        Rvalue::CallClosure { callee, args, .. } => {
            let parts: Vec<String> = args.iter().map(operand_text).collect();
            format!(
                "CallClosure({}, [{}])",
                operand_text(callee),
                parts.join(", ")
            )
        }
        Rvalue::VirtualCall {
            recv, slot, args, ..
        } => {
            let parts: Vec<String> = args.iter().map(operand_text).collect();
            format!(
                "VirtualCall({}, slot {slot}, [{}])",
                operand_text(recv),
                parts.join(", ")
            )
        }
        Rvalue::AccessRef {
            base,
            path,
            kind,
            by_ref,
        } => {
            let op = if *by_ref && *kind == hir::HirAccess::Read {
                "ReadPlace"
            } else {
                "AccessRef"
            };
            format!("{op}({}, {path:?}, {kind:?})", operand_text(base))
        }
        Rvalue::AccessIndexRef {
            base,
            index,
            unchecked,
            ..
        } => format!(
            "AccessIndexRef({}, {}{})",
            operand_text(base),
            operand_text(index),
            if *unchecked { " unchecked" } else { "" }
        ),
        Rvalue::InterfaceCtor { value, iface, .. } => {
            format!(
                "InterfaceCtor({}, {})",
                ctx.def(*iface),
                operand_text(value)
            )
        }
        Rvalue::InterfaceCall {
            recv, slot, args, ..
        } => {
            let parts: Vec<String> = args.iter().map(operand_text).collect();
            format!(
                "InterfaceCall({}, slot {slot}, [{}])",
                operand_text(recv),
                parts.join(", ")
            )
        }
        Rvalue::Nop => "nop".to_string(),
    }
}

fn term_text(term: &Terminator) -> String {
    match term {
        Terminator::AsyncSuspend {
            resume,
            cleanup,
            initial,
        } => format!("async_suspend initial={initial} resume=bb{resume} destroy=bb{cleanup}"),
        Terminator::AsyncDestroy => "async_destroy".into(),
        Terminator::Goto(block) => format!("goto bb{block}"),
        Terminator::Branch {
            cond,
            then_block,
            else_block,
        } => format!(
            "branch {}, bb{}, bb{}",
            operand_text(cond),
            then_block,
            else_block
        ),
        Terminator::Return(Some(op)) => format!("return {}", operand_text(op)),
        Terminator::Return(None) => "return".to_string(),
        Terminator::Unreachable => "unreachable".to_string(),
    }
}
