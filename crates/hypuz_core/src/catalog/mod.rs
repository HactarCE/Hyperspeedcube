//! Catalog of puzzles and related objects, along with functionality for loading
//! them.

use std::any::{Any, TypeId};
use std::collections::{BTreeSet, HashMap, hash_map};
use std::fmt;
use std::ops::Deref;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::time::Duration;

use eyre::{Context, OptionExt, Result, bail, eyre};
use itertools::Itertools;
use parking_lot::{MappedMutexGuard, Mutex, MutexGuard};
use serde::Serialize;

mod builder;
mod cancel;
mod entry;
mod error;
mod generator;
mod hook;
mod list;
mod menu;
mod object;
mod params;
mod request;
mod subcatalog;

pub use builder::CatalogBuilder;
pub use cancel::CancelFlag;
use entry::*;
pub use error::*;
pub use generator::*;
pub use hook::CatalogHook;
pub use hsc_cli_types::catalog_id::*;
pub use list::*;
pub use menu::*;
pub use object::*;
pub use params::*;
pub use request::*;
pub use subcatalog::*;

use crate::notify::{NotifyWhenDropped, Waiter};
use crate::{ColorSystem, Logger, Puzzle, PuzzleMigration, TagSet, TwistSystem, Version};

/// Error indicating that the building the object was canceled.
#[derive(thiserror::Error, Debug, Default, Copy, Clone, PartialEq, Eq)]
#[error("canceled")]
pub struct Cancel;

/// Catalog of shapes, puzzles, twist systems, etc.
///
/// This type is a simple wrapper around `Arc<`[`CatalogData`]`>` and thus cheap
/// to clone.
///
/// To construct a catalog, use [`CatalogBuilder::new()`] and
/// [`CatalogBuilder::build()`].
#[derive(Debug, Default, Clone)]
pub struct Catalog(Arc<CatalogData>);

impl Deref for Catalog {
    type Target = CatalogData;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Catalog {
    /// Requests an object to be built if it has not been built already,
    /// returning a [`Request`] that can be used to check status and receive
    /// results.
    ///
    /// It may take time for the object to build. If you want to block the
    /// current thread until the object is built, see
    /// [`Self::build_blocking()`].
    ///
    /// **Note: Do not call this method from within an object generator.** Use
    /// [`BuildCtx::build_blocking()`] or [`BuildCtx::build_str_blocking()`]
    /// instead.
    ///
    /// **Note: The returned object might not have the ID as the request.** When
    /// this happens, it is called an "ID redirect."
    pub fn build<T: CatalogObject>(&self, id: &CatalogId) -> Request<T> {
        let (request, call_if_new) = self.new_request(id, 0);
        if let Some(f) = call_if_new {
            spawn_build_thread::<T>(id, f);
        }
        request
    }

    /// Builds an object and blocks the current thread until it is complete.
    ///
    /// The result is cached.
    ///
    /// This method is equivalent to `catalog.build().get_blocking()` except
    /// that it avoids spawning a new thread.
    ///
    /// **Note: Do not call this method from within an object generator.** Use
    /// [`BuildCtx::build_blocking()`] or [`BuildCtx::build_str_blocking()`]
    /// instead.
    ///
    /// **Note: The returned object might not have the ID as the request.** When
    /// this happens, it is called an "ID redirect."
    pub fn build_blocking<T: CatalogObject>(&self, id: &CatalogId) -> CatalogResult<T> {
        let (request, call_if_new) = self.new_request(id, 0);
        if let Some(f) = call_if_new {
            f();
        }
        request.get_blocking()
    }

    /// Returns an object if it has already been built; otherwise returns
    /// `None`.
    ///
    /// This does not count as a request, so it does not keep an in-progress
    /// build alive.
    ///
    /// Usually [`Catalog::build()`] or [`Catalog::build_blocking()`] are more
    /// useful.
    pub fn try_get<T: CatalogObject>(&self, id: &CatalogId) -> Option<CatalogResult<T>> {
        self.get_subcatalog::<T>()?.try_get_result(id)
    }

    /// Returns a request for an object if it has already been built or there is
    /// already an outstanding request (e.g., from [`Catalog::build()`] or from
    /// a subrequest).
    pub fn try_get_request<T: CatalogObject>(&self, id: &CatalogId) -> Option<Request<T>> {
        self.get_subcatalog::<T>()?.get_cache_entry(id.clone())
    }

    /// Fetches or creates the cache entry for a request.
    ///
    /// Returns a request, which can be cloned to create additional handles to
    /// the same request, and an optional callback. If the callback is present,
    /// then it should be invoked by the caller either on the same thread or on
    /// a new thread.
    ///
    /// `depth` is the number of nested builds that led to this request.
    ///
    /// The ID of the returned request is the canonicalized form of `id`.
    fn new_request<T: CatalogObject>(
        &self,
        id: &CatalogId,
        depth: usize,
    ) -> (Request<T>, Option<Box<dyn Send + FnOnce()>>) {
        let Some(subcatalog) = self.get_subcatalog::<T>() else {
            let e = eyre!("{} catalog is empty", T::catalog_type_name());
            return (Request::new_error(id, e), None);
        };

        // Make sure the generator exists before creating a cache entry
        let generator = match subcatalog.try_get_generator(&id.base) {
            Ok(g) => MaybeFallbackGenerator::NotFallback(Arc::clone(g)),
            Err(e) => match &subcatalog.fallback_generator {
                Some(g) => MaybeFallbackGenerator::Fallback(Arc::clone(&g)),
                None => return (Request::new_error(id, e), None),
            },
        };

        // Validate parameters to avoid cache entries for obvious errors
        let id = match generator.validate_and_canonicalize(self, id.clone()) {
            Ok(i) => i,
            Err(e) => return (Request::new_error(id, e), None),
        };

        let (request, this_thread_must_build) =
            subcatalog.request_cache_entry(self, id.clone(), depth);

        let call_if_new = this_thread_must_build.then(|| {
            let RequestInner::Requested(generic_request) = &request.inner else {
                panic!("invalid request contents for new cache entry");
            };
            let build_ctx = BuildCtx {
                request: Arc::clone(&generic_request.data),
                depth: depth + 1,
            };

            let make_result = move |build_ctx: &BuildCtx| {
                // Generate
                let mut result = generator.generate(build_ctx);

                // Run hooks
                if let Ok(obj) = &mut result
                    && let Some(subcat) = build_ctx.request.catalog.get_subcatalog::<T>()
                {
                    build_ctx.push_task("executing matching hooks".to_string());
                    for hook in &subcat.hooks {
                        if let Some(wildcard_values) = hook.id_pattern.match_wildcards(obj.id()) {
                            build_ctx.push_task(format!(
                                "executing hook matching `{}`",
                                hook.id_pattern
                            ));
                            if let Err(e) = (hook.callback)(obj, wildcard_values) {
                                (build_ctx.warn_fn())(
                                    e.wrap_err(format!("error in hook `{}`", hook.id_pattern)),
                                );
                            }
                            build_ctx.pop_task();
                        }
                    }
                    build_ctx.pop_task();
                }

                result
            };

            Box::new(move || {
                // Catch panics so that the request is completed with an error
                // instead of leaving its waiters hanging forever.
                let result = catch_unwind(AssertUnwindSafe(|| make_result(&build_ctx)))
                    .unwrap_or_else(|panic_payload| {
                        Err(build_ctx.error(panic_to_eyre(panic_payload)))
                    });

                // Always store a result, even a panic, so that waiters are
                // notified.
                build_ctx.store_result(result);
            }) as Box<dyn 'static + Send + FnOnce()>
        });

        (request, call_if_new)
    }

    /// Validates and canonicalizes an ID.
    ///
    /// Returns an error if there is no such generator or if the ID is invalid.
    pub fn validate_and_canonicalize_id<T: CatalogObject>(
        &self,
        id: CatalogId,
    ) -> Result<CatalogId> {
        let Some(subcatalog) = self.get_subcatalog::<T>() else {
            bail!("{} catalog is empty", T::catalog_type_name());
        };

        let generator = match subcatalog.try_get_generator(&id.base) {
            Ok(g) => MaybeFallbackGenerator::NotFallback(Arc::clone(g)),
            Err(e) => match &subcatalog.fallback_generator {
                Some(g) => MaybeFallbackGenerator::Fallback(Arc::clone(&g)),
                None => return Err(e),
            },
        };

        generator.validate_and_canonicalize(self, id)
    }
}

/// Spawns a thread that builds the object with the given ID.
pub(super) fn spawn_build_thread<T: CatalogObject>(
    id: &CatalogId,
    f: impl FnOnce() + Send + 'static,
) {
    std::thread::Builder::new()
        // thread name appears in panic messages
        .name(format!("build {} `{id}`", T::catalog_type_name()))
        .spawn(f)
        .expect("failed to spawn build thread");
}

/// Data store for [`Catalog`].
///
/// Prefer interacting with [`Catalog`] directly.
#[derive(Debug, Default)]
pub struct CatalogData {
    /// Subcatalog for each type of [`CatalogObject`].
    pub subcatalogs: HashMap<TypeId, Box<dyn Send + Sync + Any>>,

