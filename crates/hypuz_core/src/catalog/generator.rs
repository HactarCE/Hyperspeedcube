use super::*;

/// How often a build checks for cancellation while waiting for a subrequest.
///
/// A canceled build must not keep waiting for a subrequest that other requests
/// are still using, so the wait is bounded by this interval.
const CANCEL_CHECK_INTERVAL: Duration = Duration::from_millis(50);

/// Context when building an object in the catalog.
///
/// This type is reference-counted and thus cheap to clone.
#[derive(Clone)]
pub struct BuildCtx {
    /// Request that this build fulfills.
    pub(super) request: Arc<GenericRequestData>,
    /// Number of nested builds that led to this one.
    ///
    /// If a subrequest would exceed [`crate::MAX_BUILD_DEPTH`], then an error
    /// is returned instead.
    pub(super) depth: usize,
}

impl BuildCtx {
    /// Returns the ID of the requested object.
    ///
    /// It is ok to return an object with a different ID only if the object has
    /// been built using the new ID.
    pub fn id(&self) -> &CatalogId {
        &self.request.id
    }

    fn catalog(&self) -> &Catalog {
        &self.request.catalog
    }

    pub fn logger(&self) -> &Logger {
        &self.catalog().logger
    }

    /// Returns whether all requests to build the object have been dropped.
    pub fn is_canceled(&self) -> bool {
        self.request.cancel_flag.is_canceled()
    }

    /// Returns an error if all requests to build the object have been dropped.
    pub fn cancel_if_unrequested(&self) -> Result<()> {
        if self.is_canceled() {
            bail!("canceled")
        } else {
            Ok(())
        }
    }

    pub fn warn_fn(&self) -> impl Fn(eyre::Report) {
        let l = self.logger().clone();
        move |e| {
            l.log(crate::LogLine {
                level: log::Level::Warn,
                filename: None,
                msg: format!("{e}"),
                full: Some(format!("{e:?}")), // include backtrace
            });
        }
    }

    /// Adds a task to the task stack.
    ///
    /// Each call to [`BuildCtx::push_task()`] should have a matching call to
    /// [`BuildCtx::pop_task()`].
    ///
    /// Prefer a lowercased verb phrase as the description; e.g., `attaching
    /// knobs` rather than `Attaching knobs`.
    pub fn push_task(&self, description: impl ToString) {
        self.request
            .state
            .lock()
            .task_stack
            .push(description.to_string());
    }
    /// Removes a task from the task stack.
    ///
    /// Each call to [`BuildCtx::pop_task()`] should have a matching call to
    /// [`BuildCtx::push_task()`]; however, [`BuildCtx::pop_task()`] should
    /// _not_ be called in the event that an error occurs during a task.
    pub fn pop_task(&self) {
        self.request.state.lock().task_stack.pop();
    }

    /// Installs the subrequest in this build's state.
    ///
    /// Returns a guard that removes the subrequest when dropped, so that no
    /// return path can leave it installed.
    ///
    /// Returns an error if there was already a subrequest in progress.
    fn install_subrequest(&self, request: &GenericRequest) -> Result<InstalledSubrequest> {
        let mut state_guard = self.request.state.lock();
        if state_guard.subrequest.is_some() {
            bail!("parallel subrequests are not allowed");
        }
        state_guard.subrequest = Some(request.clone());
        drop(state_guard);
        Ok(InstalledSubrequest(Arc::clone(&self.request)))
    }

