//! [`Request`] and related types.
//!
//! There are five types defined in this module, each containing the next:
//!
//! - [`Request`] — appears in the public API
//! - [`RequestInner`] — enum to handle the case of an already-completed request
//! - [`GenericRequest`] — struct containing an `Arc` to allow cheap cloning
//! - [`GenericRequestData`] — allows waiting and tracks cancellation
//! - [`GenericRequestState`] — shared mutable state (subrequests, diagnostics)
//!
//! If you are trying to get your bearings, read the documentation for each of
//! those types in order.

use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

/// Status for a [`CatalogRequest`].
pub enum CatalogRequestStatus<T> {
    /// The request has been completed.
    Done(CatalogResult<T>),
    /// The request is in progress.
    ///
    /// The contained value is a list of in-progress tasks arranged from most
    /// general to most specific, like a stack trace.
    InProgress(Vec<String>),
}

impl<T> CatalogRequestStatus<T> {
    /// Returns the contents of the `Done` variant, if it done.
    pub fn as_done(&self) -> Option<&CatalogResult<T>> {
        match self {
            CatalogRequestStatus::Done(result) => Some(result),
            CatalogRequestStatus::InProgress(_) => None,
        }
    }

    /// Returns the contents of the `Done` variant, if it done.
    pub fn into_done(self) -> Option<CatalogResult<T>> {
        match self {
            CatalogRequestStatus::Done(result) => Some(result),
            CatalogRequestStatus::InProgress(_) => None,
        }
    }
}

/// Request to build a catalog object.
///
/// When the last request to build an object is dropped, the task is canceled.
///
/// See [`Catalog::build()`] for more info.
#[derive(Debug)]
pub struct Request<T: CatalogObject> {
    pub(super) requested_id: CatalogId,
    pub(super) inner: RequestInner<T>,
}

impl<T: CatalogObject> Clone for Request<T> {
    fn clone(&self) -> Self {
        Self {
            requested_id: self.requested_id.clone(),
            inner: self.inner.clone(),
        }
    }
}

impl<T: CatalogObject> Request<T> {
    /// Constructs an already-completed request that results in an error value.
    pub(super) fn new_error(requested_id: &CatalogId, e: eyre::Report) -> Self {
        Self {
            requested_id: requested_id.clone(),
            inner: RequestInner::Precomputed(Err(Arc::new(CatalogError {
                type_name: T::catalog_type_name(),
                id: requested_id.clone(),
                task_stack: vec![],
                cause: e.into(),
            }))),
        }
    }

    /// Constructs a request from an existing `RequestInner`.
    pub(super) fn new(requested_id: CatalogId, inner: RequestInner<T>) -> Self {
        Self {
            requested_id,
            inner,
        }
    }

    /// Returns the requested ID.
    ///
    /// This may be different from the ID of the object once it is built, such
    /// as in the case of an ID redirect.
    pub fn id(&self) -> &CatalogId {
        &self.requested_id
    }

    /// Returns whether the task is done.
    pub fn is_done(&self) -> bool {
        match &self.inner {
            RequestInner::Precomputed(_) => true,
            RequestInner::Requested {
                generic_request, ..
            } => generic_request.data.is_done(),
        }
    }

    /// Returns the result if the task has completed, or a list of tasks if it
    /// is in progress.
    ///
    /// **Note: The returned object might _not_ have the same ID as the
    /// request.** When this happens, it is called an "ID redirect."
    pub fn get(&self) -> CatalogRequestStatus<T> {
        match &self.inner {
            RequestInner::Precomputed(result) => CatalogRequestStatus::Done(result.clone()),
            RequestInner::Requested {
                generic_request, ..
            } => {
                if generic_request.data.is_done() {
                    CatalogRequestStatus::Done(self.get_blocking())
                } else {
                    // race condition between `.is_done()` and `.lock()` is ok.
                    // caller just gets slightly stale state
                    CatalogRequestStatus::InProgress(generic_request.data.flat_task_stack())
                }
            }
        }
    }

    /// Blocks until the task has completed and then returns the result.
    ///
    /// **Note: The returned object might not have the ID as the request.** When
    /// this happens, it is called an "ID redirect."
    pub fn get_blocking(&self) -> CatalogResult<T> {
        match &self.inner {
            RequestInner::Precomputed(result) => result.clone(),
            RequestInner::Requested {
                catalog,
                generic_request,
            } => {
                generic_request.data.waiter.clone().wait();
                // IIFE to mimic try_block
                (|| {
                    catalog
                        .get_subcatalog::<T>()
                        .ok_or_eyre("missing subcatalog")?
                        .cache
                        .lock()
                        .get(&self.requested_id.to_string())
                        .ok_or_eyre("missing cache entry")?
                        .as_done()
                        .ok_or_eyre("object is not yet built")
                        .cloned()
                })()
                .unwrap_or_else(|e| {
                    Err(Arc::new(CatalogError {
                        type_name: T::catalog_type_name(),
                        id: self.requested_id.clone(),
                        task_stack: vec![], // error occurred outside the generator
                        cause: e.into(),
                    }))
                })
            }
        }
    }

