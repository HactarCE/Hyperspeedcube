#![allow(missing_docs)]

use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::LazyLock;
use std::{env, fmt};

use directories::ProjectDirs;

/// Whether this is an official build of the software (as opposed to a local
/// build).
pub const IS_OFFICIAL_BUILD: bool = std::option_env!("HSC_OFFICIAL_BUILD").is_some();

/// Whether to consider all scrambles to be full scrambles. Controlled by the
/// `HSC2_ALL_SCRAMBLES_FULL` env var.
///
/// This is intended for testing.
pub const ALL_SCRAMBLES_FULL: bool =
    !IS_OFFICIAL_BUILD && std::option_env!("HSC2_ALL_SCRAMBLES_FULL").is_some();

const PREFS_FILE_NAME: &str = "hsc2-prefs";
const PREFS_FILE_EXTENSION: &str = "kdl";

const STATS_FILE_NAME: &str = "hsc2-stats";
const STATS_FILE_EXTENSION: &str = "kdl";

const SOLVES_DIR_NAME: &str = "solves";

const HPS_DIR_NAME: &str = "hps";

pub const LEADERBOARDS_TOKEN_FILE_NAME: &str = "hsc2-token";

static PATHS: LazyLock<Option<AppPaths>> = LazyLock::new(app_paths);

#[derive(Debug, Default, Copy, Clone, PartialEq, Eq, Hash)]
pub struct NoPaths;

impl fmt::Display for NoPaths {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "paths are not supported on this platform")
    }
}

impl std::error::Error for NoPaths {}

fn get() -> Result<&'static AppPaths, NoPaths> {
    PATHS.as_ref().ok_or(NoPaths)
}

/// Returns the user preferences file.
pub fn prefs_file() -> Result<&'static Path, NoPaths> {
    Ok(&get()?.prefs_file)
}
/// Returns the user statistics file.
pub fn stats_file() -> Result<&'static Path, NoPaths> {
    Ok(&get()?.stats_file)
}
/// Returns the directory containing autosaved solves.
pub fn solves_dir() -> Result<&'static Path, NoPaths> {
    Ok(&get()?.solves_dir)
}
/// Returns the directory containing autosaved solves for a particular puzzle.
pub fn solves_dir_for_puzzle(puzzle_id: &str) -> Result<PathBuf, NoPaths> {
    Ok(solves_dir()?.join(puzzle_id))
}
/// Returns the file name for an autosaved solve.
pub fn solve_autosave_filename(timestamp: &str, stm: u64) -> String {
    format!("{timestamp}_stm{stm}.hsc").replace(":", "_")
}
/// Returns the file path for an autosaved solve.
pub fn solve_autosave_path(puzzle_id: &str, timestamp: &str, stm: u64) -> Result<PathBuf, NoPaths> {
    Ok(solves_dir_for_puzzle(puzzle_id)?.join(solve_autosave_filename(timestamp, stm)))
}
/// Returns the directory containing Hyperpuzzlescript files.
pub fn hps_dir() -> Result<&'static Path, NoPaths> {
    Ok(&get()?.hps_dir)
}
/// Returns the directory in which to create crash reports.
pub fn crash_report_dir() -> Result<&'static Path, NoPaths> {
    Ok(&get()?.crash_report_dir)
}

/// Renames a file to create a backup. Emits a log message indicating success or
/// failure.
pub fn move_to_backup_file(original: &Path) {
    let now = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    let backup_path = backup_path_at(original, now);

    match std::fs::rename(original, &backup_path) {
        Ok(()) => {
            log::info!(
                "Backup of {} stored at {}",
                original.display(),
                backup_path.display(),
            );
        }
        Err(e) => {
            if original.is_file() {
                log::error!("Error backing up {}: {e}", original.display());
            }
        }
    }
}
/// Returns the path that [`move_to_backup_file()`] would move `original` to.
pub fn backup_path(original: &Path) -> PathBuf {
    let now = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    backup_path_at(original, now)
}
fn backup_path_at(original: &Path, now: time::OffsetDateTime) -> PathBuf {
    let mut ret = original.to_owned();

    let stem = match ret.file_stem() {
        Some(stem) => stem.to_string_lossy().into_owned(),
        None => "unknown".to_string(),
    };
    let suffix = match ret.extension() {
        Some(extension) => format!(".{}", extension.to_string_lossy()),
        None => String::new(),
    };

    ret.pop();

    ret.push(format!(
        "{stem}_{:04}-{:02}-{:02}_{:02}-{:02}-{:02}_bak{suffix}",
        now.year(),
        now.month() as u8,
        now.day(),
        now.hour(),
        now.minute(),
        now.second(),
    ));

    ret
}

