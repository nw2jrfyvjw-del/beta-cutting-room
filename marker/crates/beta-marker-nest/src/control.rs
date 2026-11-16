//! Scoped native search context. Each portfolio thread owns its context; nested
//! matching/region calls inherit the same deadline without changing their engine.
use crate::Instant;
use sparrow::util::terminator::{BasicTerminator, Terminator};
use std::{
    cell::RefCell,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

#[derive(Clone)]
pub(crate) struct Control {
    pub cancel: Arc<AtomicBool>,
    pub deadline: Instant,
    /// Ends only this search early, like its deadline (a portfolio restart).
    pub local: Option<Arc<AtomicBool>>,
}
impl Control {
    fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
            || self
                .local
                .as_ref()
                .is_some_and(|flag| flag.load(Ordering::Relaxed))
            || Instant::now() >= self.deadline
    }
}
thread_local! {
    static CURRENT: RefCell<Option<Control>> = const { RefCell::new(None) };
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn with_control<T>(control: Control, work: impl FnOnce() -> T) -> T {
    struct Restore(Option<Control>);
    impl Drop for Restore {
        fn drop(&mut self) {
            CURRENT.with(|slot| *slot.borrow_mut() = self.0.take());
        }
    }
    let _restore = Restore(CURRENT.with(|slot| slot.replace(Some(control))));
    work()
}

pub(crate) fn stop_requested(explicit: Option<&AtomicBool>) -> bool {
    explicit.is_some_and(|flag| flag.load(Ordering::Relaxed))
        || CURRENT.with(|slot| {
            slot.borrow()
                .as_ref()
                .is_some_and(|control| control.cancel.load(Ordering::Relaxed))
        })
}

pub(crate) fn cancelled(explicit: Option<&AtomicBool>) -> bool {
    explicit.is_some_and(|flag| flag.load(Ordering::Relaxed))
        || CURRENT.with(|slot| slot.borrow().as_ref().is_some_and(Control::stopped))
}

pub(crate) struct SearchTerminator {
    clock: BasicTerminator,
    control: Option<Control>,
}
impl SearchTerminator {
    pub(crate) fn new() -> Self {
        Self {
            clock: BasicTerminator::new(),
            control: CURRENT.with(|slot| slot.borrow().clone()),
        }
    }
}
impl Terminator for SearchTerminator {
    fn kill(&self) -> bool {
        self.clock.kill() || self.control.as_ref().is_some_and(Control::stopped)
    }
    fn new_timeout(&mut self, timeout: Duration) {
        self.clock.new_timeout(timeout);
    }
    fn timeout_at(&self) -> Option<Instant> {
        match (self.clock.timeout_at(), self.control.as_ref()) {
            (Some(clock), Some(control)) => Some(clock.min(control.deadline)),
            (None, Some(control)) => Some(control.deadline),
            (clock, None) => clock,
        }
    }
}