    /// Builds a catalog object by ID.
    ///
    /// This is a wrapper around [`Catalog::build_blocking()`] that ensures
    /// cancellations propagate to the subrequest.
    pub fn build_blocking<T: CatalogObject>(
        &self,
        id: &CatalogId,
    ) -> Result<MigratedCatalogObject<T>> {
        self.cancel_if_unrequested()?;

        let (new_request, call_if_new) = self.catalog().new_request(id, self.depth);
        let id = new_request.requested_id.clone();

        match new_request.inner {
            RequestInner::Precomputed(result) => Ok(result.clone()?),
            RequestInner::Requested(generic_request) => {
                let waiter = generic_request.data.waiter.clone();

                // Move the subrequest into `self.request.state` so that it is
                // dropped if the original request is dropped.
                let installed_subrequest = match self.install_subrequest(&generic_request) {
                    Ok(installed) => installed,
                    Err(e) => {
                        drop(generic_request); // do not prevent cancellation of subrequest
                        if let Some(f) = call_if_new {
                            // Still complete the build in case someone else
                            // requested it after we requested it.
                            spawn_build_thread::<T>(&id, f);
                        }
                        return Err(e);
                    }
                };

                // Check for cycles after installing the subrequest, but with
                // the mutex unlocked.
                generic_request.check_for_subrequest_cycle_formation(&self.request)?;

                drop(generic_request); // do not prevent cancellation of subrequest

                // Build the object and/or wait until it has been built.
                if let Some(f) = call_if_new {
                    f();
                }
                // A shared subrequest can keep building for another requester,
                // so wait with a timeout and stop early if this build is
                // canceled.
                while !waiter.wait_timeout(CANCEL_CHECK_INTERVAL) {
                    self.cancel_if_unrequested()?;
                }

                drop(installed_subrequest);

                // The object should already be built. The error case here
                // should be impossible because we have already caught
                // cancellation.
                let result = self
                    .request
                    .catalog
                    .try_get::<T>(&id)
                    .ok_or_eyre("object is not yet built (should be impossible)")?;
                Ok(result?)
            }
        }
    }

    /// Parses an ID string and builds the corresponding catalog object.
    ///
    ///
    /// This is a wrapper around [`Catalog::build_blocking()`] that parses an ID
    /// from a string and ensures cancellations propagate to the subrequest.
    pub fn build_str_blocking<T: CatalogObject>(
        &self,
        id_str: &str,
    ) -> Result<MigratedCatalogObject<T>> {
        let type_name = T::catalog_type_name();
        self.build_blocking(
            &id_str
                .parse()
                .map_err(|e| eyre!("error parsing {type_name} ID string {id_str:?}: {e}"))?,
        )
    }

    /// Builds the corresponding catalog objects for a list of IDs specified in
    /// a single argument.
    pub fn build_list_blocking<T: CatalogObject>(
        &self,
        arg: &CatalogIdValue,
    ) -> Result<Vec<MigratedCatalogObject<T>>> {
        arg.clone()
            .into_list()?
            .into_iter()
            .map(|val| self.build_blocking(&val.into_id()?))
            .collect()
    }

    /// Returns a generator by its ID, if it exists.
    pub fn get_versioned_generator<T: CatalogObject>(
        &self,
        id: &VersionedCatalogWord,
    ) -> Option<&Arc<Generator<T>>> {
        self.catalog().get_versioned_generator(id)
    }

    /// Returns a generator by its ID, if it exists.
    ///
    /// When multiple versions exist, the one with the greatest version number
    /// is returned.
    pub fn get_generator<T: CatalogObject>(&self, id: &str) -> Option<&Arc<Generator<T>>> {
        self.catalog().get_generator(id)
    }

    /// Constructs a [`CatalogError`] at the current task.
    pub(super) fn error(&self, cause: impl Into<CatalogErrorCause>) -> Arc<CatalogError> {
        Arc::new(CatalogError {
            type_name: self.request.type_name,
            id: self.request.id.clone(),
            task_stack: self.request.state.lock().task_stack.clone(),
            cause: cause.into(),
        })
    }

