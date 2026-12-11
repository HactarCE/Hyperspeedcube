//! Statistics file format V1, deprecated in 2.0.0-zeta.13.

use hyperkdl::{DocSchemaProxy, TrivialProxy, Warning};
use kdl::*;

use super::v2::StatsDb;
use crate::Error;

/// Statistics file version.
pub const STATS_FILE_VERSION: i128 = 1;

/// Deserializes a version 1 statistics file.
pub fn deserialize(mut doc: KdlDocument, warnings: &mut Vec<Warning>) -> Result<StatsDb, Error> {
    hsc_log::util::remove_expected_version_number_if_present(&mut doc, STATS_FILE_VERSION)?;

    Ok(StatsDb {
        last_modified: None,
        puzzles: hyperkdl::ChildrenMap::<TrivialProxy>::proxy_from_kdl_doc(
            &doc,
            hyperkdl::DeserCtx::new(warnings),
        )
        .unwrap_or_default(),
    })
}
