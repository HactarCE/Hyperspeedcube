//! Functions for verifying log files.

use hypuz_core::prelude::*;
use hypuz_core::verification::*;
use itertools::Itertools;
use serde::{Deserialize, Serialize};
use smallvec::{SmallVec, smallvec};

use super::*;

const TSA_SET: timecheck::tsa::TsaSet<'_> = timecheck::tsa::TsaSet::DEFAULT;

/// Which properties of a solve to verify.
#[derive(Serialize, Deserialize, Debug, Default, Copy, Clone, PartialEq, Eq, Hash)]
pub struct VerificationOptions {
    /// Construct the puzzle and verify that the scramble matches the scramble
    /// seed.
    pub verify_scramble: bool,
    /// Construct the puzzle and verify that the puzzle is solved after applying
    /// the scramble + solution.
    pub verify_solution: bool,
    /// If the scramble was derived using randomness from a randomness
    /// beacon, verify the randomness.
    pub verify_randomness_from_beacon: bool,
    /// If the solution is timestamped using a Time Stamping Authority, verify
    /// the timestamp.
    pub verify_completion_timestamp: bool,
}
impl VerificationOptions {
    /// Perform all checks, including those that may be expensive or require a
    /// network connection.
    pub const FULL: Self = Self {
        verify_scramble: true,
        verify_solution: true,
        verify_randomness_from_beacon: true,
        verify_completion_timestamp: true,
    };

    /// Skip all checks that may be computationally expensive or require network
    /// access. Use this only for solves that are already completely trusted.
    pub const QUICK: Self = Self {
        verify_scramble: false,
        verify_solution: false,
        verify_randomness_from_beacon: false,
        verify_completion_timestamp: false,
    };
}

/// Returns the timestamp signature for a solve that marks it as having been
/// completed by the current time.
///
/// The signature is base64-encoded and has redundant CA certificates removed,
/// for use in [`Solve::tsa_signature_v4`].
///
/// **This function blocks while waiting for a response from the Time Stamp
/// Authority.**
pub fn timestamp(digest: &[u8]) -> timecheck::tsa::TsaSetResult<String> {
    Ok(TSA_SET.timestamp(digest)?.to_base64_string())
}