    pub(super) fn store_result<T: CatalogObject>(self, result: CatalogResult<T>) {
        let catalog = self.catalog();
        let subcatalog = catalog.get_subcatalog::<T>().expect("missing subcatalog");
        let mut cache = subcatalog.cache.lock();

        // Bail if canceled because the task may have already been restarted.
        // It's important to do this while the subcatalog cache mutex is locked
        // to avoid race conditions.
        if self.cancel_if_unrequested().is_err() {
            log::trace!("task canceled; discarding result");
            return; // silently failure is ok
        }

        // Ensure that ID of constructed object matches ID of request
        if let Ok(migrated_obj) = &result {
            let constructed_id = migrated_obj.object.id();
            if self.id() == constructed_id {
                // ID of constructed object matches ID of request. ok.
            } else if let Some(stored_cache_entry) = cache.get(&constructed_id.to_string())
                && let CacheEntry::Done(stored_result) = stored_cache_entry
                && let Ok(stored_obj) = stored_result
                && Arc::ptr_eq(&stored_obj.object, &migrated_obj.object)
            {
                // ID of constructed object is different from ID of request, but
                // object matches cache entry with constructed ID. i.e., request
                // got redirected to a different ID. ok.
            } else {
                // ID does not match and is not an ID redirect.
                catalog.logger.warn(format!(
                    "{} `{}` has ID `{}` when built",
                    T::catalog_type_name(),
                    self.id(),
                    constructed_id,
                ));
            }
        }

        cache.insert(self.id().to_string(), CacheEntry::Done(result));
    }
}

/// Object generator.
pub struct Generator<T: CatalogObject> {
    /// Catalog ID without any parameters or subset.
    pub id: VersionedCatalogWord,
    /// Parameter types, ranges, and defaults.
    pub params: Vec<GeneratorParam>,
    /// Subset parameters.
    pub subset_params: Vec<GeneratorSubsetParam>,

    /// Options when validating parameters.
    pub validation: GeneratorParamValidation,

    /// Function to generate an the object from parameters.
    ///
    /// **This may be expensive. Do not call it from UI thread.**
    ///
    /// Inside this callback, generator parameters and subset can be retrieved
    /// from the provided [`BuildCtx::id`]. When building an object that
    /// supports subsets using [`Catalog::build()`] or a similar method, the
    /// subset will _always_ be included in [`BuildCtx::id`], even if it was
    /// omitted when requesting a catalog object.
    pub generate: GenerateFn<T>,
}

impl<T: CatalogObject> fmt::Debug for Generator<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct(&format!("Generator<{}>", std::any::type_name::<T>()))
            .field("id", &self.id)
            .field("params", &self.params)
            .finish_non_exhaustive()
    }
}

impl<T: CatalogObject> fmt::Display for Generator<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} generator `{}`", T::catalog_type_name(), self.id)
    }
}

impl<T: CatalogObject> Generator<T> {
    /// Constructs a generator that takes no parameters.
    ///
    /// The object is constructed only when requested.
    pub fn new_constant(
        id: VersionedCatalogWord,
        generate: impl 'static + Send + Sync + Fn(BuildCtx) -> Result<MigratedCatalogObject<T>>,
    ) -> Self {
        Self {
            id,
            params: vec![],
            subset_params: vec![],
            // validation doesn't matter; always empty
            validation: GeneratorParamValidation { allow_empty: true },
            generate: Box::new(generate),
        }
    }

    /// Returns an error if the ID does not match the generator parameters and
    /// canonicalizes the ID according to the generator.
    ///
    /// This catches most common error. Integer bounds are not checked.
    ///
    /// This method does not account for ID redirects.
    ///
    /// This method is idempotent.
    pub fn validate_and_canonicalize(&self, id: CatalogId) -> Result<CatalogId> {
        self.validate(&id)?;
        Ok(self.canonicalize(id))
    }

