use hypermath::pga;
use hypuz_core::{PerPiece, PuzzleStateRenderData};

mod doctrinaire;
mod jumbling;

pub use jumbling::JumblingProductPuzzleState;

/// Puzzle render data for an N-dimensional Euclidean puzzle.
pub struct NdEuclidPuzzleStateRenderData {
    /// Transform for each piece.
    pub piece_transforms: PerPiece<pga::Motor>,
}

impl PuzzleStateRenderData for NdEuclidPuzzleStateRenderData {}