/// Verifies a log file.
///
/// This function blocks while constructing/simulating a puzzle and doing
/// network requests.
pub fn verify(
    catalog: &Catalog,
    solve: &Solve,
    options: VerificationOptions,
) -> Result<SolveVerification, SolveVerificationError> {
    let mut errors: Vec<String> = vec![];

    let is_replay = solve.replay.unwrap_or(false);

    if !solve.solved {
        return Err(SolveVerificationError::NotSolved);
    }
    let scramble = solve
        .scramble
        .clone()
        .ok_or(SolveVerificationError::NoScramble)?;
    let scramble_params = scramble
        .params()
        .ok_or(SolveVerificationError::NondeterministicScramble)?;

    if !hsc_paths::ALL_SCRAMBLES_FULL && scramble_params.ty != ScrambleType::Full {
        return Err(SolveVerificationError::NotFullyScrambled);
    }

    log::info!("Building puzzle {} for verification", solve.puzzle.id);
    let puzzle = match (solve.puzzle.id.parse::<CatalogId>())
        .map_err(|e| e.to_string())
        .and_then(|id| {
            catalog
                .build_blocking::<Puzzle>(&id)
                .map_err(|e| e.to_string())
        }) {
        Ok(migrated_obj) => migrated_obj.object,
        Err(e) => {
            log::error!("Error building puzzle {}: {e}", solve.puzzle.id);
            return Err(SolveVerificationError::PuzzleBuildError(e));
        }
    };

    let scramble_twists: Vec<Move>;
    if options.verify_scramble {
        log::info!("Verifying scramble authenticity");
        if scramble.version != hypuz_core::CURRENT_SCRAMBLE_VERSION {
            return Err(SolveVerificationError::UnsupportedScrambleVersion {
                scramble_version: scramble.version,
                recommended_software: match scramble.version {
                    1 => "HSC v2.0.0-zeta.12",
                    _ => "a later version of HSC",
                },
            });
        }
        scramble_twists =
            hypuz_notation::parse_notation(&scramble.twists, hypuz_notation::Features::MAXIMAL)
                .map_err(|e| SolveVerificationError::NotationParseError(e[0].to_string()))?
                .0
                .into_iter()
                .map(node_to_move)
                .try_collect()?;
        let expected_scrambled_puzzle = puzzle.new_scrambled(scramble_params.clone()); // TODO: this may be very slow
        if expected_scrambled_puzzle.twists != scramble_twists {
            return Err(SolveVerificationError::ScrambleSeedMismatch);
        }
    } else {
        scramble_twists = vec![];
    };

    let mut log = solve.log.iter().peekable();

    let Some(&LogEvent::Scramble {
        time: scramble_generation,
    }) = log.next()
    else {
        return Err(SolveVerificationError::DoesntStartWithScramble);
    };

    let inspection_start;
    if let Some(&&LogEvent::StartSession { time }) = log.peek() {
        inspection_start = time;
        log.next();
    } else {
        inspection_start = None;
    }

    let mut undo_stack: Vec<SmallVec<[Move; 1]>> = vec![];
    let mut redo_stack: Vec<SmallVec<[Move; 1]>> = vec![];
    let mut blindfold_don = None;
    let mut solve_start = None;
    let mut solve_completion = None;
    let mut single_session = true;
    let mut bld_fsm = BlindsolveFsm::default();
    let mut used_filters = false;
    let mut used_macros = false;
    for event in log {
        match event {
            LogEvent::Scramble { .. } => return Err(SolveVerificationError::DoubleScramble), /* don't scramble again */
            LogEvent::Click { .. } | LogEvent::DragTwist { .. } => (), // ignore interaction events
            LogEvent::Twists(twists_str) => {
                bld_fsm.do_twist();
                for node in
                    hypuz_notation::parse_notation(twists_str, hypuz_notation::Features::MAXIMAL)
                        .map_err(|e| SolveVerificationError::NotationParseError(e[0].to_string()))?
                        .0
                {
                    let twist_group = match node {
                        hypuz_notation::Node::Group(group) => group
                            .contents
                            .0
                            .into_iter()
                            .map(node_to_move)
                            .try_collect()?,
                        other => smallvec![node_to_move(other)?],
                    };
                    undo_stack.push(twist_group);
                    redo_stack.clear();
                }
            }
            LogEvent::Undo { .. } => {
                if let Some(twist) = undo_stack.pop() {
                    redo_stack.push(twist);
                }
            }
            LogEvent::Redo { .. } => {
                if let Some(twist) = redo_stack.pop() {
                    undo_stack.push(twist);
                }
            }
            LogEvent::SetBlindfold { time, enabled } => {
                bld_fsm.set_blindfold_state(*enabled);
                if *enabled {
                    blindfold_don = *time;
                }
            }
            LogEvent::InvalidateFilterless { .. } => used_filters = true,
            LogEvent::Macro { .. } => {
                bld_fsm.do_twist();
                used_macros = true;
                let e = "macros are not supported in this version of `hsc_log`".to_string();
                if !errors.contains(&e) {
                    errors.push(e);
                }
            }
            LogEvent::StartSolve { time, .. } => solve_start = *time,
            LogEvent::EndSolve { time, .. } => {
                solve_completion = *time;
                break; // apparently we're done!
            }
            LogEvent::StartSession { .. } | LogEvent::EndSession { .. } => single_session = false,
        }
    }
    let twist_groups = undo_stack;

    let mut twists_done;
    if options.verify_solution {
        log::info!("Verifying solution");
        let mut puzzle_state = puzzle.new_solved_state();
        for twist in scramble_twists {
            if let Ok(new_state) = puzzle_state.do_twist_dyn(&twist) {
                puzzle_state = new_state;
            }
        }
        twists_done = vec![];
        for twist in twist_groups.into_iter().flatten() {
            if let Ok(new_state) = puzzle_state.do_twist_dyn(&twist) {
                puzzle_state = new_state;
                twists_done.push(twist);
            }
        }
        if !puzzle_state.is_solved() {
            return Err(SolveVerificationError::NotSolved);
        }
    } else {
        twists_done = twist_groups.into_iter().flatten().collect();
    }
    let solution_stm = count_stm(&puzzle, twists_done);

    let is_valid_blindsolve = bld_fsm == BlindsolveFsm::SolveComplete;

    let timestamps = Timestamps {
        scramble_generation: scramble_generation.map(|t| t.0),
        inspection_start: inspection_start.map(|t| t.0),
        blindfold_don: blindfold_don.map(|t| t.0).filter(|_| is_valid_blindsolve),
        solve_start: solve_start.map(|t| t.0),
        solve_completion: solve_completion.map(|t| t.0),
    };

    let verified_timestamps = {
        let [scramble_range_start, scramble_range_end] = if options.verify_randomness_from_beacon {
            match scramble_params.verify_from_randomness_beacon() {
                Ok(range) => [Some(range.start), Some(range.end)],
                Err(e) => {
                    errors.push(format!("cannot validate scramble timestamp: {e}"));
                    [None; 2]
                }
            }
        } else {
            [None; 2]
        };

        #[expect(deprecated)] // old digest methods
        let completion = if options.verify_completion_timestamp {
            log::info!("Verifying completion timestamp");
            let timestamp_result: timecheck::tsa::TsaSetResult<_> =
                if let Some(signature) = &solve.tsa_signature_v4 {
                    timecheck::tsa::Signature::from_base64_str(signature)
                        .map_err(|e| timecheck::tsa::TsaError::Other(e.into()).into())
                        .and_then(|sig| {
                            let expected_digest = solve.digest_v3();
                            TSA_SET.verify(&expected_digest, &sig)?;
                            Ok(sig.timestamp()?)
                        })
                } else if let Some(signature) = &solve.tsa_signature_v3 {
                    timecheck::tsa::Signature::from_str(signature)
                        .map_err(|e| timecheck::tsa::TsaError::Other(e.into()).into())
                        .and_then(|sig| {
                            let expected_digest = solve.digest_v3();
                            TSA_SET.verify(&expected_digest, &sig)?;
                            Ok(sig.timestamp()?)
                        })
                } else if solve.tsa_signature_v2.is_some() {
                    Err(timecheck::tsa::TsaError::Other(
                        "tsa_signature_v2 is insecure and cannot be verified".into(),
                    )
                    .into())
                } else if let Some(signature) = &solve.tsa_signature_v1 {
                    timecheck::tsa::Signature::from_str(signature)
                        .map_err(|e| timecheck::tsa::TsaError::Other(e.into()).into())
                        .and_then(|sig| {
                            let expected_digest = solve.digest_v1();
                            TSA_SET.verify(&expected_digest, &sig)?;
                            Ok(sig.timestamp()?)
                        })
                } else {
                    Err(timecheck::tsa::TsaError::Other("no signature".into()).into())
                };
            match timestamp_result {
                Ok(timestamp) => Some(timestamp),
                Err(e) => {
                    errors.push(format!("cannot validate completion timestamp: {e}"));
                    None
                }
            }
        } else {
            None
        };

        VerifiedTimestamps {
            scramble_range_start,
            scramble_range_end,
            completion,
        }
    };

    let mut puzzle_canonical_id = puzzle.id().clone();
    puzzle_canonical_id.strip_versions();

    log::info!("Done verifying");
    Ok(SolveVerification {
        puzzle_canonical_id: puzzle_canonical_id.to_string(),
        puzzle_version: solve.puzzle.version.clone(),
        solution_stm,
        used_filters,
        used_macros,

        timestamps,
        verified_timestamps,
        durations: if is_replay && single_session {
            Durations::new(timestamps, verified_timestamps, is_valid_blindsolve)
        } else {
            Durations::default() // empty
        },

        errors,
    })
}

