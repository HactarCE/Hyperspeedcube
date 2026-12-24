//! Versioned statistics file schemas.

pub mod v1;
pub mod v2;

use std::str::FromStr;

use hyperkdl::{DocSchema, Warning};
use kdl::KdlDocument;
pub use v2 as latest;

/// Magic string that appears at the start of the stats file.
pub const MAGIC_STRING: &str = "HyperspeedcubeStats";

/// Error returned when deserializing the stats file fails.
pub type Error = hyperkdl::util::VersionedKdlError;

/// Deserializes a statistics file from a string, automatically migrating it to
/// the latest version.
pub fn deserialize(s: &str) -> std::result::Result<(latest::StatsDb, Vec<Warning>), Error> {
    let mut doc = KdlDocument::from_str(s)?;

    let mut warnings = vec![];

    hyperkdl::util::remove_magic_string_if_present(&mut doc, MAGIC_STRING);
    let (version, version_span) =
        hyperkdl::util::remove_version_number(&mut doc).unwrap_or((1, doc.span()));
    if version > latest::STATS_FILE_VERSION {
        warnings.push(Warning {
            span: version_span,
            msg: "file was saved using a newer version and might not load correctly".to_owned(),
        });
    }
    let stats = match version {
        1 => v1::deserialize(doc, &mut warnings)?,
        2 => v2::deserialize(doc, &mut warnings)?,
        _ => return Err(Error::UnsupportedVersion),
    };

    Ok((stats, warnings))
}

impl latest::StatsDb {
    /// Serializes the stats file to a string.
    pub fn serialize(&self) -> String {
        let mut doc = self.to_kdl_doc();
        doc.nodes_mut()
            .insert(0, kdl::KdlNode::new(super::MAGIC_STRING));
        doc.nodes_mut().insert(1, {
            let mut node = kdl::KdlNode::new("version");
            node.push(kdl::KdlEntry::new(latest::STATS_FILE_VERSION));
            node
        });
        doc.autoformat();
        doc.to_string()
    }
}
