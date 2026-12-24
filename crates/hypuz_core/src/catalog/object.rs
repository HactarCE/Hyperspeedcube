use super::*;

/// Object with an ID (such as a puzzle or color system) that can be stored in
/// the catalog.
pub trait CatalogObject: 'static + Sized + Send + Sync + fmt::Debug {
    /// Data attached to redirects/migrations.
    type MigrationData: 'static + Sized + Send + Sync + fmt::Debug + Clone;

    /// Name of the type of object.
    fn catalog_type_name() -> &'static str;

    /// Returns the ID of a catalog object.
    fn id(&self) -> &CatalogId;
}

impl CatalogObject for Puzzle {
    type MigrationData = crate::TwistMigration;

    fn catalog_type_name() -> &'static str {
        "puzzle"
    }

    fn id(&self) -> &CatalogId {
        &self.meta.id
    }
}

impl CatalogObject for ColorSystem {
    type MigrationData = crate::ColorMigration;

    fn catalog_type_name() -> &'static str {
        "color system"
    }

    fn id(&self) -> &CatalogId {
        &self.id
    }
}

impl CatalogObject for TwistSystem {
    type MigrationData = ();

    fn catalog_type_name() -> &'static str {
        "twist system"
    }

    fn id(&self) -> &CatalogId {
        &self.id
    }
}

impl CatalogObject for PuzzleListEntry {
    type MigrationData = ();

    fn catalog_type_name() -> &'static str {
        "puzzle list entry"
    }

    fn id(&self) -> &CatalogId {
        &self.id
    }
}
