use std::sync::Arc;

use hypergroup::GroupElementId;
use hypermath::prelude::*;
use hypuz_core::prelude::*;

use super::NdEuclidPuzzleStateRenderData;
use crate::{
    IntersectedLayers, NdEuclidPuzzleAnimation, NdEuclidPuzzleGeometry,
    SymmetricTwistSystemComponent,
};

#[derive(Debug, Clone)]
pub struct PieceDeorbiter {
    /// Index of the piece orbit.
    orbit_index: usize,
    /// Group element to transform this piece to the first piece in its orbit.
    deorbiter: GroupElementId,
}

/// Instance of a doctrinaire product puzzle with a particular state.
#[derive(Debug, Clone)]
pub struct DoctrinaireProductPuzzleState {
    pub(crate) ty: Arc<Puzzle>,
    pub(crate) piece_deorbiter: Arc<PerPiece<PieceDeorbiter>>,
    pub(crate) grip_signatures_per_piece_orbit: Arc<Vec<PerAxis<LayerMask>>>,
    pub(crate) geom: Arc<NdEuclidPuzzleGeometry>,
    pub(crate) twists: Arc<SymmetricTwistSystemComponent>,
    pub(crate) piece_attitudes: PerPiece<GroupElementId>,
}

impl PuzzleState for DoctrinaireProductPuzzleState {
    fn ty(&self) -> &Arc<Puzzle> {
        &self.ty
    }

    fn clone_dyn(&self) -> BoxDynPuzzleState {
        self.clone().into()
    }

    fn do_twist(&self, twist: &Move) -> Result<Self, TwistError>
    where
        Self: Sized,
    {
        let resolved = self
            .twists
            .resolve_twist(twist)
            .map_err(|e| TwistError::UnknownWithReason(twist.clone(), e.to_string()))?;
        let attitude_delta = resolved.group_elem;
        let axis = resolved.primary;

        let layer_mask = twist.layers.to_layer_mask(self.ty.axis_layers[axis]);
        let pieces_affected = self.compute_grip(axis, &layer_mask);

        let mut ret = self.clone();

        let (_, axis_orbit) = self.twists.axis_undeorbiters[axis];

        for (piece, which_side) in pieces_affected {
            if which_side == WhichSide::Inside {
                ret.piece_attitudes[piece] = self
                    .twists
                    .group
                    .compose(attitude_delta, ret.piece_attitudes[piece]);
            }
        }
        Ok(ret)
    }

    fn do_twist_dyn(&self, twist: &Move) -> Result<BoxDynPuzzleState, TwistError> {
        self.do_twist(twist).map(BoxDynPuzzleState::new)
    }

    fn is_solved(&self) -> bool {
        let mut color_to_surface_normal =
            PerColor::<Option<Vector>>::new_with_len(self.ty.colors.len());
        self.piece_attitudes.iter().all(|(piece, &att)| {
            self.ty.pieces[piece].stickers.iter().all(|&sticker| {
                let surface = self.geom.sticker_surfaces[sticker];
                let surface_normal = self.geom.surfaces[surface].hyperplane.normal();
                // TODO: transform symbolically
                let transformed_surface_normal =
                    self.twists.group.motor(att).transform(surface_normal);
                match &mut color_to_surface_normal[self.ty.stickers[sticker].color] {
                    Some(existing) => APPROX.eq(&*existing, &transformed_surface_normal),
                    opt @ None => {
                        *opt = Some(transformed_surface_normal);
                        true
                    }
                }
            })
        })
    }

    fn compute_grip(&self, axis: Axis, layers: &LayerMask) -> PerPiece<WhichSide> {
        self.piece_attitudes.map_ref(|piece, _| {
            self.piece_layer_range_on_axis(piece, axis)
                .which_side(layers)
        })
    }

    fn min_layer_mask(&self, axis: Axis, piece: Piece) -> Option<LayerMask> {
        let intersecting_layers = self.piece_layer_range_on_axis(piece, axis);
        (!intersecting_layers.outside_any_layer).then_some(intersecting_layers.layers)
    }

    fn min_drag_layer_mask(&self, axis: Axis, piece: Piece) -> Option<LayerMask> {
        self.min_layer_mask(axis, piece) // no blocked layers
    }

    fn render_data(&self) -> BoxDynPuzzleStateRenderData {
        let piece_transforms = self.piece_transforms();
        NdEuclidPuzzleStateRenderData { piece_transforms }.into()
    }

    fn animated_render_data(
        &self,
        anim: &BoxDynPuzzleAnimation,
        t: f32,
    ) -> BoxDynPuzzleStateRenderData {
        let anim = anim
            .downcast_ref::<NdEuclidPuzzleAnimation>()
            .expect("expected NdEuclidPuzzleAnimation");
        let m = if t == 0.0 {
            anim.initial_transform.clone()
        } else if t == 1.0 {
            anim.final_transform.clone()
        } else {
            pga::Motor::slerp_infallible(&anim.initial_transform, &anim.final_transform, t as _)
        };

        NdEuclidPuzzleStateRenderData {
            piece_transforms: self.partial_twist_piece_transforms(&anim.pieces, &m),
        }
        .into()
    }
}

impl DoctrinaireProductPuzzleState {
    /// Returns the attitude of each piece.
    fn piece_transforms(&self) -> PerPiece<pga::Motor> {
        self.piece_attitudes
            .map_ref(|_, &e| self.twists.group.motor(e))
    }

    /// Returns piece transforms for a partial twist.
    fn partial_twist_piece_transforms(
        &self,
        grip: &PieceMask,
        transform: &pga::Motor,
    ) -> PerPiece<pga::Motor> {
        let mut piece_transforms = self.piece_transforms();
        for piece in grip.iter() {
            piece_transforms[piece] = transform * &piece_transforms[piece];
        }
        piece_transforms
    }

    /// Returns the set of layers on the axis that contain any piece geometry,
    /// and a boolean indicating whether the piece contains any geometry outside
    /// the axis layers.
    fn piece_layer_range_on_axis(&self, piece: Piece, axis: Axis) -> IntersectedLayers {
        let attitude = self.piece_attitudes[piece];
        todo!("use piece deorbiter");
    }

    /// Returns whether two twists are equivalent on the puzzle.
    ///
    /// Returns an error if either twist is invalid.
    pub fn twist_eq(
        &self,
        twist1: &Move,
        twist2: &Move,
    ) -> Result<bool, crate::twist_system::TwistError> {
        let resolved1 = self.twists.resolve_twist(twist1)?;
        let resolved2 = self.twists.resolve_twist(twist2)?;

        Ok(resolved1.is_equivalent_to(&resolved2) && {
            let axis = resolved1.primary;
            let axis_layers = self.ty.axis_layers[axis];
            twist1.layers.to_layer_mask(axis_layers) == twist2.layers.to_layer_mask(axis_layers)
        })
    }
}
