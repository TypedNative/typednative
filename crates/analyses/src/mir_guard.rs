//! Debug check that a MIR-rewriting pass reports its change (H2, Phase 1 follow-up).
//!
//! `analyses::Db` keys its entries on `Mir::generation`, so a pass that rewrites a body in
//! place must call `Mir::touch`. A pass that forgets would leave the `Db` serving results
//! computed before the rewrite. [`checked`] wraps a pass: in a debug build it fingerprints
//! every body before and after, and panics when a body changed while the generation did
//! not (the same design as LLVM's `-verify-analysis-invalidation`). A pass that touches
//! without changing anything is only a lost cache hit and is not reported. In a release
//! build the wrapper just runs the pass.
//!
//! The fingerprint is a session-local debugging aid, not a stable hash: it hashes the
//! `Debug` text of the body's parts with the standard hasher and may mention `DefId`/`TyId`
//! numbers, so it must never be stored or used as a cache key.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use mir::{Mir, MirBody};

/// A session-local fingerprint of one body's rewritable content.
pub fn body_fingerprint(body: &MirBody) -> u64 {
    let mut hasher = DefaultHasher::new();
    body.name.hash(&mut hasher);
    body.ret.0.hash(&mut hasher);
    body.arg_count.hash(&mut hasher);
    body.entry.hash(&mut hasher);
    body.has_env.hash(&mut hasher);
    format!("{:?}", body.locals).hash(&mut hasher);
    format!("{:?}", body.blocks).hash(&mut hasher);
    hasher.finish()
}

fn fingerprints(mir: &Mir) -> Vec<u64> {
    mir.bodies.iter().map(body_fingerprint).collect()
}

/// Runs `pass` over `mir`. In a debug build, panics if the pass changed the bodies
/// without bumping `Mir::generation`.
pub fn checked<R>(mir: &mut Mir, pass: &str, run: impl FnOnce(&mut Mir) -> R) -> R {
    if !cfg!(debug_assertions) {
        return run(mir);
    }
    let before = fingerprints(mir);
    let generation = mir.generation;
    let result = run(mir);
    if mir.generation == generation {
        let after = fingerprints(mir);
        assert!(
            before.len() == after.len(),
            "MIR pass `{pass}` added or removed bodies without calling `Mir::touch`"
        );
        if let Some(index) = before.iter().zip(&after).position(|(a, b)| a != b) {
            panic!(
                "MIR pass `{pass}` rewrote body `{}` without calling `Mir::touch`; the analysis cache would serve a stale result",
                mir.bodies[index].name
            );
        }
    }
    result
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
    fn a_pass_that_changes_nothing_needs_no_touch() {
        let mut mir = sample_mir();
        checked(&mut mir, "noop", |_| {});
        assert_eq!(mir.generation, 0);
    }

    #[test]
    fn a_touching_rewrite_is_accepted() {
        let mut mir = sample_mir();
        checked(&mut mir, "rewrite", |mir| {
            mir.touch();
            mir.bodies[0].blocks[0].term = mir::Terminator::Return(None);
            mir.bodies[0].locals[0].name = "y".into();
        });
        assert_eq!(mir.generation, 1);
    }

    #[test]
    #[cfg_attr(
        debug_assertions,
        should_panic(expected = "without calling `Mir::touch`")
    )]
    fn a_rewrite_without_touch_obeys_the_debug_guard() {
        let mut mir = sample_mir();
        checked(&mut mir, "forgetful", |mir| {
            mir.bodies[0].locals[0].name = "y".into();
        });
        // Release builds run the pass without checking its generation.
        assert_eq!(&*mir.bodies[0].locals[0].name, "y");
    }

    #[test]
    #[cfg_attr(debug_assertions, should_panic(expected = "added or removed bodies"))]
    fn adding_a_body_without_touch_obeys_the_debug_guard() {
        let mut mir = sample_mir();
        checked(&mut mir, "adder", |mir| {
            mir.bodies.push(mir::test_support::sample_body());
        });
        assert_eq!(mir.bodies.len(), 2);
    }
}
