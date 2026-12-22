//! Semantic analyses over MIR.
//!
//! MIR is the primary analysis IR (design §29–§32). This crate implements:
//! - [`mir_ownership`] — whole-local move checking (Phase 9);
//! - [`mir_liveness`] — liveness / last-use (Phase 10);
//! - [`mir_access`] — `read`/`write` regions and access conflicts (Phases 11–12);
//! - [`init`], [`contracts`], [`lifecycle`] — definite initialization (E4505),
//!   resource-state contracts (E4507), and program-storage lifecycle (E4509)
//!   (Phase 45); [`mir_init`] runs all three for the pipeline;
//! - [`report`] — human-readable storage reporting (`--explain-memory`).
//!
//! `Copy` vs move classification is the single [`ty::is_copy`] predicate.

pub mod alias;
pub mod cfg;
pub mod contracts;
pub mod db;
pub mod dump;
pub mod effect_contracts;
pub mod fresh_result;
pub mod init;
pub mod lifecycle;
pub mod mir_access;
pub mod mir_bounds;
pub mod mir_drops;
pub mod mir_effects;
pub mod mir_escape;
pub mod mir_guard;
pub mod mir_init;
pub mod mir_liveness;
pub mod mir_loops;
pub mod mir_no_gc;
pub mod mir_ownership;
pub mod mir_parallel;
pub mod mir_storage;
pub mod mir_storage_boundary;
pub mod mir_verify;
pub mod queries;
pub mod report;
pub mod view_roots;
