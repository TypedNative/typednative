//! Cooperative cancellation bound to the current compiler invocation.
//!
//! Each LSP project generation owns a token. `Token::with` binds it while
//! compiler passes run, so their existing polling sites cannot observe a
//! different project's cancellation. Callers without a binding have their own
//! uncancelled thread-local token; the command-line driver never cancels it.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Clone, Default, Debug)]
pub struct Token(Arc<AtomicBool>);

thread_local! {
    static CURRENT: RefCell<Token> = RefCell::new(Token::default());
}

impl Token {
    /// May be called by the protocol thread while another thread runs analysis.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    /// Bind this analysis token and restore the previous context, even on panic.
    pub fn with<R>(&self, action: impl FnOnce() -> R) -> R {
        struct Restore(Token);
        impl Drop for Restore {
            fn drop(&mut self) {
                CURRENT.with(|current| {
                    current.replace(self.0.clone());
                });
            }
        }
        let previous = CURRENT.with(|current| current.replace(self.clone()));
        let _restore = Restore(previous);
        action()
    }
}

/// Clears the current caller's token; a new LSP generation uses a fresh token.
pub fn reset() {
    CURRENT.with(|current| current.borrow().0.store(false, Ordering::SeqCst));
}

/// Requests cancellation of the current caller's compiler context.
pub fn cancel() {
    CURRENT.with(|current| current.borrow().cancel());
}

/// Poll the token bound to this compiler invocation.
pub fn is_cancelled() -> bool {
    CURRENT.with(|current| current.borrow().0.load(Ordering::Relaxed))
}

/// Unwind payload for an abandoned compiler invocation. It is not a diagnostic.
#[derive(Debug)]
pub struct Cancelled;

thread_local! {
    static CHECKPOINT_TICK: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    #[cfg(feature = "test-cancellation")]
    static CANCEL_AFTER: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// Poll once per 256 units of inner-pass work. Unwinding drops partial pass
/// products before a caller can publish them or insert them into a query cache.
/// Editor callers catch the unwind and inspect their bound generation token;
/// the driver leaves its token uncancelled. No panic hook runs for cancellation.
#[inline]
pub fn checkpoint() {
    #[cfg(feature = "test-cancellation")]
    CANCEL_AFTER.with(|remaining| {
        if let Some(n) = remaining.get() {
            remaining.set(n.checked_sub(1));
            if n == 0 {
                cancel();
            }
        }
    });
    let poll = CHECKPOINT_TICK.with(|tick| {
        let n = tick.get();
        tick.set(n.wrapping_add(1));
        n == 0
    });
    if poll && is_cancelled() {
        std::panic::resume_unwind(Box::new(Cancelled));
    }
}

/// Runs real compiler work with cancellation requested after `visits` inner
/// checkpoints. Test-only injection avoids scheduler/timing dependent tests.
#[cfg(feature = "test-cancellation")]
#[doc(hidden)]
pub fn with_test_cancel_after<R>(visits: usize, action: impl FnOnce() -> R) -> R {
    struct Restore(Option<usize>, u8);
    impl Drop for Restore {
        fn drop(&mut self) {
            CANCEL_AFTER.with(|remaining| remaining.set(self.0));
            CHECKPOINT_TICK.with(|tick| tick.set(self.1));
        }
    }
    let _restore = Restore(
        CANCEL_AFTER.with(|remaining| remaining.replace(Some(visits))),
        CHECKPOINT_TICK.with(|tick| tick.replace(0)),
    );
    Token::default().with(action)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(feature = "test-cancellation")]
    fn deterministic_injection_restores_an_unused_budget_even_on_panic() {
        with_test_cancel_after(512, checkpoint);
        let result = std::panic::catch_unwind(|| {
            with_test_cancel_after(512, || {
                checkpoint();
                panic!("leave an unused injection budget");
            });
        });
        assert!(result.is_err());
        assert!(!is_cancelled());
        // A leaked budget would cancel this caller's otherwise untouched token.
        for _ in 0..1024 {
            checkpoint();
        }
        assert!(!is_cancelled());
    }

    #[test]
    fn inner_checkpoints_unwind_within_256_visits_and_restore_context() {
        let token = Token::default();
        let visits = std::cell::Cell::new(0);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            token.with(|| {
                checkpoint();
                token.cancel();
                for n in 1..=256 {
                    visits.set(n);
                    checkpoint();
                }
            })
        }));
        assert!(result
            .expect_err("cancelled work must unwind")
            .is::<Cancelled>());
        assert!(visits.get() <= 256);
        assert!(!is_cancelled(), "unwinding must restore the caller's token");
        Token::default().with(|| {
            for _ in 0..512 {
                checkpoint();
            }
        });
    }

    #[test]
    fn a_token_can_be_cancelled_from_another_thread() {
        let token = Token::default();
        let worker_token = token.clone();
        let ready = Arc::new(std::sync::Barrier::new(2));
        let worker_ready = ready.clone();
        let worker = std::thread::spawn(move || {
            worker_token.with(|| {
                worker_ready.wait();
                worker_ready.wait();
                is_cancelled()
            })
        });
        ready.wait();
        token.cancel();
        ready.wait();
        assert!(worker.join().unwrap());
        assert!(
            !is_cancelled(),
            "the cancelling thread has a different default token"
        );
    }

    #[test]
    fn nested_contexts_restore_the_previous_token_even_after_a_panic() {
        reset();
        let cancelled = Token::default();
        cancelled.cancel();
        cancelled.with(|| {
            assert!(is_cancelled());
            let result = std::panic::catch_unwind(|| {
                Token::default().with(|| {
                    assert!(!is_cancelled());
                    panic!("restore context");
                })
            });
            assert!(result.is_err());
            assert!(is_cancelled());
        });
        assert!(!is_cancelled());
    }

    #[test]
    fn independent_analysis_threads_do_not_cancel_or_reset_each_other() {
        let ready = std::sync::Arc::new(std::sync::Barrier::new(2));
        let reset_done = ready.clone();
        let first = std::thread::spawn(move || {
            cancel();
            ready.wait();
            ready.wait();
            let still_cancelled = is_cancelled();
            reset();
            still_cancelled
        });
        let second = std::thread::spawn(move || {
            reset_done.wait();
            let inherited_cancellation = is_cancelled();
            reset();
            reset_done.wait();
            inherited_cancellation
        });
        assert!(
            first.join().unwrap(),
            "another analysis must not clear cancellation"
        );
        assert!(
            !second.join().unwrap(),
            "another analysis must not inherit cancellation"
        );
    }

    #[test]
    fn the_flag_is_cleared_and_set() {
        reset();
        assert!(!is_cancelled());
        cancel();
        assert!(is_cancelled());
        reset();
        assert!(!is_cancelled());
    }
}
