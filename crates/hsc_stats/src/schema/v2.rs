//! Schema version 2 of the statistics file.
//!
//! This version added a `version` node to the file.

use std::collections::BTreeMap;
use std::path::PathBuf;

use hsc_paths::NoPaths;
use hyperkdl::{DocSchema, Warning};
use hypuz_core::Timestamp;
use hypuz_core::verification::SolveVerification;
use kdl::{KdlDocument, KdlEntry, KdlNode};

use crate::Error;

/// Magic string that appears at the start of the stats file.
pub const MAGIC_STRING: &str = "HyperspeedcubeStats";

/// Statistics file version. This **MUST** be incremented whenever breaking
/// changes are made to the statistics file format.
pub const STATS_FILE_VERSION: i128 = 2;

/// Deserializes a statistics file from a KDL document.
pub fn deserialize(mut doc: KdlDocument, warnings: &mut Vec<Warning>) -> Result<StatsDb, Error> {
    hsc_log::util::remove_expected_version_number_if_present(&mut doc, STATS_FILE_VERSION)?;

    Ok(StatsDb::from_kdl_doc(&doc, hyperkdl::DeserCtx::new(warnings)).unwrap_or_default())
}

/// Database of solve statistics.
#[derive(Debug, Default, Clone, PartialEq, Eq, hyperkdl_derive::Doc)]
pub struct StatsDb {
    /// Timestamp of the last time the document was modified.
    ///
    /// `None` indicates that the value is unknown.
    #[kdl(child("last_modified"), optional, proxy = hyperkdl::SingleArgument<hsc_log::KdlProxy>)]
    pub last_modified: Option<Timestamp>,
    /// Puzzle PBs, indexed by catalog ID string.
    #[kdl(child("puzzles"), proxy = hyperkdl::ChildrenMap)]
    pub puzzles: BTreeMap<String, PuzzlePBs>,
}
impl StatsDb {
    /// Serializes the PB database to a string.
    pub fn serialize(&self) -> String {
        let mut doc = self.to_kdl_doc();

        doc.nodes_mut().insert(0, KdlNode::new(MAGIC_STRING));
        doc.nodes_mut().insert(1, {
            let mut node = KdlNode::new("version");
            node.push(KdlEntry::new(STATS_FILE_VERSION));
            node
        });

        doc.autoformat();

        doc.to_string()
    }

    /// Updates the `last_modified` time to now.
    pub fn update_last_modified_time(&mut self) {
        self.last_modified = Some(Timestamp::now());
    }

    /// Records a first solve, but no other stats.
    pub fn record_first_solve(&mut self, verification: &SolveVerification) {
        if let Some(time) = verification.timestamps.solve_completion {
            let pbs = self
                .puzzles
                .entry(verification.puzzle_canonical_id.clone())
                .or_default();
            if pbs.first.is_none() {
                pbs.first = Some(FirstSolve {
                    time: Timestamp(time),
                });
            }
        }
        self.update_last_modified_time();
    }

    /// Records a solve and updates the PB database.
    pub fn record_new_pb(&mut self, verification: &SolveVerification, filename: &str) {
        let new_pbs @ NewPbs {
            first,
            fmc,
            speed,
            blind,
        } = self.check_new_pb(verification);

        if !new_pbs.any() {
            return;
        }

        let pbs = self
            .puzzles
            .entry(verification.puzzle_canonical_id.clone())
            .or_default();

        if first && let Some(time) = verification.timestamps.solve_completion {
            pbs.first = Some(FirstSolve {
                time: Timestamp(time),
            });
        }

        if fmc {
            pbs.fmc = Some(FmcPB {
                file: filename.to_string(),
                stm: verification.solution_stm.try_into().unwrap_or(i64::MAX),
            });
        }

        if speed && let Some(dur) = verification.durations.speedsolve {
            pbs.speed = Some(SpeedPB {
                file: filename.to_string(),
                duration: dur.num_milliseconds(),
            });
        }

        if blind && let Some(dur) = verification.durations.blindsolve {
            pbs.blind = Some(SpeedPB {
                file: filename.to_string(),
                duration: dur.num_milliseconds(),
            });
        }

        self.update_last_modified_time();
    }

