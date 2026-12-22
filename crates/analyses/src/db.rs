//! Demand-driven analysis database: the incremental core.
//!
//! [`Db`] caches whole-program analysis results at a [`Db::revision`]. A query
//! computes on first request within a revision and returns the cached entry on
//! later requests; [`Db::advance`] bumps the revision (source edits; an in-place MIR rewrite is tracked by `Mir::generation` instead), which lazily
//! invalidates every entry (each entry stores the revision it was computed
//! at, so a request with a stale entry recomputes).
//!
//! Liveness is exposed per body ([`Db::liveness`], keyed by [`BodyKey`]) and
//! computes only that body; [`Db::liveness_all`] is the whole-program form for
//! callers that need every body. Escape stays whole-program ([`Db::escape`]): it
//! is recomputed at most once per revision and cached within it (the known
//! whole-program fallback).
//!
//! **Determinism constraint (binding):** cache keys derive ONLY from source
//! bytes (via [`span::hash::file_hash`], recorded by the driver `Session`) and
//! stable definition paths ([`BodyKey::path`], built from the `DefTable`
//! parent-name chain in `mir::lower`, independent of allocation order).
//! Fingerprints and cache keys must NEVER derive from diagnostic text, `DefId`
//! integers, or `HashMap` iteration order: cycle diagnostics are known to flip
//! text run-to-run on identical input, and `DefId`s are session-local
//! allocation indices.

use std::collections::HashMap;

use mir::{BodyKey, Mir};

use crate::mir_escape::EscapeInfo;
use crate::mir_liveness::{FnLive, MirLiveness};

/// What an entry was computed against: the session revision (source edits) and the
/// MIR's own mutation generation (`Mir::touch`), so an in-place rewrite invalidates
/// without any caller remembering to `advance`.
type Stamp = (u64, u64);

/// Cached analyses at a monotonically increasing revision.
#[derive(Default)]
pub struct Db {
    revision: u64,
    live: Option<(Stamp, MirLiveness)>,
    live_bodies: HashMap<BodyKey, (Stamp, FnLive)>,
    escape: Option<(Stamp, EscapeInfo)>,
    live_computes: u64,
    live_body_computes: u64,
    escape_computes: u64,
}

impl Db {
    pub fn new() -> Db {
        Db::default()
    }

