//! Database of personal bests.

use eyre::Result;
use hyperkdl::Warning;

mod schema;

pub use schema::latest::*;
pub use schema::{Error, MAGIC_STRING, deserialize};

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
