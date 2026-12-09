use super::*;

pub(super) struct FallbackGenerator<T> {
    /// ID validator, to avoid cache entries for obvious errors.
    pub validate_and_canonicalize_id:
        Box<dyn Send + Sync + Fn(&Catalog, CatalogId) -> Result<CatalogId>>,
    /// Generate
    pub generate: GenerateFn<T>,
    /// Whether to include the "generating {type} `{object}`" task from the task
    /// stack when using the fallback generator.
    pub include_task: bool,
}

pub(super) enum MaybeFallbackGenerator<T> {
    NotFallback(Arc<Generator<T>>),
    Fallback(Arc<FallbackGenerator<T>>),
}

impl<T: CatalogObject> MaybeFallbackGenerator<T> {
    pub(super) fn validate_and_canonicalize(
        &self,
        catalog: &Catalog,
        id: CatalogId,
    ) -> Result<CatalogId> {
        match self {
            MaybeFallbackGenerator::NotFallback(g) => {
                g.validate(&id)?;
                Ok(g.canonicalize(id))
            }
            MaybeFallbackGenerator::Fallback(g) => (g.validate_and_canonicalize_id)(catalog, id),
        }
    }
    fn should_include_task(&self) -> bool {
        match self {
            MaybeFallbackGenerator::NotFallback(_) => true,
            MaybeFallbackGenerator::Fallback(g) => g.include_task,
        }
    }
    pub(super) fn generate(&self, build_ctx: &BuildCtx) -> CatalogResult<T> {
        if self.should_include_task() {
            build_ctx.push_task(format!(
                "generating {} `{}`",
                T::catalog_type_name(),
                build_ctx.id()
            ));
        }

        // Call `build_ctx.error()` before `pop_task()` so it captures the whole
        // task stack.
        let result = match self {
            MaybeFallbackGenerator::NotFallback(g) => (g.generate)(build_ctx.clone()),
            MaybeFallbackGenerator::Fallback(g) => (g.generate)(build_ctx.clone()),
        }
        .map_err(|e| build_ctx.error(e));

        if self.should_include_task() {
            build_ctx.pop_task();
        }

        result
    }
}

/// Subcatalog for a specific object type (puzzles, color systems, twist
/// systems, etc.).
pub struct SubCatalog<T> {
    /// Object generators, indexed by generator ID.
    ///
    /// The generator ID may be versioned (e.g., `ft_cube@1`) or unversioned
    /// (e.g., `ft_cube`).
    ///
    /// This includes non-generated objects, which are equivalent to generators
    /// that take no parameters.
    pub generators: HashMap<VersionedCatalogWord, Arc<Generator<T>>>,
    /// Hooks, which are called on the output of generators before they are
    /// cached and returned.
    ///
    /// Hooks are sorted by priority.
    pub hooks: Vec<Arc<CatalogHook<T>>>,
    /// Cache of objects created from generators, indexed by ID (e.g.,
    /// `ft_cube(3)`).
    pub(super) cache: Mutex<HashMap<String, CacheEntry<T>>>,

    /// Fallback generator function.
    ///
    /// If present, this is invoked when there is no generator present for the
    /// requested object ID instead of returning an error.
    pub(super) fallback_generator: Option<Arc<FallbackGenerator<T>>>,
}

impl<T> fmt::Debug for SubCatalog<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SubCatalog")
            .field("generators", &self.generators.keys().collect_vec())
            .finish_non_exhaustive()
    }
}

impl<T: CatalogObject> Default for SubCatalog<T> {
    fn default() -> Self {
        Self {
            generators: HashMap::default(),
            hooks: vec![],
            cache: Mutex::default(),
            fallback_generator: None,
        }
    }
}