    /// Returns an error if the ID does not match the generator parameters.
    ///
    /// This catches most common error. Integer bounds are not checked.
    fn validate(&self, id: &CatalogId) -> Result<()> {
        if self.validation.allow_empty && id.args().is_empty() && id.subsets.is_empty() {
            return Ok(());
        }

        // Check arguments
        let expected = self.params.len();
        let got = id.args().len();
        if expected != got {
            bail!("{self} requires {expected} params; got {got}");
        }
        for (i, (param, arg)) in std::iter::zip(&self.params, id.args()).enumerate() {
            param
                .typed_value(arg.clone())
                .with_context(|| format!("bad value for param at index {i} for {self}"))?;
        }

        // Check subsets
        let mut subset_params_specified = vec![false; self.subset_params.len()];
        for subset in &id.subsets {
            let i = self
                .subset_params
                .iter()
                .position(|p| p.has_option(subset))
                .ok_or_else(|| eyre!("no subset {subset:?}"))?;
            if subset_params_specified[i] {
                bail!("subset {} was specified twice", self.subset_params[i]);
            }
            subset_params_specified[i] = true;
        }
        if let Some(i) = subset_params_specified.iter().position(|present| !present) {
            bail!("missing subset {}", self.subset_params[i]);
        }

        Ok(())
    }

    /// Canonicalizes the ID according to the generator.
    ///
    /// This method is idempotent.
    #[must_use]
    fn canonicalize(&self, mut id: CatalogId) -> CatalogId {
        // Canonicalize empty argument list
        if id.args().is_empty() {
            id.args = None;
        }

        // Set version number
        id.base.version = self.id.version;

        // Sort subsets
        id.subsets.sort();

        id
    }

    /// Returns the ID of some default value for this generator.
    pub fn default_id(&self) -> CatalogId {
        CatalogId::new(
            self.id.clone(),
            self.params.iter().map(|p| p.default.clone()),
            self.subset_params.iter().map(|p| p.default.clone()),
        )
    }
}

/// Type of [`Generator::generate`].
pub type GenerateFn<T> = Box<dyn Send + Sync + Fn(BuildCtx) -> Result<MigratedCatalogObject<T>>>;

/// Subset parameter for a [`Generator`].
#[derive(Debug, Clone)]
pub struct GeneratorSubsetParam {
    /// Available subsets. Only one of these may be selected at a time.
    ///
    /// Examples:
    ///
    /// - `rot`, `refl`
    /// - `doc`, `jumbl`
    /// - `doc`, `jumbl1`, `jumbl2`
    pub options: Vec<GeneratorSubsetParamValue>,
    /// Default subset to use when constructing the object, in case the ID does
    /// not specify.
    pub default: CatalogWord,
    /// Maximal subset, if there is an unambiguous answer. This is sometimes
    /// used as the default subset, such as when constructing one factor of a
    /// product puzzle.
    pub maximal: Option<CatalogWord>,
}

impl fmt::Display for GeneratorSubsetParam {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.options.iter().map(|o| &o.id).join("/"))?;
        write!(f, " subset")?;
        Ok(())
    }
}

impl GeneratorSubsetParam {
    pub fn has_option(&self, s: &str) -> bool {
        self.options.iter().any(|o| &*o.id == s)
    }
}

/// Allowed value for the subset parameter of a [`Generator`].
#[derive(Debug, Clone)]
pub struct GeneratorSubsetParamValue {
    /// ID suffix for the subset, such as `rot` or `refl`.
    pub id: CatalogWord,
    /// Human-friendly name for the subset, such as `Rotations` or
    /// `Reflections`.
    pub name: String,
}

/// Validation options for a generator.
#[derive(Debug, Clone)]
pub struct GeneratorParamValidation {
    /// Whether to allow an empty parameter list.
    ///
    /// This can be used to generate metadata for a generator itself.
    pub allow_empty: bool,
}

/// Removes a build's subrequest from its state when dropped.
///
/// This makes it impossible for an early return to leave a subrequest
/// installed.
struct InstalledSubrequest(Arc<GenericRequestData>);

impl Drop for InstalledSubrequest {
    fn drop(&mut self) {
        let subrequest = self.0.state.lock().subrequest.take();
        // Drop it only after releasing the lock, because dropping it may
        // recursively lock more request state.
        drop(subrequest);
    }
}
