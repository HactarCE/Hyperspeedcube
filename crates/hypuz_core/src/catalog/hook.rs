use super::*;

/// Hook to modify catalog objects after generation.
///
/// This is primarily intended for programmatically adding presets in a way that
/// is user-extensible, such as default color schemes for duoprism generators.
pub struct CatalogHook<T> {
    /// ID of the catalog object to modify.
    ///
    /// This ID may contain [`CatalogIdValue::Wildcard`], which match any ID
    /// value. The values filling in these wildcards are passed as parameters to
    /// the callback.
    pub id_pattern: CatalogId,

    /// Priority of the hook. Low-priority hooks are called **first** and
    /// high-priority hooks are called **last**.
    pub priority: i64,

    /// Callback to run to modify a catalog object.
    pub callback: Box<dyn Send + Sync + Fn(&mut Arc<T>, Vec<CatalogIdValue>) -> eyre::Result<()>>,
}

impl<T> fmt::Debug for CatalogHook<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CatalogHook")
            .field("id_pattern", &self.id_pattern)
            .field("priority", &self.priority)
            .finish_non_exhaustive()
    }
}
