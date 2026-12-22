//! Canonical MIR operand walkers.
//!
//! The single owner of "which operands does this rvalue/statement reference?"
//! All analyses must use these instead of local matches.

use super::data::Stmt;
use super::data::{Operand, Rvalue};

/// The operands referenced by an rvalue.
pub fn rvalue_operands(rvalue: &Rvalue) -> Vec<&Operand> {
    let mut out = Vec::new();
    match rvalue {
        Rvalue::AsyncPoll { task }
        | Rvalue::AsyncTake { task, .. }
        | Rvalue::AsyncRun { task, .. } => out.push(task),
        Rvalue::AsyncScopeEnter | Rvalue::CaptureTake { .. } => {}
        Rvalue::Use(op)
        | Rvalue::Print(op)
        | Rvalue::Println(op)
        | Rvalue::Len(op, _)
        | Rvalue::StringClone(op) => out.push(op),
        Rvalue::GlobalLoad { .. } | Rvalue::GlobalAddr { .. } => {}
        // BLK-3 slice 1: the binding form reads its pointer operand.
        Rvalue::PlaceFromPtr { ptr, .. } => out.push(ptr),
        Rvalue::StaticLoad { .. } => {}
        Rvalue::Binary(_, a, b) | Rvalue::Index(a, b, _) => {
            out.push(a);
            out.push(b);
        }
        Rvalue::Unary(_, a) | Rvalue::Field(a, _, _) | Rvalue::Is { value: a, .. } => out.push(a),
        Rvalue::UnknownCtor { value: a, .. } | Rvalue::UnknownPayload { value: a, .. } => {
            out.push(a)
        }
        Rvalue::MoveField { base, .. } => out.push(base),
        Rvalue::MovePayload { base, .. } => out.push(base),
        Rvalue::MoveIndex { base, .. } => out.push(base),
        Rvalue::Call { args, .. } | Rvalue::StructCtor { args, .. } | Rvalue::Format(args, _) => {
            out.extend(args.iter())
        }
        Rvalue::ArrayCtor { elems, .. } => out.extend(elems.iter()),
        Rvalue::ArrayRepeat { value, .. } => out.push(value),
        Rvalue::TupleCtor { elems, .. } => out.extend(elems.iter()),
        Rvalue::VectorCtor { args, .. } => out.extend(args.iter()),
        Rvalue::VectorBinOp { lhs, rhs, .. } => {
            out.push(lhs);
            out.push(rhs);
        }
        Rvalue::VectorSwizzle { value, .. } => out.push(value),
        Rvalue::VectorReduceAdd { value, .. } => out.push(value),
        Rvalue::FloatSqrt { value, .. } => out.push(value),
        Rvalue::IntWrap { value, .. } => out.push(value),
        Rvalue::FloatToInt { value, .. } => out.push(value),
        Rvalue::FloatResize { value, .. } => out.push(value),
        Rvalue::IntToFloat { value, .. } => out.push(value),
        Rvalue::InterfaceData { value, .. } => out.push(value),
        Rvalue::MatrixCtor { cols, .. } => out.extend(cols.iter()),
        Rvalue::MatrixColumn { value, .. } => out.push(value),
        Rvalue::MathUnary { value, .. } => out.push(value),
        Rvalue::MathBinary { lhs, rhs, .. } => {
            out.push(lhs);
            out.push(rhs);
        }
        Rvalue::SimdCompare { lhs, rhs, .. } => {
            out.push(lhs);
            out.push(rhs);
        }
        Rvalue::SimdSelect { mask, a, b, .. } => {
            out.push(mask);
            out.push(a);
            out.push(b);
        }
        Rvalue::SimdReduce { value, .. } => out.push(value),
        Rvalue::MaskTest { value, .. } => out.push(value),
        Rvalue::SimdLoad { slice, index, .. } => {
            out.push(slice);
            out.push(index);
        }
        Rvalue::SimdStore {
            slice,
            index,
            value: v,
            ..
        } => {
            out.push(slice);
            out.push(index);
            out.push(v);
        }
        Rvalue::AddressOf(op) | Rvalue::PlaceAddr { base: op, .. } => out.push(op),
        Rvalue::IndexAddr { base, index, .. } => {
            out.push(base);
            out.push(index);
        }
        Rvalue::StorageAddr { .. } => {}
        Rvalue::Gather { slice, indices, .. } => {
            out.push(slice);
            out.push(indices);
        }
        Rvalue::Scatter {
            slice,
            indices,
            values,
            ..
        } => {
            out.push(slice);
            out.push(indices);
            out.push(values);
        }
        Rvalue::LayoutOf { .. } => {}
        Rvalue::TypeIdOf { .. } => {}
        Rvalue::TypeNameOf { .. } => {}
        Rvalue::TypeMeta { .. } => {}
        Rvalue::TypeInfo { .. } => {}
        Rvalue::Reflection { .. } => {}
        Rvalue::RawRead { addr, .. } => out.push(addr),
        Rvalue::RawWrite { addr, value, .. } => {
            out.push(addr);
            out.push(value);
        }
        Rvalue::IndexUnchecked(base, index, _) => {
            out.push(base);
            out.push(index);
        }
        Rvalue::IntToPtr { addr } => out.push(addr),
        Rvalue::PtrToInt { value } => out.push(value),
        Rvalue::PtrRead { value, .. } => out.push(value),
        Rvalue::Atomic {
            place,
            value,
            expected,
            ..
        } => {
            out.push(place);
            if let Some(value) = value {
                out.push(value);
            }
            if let Some(expected) = expected {
                out.push(expected);
            }
        }
        Rvalue::CriticalSection { base, closure, .. } => {
            out.push(base);
            out.push(closure);
        }
        Rvalue::ParallelFor { count, closure, .. } => {
            out.push(count);
            out.push(closure);
        }
        Rvalue::ParallelWorkers { count, .. } => out.push(count),
        Rvalue::ParallelSlot { .. } | Rvalue::CancelPoll { .. } => {}
        Rvalue::PtrWrite { value, stored, .. } => {
            out.push(value);
            out.push(stored);
        }
        Rvalue::PtrOffset { value, index, .. } => {
            out.push(value);
            out.push(index);
        }
        Rvalue::Pin { value, .. } => out.push(value),
        Rvalue::Relocate { value, .. } => out.push(value),
        Rvalue::MemCopy {
            dst, src, count, ..
        } => {
            out.push(dst);
            out.push(src);
            out.push(count);
        }
        Rvalue::DropRange { addr, count, .. } => {
            out.push(addr);
            out.push(count);
        }
        Rvalue::SliceFromParts { ptr, len, .. } => {
            out.push(ptr);
            out.push(len);
        }
        Rvalue::SliceTail { base, start } => {
            out.push(base);
            out.push(start);
        }
        Rvalue::SliceRange { base, start, end } => {
            out.push(base);
            if let Some(start) = start {
                out.push(start);
            }
            if let Some(end) = end {
                out.push(end);
            }
        }
        Rvalue::ColumnAlloc { count, .. } => out.push(count),
        Rvalue::ColumnPush { base, value, .. } => {
            out.push(base);
            out.push(value);
        }
        Rvalue::IndexSet {
            base, index, value, ..
        } => {
            out.push(base);
            out.push(index);
            out.push(value);
        }
        Rvalue::Convert { value, .. } => out.push(value),
        Rvalue::Saturating { lhs, rhs, .. } => {
            out.push(lhs);
            out.push(rhs);
        }
        Rvalue::Wrapping { lhs, rhs, .. } => {
            out.push(lhs);
            out.push(rhs);
        }
        Rvalue::TupleField { value, .. } => out.push(value),
        Rvalue::MaybeCtor { value, .. } => {
            if let Some(value) = value {
                out.push(value);
            }
        }
        Rvalue::ResultCtor { value, .. }
        | Rvalue::HasVariant { value, .. }
        | Rvalue::Payload { value, .. }
        | Rvalue::AccessRef { base: value, .. } => out.push(value),
        Rvalue::AccessIndexRef { base, index, .. } => {
            out.push(base);
            out.push(index);
        }
        Rvalue::EnumCtor { args, .. } => out.extend(args.iter()),
        Rvalue::ReadElement { value, index, .. } => {
            out.push(value);
            out.push(index);
        }
        Rvalue::Range { start, end, .. } => {
            if let Some(start) = start {
                out.push(start);
            }
            if let Some(end) = end {
                out.push(end);
            }
        }
        Rvalue::ClosureCtor { captures, .. } => {
            out.extend(captures.iter());
        }
        Rvalue::CallClosure { callee, args, .. } => {
            out.push(callee);
            out.extend(args.iter());
        }
        Rvalue::VirtualCall { recv, args, .. } => {
            out.push(recv);
            out.extend(args.iter());
        }
        Rvalue::InterfaceCtor { value, .. } => out.push(value),
        Rvalue::InterfaceCall { recv, args, .. } => {
            out.push(recv);
            out.extend(args.iter());
        }
        Rvalue::EnvLoad { .. } | Rvalue::EnvAddr { .. } | Rvalue::FnAddr { .. } | Rvalue::Nop => {}
    }
    out
}

/// The operands referenced by a statement (assignments and stored values).
pub fn stmt_operands(stmt: &Stmt) -> Vec<&Operand> {
    match stmt {
        Stmt::AsyncScopeExit(op) | Stmt::AsyncSpawn(op) => vec![op],
        Stmt::Assign(_, rvalue) => rvalue_operands(rvalue),
        Stmt::StoreField { value, .. }
        | Stmt::StoreTupleField { value, .. }
        | Stmt::StoreEnv { value, .. }
        | Stmt::GlobalStore { value, .. }
        | Stmt::StaticStore { value, .. } => vec![value],
        _ => Vec::new(),
    }
}
