use std::sync::Arc;

use hypermath::prelude::*;
use hypuz_core::prelude::*;
use itertools::Itertools;

use crate::{
    Attitude, IntersectedLayers, JumbleStop, LayerMap, NdEuclidAxisVectors,
    NdEuclidPuzzleAnimation, NdEuclidPuzzleGeometry, SymmetricTwistSystemComponent,
};

/// Instance of a product puzzle with a particular state.
#[derive(Debug, Clone)]
pub struct ProductPuzzleState {
    pub(crate) ty: Arc<Puzzle>,
    pub(crate) geom: Arc<NdEuclidPuzzleGeometry>,
    pub(crate) twists: Arc<SymmetricTwistSystemComponent>,
    pub(crate) piece_points: Arc<PerPiece<Vec<Point>>>,
    pub(crate) layer_maps: Arc<PerAxis<LayerMap>>,
    pub(crate) axis_vectors: Arc<NdEuclidAxisVectors>,
    /// Current jumble stop for each layer on each axis, or `None` if this
    /// puzzle has no jumbling.
    pub(crate) axis_jumble_states: Option<PerAxis<PerLayer<JumbleStop>>>,
    pub(crate) piece_attitudes: PerPiece<Attitude>,
}

impl PuzzleState for ProductPuzzleState {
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
        let attitude_delta = Attitude {
            element: resolved.group_elem,
            jumble_offset: resolved.jumble_offset_motor(&self.twists.axis_vectors),
        };
        let axis = resolved.primary;

        let layer_mask = twist.layers.to_layer_mask(self.ty.axis_layers[axis]);
        let pieces_affected = self.compute_grip(axis, &layer_mask);
        let blocking_pieces = pieces_affected
            .iter_filter(|_piece, &which_side| which_side == WhichSide::Split)
            .collect_vec();
        if !blocking_pieces.is_empty() {
            return Err(TwistError::Blocked(blocking_pieces));
        }

        let mut ret = self.clone();

        let (_, axis_orbit) = self.twists.axis_undeorbiters[axis];
        if let Some(axis_jumble_states) = &mut ret.axis_jumble_states
            && let Some(angle_delta) = resolved.jumble_angle
            && let Some(jumble_data) = &self.twists.axis_orbits[axis_orbit].jumble_data
        {
            for layer in &layer_mask {
                let old_stop = axis_jumble_states[axis][layer];
                let old_angle = jumble_data.stops[old_stop].angle;
                let new_angle = old_angle + angle_delta;
                let new_stop = jumble_data
                    .factor_exact(new_angle)
                    .ok_or(TwistError::MissesJumbleStop(layer))?;
                // TODO: check per-layer validity

                // if !jumble_data.stops[new_stop].layer_mask.contains(layer) {
                //     return Err(TwistError::MissesJumbleStop(layer));
                // }
                axis_jumble_states[axis][layer] = new_stop;
            }
        }

        for (piece, which_side) in pieces_affected {
            if which_side == WhichSide::Inside {
                ret.piece_attitudes[piece] =
                    attitude_delta.compose(&ret.piece_attitudes[piece], &self.twists.group);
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
        self.piece_attitudes.iter().all(|(piece, att)| {
            self.ty.pieces[piece].stickers.iter().all(|&sticker| {
                let surface = self.geom.sticker_surfaces[sticker];
                // TODO: compare by hyperplane instead of normal vector.
                let surface_normal = self.geom.surfaces[surface].hyperplane.normal();
                // TODO: precompute a table `PerGenerator<PerSurface<Surface>>`
                //       to make lookup more efficient. nontrivial because a
                //       `Surface` might not map cleanly to another surface.
                //       also jumbling lmao.
                let transformed_surface_normal =
                    att.motor(&self.twists.group).transform(surface_normal);
                // TODO: allow multiple surfaces with the same color (numbers
                //       must match solved state)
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
        NdEuclidPuzzleStateRenderData {
            piece_transforms: self
                .piece_attitudes
                .map_ref(|_, e| e.motor(&self.twists.group)),
        }
        .into()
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

impl ProductPuzzleState {
    /// Returns the attitude of each piece.
    fn piece_transforms(&self) -> PerPiece<pga::Motor> {
        self.piece_attitudes
            .map_ref(|_, e| e.motor(&self.twists.group))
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
        let attitude = &self.piece_attitudes[piece];
        let inverse_attitude = attitude.motor(&self.twists.group).reverse();
        let Some(transformed_axis_vector) = inverse_attitude
            .transform(&self.axis_vectors.vectors_by_id[axis])
            .normalize()
        else {
            return Default::default(); // bad axis vector
        };
        let Some((min, max)) = self.piece_points[piece]
            .iter()
            .map(|p| transformed_axis_vector.dot(p.as_vector()))
            .minmax_float()
            .into_option()
        else {
            return Default::default(); // no geometry
        };

        self.layer_maps[axis]
            .intersecting_layers(min..max)
            .unwrap_or_default()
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

/// Puzzle render data for an N-dimensional Euclidean puzzle.
pub struct NdEuclidPuzzleStateRenderData {
    /// Transform for each piece.
    pub piece_transforms: PerPiece<pga::Motor>,
}

impl PuzzleStateRenderData for NdEuclidPuzzleStateRenderData {}
