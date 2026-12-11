use super::*;

/// Entry in the catalog.
#[derive(Debug)]
pub(super) enum CacheEntry<T: CatalogObject> {
    /// A worker thread is building the object or is waiting to build the
    /// object.
    Building {
        /// Shared request data.
        ///
        /// This cannot be a [`GenericRequest`] because that has a `Drop` impl.
        request_data: Arc<GenericRequestData>,

        /// Notifier for [`Waiter`]s. This field is never accessed except
        /// implicitly by its [`Drop`] impl.
        _notify: NotifyWhenDropped,
    },
    /// Object has been built.
    Done(CatalogResult<T>),
}

impl<T: CatalogObject> CacheEntry<T> {
    pub(super) fn as_done(&self) -> Option<&CatalogResult<T>> {
        match self {
            CacheEntry::Building { .. } => None,
            CacheEntry::Done(result) => Some(result),
        }
    }

    pub(super) fn to_request_inner(&self) -> RequestInner<T> {
        match self {
            CacheEntry::Building { request_data, .. } => {
                RequestInner::Requested(GenericRequest::new(Arc::clone(request_data)))
            }
            CacheEntry::Done(result) => RequestInner::Precomputed(result.clone()),
        }
    }
}

/// Result stored in a [`Catalog`] and thus outputted by
/// [`Catalog::build_blocking()`] and [`Request::get_blocking()`].
pub type CatalogResult<T> = std::result::Result<MigratedCatalogObject<T>, Arc<CatalogError>>;

/// Result stored in a [`Catalog`] and thus outputted by
/// [`Catalog::build_blocking()`] and [`Request::get_blocking()`].
#[derive(Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MigratedCatalogObject<T: CatalogObject> {
    /// Generated object.
    pub object: Arc<T>,
    /// Migrations to apply when loading data using the object, such as puzzle
    /// log files.
    pub migrations: Vec<T::MigrationData>,
}

impl<T: CatalogObject> Clone for MigratedCatalogObject<T> {
    fn clone(&self) -> Self {
        Self {
            object: Arc::clone(&self.object),
            migrations: self.migrations.clone(),
        }
    }
}

impl<T: CatalogObject> From<Arc<T>> for MigratedCatalogObject<T> {
    fn from(object: Arc<T>) -> Self {
        let migrations = vec![];
        Self { object, migrations }
    }
}
