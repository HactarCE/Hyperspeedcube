//! Preferences file format V3, introduced in 2.0.0-zeta.13.

use hyperkdl::{DocSchema, Warning};
use kdl::*;

use super::Error;
use crate::Preferences;

/// Preferences file version. This **MUST** be incremented whenever breaking
/// changes are made to the preferences file format.
pub const PREFS_FILE_VERSION: i128 = 3;

/// Deserializes a preferences file from a KDL document without the magic string
/// or version node.
pub(super) fn deserialize(
    doc: KdlDocument,
    warnings: &mut Vec<Warning>,
) -> Result<Preferences, Error> {
    Ok(Preferences::from_kdl_doc(&doc, hyperkdl::DeserCtx::new(warnings)).unwrap_or_default())
}
