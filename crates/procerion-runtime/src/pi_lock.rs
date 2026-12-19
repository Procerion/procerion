//! A mutex with priority inheritance on Linux (runtime v0.19.0), for the scanner the task
//! threads share. A slow task that holds it while a fast task waits runs at the fast task's
//! priority until it lets go, so a task of middling priority cannot hold up the fast one
//! (priority inversion). Elsewhere it is a plain [`std::sync::Mutex`].
//!
//! A panic while it is held unlocks it as the guard unwinds; the value is used as it is, as
//! the scan loop does with a poisoned [`std::sync::Mutex`].
use std::cell::UnsafeCell;
use std::ops::{Deref, DerefMut};

pub struct PiMutex<T> {
    #[cfg(target_os = "linux")]
    raw: Box<UnsafeCell<libc::pthread_mutex_t>>,
    #[cfg(not(target_os = "linux"))]
    raw: std::sync::Mutex<()>,
    value: UnsafeCell<T>,
}

// SAFETY: the value is only reached through a guard, which holds the lock.
unsafe impl<T: Send> Send for PiMutex<T> {}
unsafe impl<T: Send> Sync for PiMutex<T> {}

pub struct PiGuard<'a, T> {
    mutex: &'a PiMutex<T>,
    #[cfg(not(target_os = "linux"))]
    _guard: std::sync::MutexGuard<'a, ()>,
}

impl<T> PiMutex<T> {
    pub fn new(value: T) -> Self {
        Self {
            raw: Self::raw(),
            value: UnsafeCell::new(value),
        }
    }

    #[cfg(target_os = "linux")]
    fn raw() -> Box<UnsafeCell<libc::pthread_mutex_t>> {
        // SAFETY: an initialised attribute object sets up a mutex at a fixed (boxed) address.
        unsafe {
            let raw = Box::new(UnsafeCell::new(std::mem::zeroed::<libc::pthread_mutex_t>()));
            let mut attr = std::mem::zeroed::<libc::pthread_mutexattr_t>();
            libc::pthread_mutexattr_init(&mut attr);
            // Without kernel support (no PI futexes) it stays a plain mutex.
            if libc::pthread_mutexattr_setprotocol(&mut attr, libc::PTHREAD_PRIO_INHERIT) != 0 {
                libc::pthread_mutexattr_init(&mut attr);
            }
            let result = libc::pthread_mutex_init(raw.get(), &attr);
            libc::pthread_mutexattr_destroy(&mut attr);
            assert_eq!(result, 0, "pthread_mutex_init");
            raw
        }
    }

    #[cfg(not(target_os = "linux"))]
    fn raw() -> std::sync::Mutex<()> {
        std::sync::Mutex::new(())
    }

    /// Whether a holder takes on the priority of a thread that waits (Linux).
    pub const fn inherits_priority() -> bool {
        cfg!(target_os = "linux")
    }

    pub fn lock(&self) -> PiGuard<'_, T> {
        #[cfg(target_os = "linux")]
        {
            // SAFETY: the mutex was initialised in `raw` and lives as long as `self`.
            let result = unsafe { libc::pthread_mutex_lock(self.raw.get()) };
            assert_eq!(result, 0, "pthread_mutex_lock");
            PiGuard { mutex: self }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let guard = self.raw.lock().unwrap_or_else(|e| e.into_inner());
            PiGuard {
                mutex: self,
                _guard: guard,
            }
        }
    }

    pub fn into_inner(self) -> T {
        #[cfg(target_os = "linux")]
        {
            let this = std::mem::ManuallyDrop::new(self);
            // SAFETY: `self` is owned, so no guard is alive; each field is taken out once and
            // `this` is never dropped.
            unsafe {
                libc::pthread_mutex_destroy(this.raw.get());
                drop(std::ptr::read(&this.raw));
                std::ptr::read(&this.value).into_inner()
            }
        }
        #[cfg(not(target_os = "linux"))]
        self.value.into_inner()
    }
}

impl<T> Drop for PiGuard<'_, T> {
    fn drop(&mut self) {
        #[cfg(target_os = "linux")]
        // SAFETY: this guard holds the lock.
        unsafe {
            libc::pthread_mutex_unlock(self.mutex.raw.get());
        }
    }
}

#[cfg(target_os = "linux")]
impl<T> Drop for PiMutex<T> {
    fn drop(&mut self) {
        // SAFETY: no guard can be alive while the mutex is dropped.
        unsafe {
            libc::pthread_mutex_destroy(self.raw.get());
        }
    }
}

impl<T> Deref for PiGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: the guard holds the lock.
        unsafe { &*self.mutex.value.get() }
    }
}

impl<T> DerefMut for PiGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: the guard holds the lock.
        unsafe { &mut *self.mutex.value.get() }
    }
}

#[cfg(test)]
mod tests {
    use super::PiMutex;
    use std::sync::Arc;

    #[test]
    fn threads_take_turns_and_the_value_comes_back() {
        let shared = Arc::new(PiMutex::new(0u64));
        let threads: Vec<_> = (0..4)
            .map(|_| {
                let shared = shared.clone();
                std::thread::spawn(move || {
                    for _ in 0..10_000 {
                        *shared.lock() += 1;
                    }
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        let shared = Arc::try_unwrap(shared).ok().unwrap();
        assert_eq!(shared.into_inner(), 40_000);
    }

    #[test]
    fn a_panic_while_held_unlocks() {
        let shared = Arc::new(PiMutex::new(1));
        let other = shared.clone();
        let _ = std::thread::spawn(move || {
            let _guard = other.lock();
            panic!("in the program");
        })
        .join();
        assert_eq!(*shared.lock(), 1);
    }
}