    /// Returns the existing PBs for a puzzle.
    pub fn pbs(&self, puzzle_canonical_id: &str) -> &PuzzlePBs {
        self.puzzles
            .get(puzzle_canonical_id)
            .unwrap_or(&PuzzlePBs::NONE)
    }

    /// Returns whether a solve breaks existing PBs.
    pub fn check_new_pb(&self, verification: &SolveVerification) -> NewPbs {
        let old_pbs = self.pbs(&verification.puzzle_canonical_id);

        NewPbs {
            first: verification
                .timestamps
                .solve_completion
                .is_some_and(|time| old_pbs.first.is_none_or(|old_pb| old_pb.time.0 > time)),

            fmc: old_pbs.fmc.as_ref().is_none_or(|old_pb| {
                old_pb.stm > verification.solution_stm.try_into().unwrap_or(i64::MAX)
            }),

            speed: verification.durations.speedsolve.is_some_and(|dur| {
                old_pbs
                    .speed
                    .as_ref()
                    .is_none_or(|old_pb| old_pb.duration > dur.num_milliseconds())
            }),

            blind: verification.durations.blindsolve.is_some_and(|dur| {
                old_pbs
                    .blind
                    .as_ref()
                    .is_none_or(|old_pb| old_pb.duration > dur.num_milliseconds())
            }),
        }
    }
}

/// Categories in which a new solve is a personal best.
#[derive(Debug, Default, Copy, Clone, PartialEq, Eq, Hash)]
pub struct NewPbs {
    /// First solution to a puzzle.
    pub first: bool,
    /// Shortest (fewest move count) solution to a puzzle.
    pub fmc: bool,
    /// Fastest speedsolve of a puzzle.
    pub speed: bool,
    /// Fastest blindsolve of a puzzle.
    pub blind: bool,
}
impl NewPbs {
    /// Returns whether the solve is a PB in any category.
    pub fn any(self) -> bool {
        let Self {
            first,
            fmc,
            speed,
            blind,
        } = self;
        first || fmc || speed || blind
    }
}

/// Personal bests for a single puzzle.
#[derive(Debug, Default, Clone, PartialEq, Eq, Hash, hyperkdl_derive::NodeContents)]
pub struct PuzzlePBs {
    /// First solve.
    #[kdl(child("first"), optional)]
    pub first: Option<FirstSolve>,
    /// Fewest move count PB.
    #[kdl(child("fmc"), optional)]
    pub fmc: Option<FmcPB>,
    /// Speedsolving PB.
    #[kdl(child("speed"), optional)]
    pub speed: Option<SpeedPB>,
    /// Blindsolving PB.
    #[kdl(child("blind"), optional)]
    pub blind: Option<SpeedPB>,
}

impl PuzzlePBs {
    /// No solves.
    pub const NONE: Self = Self {
        first: None,
        fmc: None,
        speed: None,
        blind: None,
    };
}

/// First solve.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, hyperkdl_derive::NodeContents)]
pub struct FirstSolve {
    /// Timestamp when the puzzle was first solved.
    #[kdl(argument, proxy = hsc_log::KdlProxy)]
    pub time: Timestamp,
}

/// Twist count PB.
#[derive(Debug, Clone, PartialEq, Eq, Hash, hyperkdl_derive::NodeContents)]
pub struct FmcPB {
    /// Log file path within the `solves` directory.
    #[kdl(property("file"))]
    pub file: String,
    /// Twist count in Slice Turn Metric.
    #[kdl(property("stm"))]
    pub stm: i64,
}

impl FmcPB {
    /// Returns the absolute path to the log file.
    pub fn abs_path(&self) -> Result<PathBuf, NoPaths> {
        Ok(hsc_paths::solves_dir()?.join(&self.file))
    }
}

/// Speed PB.
#[derive(Debug, Clone, PartialEq, Eq, Hash, hyperkdl_derive::NodeContents)]
pub struct SpeedPB {
    /// Log file path within the `solves` directory.
    #[kdl(property("file"))]
    pub file: String,
    /// Duration in milliseconds.
    #[kdl(property("duration"))]
    pub duration: i64,
}

impl SpeedPB {
    /// Returns the absolute path to the log file.
    pub fn abs_path(&self) -> Result<PathBuf, NoPaths> {
        Ok(hsc_paths::solves_dir()?.join(&self.file))
    }
}
