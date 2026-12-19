//! Log file format V2, deprecated in 2.0.0-zeta.13.

use hyperkdl::Warning;
use kdl::*;

use super::v3::LogFile;
use crate::Error;

/// Log file version.
pub const LOG_FILE_VERSION: i128 = 2;

/// Deserializes a preferences file from a KDL document without the magic string
/// or version node.
pub fn deserialize(doc: KdlDocument, warnings: &mut Vec<Warning>) -> Result<LogFile, Error> {
    let log_file = super::v3::deserialize(doc, warnings)?;
    // Catalog ID syntax will be automatically by the puzzle simulation.
    Ok(log_file)
}