/// Paths to external files read by Hyperspeedcube.
struct AppPaths {
    /// Path to the Hyperspeedcube user preferences file.
    pub prefs_file: PathBuf,
    /// Path to the Hyperspeedcube user statistics file.
    pub stats_file: PathBuf,
    /// Path to the Hyperspeedcube autosaved solves directory.
    pub solves_dir: PathBuf,
    /// Path to the Hyperpuzzlescript directory.
    pub hps_dir: PathBuf,
    /// Path to Hyperspeedcube crash reports.
    pub crash_report_dir: PathBuf,
}

/// Returns the app paths.
///
/// - For dev builds, uses the project directory.
/// - For official release builds in portable mode (the default on Windows &
///   Linux), uses the directory of the current executable.
/// - For official release builds in nonportable mode (the default on macOS),
///   uses the system directories.
///
/// If the preferred behavior (portable vs. nonportable) fails, then this
/// function falls back on the other.
fn app_paths() -> Option<AppPaths> {
    match is_nonportable() {
        true => nonportable_paths().or_else(portable_paths),
        false => portable_paths().or_else(nonportable_paths),
    }
}

fn nonportable_paths() -> Option<AppPaths> {
    match ProjectDirs::from("", "", "Hyperspeedcube") {
        Some(dirs) => {
            log::info!("Using nonportable paths");
            Some(AppPaths {
                prefs_file: dirs
                    .config_dir()
                    .join(format!("{PREFS_FILE_NAME}.{PREFS_FILE_EXTENSION}")),
                stats_file: dirs
                    .data_dir()
                    .join(format!("{STATS_FILE_NAME}.{STATS_FILE_EXTENSION}")),
                solves_dir: dirs.data_dir().join(SOLVES_DIR_NAME),
                hps_dir: dirs.data_dir().join(HPS_DIR_NAME),
                crash_report_dir: dirs.cache_dir().to_path_buf(),
            })
        }
        None => {
            log::error!("Error getting nonportable directories");
            None
        }
    }
}

fn portable_paths() -> Option<AppPaths> {
    match portable_dir() {
        Some(dir) => {
            log::info!("Using portable paths");
            Some(AppPaths {
                prefs_file: dir.join(format!("{PREFS_FILE_NAME}.{PREFS_FILE_EXTENSION}")),
                stats_file: dir.join(format!("{STATS_FILE_NAME}.{STATS_FILE_EXTENSION}")),
                solves_dir: dir.join(SOLVES_DIR_NAME),
                hps_dir: dir.join(HPS_DIR_NAME),
                crash_report_dir: dir,
            })
        }
        None => {
            log::error!("Error getting portable directory");
            None
        }
    }
}

fn portable_dir() -> Option<PathBuf> {
    if crate::IS_OFFICIAL_BUILD {
        // `/hyperspeedcube.exe`
        let exe_path = env::current_exe().ok()?.canonicalize().ok()?;
        Some(exe_path.parent()?.to_path_buf())
    } else {
        // `/crates/hsc_paths/`
        Some(
            PathBuf::from_str(env!("CARGO_MANIFEST_DIR"))
                .ok()?
                .parent()?
                .parent()?
                .to_path_buf(),
        )
    }
}

fn is_nonportable() -> bool {
    if crate::IS_OFFICIAL_BUILD && cfg!(target_os = "macos") {
        // If we are in a macOS app package, then we are always nonportable
        // because macOS doesn't allow storing files in the same directory as
        // the executable.
        true
    } else if cfg!(target_os = "windows")
        && let Ok(exe_path) = std::env::current_exe()
        && let exe_path_str = exe_path.to_string_lossy()
        && exe_path_str.contains(r"\Program Files")
    {
        true
    } else if cfg!(target_os = "linux")
        && let Ok(exe_path) = std::env::current_exe()
        && let exe_path_str = exe_path.to_string_lossy()
        && (exe_path_str.starts_with("/bin/")
            || exe_path_str.starts_with("/usr/")
            || exe_path_str.contains("/.local/bin/"))
    {
        true
    } else {
        false
    }
}
