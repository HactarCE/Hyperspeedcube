use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::mpsc;

use hyperpuzzle::notation::Str;
use hyperpuzzle::{CatalogId, CatalogObject, ColorSystem, PerColor, Puzzle, PuzzleListEntry};

/// Modal that asks the user whether they want to upgrade puzzle IDs in the
/// stats file, solves directory, and preferences.
#[derive(Debug)]
pub enum MigrationCheck {
    Checking {
        rx: mpsc::Receiver<MigrationPlan>,
        display_if_empty: bool,
    },
    ModalOpen(MigrationPlan),
    Dismissed,
}

impl MigrationCheck {
    /// Advances the migration check state machine, opening the modal if the
    /// background check finished and found migrations to apply.
    pub fn poll(&mut self) {
        if let Self::Checking {
            rx,
            display_if_empty,
        } = self
        {
            match rx.try_recv() {
                Ok(plan) if plan.is_trivial() && !*display_if_empty => *self = Self::Dismissed,
                Ok(plan) => *self = Self::ModalOpen(plan),
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    log::error!("migration channel disconnected");
                    *self = Self::Dismissed;
                }
            }
        }
    }

    pub fn new(
        prefs: &hsc_prefs::Preferences,
        stats: &hsc_stats::StatsDb,
        display_if_empty: bool,
    ) -> Self {
        let (tx, rx) = mpsc::channel();

        let mut prefs_color_system_ids = HashSet::<String>::new();
        let mut prefs_puzzle_ids = HashSet::<String>::new();
        let mut solves_puzzle_ids = HashSet::<String>::new();
        let mut stats_puzzle_ids = HashSet::<String>::new();

        // Read puzzle and color system IDs from prefs.
        prefs_color_system_ids.extend(prefs.color_schemes.all_color_system_ids().cloned());
        prefs_puzzle_ids.extend(prefs.filters.keys().cloned());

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
                prefs_puzzle_ids: make_migration_map::<PuzzleListEntry>(prefs_puzzle_ids, false),
                solves_puzzle_ids: make_migration_map::<PuzzleListEntry>(solves_puzzle_ids, true),
                stats_puzzle_ids: make_migration_map::<PuzzleListEntry>(stats_puzzle_ids, true),

                backup_prefs: true,
                backup_solves: false,
                backup_stats: true,

                solves_dir_size: solves_dir_size(),
            };

            log::info!(
                "Found {} ID migrations in {:?}",
                remap.len(),
                start_time.elapsed(),
            );
            _ = tx.send(remap); // ignore errors
        });

        Self::Checking {
            rx,
            display_if_empty,
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct MigrationPlan {
    pub last_version: String,

    pub prefs_color_system_ids: BTreeMap<String, (String, bool)>,
    pub prefs_puzzle_ids: BTreeMap<String, (String, bool)>,
    pub solves_puzzle_ids: BTreeMap<String, (String, bool)>,
    pub stats_puzzle_ids: BTreeMap<String, (String, bool)>,

    pub backup_prefs: bool,
    pub backup_solves: bool,
    pub backup_stats: bool,

    /// Size (disk usage) of the solves directory, formatted as a string like
    /// `15.3 KiB`. This is cached to avoid computing it every frame.
    pub solves_dir_size: String,
}

impl MigrationPlan {
    fn new(last_version: String) -> Self {
        Self {
            last_version,
            ..Default::default()
        }
    }

    /// Backs up the affected user data and applies all migrations in this
    /// plan.
    pub fn apply(
        &self,
        prefs: &mut hsc_prefs::Preferences,
        stats: &mut hsc_stats::StatsDb,
    ) -> eyre::Result<()> {
        let catalog = hyperpuzzle::catalog();

        // Back up data.
        if self.backup_prefs
            && let Ok(path) = hsc_paths::prefs_file()
        {
            hsc_paths::move_to_backup_file(path);
        }
        if self.backup_stats
            && let Ok(path) = hsc_paths::stats_file()
        {
            hsc_paths::move_to_backup_file(path);
        }
        if self.backup_solves
            && let Ok(solves_dir) = hsc_paths::solves_dir()
        {
            let backup_dir = hsc_paths::backup_path(solves_dir);
            copy_dir_recursive(solves_dir, &backup_dir)?;
        }

        // Migrate preference IDs.
        let mut color_names = BTreeMap::<String, PerColor<Str>>::new();
        for (new_id, is_selected) in self.prefs_color_system_ids.values() {
            if *is_selected
                && let Ok(new_id_parsed) = new_id.parse::<hyperpuzzle::CatalogId>()
                && let Ok(migrated) = catalog.build_blocking::<ColorSystem>(&new_id_parsed)
            {
                color_names.insert(new_id.clone(), migrated.object.names.list().clone());
            }
        }
        prefs.migrate_ids(
            |id| {
                self.prefs_puzzle_ids
                    .get(id)
                    .filter(|(_, is_selected)| *is_selected)
                    .map(|(new_id, _)| new_id.clone())
            },
            |id| {
                self.prefs_color_system_ids
                    .get(id)
                    .filter(|(_, is_selected)| *is_selected)
                    .map(|(new_id, _)| new_id.clone())
            },
            |id| color_names.get(id),
            |old_id, name| {
                let migrated_color_system = catalog
                    .build_blocking::<ColorSystem>(&old_id.parse().ok()?)
                    .ok()?;
                Some(
                    migrated_color_system
                        .migrations
                        .iter()
                        .try_fold(name.to_string(), |prev_name, f| {
                            (f.migrate_color)(prev_name).ok()
                        })?
                        .into(),
                )
            },
            |_old_id, name| None, // TODO: migrate color names
            |_old_id, name| None, // TODO: migrate piece type names
        );

        // Migrate statistics.
        for (old_id, (new_id, is_selected)) in &self.stats_puzzle_ids {
            if *is_selected && let Some(pbs) = stats.puzzles.remove(old_id) {
                match stats.puzzles.entry(new_id.clone()) {
                    std::collections::btree_map::Entry::Vacant(e) => {
                        e.insert(pbs);
                    }
                    std::collections::btree_map::Entry::Occupied(mut e) => {
                        merge_puzzle_pbs(e.get_mut(), pbs);
                    }
                }
            }
        }
        if !self.stats_puzzle_ids.is_empty() {
            stats.update_last_modified_time();
        }

        // Migrate solves directory names.
        if let Ok(solves_dir) = hsc_paths::solves_dir() {
            for (old_id, (new_id, is_selected)) in &self.solves_puzzle_ids {
                if *is_selected {
                    let old_paths = [old_id.clone(), old_id.replace(':', "~")];
                    for old_path in old_paths {
                        let old_path = solves_dir.join(old_path);
                        if !old_path.is_dir() {
                            continue;
                        }
                        let new_path = solves_dir.join(new_id);
                        if new_path.exists() {
                            copy_dir_recursive(&old_path, &new_path)?;
                            std::fs::remove_dir_all(&old_path)?;
                        } else {
                            std::fs::rename(&old_path, &new_path)?;
                        }
                        break;
                    }
                }
            }
        }

        Ok(())
    }

    /// Returns whether there is nothing to migrate.
    pub fn is_trivial(&self) -> bool {
        let Self {
            last_version: _,
            prefs_color_system_ids,
            prefs_puzzle_ids,
            solves_puzzle_ids,
            stats_puzzle_ids,

            backup_prefs: _,
            backup_solves: _,
            backup_stats: _,

            solves_dir_size: _,
        } = self;

        prefs_color_system_ids.is_empty()
            && prefs_puzzle_ids.is_empty()
            && solves_puzzle_ids.is_empty()
            && stats_puzzle_ids.is_empty()
    }

    /// Returns the number of IDs to migrate.
    ///
    /// This double-counts among prefs, solves, and stats.
    pub fn len(&self) -> usize {
        let Self {
            last_version: _,
            prefs_color_system_ids,
            prefs_puzzle_ids,
            solves_puzzle_ids,
            stats_puzzle_ids,

            backup_prefs: _,
            backup_solves: _,
            backup_stats: _,

            solves_dir_size: _,
        } = self;

        prefs_color_system_ids.len()
            + prefs_puzzle_ids.len()
            + solves_puzzle_ids.len()
            + stats_puzzle_ids.len()
    }
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            std::fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

fn merge_puzzle_pbs(dst: &mut hsc_stats::PuzzlePBs, src: hsc_stats::PuzzlePBs) {
    if let Some(first) = src.first
        && dst.first.is_none_or(|existing| first.time < existing.time)
    {
        dst.first = Some(first);
    }
    if let Some(fmc) = src.fmc
        && dst
            .fmc
            .as_ref()
            .is_none_or(|existing| fmc.stm < existing.stm)
    {
        dst.fmc = Some(fmc);
    }
    if let Some(speed) = src.speed
        && dst
            .speed
            .as_ref()
            .is_none_or(|existing| speed.duration < existing.duration)
    {
        dst.speed = Some(speed);
    }
    if let Some(blind) = src.blind
        && dst
            .blind
            .as_ref()
            .is_none_or(|existing| blind.duration < existing.duration)
    {
        dst.blind = Some(blind);
    }
}

fn solves_dir_size() -> String {
    let Ok(solves_dir) = hsc_paths::solves_dir() else {
        return format_size(0);
    };
    format_size(dir_size(solves_dir))
}

fn dir_size(path: &std::path::Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| {
            let path = entry.path();
            if path.is_dir() {
                dir_size(&path)
            } else {
                entry.metadata().map_or(0, |meta| meta.len())
            }
        })
        .sum()
}

fn format_size(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "KiB", "MiB", "GiB", "TiB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit + 1 < UNITS.len() {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        // Display 3 sigfigs
        let prec = (2.0 - size.log10().floor()).clamp(0.0, 2.0) as usize;
        format!("{size:.prec$} {}", UNITS[unit])
    }
}

