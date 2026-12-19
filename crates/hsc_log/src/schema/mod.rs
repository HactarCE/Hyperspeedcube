//! Log file format schemas.

use std::str::FromStr;

use hyperkdl::{DocSchema, Warning};
use kdl::KdlDocument;

pub mod v2;
pub mod v3;

pub use v3 as latest;

/// Magic string that appears at the start of the log file.
pub const MAGIC_STRING: &str = "HyperspeedcubeLog";

/// Error returned when deserializing a log file fails.
pub type Error = hyperkdl::util::VersionedKdlError;

/// Deserializes a log file from a string, automatically migrating it to the
/// latest version.
pub fn deserialize(s: &str) -> Result<(latest::LogFile, Vec<Warning>), Error> {
    let mut doc = KdlDocument::from_str(s)?;

    let mut warnings = vec![];

    hyperkdl::util::remove_magic_string_if_present(&mut doc, MAGIC_STRING);
    let (version, version_span) =
        hyperkdl::util::remove_version_number(&mut doc).ok_or(Error::MissingVersion)?;
    if version > latest::LOG_FILE_VERSION {
        warnings.push(Warning {
            span: version_span,
            msg: "file was saved using a newer version and might not load correctly".to_owned(),
        });
    }

    let log_file = match version {
        2 => v2::deserialize(doc, &mut warnings)?,
        3 => v3::deserialize(doc, &mut warnings)?,
        _ => return Err(Error::UnsupportedVersion),
    };

    Ok((log_file, warnings))
}

impl latest::LogFile {
    /// Serializes the log file to a string.
    pub fn serialize(&self) -> String {
        let mut doc = self.to_kdl_doc();
        doc.nodes_mut()
            .insert(0, kdl::KdlNode::new(super::MAGIC_STRING));
        doc.nodes_mut().insert(1, {
            let mut node = kdl::KdlNode::new("version");
            node.push(kdl::KdlEntry::new(latest::LOG_FILE_VERSION));
            node
        });
        doc.autoformat();
        doc.to_string()
    }
}
