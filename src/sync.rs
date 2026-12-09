// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Jonatas Wingeter

//! Spinlock: the simplest possible lock.
//!
//! Without an operating system there is no `std::sync::Mutex`. A spinlock
//! keeps "spinning" in a loop until it manages to atomically flip `locked`
//! from false -> true. In v0.1 there is only one flow of execution, but once
//! interrupts (v0.3) and processes (v0.5) arrive this becomes essential.

use core::cell::UnsafeCell;
use core::hint::spin_loop;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicBool, Ordering};

pub struct SpinLock<T> {
    locked: AtomicBool,
    data: UnsafeCell<T>,
}

// SAFETY: `data` is only accessed while the lock is held.
unsafe impl<T: Send> Sync for SpinLock<T> {}

impl<T> SpinLock<T> {
    pub const fn new(data: T) -> SpinLock<T> {
        SpinLock { locked: AtomicBool::new(false), data: UnsafeCell::new(data) }
    }

    pub fn lock(&self) -> SpinLockGuard<'_, T> {
        while self
            .locked
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            while self.locked.load(Ordering::Relaxed) {
                spin_loop(); // hint to the CPU: "I am waiting" (`pause` instruction)
            }
        }
        SpinLockGuard { lock: self }
    }

    /// Forcibly releases the lock.
    ///
    /// # Safety
    /// May only be used when nobody will use the existing guard anymore
    /// (e.g. in the panic handler, right before halting the machine).
    pub unsafe fn force_unlock(&self) {
        self.locked.store(false, Ordering::Release);
    }
}

/// While this guard exists, the lock is held. When it goes out of scope
/// (`Drop`), the lock is released automatically — the RAII pattern.
pub struct SpinLockGuard<'a, T> {
    lock: &'a SpinLock<T>,
}

impl<T> Deref for SpinLockGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        unsafe { &*self.lock.data.get() }
    }
}

impl<T> DerefMut for SpinLockGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        unsafe { &mut *self.lock.data.get() }
    }
}

impl<T> Drop for SpinLockGuard<'_, T> {
    fn drop(&mut self) {
        self.lock.locked.store(false, Ordering::Release);
    }
}