/// Returns a map from old catalog ID to new catalog ID with a boolean
/// indicating the checkbox state.
fn make_migration_map<T: CatalogObject>(
    old_ids: HashSet<String>,
    strip_version: bool,
) -> BTreeMap<String, (String, bool)> {
    let catalog = hyperpuzzle::catalog();

    let mut ret = BTreeMap::new();

    for old_id_str in old_ids {
        if let Some(mut new_id) = get_migrated_catalog_id::<T>(&old_id_str) {
            if strip_version {
                new_id.strip_versions();
            }
            let new_id_str = new_id.to_string();
            if new_id_str != old_id_str {
                ret.insert(old_id_str, (new_id_str, true));
            }
        } else {
            let type_name = T::catalog_type_name();
            log::warn!("unable to migrate {type_name} ID `{old_id_str}`");
        }
    }

    ret
}

fn get_migrated_catalog_id<T: CatalogObject>(id: &str) -> Option<CatalogId> {
    let t = std::time::Instant::now();
    let build_result = hyperpuzzle::catalog().build_blocking::<T>(&id.parse().ok()?);

    let elapsed = t.elapsed();
    if elapsed > std::time::Duration::from_millis(10) {
        let type_name = T::catalog_type_name();
        log::warn!("migrating {type_name} ID `{id}` took {elapsed:?}");
    }

    Some(build_result.ok()?.object.id().clone())
}
