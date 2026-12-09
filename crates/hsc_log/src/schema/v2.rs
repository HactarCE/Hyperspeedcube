/// Log file version.
pub const LOG_FILE_VERSION: i128 = 3;

use hyperkdl::Warning;
use kdl::*;

use super::v3::LogFile;
use crate::Error;

/// Deserializes a log file from a string and updates it to the latest schema.
pub fn deserialize(mut doc: KdlDocument, warnings: &mut Vec<Warning>) -> Result<LogFile, Error> {
    if let Some((version, _)) = crate::remove_kdl_version_number(&mut doc)
        && version != LOG_FILE_VERSION
    {
        return Err(Error::UnsupportedVersion);
    }

    let mut log_file = super::v3::deserialize(doc, warnings)?;

    // Convert IDs to new syntax
    for solve in &mut log_file.solves {
        if let Some(id) =
            hypuz_core::catalog_id_migration_zeta_12::parse_zeta12_id(&solve.puzzle.id)
        {
            solve.puzzle.id = id.to_string();
        }
    }

    Ok(log_file)
}