fn node_to_move(node: hypuz_notation::Node) -> Result<Move, SolveVerificationError> {
    node.into_move()
        .ok_or(SolveVerificationError::UnsupportedNotation)
}

#[derive(thiserror::Error, Debug, PartialEq, Eq)]
#[expect(missing_docs)]
pub enum SolveVerificationError {
    #[error("not solved")]
    NotSolved,
    #[error("no scramble")]
    NoScramble,
    #[error("nondeterministic scramble")]
    NondeterministicScramble,
    #[error("scramble does not match seed")]
    ScrambleSeedMismatch,
    #[error("not fully scrambled")]
    NotFullyScrambled,
    #[error("doesn't start with scramble")]
    DoesntStartWithScramble,
    #[error("scrambled multiple times")]
    DoubleScramble,
    #[error("puzzle build error: {0}")]
    PuzzleBuildError(String),
    #[error("notation parse error: {0}")]
    NotationParseError(String),
    #[error(
        "scramble version {scramble_version} is not supported; use {recommended_software} to verify this solve."
    )]
    UnsupportedScrambleVersion {
        scramble_version: u32,
        recommended_software: &'static str,
    },
    #[error("unsupported notation")]
    UnsupportedNotation,
    #[error("undo stack underflow")]
    UndoError,
    #[error("redo stack underflow")]
    RedoError,
    #[error("no completion time")]
    NoCompletionTime,
}

/// Finite state machine for validating blindsolves.
#[derive(Debug, Default, Copy, Clone, PartialEq, Eq, Hash)]
enum BlindsolveFsm {
    /// Blindfold off, no moves done
    #[default]
    InspectionBlindfoldOff,
    /// Blindfold on, no moves done
    InspectionBlindfoldOn,
    /// Blindfold on, some moves done
    Solving,
    /// Blindfold off, solve is complete
    SolveComplete,
    /// Not a valid blindsolve
    Invalid,
}

impl BlindsolveFsm {
    fn do_twist(&mut self) {
        match self {
            Self::InspectionBlindfoldOff => *self = Self::Invalid,
            Self::InspectionBlindfoldOn => *self = Self::Solving,
            Self::Solving => (),
            Self::SolveComplete => *self = Self::Invalid,
            Self::Invalid => (),
        }
    }

    fn set_blindfold_state(&mut self, new_state: bool) {
        match new_state {
            true => self.don_blindfold(),
            false => self.doff_blindfold(),
        }
    }

    fn don_blindfold(&mut self) {
        match self {
            BlindsolveFsm::InspectionBlindfoldOff => *self = Self::InspectionBlindfoldOn,
            BlindsolveFsm::InspectionBlindfoldOn => *self = Self::Invalid,
            BlindsolveFsm::Solving => *self = Self::Invalid,
            BlindsolveFsm::SolveComplete => *self = Self::Invalid,
            BlindsolveFsm::Invalid => (),
        }
    }

    fn doff_blindfold(&mut self) {
        match self {
            BlindsolveFsm::InspectionBlindfoldOff => *self = Self::Invalid,
            BlindsolveFsm::InspectionBlindfoldOn => *self = Self::InspectionBlindfoldOff,
            BlindsolveFsm::Solving => *self = Self::SolveComplete,
            BlindsolveFsm::SolveComplete => *self = Self::Invalid,
            BlindsolveFsm::Invalid => (),
        }
    }
}
