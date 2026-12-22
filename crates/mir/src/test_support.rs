//! Test-only MIR fixtures.
//!
//! Helpers for building minimal [`MirBody`](super::data::MirBody) values in
//! unit tests without running the full frontend. The bodies are real (they
//! pass [`verify`](super::verify::verify)) but carry no meaningful program.

use super::data::{BasicBlock, BodyKey, LocalDecl, MirBody, Terminator};
use hir::HirAccess;
use resolve::DefId;
use ty::TyId;

/// A minimal one-block body: a single owned local with no statements and a
/// bare `return`. Passes [`verify`](super::verify::verify).
pub fn sample_body() -> MirBody {
    let zero = span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0));
    MirBody {
        return_access: None,
        async_task: None,
        owner: DefId(0),
        key: BodyKey {
            path: "test::sample".to_string(),
            substs_fp: 0,
        },
        name: "tn_sample".to_string(),
        closure: None,
        capture_tys: Vec::new(),
        has_env: false,
        ret: TyId(0),
        arg_count: 0,
        locals: vec![LocalDecl {
            id: 0,
            name: "x".into(),
            ty: TyId(0),
            access: HirAccess::Owned,
            storage: None,
            span: zero,
            align: None,
            parallel: None,
            scope: u32::MAX,
        }],
        access: Vec::new(),
        blocks: vec![BasicBlock {
            stmts: Vec::new(),
            term: Terminator::Return(None),
        }],
        entry: 0,
        read_spans: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_body_is_well_formed() {
        assert!(super::super::verify(&sample_body()).is_empty());
    }
}
