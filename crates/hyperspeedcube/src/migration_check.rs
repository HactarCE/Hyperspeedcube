use std::{
    collections::{BTreeMap, HashSet},
    sync::mpsc,
};

use hyperkdl::kdl::de;
use hyperpuzzle::{Catalog, CatalogId, CatalogObject, ColorSystem, Puzzle, PuzzleListEntry};

/// Modal that asks the user whether they want to upgrade puzzle IDs in the
/// stats file, solves directory, and preferences.
pub enum MigrationCheck {
    Checking(mpsc::Receiver<MigrationPlan>),
    ModalOpen(MigrationPlan),
    Dismissed,
}

impl MigrationCheck {
    pub fn new(prefs: &hsc_prefs::Preferences, stats: &hsc_stats::StatsDb) -> Self {
        let (tx, rx) = mpsc::channel();

        let mut prefs_color_system_ids = HashSet::<String>::new();
        let mut prefs_puzzle_ids = HashSet::<String>::new();
        let mut solves_puzzle_ids = HashSet::<String>::new();
        let mut stats_puzzle_ids = HashSet::<String>::new();

        // Read puzzle and color system IDs from prefs.
        prefs_color_system_ids.extend(prefs.color_schemes.all_color_system_ids().cloned());
        prefs_color_system_ids.extend(prefs.filters.keys().cloned());

        // Read puzzle IDs from stats.
        stats_puzzle_ids.extend(stats.puzzles.keys().cloned());

        // Read puzzle IDs from solves dir.
        if let Ok(solves_dir) = hsc_paths::solves_dir()
            && let Ok(dir_entries) = std::fs::read_dir(solves_dir)
        {
            for entry_result in dir_entries {
                if let Ok(entry) = entry_result
                    && entry.path().is_dir()
                {
                    // In HSC-v2.0.0-zeta.12 and earlier, stats files used old
                    // ID syntax `generator:arg1,arg2` instead of
                    // `generator(arg1,arg2)` and paths used `~` instead of `:`.
                    solves_puzzle_ids.insert(entry.file_name().to_string_lossy().replace('~', ":"));
                }
            }
        }

        let last_version = prefs.hsc_version.clone();

        std::thread::spawn(move || {
            log::info!("Checking for ID migrations");
            let start_time = std::time::Instant::now();
            let mut remap = MigrationPlan {
                last_version,
                prefs_color_system_ids: make_migration_map::<ColorSystem>(
                    prefs_color_system_ids,
                    false,
                ),
                prefs_puzzle_ids: make_migration_map::<Puzzle>(prefs_puzzle_ids, false),
                solves_puzzle_ids: make_migration_map::<Puzzle>(solves_puzzle_ids, true),
                stats_puzzle_ids: make_migration_map::<Puzzle>(stats_puzzle_ids, true),
            };

            log::info!(
                "Found {} ID migrations in {:?}",
                remap.len(),
                start_time.elapsed(),
            );
            _ = tx.send(remap); // ignore errors
        });

        Self::Checking(rx)
    }
}

#[derive(Debug, Default)]
pub struct MigrationPlan {
    pub last_version: String,
    pub prefs_color_system_ids: BTreeMap<String, String>,
    pub prefs_puzzle_ids: BTreeMap<String, String>,
    pub solves_puzzle_ids: BTreeMap<String, String>,
    pub stats_puzzle_ids: BTreeMap<String, String>,
}

impl MigrationPlan {
    fn new(last_version: String) -> Self {
        Self {
            last_version,
            ..Default::default()
        }
    }

    pub fn is_empty(&self) -> bool {
        let Self {
            last_version: _,
            prefs_color_system_ids,
            prefs_puzzle_ids,
            solves_puzzle_ids,
            stats_puzzle_ids,
        } = self;

        prefs_color_system_ids.is_empty()
            && prefs_puzzle_ids.is_empty()
            && solves_puzzle_ids.is_empty()
            && stats_puzzle_ids.is_empty()
    }

    pub fn len(&self) -> usize {
        let Self {
            last_version: _,
            prefs_color_system_ids,
            prefs_puzzle_ids,
            solves_puzzle_ids,
            stats_puzzle_ids,
        } = self;

        prefs_color_system_ids.len()
            + prefs_puzzle_ids.len()
            + solves_puzzle_ids.len()
            + stats_puzzle_ids.len()
    }
}

fn make_migration_map<T: CatalogObject>(
    old_ids: HashSet<String>,
    strip_version: bool,
) -> BTreeMap<String, String> {
    let catalog = hyperpuzzle::catalog();

    let mut ret = BTreeMap::new();

    for old_id_str in old_ids {
        if let Ok(old_id) = old_id_str.parse()
            && let Ok(migrated_puzzle_list_entry) =
                catalog.build_blocking::<PuzzleListEntry>(&old_id)
        {
            let mut new_id = migrated_puzzle_list_entry.object.id.clone();
            if strip_version {
                new_id.strip_versions();
            }
            let new_id_str = new_id.to_string();
            if new_id_str != old_id_str {
                ret.insert(old_id_str, new_id_str);
            }
        }
    }

    ret
}
