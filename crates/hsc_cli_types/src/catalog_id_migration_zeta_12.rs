//! Catalog ID migration from HSC 2.0.0-zeta.12 and earlier.

use crate::catalog_id::{CatalogId, CatalogIdValue, CatalogWord};

/// Parses an ID from the HSC 2.0.0-zeta.12 format (`puzzle_id:arg1,arg2`).
///
/// Returns `None` if `id_str` is not a valid HSC 2.0.0-zeta.12 catalog ID.
pub fn parse_zeta12_id(id_str: &str) -> Option<CatalogId> {
    if let Some((base, args)) = id_str.split_once(':') {
        let args: Vec<_> = args
            .split(',')
            .map(|s| s.parse::<CatalogIdValue>().ok())
            .collect::<Option<Vec<CatalogIdValue>>>()?;
        Some(CatalogId::new(base.parse::<CatalogWord>().ok()?, args, []))
    } else {
        Some(CatalogId::new(id_str.parse::<CatalogWord>().ok()?, [], []))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_name() {}
}
