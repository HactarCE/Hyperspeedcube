//! Log file format V2, deprecated in 2.0.0-zeta.13.

use hyperkdl::Warning;
use kdl::*;

use super::v3::LogFile;
use crate::Error;

/// Log file version.
pub const LOG_FILE_VERSION: i128 = 2;

/// Deserializes a log file from a string and updates it to the latest schema.
pub fn deserialize(mut doc: KdlDocument, warnings: &mut Vec<Warning>) -> Result<LogFile, Error> {
    crate::util::remove_expected_version_number_if_present(&mut doc, LOG_FILE_VERSION)?;

    let log_file = super::v3::deserialize(doc, warnings)?;

    Ok(log_file)
}
