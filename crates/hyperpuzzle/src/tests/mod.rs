use std::fmt;
use std::io::Write;

use hypuz_core::{Catalog, CatalogBuilder};

mod hps_construction;
mod hps_euclid_integration_tests;
mod precision_balance;
mod verification;

fn load_new_catalog() -> Catalog {
    let mut catalog = CatalogBuilder::new();
    time_it("Loading all puzzles", || {
        crate::load_standard_catalog(&mut catalog, false).expect("error loading catalog");
        catalog.build().expect("error building catalog")
    })
    .0
}

fn time_it<T>(task: impl fmt::Display, f: impl FnOnce() -> T) -> (T, std::time::Duration) {
    print!("{task} ...");
    std::io::stdout().flush().expect("error flushing stdout");
    let t1 = std::time::Instant::now();
    let ret = f();
    let elapsed = t1.elapsed();
    println!(" done in {elapsed:?}");
    (ret, elapsed)
}
