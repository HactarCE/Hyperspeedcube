//! Log file format schemas.

use std::str::FromStr;

use hyperkdl::{DocSchema, Warning};
use kdl::KdlDocument;

pub mod v3;

pub use v3 as latest;

/// Magic string that appears at the start of the preferences file.
pub const MAGIC_STRING: &str = "HyperspeedcubePreferences";

/// Error returned when deserializing a log file fails.
pub type Error = hyperkdl::util::VersionedKdlError;

/// Deserializes a log file from a string, automatically migrating it to the
/// latest version.
pub fn deserialize(s: &str) -> Result<(crate::Preferences, Vec<Warning>), Error> {
    let mut doc = KdlDocument::from_str(s)?;

    let mut warnings = vec![];

    hyperkdl::util::remove_magic_string_if_present(&mut doc, MAGIC_STRING);
    let (version, version_span) =
        hyperkdl::util::remove_version_number(&mut doc).ok_or(Error::MissingVersion)?;
    if version > latest::PREFS_FILE_VERSION {
        warnings.push(Warning {
            span: version_span,
            msg: "file was saved using a newer version and might not load correctly".to_owned(),
        });
    }

    let prefs = match version {
        3 => v3::deserialize(doc, &mut warnings)?,
        _ => return Err(Error::UnsupportedVersion),
    };

    Ok((prefs, warnings))
}

impl crate::Preferences {
    /// Serializes the log file to a string.
    pub fn serialize(&self) -> String {
        let mut doc = self.to_kdl_doc();
        doc.nodes_mut().insert(0, kdl::KdlNode::new(MAGIC_STRING));
        doc.nodes_mut().insert(1, {
            let mut node = kdl::KdlNode::new("version");
            node.push(kdl::KdlEntry::new(latest::PREFS_FILE_VERSION));
            node
        });
        doc.autoformat();

        // Add newlines for aesthetics.
        if let Some(f) = doc.nodes_mut()[1].format_mut() {
            f.trailing += "\n";
        }
        for node in doc.nodes_mut() {
            if node.children().is_some()
                && let Some(f) = node.format_mut()
            {
                f.leading += "\n";
            }
        }

        doc.to_string()
    }
}