impl<T: CatalogObject> SubCatalog<T> {
    /// Adds a generator to the catalog.
    pub(super) fn add(&mut self, generator: Arc<Generator<T>>) -> Result<()> {
        if generator.id.version.is_none() {
            bail!(
                "{} generator ID `{}` is missing version number",
                T::catalog_type_name(),
                generator.id.word,
            )
        }

        match self.generators.entry(generator.id.clone()) {
            hash_map::Entry::Occupied(occupied_entry) => {
                bail!("duplicate ID {:?}", occupied_entry.key());
            }
            hash_map::Entry::Vacant(vacant_entry) => {
                vacant_entry.insert(Arc::clone(&generator));
            }
        }

        // Update unversioned ID
        match self
            .generators
            .entry(generator.id.word.clone().with_version(None))
        {
            hash_map::Entry::Occupied(mut e) => {
                if generator.id.version > e.get().id.version {
                    e.insert(generator); // newer version!
                }
            }
            hash_map::Entry::Vacant(e) => {
                e.insert(generator); // first!
            }
        }

        Ok(())
    }

    /// Adds a hook to the catalog.
    pub(super) fn add_hook(&mut self, hook: Arc<CatalogHook<T>>) {
        self.hooks.push(hook);

        // Sorting every time ends up being O(n^2) with respect to number of
        // hooks but this is probably fine. Emit a warning if there seems to be
        // a lot of hooks.
        self.hooks.sort_by_key(|h| h.priority);
        if self.hooks.len() == 100 {
            log::warn!(
                "{} subcatalog has 100+ hooks! this may cause performance problems",
                T::catalog_type_name(),
            );
        }
    }

    pub(super) fn try_get_generator(
        &self,
        id_base: &VersionedCatalogWord,
    ) -> Result<&Arc<Generator<T>>> {
        self.generators.get(id_base).ok_or_else(|| {
            eyre!(
                "no {ty} or {ty} generator with ID `{id_base}`",
                ty = T::catalog_type_name(),
            )
        })
    }

    /// Fetches the cache entry for an ID, creating one if it is missing.
    ///
    /// Returns a request, which can be cloned to create additional handles to
    /// the same request, and a boolean, which indicates whether the caller is
    /// responsible for fulfilling the request by building the object.
    pub(super) fn request_cache_entry(
        &self,
        catalog: &Catalog,
        id: CatalogId,
        depth: usize,
    ) -> (Request<T>, bool) {
        if *id.base.word == *crate::AD_HOC_ID_STR {
            let e = eyre!("ad-hoc generator cannot be invoked directly");
            return (Request::new_error(&id, e), false);
        }

        let mut cache_guard = self.cache.lock();

        match cache_guard.entry(id.to_string()) {
            hash_map::Entry::Occupied(e) => (Request::new(id, e.get().to_request_inner()), false),
            hash_map::Entry::Vacant(e) => {
                if depth >= crate::MAX_BUILD_DEPTH {
                    let e = eyre!(
                        "too many nested requests (max is {})",
                        crate::MAX_BUILD_DEPTH,
                    );
                    return (Request::new_error(&id, e), false);
                }

                let notify = NotifyWhenDropped::new();
                let request_data =
                    GenericRequestData::new::<T>(catalog.clone(), id.clone(), notify.waiter());

                e.insert(CacheEntry::Building {
                    request_data: Arc::clone(&request_data),
                    _notify: notify,
                });

                let inner = RequestInner::Requested(GenericRequest::new(request_data));
                (Request::new(id, inner), true)
            }
        }
    }

    /// Fetches a cache entry for an ID, returning `None` if it is missing.
    pub(super) fn get_cache_entry(&self, id: CatalogId) -> Option<Request<T>> {
        let request_inner = self.cache.lock().get(&id.to_string())?.to_request_inner();
        Some(Request {
            requested_id: id,
            inner: request_inner,
        })
    }

    /// Returns the result for an ID if it has been built, or `None` if it is
    /// still being built or does not exist.
    ///
    /// Unlike [`Self::get_cache_entry()`], this does not create a request, so
    /// it does not keep an in-progress build alive.
    pub(super) fn try_get_result(&self, id: &CatalogId) -> Option<CatalogResult<T>> {
        self.cache.lock().get(&id.to_string())?.as_done().cloned()
    }
}
