use hyperkdl::Warning;
use kdl::*;

use super::v3::LogFile;
use crate::Error;

/// Log file version.
pub const LOG_FILE_VERSION: i128 = 2;

/// Deserializes a log file from a string and updates it to the latest schema.
pub fn deserialize(mut doc: KdlDocument, warnings: &mut Vec<Warning>) -> Result<LogFile, Error> {
    crate::util::remove_expected_version_number_if_present(&mut doc, LOG_FILE_VERSION)?;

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
