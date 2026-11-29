use std::sync::atomic::{AtomicBool, Ordering};

/// Flag used to signal that a task should be canceled. This should usually be
/// wrapped in a [`std::sync::Arc`].
///
/// This is implemented simply as a wrapper around [`AtomicBool`].
#[derive(Debug, Default)]
pub struct CancelFlag(AtomicBool);

impl CancelFlag {
    /// Returns a new uncanceled cancel flag.
    pub fn new() -> Self {
        Self::default()
    }

    /// Signals that the task should be canceled.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// Returns whether the task should be canceled.
    pub fn is_canceled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}