    /// Blocks until the task has been completed or canceled and then returns
    /// the result, or `None` if it was canceled.
    ///
    /// Holding a [`Request`] or calling [`Self::get_blocking()`] prevents it
    /// from being canceled. In contrast, this method does _not_ keep prevent
    /// the request from being canceled while it is blocking.
    pub fn get_blocking_weak(self) -> Option<CatalogResult<T>> {
        match self.inner {
            RequestInner::Precomputed(result) => return Some(result),
            RequestInner::Requested {
                catalog,
                generic_request,
            } => {
                let id = self.requested_id;
                let waiter = generic_request.data.waiter.clone();
                drop(generic_request); // allow cancellation
                waiter.wait();
                catalog.try_get(&id)
            }
        }
    }
}

/// Enum to handle the case where the result of a request is already known at
/// the time the request is made.
///
/// This is contained within [`Request`].
#[derive(Debug)]
pub(super) enum RequestInner<T> {
    /// The result of the request is already known at the time the request is
    /// made.
    Precomputed(CatalogResult<T>),
    /// The request requires computation.
    Requested {
        catalog: Catalog,
        generic_request: GenericRequest,
    },
}

impl<T> Clone for RequestInner<T> {
    fn clone(&self) -> Self {
        match self {
            Self::Precomputed(result) => Self::Precomputed(result.clone()),
            Self::Requested {
                catalog,
                generic_request,
            } => Self::Requested {
                catalog: catalog.clone(),
                generic_request: generic_request.clone(),
            },
        }
    }
}

/// Wrapper around [`GenericRequestData`] that tracks the number of handles and
/// cancels a task when the last [`GenericRequest`] is dropped. See
/// [`GenericRequestData`] for more info.
///
/// This is contained within [`RequestInner`].
#[derive(Debug)]
pub(super) struct GenericRequest {
    pub(super) data: Arc<GenericRequestData>,
}

impl GenericRequest {
    /// Constructs a new request handle.
    pub(super) fn new(data: Arc<GenericRequestData>) -> Self {
        data.handle_count.fetch_add(1, Ordering::Relaxed);
        Self { data }
    }

    /// Cancels the request if it has not completed yet.
    ///
    /// This is called when the last [`GenericRequest`] handle is dropped, and
    /// only if the cache entry still belongs to this attempt.
    ///
    /// This requires `&mut self` for correctness to guarantee that this is the
    /// only reference to the [`GenericRequest`].
    fn cancel_if_last_handle<T: CatalogObject>(&mut self) {
        // We check the handle count again because a new request may have been
        // created after the count reached zero but before the cache lock was
        // acquired. A new handle could only be created by cloning the `Arc` in
        // the cache, so acquiring the cache lock prevents a new handle from
        // being created if this is indeed the last one.
        if let Some(subcatalog) = self.data.catalog.get_subcatalog::<T>()
            && let mut cache_guard = subcatalog.cache.lock()
            && self.data.handle_count.load(Ordering::Relaxed) == 0
            && let hash_map::Entry::Occupied(hash_map_entry) =
                cache_guard.entry(self.data.id.to_string())
            && let CacheEntry::Building { request_data, .. } = hash_map_entry.get()
            && Arc::ptr_eq(&self.data, request_data)
        {
            // Take the subrequest and set the cancel flag while the lock is held,
            // so a concurrent `build_blocking()` either sees the subrequest or sees
            // the flag.
            let mut state_guard = self.data.state.lock();
            let subrequest = state_guard.subrequest.take();
            self.data.cancel_flag.cancel();
            drop(state_guard);

            // Removing the entry drops `_notify` and wakes waiters; they'll see the
            // cancel flag.
            hash_map_entry.remove();
            drop(cache_guard);

            // Drop the subrequest only after everything has been unlocked again
            // because it may recurse.
            drop(subrequest);
        }
    }
}

impl Clone for GenericRequest {
    fn clone(&self) -> Self {
        // can't `#[derive(Clone)]` because we must increment the handle count
        Self::new(Arc::clone(&self.data))
    }
}

impl Drop for GenericRequest {
    fn drop(&mut self) {
        // `handle_count` is tracked explicitly instead of inferred from
        // `Arc::strong_count()` because the strong count is not decremented
        // until after this method returns, so two concurrent drops could both
        // see a count that is too high.
        //
        // This check is not strictly necessary, but it saves checking a lock
        // inside `call_when_last_handle_is_dropped` in the common case.
        if self.data.handle_count.fetch_sub(1, Ordering::AcqRel) == 1 {
            (self.data.call_when_last_handle_is_dropped)(self);
        }
    }
}

