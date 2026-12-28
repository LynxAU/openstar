//! What of the scene is changed through a shared reference, in a form two threads may hold at once: the scene's
//! draws are recorded on one thread while the scripts read the scene on another (`renderer.rs`).

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard};

/// A value changed through a shared reference, one holder at a time. It stands where a `RefCell` stood, and is
/// borrowed the same way; unlike one, a second borrow while the first is held waits for ever, so no borrow is kept
/// over a call that borrows again.
#[derive(Default)]
pub(crate) struct Locked<T>(Mutex<T>);

impl<T> Locked<T> {
    pub fn new(value: T) -> Locked<T> {
        Locked(Mutex::new(value))
    }

    pub fn borrow(&self) -> MutexGuard<'_, T> {
        self.borrow_mut()
    }

    pub fn borrow_mut(&self) -> MutexGuard<'_, T> {
        // A holder that panicked left the value as it was: there is nothing to make good.
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn get_mut(&mut self) -> &mut T {
        self.0.get_mut().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// An `f32` changed through a shared reference, where a `Cell<f32>` stood.
#[derive(Default)]
pub(crate) struct SharedF32(AtomicU32);

impl SharedF32 {
    pub fn new(value: f32) -> SharedF32 {
        SharedF32(AtomicU32::new(value.to_bits()))
    }

    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }

    pub fn set(&self, value: f32) {
        self.0.store(value.to_bits(), Ordering::Relaxed);
    }

    pub fn replace(&self, value: f32) -> f32 {
        f32::from_bits(self.0.swap(value.to_bits(), Ordering::Relaxed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_hold_what_they_are_given() {
        let mut seen = Locked::new(vec![false]);
        seen.borrow_mut().push(true);
        assert_eq!(*seen.borrow(), [false, true]);
        seen.get_mut().clear();
        assert!(seen.borrow().is_empty());
        let size = SharedF32::new(1.5);
        assert_eq!(size.replace(2.5), 1.5);
        size.set(-0.0);
        assert_eq!(size.get().to_bits(), (-0.0f32).to_bits());
    }
}
