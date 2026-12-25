//! Catalog of all official puzzles for Hyperspeedcube.
//!
//! For convenience, this crate also re-exports all of `hypuz_core`.
//!
//! # Example
//!
//! ```rust
//! # use std::sync::Arc;
//! # use hyperpuzzle::{CatalogId, Puzzle};
//! hyperpuzzle::load_global_catalog();
//!
//! let id: CatalogId = "cube_ft(3)".parse().unwrap();
//! let puzzle: Arc<Puzzle> = hyperpuzzle::catalog().build_blocking(id).unwrap();
//! assert_eq!("3x3x3", puzzle.meta.name);
//!
//! let id: CatalogId = "cube_ft(2)".parse().unwrap();
//! let puzzle: Arc<Puzzle> = hyperpuzzle::catalog().build_blocking(id).unwrap();
//! assert_eq!("2x2x2", puzzle.meta.name);
//! ```
//!
//! # Dynamically loading Hyperpuzzlescript files
//!
//! By default, the built-in files are baked in. To load them at runtime, add
//! this to your `Cargo.toml`:
//!
//! ```toml
//! hyperpuzzlescript = { version = "*", features = ["hsc_paths"] }
//! ```

use std::sync::{Arc, LazyLock, mpsc};

#[cfg(test)]
use criterion as _;
pub use hypuz_core as core;
pub use hypuz_core::*;
pub use hypuz_impl_euclid as euclid;
use parking_lot::Mutex;
pub use prelude::*;

/// Prelude of common imports.
pub mod prelude {
    pub use hypuz_core::prelude::*;
    pub use hypuz_impl_euclid::prelude::*;
}

/// Global catalog.
///
/// Even though [`Catalog`] already contains an `Arc<Mutex<T>>` internally, we
/// use another layer of `Arc<Mutex<Catalog>>` here so that we can reset the
/// catalog without interfering with old references to it.
static CATALOG: LazyLock<Arc<Mutex<Catalog>>> =
    LazyLock::new(|| Arc::new(Mutex::new(Catalog::default())));

/// Global catalog for use in integration tests.
///
/// On first use, this is initialized by loading from the HPS files just like in
/// the Hyperspeedcube application.
///
/// This is unsuitable for use in interactive applications because it cannot be
/// reloaded. Prefer [`load_global_catalog()`] + [`catalog()`].
pub static TEST_CATALOG: LazyLock<Catalog> = LazyLock::new(|| build_standard_catalog(false));

/// Returns the global catalog.
pub fn catalog() -> Catalog {
    CATALOG.lock().clone()
}

/// Reloads all puzzle backends into the global catalog and clears the cache.
pub fn load_global_catalog() {
    let new_catalog = build_standard_catalog(true);
    *CATALOG.lock() = new_catalog;
}

/// Constructs a new catalog with all puzzle backends.
#[must_use]
pub fn build_standard_catalog(capture_hps_output: bool) -> Catalog {
    let catalog_builder = CatalogBuilder::default();
    load_standard_catalog(&catalog_builder, capture_hps_output).expect("error loading catalog");
    catalog_builder.build().expect("error building catalog")
}

/// Loads all puzzle backends into a catalog builder.
pub fn load_standard_catalog(
    catalog: &CatalogBuilder,
    capture_hps_output: bool,
) -> eyre::Result<()> {
    let mut rt = hyperpuzzlescript::Runtime::new();

    if capture_hps_output {
        let logger = catalog.logger()?;
        rt.on_print = Box::new(move |filename, msg| {
            logger.log(LogLine {
                level: Level::Info,
                filename: filename.map(str::to_owned),
                msg,
                full: None,
            });
        });

        let logger = catalog.logger()?;
        rt.on_diagnostic = Box::new(move |modules, diagnostic| {
            logger.log(LogLine {
                level: match diagnostic.msg {
                    hyperpuzzlescript::Diagnostic::Error(_) => Level::Error,
                    hyperpuzzlescript::Diagnostic::Warning(_) => Level::Warn,
                },
                filename: modules.get_path(diagnostic.span.context).map(str::to_owned),
                msg: diagnostic.msg.to_string(),
                full: Some(diagnostic.formatted(modules)),
            });
        });
    }

    let (eval_tx, eval_rx) = hyperpuzzlescript::EvalRequestTx::new();

    // Add base built-ins.
    rt.with_builtins(hyperpuzzlescript::builtins::define_base_in)
        .expect("error defining HPS built-ins");

    // Add catalog built-ins.
    rt.with_builtins(|builtins| {
        hyperpuzzlescript::builtins::catalog::define_in(builtins, catalog, &eval_tx)
    })
    .expect("error defining HPS catalog built-ins");

    hypuz_impl_euclid::hps::register_hps_engines(&mut rt);
    rt.with_builtins(|builtins| hypuz_impl_euclid::hps::define_in(builtins, catalog))
        .expect("error defining HPS symmetric built-ins");
    hypuz_impl_euclid::add_catalog_entries(catalog)
        .expect("error adding symmetric puzzles to catalog");

    // Load user files on a new thread in case it panics.
    rt.modules.add_default_files();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        rt.exec_all_files();
        tx.send(()).expect("HPS exec receiver dropped");
        for eval_request in eval_rx {
            eval_request(&mut rt);
        }
    });
    // Wait for files to finish loading.
    if rx.recv().is_err() {
        catalog.logger()?.error(hyperpuzzlescript::HpsThreadPanic);
    }

    Ok(())
}

#[cfg(test)]
mod tests;
