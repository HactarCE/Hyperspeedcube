//! Statistics file format V1, deprecated in 2.0.0-zeta.13.

use hyperkdl::{DocSchemaProxy, TrivialProxy, Warning};
use kdl::*;

use super::v2::StatsDb;
use crate::Error;

/// Statistics file version.
pub const STATS_FILE_VERSION: i128 = 1;

/// Deserializes a version 1 statistics file.
pub fn deserialize(mut doc: KdlDocument, warnings: &mut Vec<Warning>) -> Result<StatsDb, Error> {
    Ok(StatsDb {
        last_modified: None,
        puzzles: hyperkdl::ChildrenMap::<_, TrivialProxy>::proxy_from_kdl_doc(
            &doc,
            hyperkdl::DeserCtx::new(warnings),
        )
        .unwrap_or_default(),
    })
}
