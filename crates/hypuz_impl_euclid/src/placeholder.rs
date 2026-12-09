use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Weak};

use hypuz_core::prelude::*;

use crate::{NdEuclidPuzzleGeometry, NdEuclidPuzzleStateRenderData};

/// Hard-coded placeholder puzzle with no pieces, no stickers, no mesh, etc.
pub static PLACEHOLDER_PUZZLE: LazyLock<Arc<Puzzle>> = LazyLock::new(|| {
    let mut components = ComponentList::new();
    let geom = Arc::new(NdEuclidPuzzleGeometry::placeholder());
    components.insert(geom);

    Arc::new_cyclic(|this| Puzzle {
        this: Weak::clone(this),
        meta: Arc::new(PuzzleListEntry {
            id: "placeholder".parse().expect("bad ID"),
            version: None,
            name: "🤔".to_string(),
            aliases: vec![],
            tags: TagSet::new(),
        }),
        view_prefs_set: None,
        pieces: PerPiece::new(),
        stickers: PerSticker::new(),
        piece_types: PerPieceType::new(),
        piece_type_hierarchy: PieceTypeHierarchy::new(0),
        piece_type_masks: HashMap::new(),
        colors: Arc::new(ColorSystem::new_empty()),
        can_scramble: false,
        full_scramble_length: 0,
        axis_layers: Arc::new(PerAxis::new()),
        twists: Arc::new(TwistSystem::new_empty()),
        new: Box::new(move |this| PlaceholderPuzzleState(this).into()),
        random_move: Box::new(move |_rng| None),
        components,
    })
});

#[derive(Debug, Clone)]
struct PlaceholderPuzzleState(Arc<Puzzle>);

impl PuzzleState for PlaceholderPuzzleState {
    fn ty(&self) -> &Arc<Puzzle> {
        &self.0
    }

    fn clone_dyn(&self) -> BoxDynPuzzleState {
        self.clone().into()
    }

    fn do_twist(&self, twist: &Move) -> Result<Self, TwistError>
    where
        Self: Sized,
    {
        Err(TwistError::Unknown(twist.clone()))
    }

    fn do_twist_dyn(&self, twist: &Move) -> Result<BoxDynPuzzleState, TwistError> {
        Err(TwistError::Unknown(twist.clone()))
    }

    fn is_solved(&self) -> bool {
        true
    }

    fn compute_grip(
        &self,
        _axis: Axis,
        _layers: &LayerMask,
    ) -> PerPiece<hypermath::prelude::WhichSide> {
        PerPiece::new() // no pieces
    }

    fn min_layer_mask(&self, _axis: Axis, _piece: Piece) -> Option<LayerMask> {
        None
    }

    fn min_drag_layer_mask(&self, _axis: Axis, _piece: Piece) -> Option<LayerMask> {
        None
    }

    fn render_data(&self) -> BoxDynPuzzleStateRenderData {
        NdEuclidPuzzleStateRenderData {
            piece_transforms: PerPiece::new(),
        }
        .into()
    }

    fn animated_render_data(
        &self,
        _anim: &BoxDynPuzzleAnimation,
        _t: f32,
    ) -> BoxDynPuzzleStateRenderData {
        self.render_data()
    }
}
