use std::sync::Arc;
use std::time::Duration;

use parking_lot::{Condvar, Mutex};

/// Flag that wakes waiting threads when it is dropped.
#[derive(Debug, Default)]
pub(crate) struct NotifyWhenDropped(Arc<(Mutex<bool>, Condvar)>);

impl NotifyWhenDropped {
    /// Constructs a new notify-when-dropped flag.
    pub(crate) fn new() -> Self {
        Self::default()
    }
    /// Returns a handle to the flag that can be waited on.
    pub(crate) fn waiter(&self) -> Waiter {
        Waiter(Arc::clone(&self.0))
    }
}

impl Drop for NotifyWhenDropped {
    fn drop(&mut self) {
        let (mutex, condvar) = &*self.0;
        *mutex.lock() = true;
        condvar.notify_all();
    }
}

/// Handle to a [`NotifyWhenDropped`] flag.
#[derive(Debug, Clone)]
pub(crate) struct Waiter(Arc<(Mutex<bool>, Condvar)>);

impl Waiter {
    /// Waits until the flag is set.
    pub(crate) fn wait(&self) {
        let (mutex, condvar) = &*self.0;
        condvar.wait_while(&mut mutex.lock(), |is_done| !*is_done);
    }

    /// Waits until the flag is set or a timeout elapses.
    ///
    /// Returns whether the flag is set. Spurious wakeups are possible, so a
    /// `false` return does not mean the timeout elapsed.
    pub(crate) fn wait_timeout(&self, timeout: Duration) -> bool {
        let (mutex, condvar) = &*self.0;
        let mut is_done = mutex.lock();
        if !*is_done {
            condvar.wait_for(&mut is_done, timeout);
        }
        *is_done
    }

    /// Returns whether the flag is set.
    pub(crate) fn is_done(&self) -> bool {
        let (mutex, _condvar) = &*self.0;
        *mutex.lock()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use super::*;

    #[test]
    fn test_notify_when_dropped() {
        let notify = NotifyWhenDropped::new();
        let waiter = notify.waiter();
        assert!(!waiter.is_done());
        assert!(!waiter.wait_timeout(Duration::ZERO));

        let thread_waiter = waiter.clone();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            thread_waiter.wait();
            let _ = tx.send(());
        });
        // Give the thread time to park.
        thread::sleep(Duration::from_millis(50));

        drop(notify);

        rx.recv_timeout(Duration::from_secs(5))
            .expect("waiter not woken when `notify` dropped");
        assert!(waiter.wait_timeout(Duration::ZERO));
    }
}