impl GenericRequest {
    /// Returns an error if the chain of subrequests starting at this request
    /// contains a cycle.
    ///
    /// `state` is the state of the request that is about to wait for this one.
    /// A cycle that reaches it is the deadlock this check exists to prevent.
    /// Any other cycle is also an error, because it can never make progress.
    pub(super) fn check_for_subrequest_cycle(
        &self,
        state: &Arc<Mutex<GenericRequestState>>,
    ) -> Result {
        let mut chain = vec![];
        let mut visited = vec![];
        let mut next = Some(self.clone());
        while let Some(request) = next {
            let state_ptr = Arc::as_ptr(&request.data.state);
            let is_cycle = Arc::ptr_eq(&request.data.state, state) || visited.contains(&state_ptr);
            next = request.data.state.lock().subrequest.clone();
            visited.push(state_ptr);
            chain.push(request);
            if is_cycle {
                // Append the first request again to show where the cycle closes.
                chain.extend(chain.first().cloned());
                bail!("subrequest cycle: {}", format_id_chain(&chain));
            }
        }
        Ok(())
    }
}

fn format_id_chain(chain: &[GenericRequest]) -> String {
    chain.iter().map(|req| &req.data.id).join(" -> ")
}

/// Data for a request, which is always contained in an [`Arc`].
///
/// For a given `Arc<GenericRequestData>`, There is at most one [`CacheEntry`]
/// that holds a reference to it. All other references are held by
/// [`GenericRequest`]s. When the last [`GenericRequest`] is dropped, the cache
/// entry is removed and then the `subrequest` field is dropped, which may
/// recursively cause another cache entry to be removed, etc.
pub(super) struct GenericRequestData {
    /// Catalog that this request belongs to.
    pub(super) catalog: Catalog,
    /// ID that the request was made with.
    ///
    /// This may differ from the ID of the resulting object, in the case of an
    /// ID redirect.
    pub(super) id: CatalogId,
    /// Mutable state for the request.
    pub(super) state: Arc<Mutex<GenericRequestState>>,
    /// Waiter, which can be used to block a thread until the request completes.
    pub(super) waiter: Waiter,
    /// Cancel flag for the request.
    ///
    /// Semantically this could be in `state`, but it's probably slightly faster
    /// to check it without having to lock a mutex.
    pub(super) cancel_flag: CancelFlag,

    /// Number of [`GenericRequest`] handles to this request.
    pub(super) handle_count: AtomicUsize,
    /// Cancels the request if it has not completed yet.
    ///
    /// Called exactly once, when the last [`GenericRequest`] handle is dropped.
    pub(super) call_when_last_handle_is_dropped: fn(&mut GenericRequest),
}

impl fmt::Debug for GenericRequestData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GenericRequestData")
            .field("id", &self.id)
            .field("state", &self.state)
            .field("waiter", &self.waiter)
            .field("cancel_flag", &self.cancel_flag)
            .field("handle_count", &self.handle_count)
            .finish_non_exhaustive()
    }
}

impl GenericRequestData {
    pub(super) fn new<T: CatalogObject>(
        catalog: Catalog,
        id: CatalogId,
        waiter: Waiter,
    ) -> Arc<Self> {
        Arc::new(Self {
            catalog,
            id,
            state: Arc::new(Mutex::new(GenericRequestState::default())),
            waiter,
            cancel_flag: CancelFlag::new(),
            handle_count: AtomicUsize::new(0),
            call_when_last_handle_is_dropped: GenericRequest::cancel_if_last_handle::<T>,
        })
    }

    fn is_done(&self) -> bool {
        self.waiter.is_done()
    }

    /// Returns the task stacks of this request and its subrequests, flattened.
    ///
    /// Each link is a nested build, so this normally terminates; stop on a
    /// repeated request anyway so that a cycle that formed concurrently cannot
    /// hang the caller (which polls this from the UI thread). No state lock is
    /// held while walking.
    fn flat_task_stack(&self) -> Vec<String> {
        let mut flat_task_stack = Vec::new();
        let mut seen = HashSet::new();
        let mut next = Some(Arc::clone(&self.state));
        while let Some(state) = next {
            if !seen.insert(Arc::as_ptr(&state)) {
                break;
            }

            let state_guard = state.lock();
            flat_task_stack.extend(state_guard.task_stack.clone());
            next = state_guard
                .subrequest
                .as_ref()
                .map(|subrequest| Arc::clone(&subrequest.data.state));
            drop(state_guard);
        }
        flat_task_stack
    }
}

/// Mutable state for a request.
///
/// This is contained within an `Arc<Mutex<T>>` inside [`GenericRequestData`].
#[derive(Debug, Default)]
pub(super) struct GenericRequestState {
    /// Stack of tasks, each described by a human-friendly one-liner.
    pub(super) task_stack: Vec<String>,
    /// Request for an object that is required as part of building this one.
    ///
    /// When the last [`Request`] for the parent object is dropped, then this
    /// field is also dropped. Note that when this happens, one reference to the
    /// subrequest still remains in the subrequest's [`CacheEntry`].
    pub(super) subrequest: Option<GenericRequest>,
}
