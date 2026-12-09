//! Database of personal bests.

use std::str::FromStr;

use eyre::Result;
use hyperkdl::Warning;
use kdl::KdlDocument;

/// Error returned when deserializing a stats file fails.
pub type Error = hsc_log::Error;

mod schema;
pub use schema::latest::*;

/// Deserializes a statistics file from a string, automatically migrating it to
/// the latest version.
pub fn deserialize(s: &str) -> std::result::Result<(schema::latest::StatsDb, Vec<Warning>), Error> {
    let mut doc = KdlDocument::from_str(s)?;

    let mut warnings = vec![];

    let stats = match remove_kdl_version_number(&mut doc) {
        None => schema::v1::deserialize(doc, &mut warnings)?,
        Some((version, version_span)) => {
            if version > schema::latest::STATS_FILE_VERSION {
                warnings.push(Warning {
                    span: version_span,
                    msg: "This file was saved using a newer version, and might not load correctly"
                        .to_owned(),
                });
            }

            match version {
                2 => schema::v2::deserialize(doc, &mut warnings)?,
                _ => return Err(Error::UnsupportedVersion),
            }
        }
    };

    Ok((stats, warnings))
}

/// Removes the `version` node from the document and returns its version number
/// and span.
fn remove_kdl_version_number(
    doc: &mut KdlDocument,
) -> Option<(i128, hyperkdl::miette::SourceSpan)> {
    let nodes = doc.nodes_mut();
    let version_node_index = nodes
        .iter_mut()
        .position(|node| node.name().value() == "version")?;
    let version_node = nodes.remove(version_node_index);
    let version_number = version_node.entries().iter().next()?.value().as_integer()?;
    Some((version_number, version_node.span()))
}

/// Saves the statistics file, overwriting the existing one.
pub fn save(stats: &StatsDb) -> Result<()> {
    let path = hsc_paths::stats_file()?;
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    std::fs::write(path, stats.serialize())?;
    Ok(())
}

/// Loads the statistics file, backing it up if there were any errors or
/// warnings on load.
pub fn load() -> StatsDb {
    // IIFE to mimic try_block
    (|| {
        let path = hsc_paths::stats_file().ok()?;
        let file_contents = std::fs::read_to_string(path).ok()?;
        match StatsDb::deserialize(&file_contents) {
            Ok((stats, warnings)) if warnings.is_empty() => Some(stats),
            Ok((stats, warnings)) => {
                for warning in warnings {
                    log::warn!("Warning loading stats: {warning}");
                }
                hsc_paths::move_to_backup_file(path);
                Some(stats)
            }
            Err(e) => {
                log::error!("Error loading stats: {e}");
                hsc_paths::move_to_backup_file(path);
                None
            }
        }
    })()
    .unwrap_or_default()
}

impl StatsDb {
    /// Deserializes the PB database from a string, automatically migrating it
    /// to the latest version.
    pub fn deserialize(s: &str) -> std::result::Result<(Self, Vec<Warning>), Error> {
        crate::deserialize(s)
    }
}

#[cfg(test)]
mod tests {
    const V1_FILE: &str = "// Hyperspeedcube PB database\n\
        \"cube_ft(3)\" {\n\
            first \"2026-03-25T02:02:06.054Z\"\n\
        }\n";

    #[test]
    fn test_stats_round_trip() {
        let (stats, warnings) = crate::deserialize(V1_FILE).unwrap();
        assert!(warnings.is_empty());
        assert!(stats.pbs("cube_ft(3)").first.is_some());

        let serialized = stats.serialize();
        assert!(serialized.contains("version 2"));

        let (deserialized, warnings) =
            crate::deserialize(&serialized).expect("serialized stats should deserialize");
        assert!(warnings.is_empty());
        assert_eq!(stats, deserialized);
    }
}