    /// The current revision. Entries computed at an older revision are stale.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Bumps the revision (call after the MIR changes, e.g. after
    /// `mir_drops::elaborate` mutates it). Invalidation is lazy: stale
    /// entries recompute on next request.
    pub fn advance(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    fn stamp(&self, mir: &Mir) -> Stamp {
        (self.revision, mir.generation)
    }

    fn live_fresh(&self, mir: &Mir) -> bool {
        matches!(&self.live, Some((stamp, _)) if *stamp == self.stamp(mir))
    }

    fn escape_fresh(&self, mir: &Mir) -> bool {
        matches!(&self.escape, Some((stamp, _)) if *stamp == self.stamp(mir))
    }

    /// Whole-program liveness at the current revision, computing on first
    /// request per revision and caching within it.
    pub fn liveness_all(&mut self, mir: &Mir) -> &MirLiveness {
        if !self.live_fresh(mir) {
            // Release the stale generation before allocating the replacement.
            self.live = None;
            let computed = crate::mir_liveness::analyze(mir);
            self.live_computes += 1;
            self.live = Some((self.stamp(mir), computed));
        }
        &self.live.as_ref().expect("Db::liveness_all just filled").1
    }

    /// One body's liveness at the current revision (demand query keyed by
    /// [`BodyKey`]). Computes and caches **that body only** - the per-body cost,
    /// not the whole-program [`Self::liveness_all`] cost - and recomputes it
    /// after [`Self::advance`].
    ///
    /// # Panics
    /// Panics when `key` names no body in `mir`. Callers must query keys
    /// taken from the same `mir` (the pipeline does).
    pub fn liveness(&mut self, mir: &Mir, key: &BodyKey) -> &FnLive {
        let stamp = self.stamp(mir);
        let fresh = matches!(self.live_bodies.get(key), Some((have, _)) if *have == stamp);
        if !fresh {
            let body = mir
                .bodies
                .iter()
                .find(|body| &body.key == key)
                .expect("Db::liveness: unknown BodyKey");
            let computed = crate::mir_liveness::analyze_body(body);
            self.live_body_computes += 1;
            self.live_bodies.insert(key.clone(), (stamp, computed));
        }
        &self
            .live_bodies
            .get(key)
            .expect("Db::liveness just filled")
            .1
    }

    /// Whole-program escape information at the current revision, computing on
    /// first request per revision and caching within it.
    pub fn escape(&mut self, mir: &Mir) -> &EscapeInfo {
        if !self.escape_fresh(mir) {
            let computed = crate::mir_escape::analyze(mir);
            self.escape_computes += 1;
            self.escape = Some((self.stamp(mir), computed));
        }
        &self.escape.as_ref().expect("Db::escape just filled").1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_mir() -> Mir {
        Mir {
            bodies: vec![mir::test_support::sample_body()],
            destructor_glue: Default::default(),
            generation: 0,
            instance_names: Default::default(),
        }
    }

    #[test]
    fn cancellation_inside_one_large_block_never_caches_partial_queries() {
        let mut mir = sample_mir();
        mir.bodies[0].blocks[0].stmts = vec![mir::Stmt::Nop; 8192];
        let key = mir.bodies[0].key.clone();
        for query in 0..3 {
            let mut db = Db::new();
            let cancelled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                diag::cancel::with_test_cancel_after(512, || match query {
                    0 => {
                        db.liveness(&mir, &key);
                    }
                    1 => {
                        db.liveness_all(&mir);
                    }
                    _ => {
                        db.escape(&mir);
                    }
                })
            }));
            assert!(
                cancelled.is_err(),
                "query {query} finished a large block without polling"
            );
            assert!(cancelled.err().unwrap().is::<diag::cancel::Cancelled>());
            assert!(db.live_bodies.is_empty());
            assert!(db.live.is_none());
            assert!(db.escape.is_none());
            assert_eq!(
                (db.live_body_computes, db.live_computes, db.escape_computes),
                (0, 0, 0)
            );
            assert!(!diag::cancel::is_cancelled());
            db.liveness(&mir, &key);
            db.liveness_all(&mir);
            db.escape(&mir);
            assert_eq!(
                (db.live_body_computes, db.live_computes, db.escape_computes),
                (1, 1, 1)
            );
        }
    }

    #[test]
    fn db_caches_within_revision_and_recomputes_after_advance() {
        let mut db = Db::new();
        let mir = sample_mir();
        let key = mir.bodies[0].key.clone();
        // Two requests within one revision hit the same cached entry: the
        // raw pointers compare equal and only one computation ran.
        let first = db.liveness(&mir, &key) as *const FnLive;
        let second = db.liveness(&mir, &key) as *const FnLive;
        assert_eq!(first, second);
        assert_eq!(db.live_body_computes, 1);
        let before = format!("{:?}", unsafe { &*first });
        db.advance();
        assert_eq!(db.revision(), 1);
        let third = db.liveness(&mir, &key) as *const FnLive;
        assert_eq!(db.live_body_computes, 2);
        assert_eq!(before, format!("{:?}", unsafe { &*third }));
    }

    #[test]
    fn an_in_place_mutation_invalidates_without_an_advance() {
        let mut db = Db::new();
        let mut mir = sample_mir();
        let key = mir.bodies[0].key.clone();
        let _ = db.liveness(&mir, &key);
        let _ = db.liveness_all(&mir);
        let _ = db.escape(&mir);
        // No `advance`: the pass that rewrites the bodies touches the MIR.
        mir.touch();
        let _ = db.liveness(&mir, &key);
        let _ = db.liveness_all(&mir);
        let _ = db.escape(&mir);
        assert_eq!(db.revision(), 0);
        assert_eq!(db.live_body_computes, 2);
        assert_eq!(db.live_computes, 2);
        assert_eq!(db.escape_computes, 2);
        // And without a touch the entries are reused.
        let _ = db.liveness(&mir, &key);
        assert_eq!(db.live_body_computes, 2);
    }

    #[test]
    fn every_rewriting_pass_touches_the_mir() {
        let mut mir = sample_mir();
        let before = mir.generation;
        crate::mir_drops::strip_moved_replacements(&mut mir);
        assert_ne!(mir.generation, before, "strip_moved_replacements");
        let before = mir.generation;
        crate::mir_storage::apply(&mut mir, &[]);
        assert_ne!(mir.generation, before, "mir_storage::apply");
        let before = mir.generation;
        let live = crate::mir_liveness::analyze(&mir);
        crate::mir_drops::elaborate_with(
            &mut mir,
            &live,
            &|_| false,
            &|_, _, _| false,
            ty::TyId(0),
        );
        assert_ne!(mir.generation, before, "elaborate_with");
    }

    #[test]
    fn the_whole_program_passes_touch_the_mir() {
        let defs = resolve::DefTable::default();
        let cx = ty::TyCtx::new();
        let tables = ty::TypeTables::default();
        let sm = span::SourceMap::new();
        let mut mir = sample_mir();
        let before = mir.generation;
        let _ = crate::mir_no_gc::check(&mut mir, &defs, &cx, &tables, &sm, &|_| false);
        assert_ne!(mir.generation, before, "mir_no_gc::check");
        let before = mir.generation;
        crate::lifecycle::strip_dead_global_replacements(&mut mir, &tables, &defs);
        assert_ne!(mir.generation, before, "strip_dead_global_replacements");
    }

    #[test]
    fn escape_is_cached_within_a_revision() {
        let mut db = Db::new();
        let mir = sample_mir();
        let _ = db.escape(&mir);
        let _ = db.escape(&mir);
        assert_eq!(db.escape_computes, 1);
        db.advance();
        let _ = db.escape(&mir);
        assert_eq!(db.escape_computes, 2);
    }

    #[test]
    fn per_body_query_addresses_each_body() {
        let mut db = Db::new();
        let mut mir = sample_mir();
        let mut second = mir::test_support::sample_body();
        second.key = mir::body_key("test::other", 0);
        second.name = "tn_other".to_string();
        mir.bodies.push(second);
        let live_a = db.liveness(&mir, &mir.bodies[0].key.clone()) as *const FnLive;
        let live_b = db.liveness(&mir, &mir.bodies[1].key.clone()) as *const FnLive;
        assert_eq!(db.live_body_computes, 2);
        assert!(!std::ptr::eq(live_a, live_b));
    }

    #[test]
    fn a_per_body_query_does_not_compute_the_whole_program() {
        let mut db = Db::new();
        let mut mir = sample_mir();
        let mut second = mir::test_support::sample_body();
        second.key = mir::body_key("test::other", 0);
        second.name = "tn_other".to_string();
        mir.bodies.push(second);
        // One per-body demand query computes that body only.
        let _ = db.liveness(&mir, &mir.bodies[0].key.clone());
        assert_eq!(db.live_body_computes, 1);
        assert_eq!(db.live_computes, 0);
        // The whole-program query remains available and separate.
        let _ = db.liveness_all(&mir);
        assert_eq!(db.live_computes, 1);
        assert_eq!(db.live_body_computes, 1);
    }
}