    /// Puzzle list to display in the UI.
    pub puzzle_list: Vec<Arc<PuzzleListEntry>>,
    /// Menus, indexed by string ID.
    pub menus: HashMap<&'static str, Menu>,

    /// Alphabetized list of all puzzle definition authors.
    pub authors: BTreeSet<String>,

    /// Logger.
    pub logger: Logger,
}

impl CatalogData {
    /// Returns the subcatalog for `T`.
    pub fn get_subcatalog<T: CatalogObject>(&self) -> Option<&SubCatalog<T>> {
        self.subcatalogs
            .get(&TypeId::of::<T>())
            .map(|any| any.downcast_ref().expect("error downcasting subcatalog"))
    }

    /// Returns a generator by its ID, if it exists.
    pub fn get_versioned_generator<T: CatalogObject>(
        &self,
        id: &VersionedCatalogWord,
    ) -> Option<&Arc<Generator<T>>> {
        self.get_subcatalog::<T>()?.generators.get(id)
    }

    /// Returns a generator by its ID, if it exists.
    ///
    /// When multiple versions exist, the one with the greatest version number
    /// is returned.
    pub fn get_generator<T: CatalogObject>(&self, id: &str) -> Option<&Arc<Generator<T>>> {
        self.get_versioned_generator(&id.parse::<CatalogWord>().ok()?.with_version(None))
    }

    fn get_subcatalog_mut<T: CatalogObject>(&mut self) -> &mut SubCatalog<T> {
        self.subcatalogs
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::new(SubCatalog::<T>::default()))
            .downcast_mut()
            .expect("error downcasting subcatalog")
    }
}

/// Converts a panic payload into an error, for use when catching panics in
/// object generators and hooks.
fn panic_to_eyre(payload: Box<dyn Any + Send>) -> eyre::Report {
    let msg = if let Some(msg) = payload.downcast_ref::<&str>() {
        (*msg).to_owned()
    } else if let Some(msg) = payload.downcast_ref::<String>() {
        msg.clone()
    } else {
        "panic with payload".to_owned()
    };
    eyre!("internal panic: {msg}")
}

#[cfg(test)]
mod tests;
