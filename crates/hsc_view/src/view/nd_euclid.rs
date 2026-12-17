use std::sync::Arc;

use cgmath::{InnerSpace, SquareMatrix};
use float_ord::FloatOrd;
use hsc_draw::{GraphicsState, NdEuclidCamera, NdEuclidPuzzleRenderer};
use hsc_prefs::{AnimationPreferences, InteractionPreferences, Preferences};
use hypermath::prelude::*;
use hyperpuzzle::euclid::NdEuclidPuzzleStateRenderData;
use hyperpuzzle::prelude::*;
use parking_lot::Mutex;

use super::{GizmoHoverState, NdEuclidPuzzleHoverState, PuzzleViewInput};
use crate::styles::PuzzleStyleStates;
use crate::{PuzzleSimulation, ReplayEvent};

/// Extra state for a view of an N-dimensional Euclidean puzzle.
#[derive(Debug, Clone)]
pub struct NdEuclidViewState {
    /// N-dimensional Euclidean puzzle geometry.
    pub geom: Arc<NdEuclidPuzzleGeometry>,

    /// Puzzle renderer.
    pub renderer: NdEuclidPuzzleRenderer,
    /// Camera defining how to view the puzzle.
    pub camera: NdEuclidCamera,

    /// Latest screen-space cursor position.
    pub cursor_pos: Option<cgmath::Point2<f32>>,
    /// Cursor drag state.
    pub drag_state: Option<DragState>,

    /// What puzzle geometry the cursor is hovering over. This is frozen during
    /// a drag.
    pub puzzle_hover_state: Option<NdEuclidPuzzleHoverState>,
    /// What twist gizmo the cursor is hovering over. This is frozen during a
    /// drag.
    pub gizmo_hover_state: Option<GizmoHoverState>,
}
impl NdEuclidViewState {
    /// Constructs a fresh state.
    ///
    /// Returns `None` if `puzzle` is not an N-dimensional Euclidean puzzle.
    pub fn new(
        gfx: &Arc<GraphicsState>,
        prefs: &mut Preferences,
        puzzle: &Arc<Puzzle>,
    ) -> Option<Self> {
        let geom = puzzle.components.get::<NdEuclidPuzzleGeometry>().ok()?;
        let renderer = NdEuclidPuzzleRenderer::new(gfx, puzzle)?;

        let view_preset = prefs
            .perspective_view_presets(PerspectiveDim::from_ndim(geom.ndim()))
            .load_last_loaded_or_default(hsc_prefs::DEFAULT_VIEW_PRESET_NAME);

        Some(Self {
            renderer,
            camera: NdEuclidCamera::new(geom.ndim(), view_preset),

            geom,

            cursor_pos: None,
            drag_state: None,

            puzzle_hover_state: None,
            gizmo_hover_state: None,
        })
    }

    /// Resets the camera.
    pub fn reset_camera(&mut self) {
        self.camera.reset();
    }

    /// Returns what the cursor was hovering over.
    pub fn puzzle_hover_state(&self) -> Option<NdEuclidPuzzleHoverState> {
        self.puzzle_hover_state.clone()
    }

    /// Returns the hovered twist gizmo element.
    pub fn gizmo_hover_state(&self) -> Option<GizmoHoverState> {
        self.gizmo_hover_state
    }

    /// Updates the puzzle view for a frame. This method is idempotent.
    pub fn update(
        &mut self,
        input: PuzzleViewInput,
        prefs: &Preferences,
        animation_prefs: &AnimationPreferences,
        sim: &Mutex<PuzzleSimulation>,
        styles: &PuzzleStyleStates,
    ) {
        let PuzzleViewInput {
            ndc_cursor_pos,
            target_size,
            is_dragging: _,
            exceeded_twist_drag_threshold,
            hover_mode: _,
        } = input;

        // Convert NDC to screen space.
        let cursor_pos = (|| {
            // IIFE to mimic try_block
            let [ndc_x, ndc_y] = ndc_cursor_pos?;
            let s = self.camera.xy_scale().ok()?;
            Some(cgmath::point2(ndc_x / s.x, ndc_y / s.y))
        })();
        // Update cursor position.
        let cursor_delta = Option::zip(cursor_pos, self.cursor_pos).map(|(old, new)| new - old);
        self.cursor_pos = cursor_pos;

        // Update drag state.
        if let Some(drag_state) = &mut self.drag_state {
            let mut sim = sim.lock();
            let puzzle = sim.puzzle();
            let nd_euclid = sim.nd_euclid();
            let ndim = match nd_euclid {
                Some(nd_euclid) => nd_euclid.geom.ndim(),
                None => 2,
            };

            match drag_state {
                // Update camera.
                DragState::ViewRot { z_axis } => {
                    if let Some(mut delta) = cursor_delta {
                        if *z_axis > 2 {
                            delta = -delta;
                        }
                        if *z_axis < ndim {
                            let cgmath::Vector2 { x: dx, y: dy } = delta;
                            self.camera.rot_by(
                                pga::Motor::from_angle_in_axis_plane(0, *z_axis, dx as _)
                                    * pga::Motor::from_angle_in_axis_plane(1, *z_axis, dy as _),
                            );
                        }
                    }
                }

                // Initialize partial twist state.
                DragState::PreTwist => {
                    if exceeded_twist_drag_threshold
                        && ndim == 3
                        && let Some(parallel_drag_delta) =
                            self.parallel_drag_delta().and_then(|v| v.normalize())
                    {
                        let mut float_pool = FloatPool::new(APPROX);
                        // IIFE to mimic try_block
                        let best_grip = (|| {
                            let hov = self.puzzle_hover_state()?;
                            let target = hov.normal_3d().cross_product_3d(&parallel_drag_delta);
                            sim.nd_euclid()?
                                .geom
                                .axis_vectors
                                .vectors_by_id
                                .iter()
                                .filter_map(|(axis, axis_vector)| {
                                    // TODO: canonicalize axis based on layer mask
                                    let layers = puzzle.min_drag_layer_mask(axis, hov.piece)?;
                                    let score1 = target.dot(axis_vector.normalize()?).abs();
                                    if !APPROX.is_pos(score1) {
                                        return None;
                                    }
                                    let score2 = axis_vector.dot(hov.position.as_vector());
                                    let score =
                                        [score1, score2].map(|x| FloatOrd(float_pool.intern(x)));
                                    Some((axis, layers, score))
                                })
                                // TODO: handle multiple good matches, maybe?
                                .max_by_key(|(_, _, score)| *score)
                                .map(|(axis, layers, _)| (axis, layers))
                        })();
                        if let Some((axis, layers)) = best_grip {
                            sim.begin_nd_euclid_partial_twist(ndim, axis, layers);
                            self.drag_state = Some(DragState::Twist);
                        } else {
                            log::trace!("Canceling partial twist");
                            self.drag_state = Some(DragState::Canceled);
                        }
                    }
                }

                // Update partial twist state.
                DragState::Twist => {
                    // IIFE to mimic try_block
                    let partial_twist = (|| {
                        let hov = self.puzzle_hover_state()?;
                        let mut parallel_drag_delta = self.parallel_drag_delta()?;
                        let axis = nd_euclid?.partial_twist_drag_state.as_ref()?.axis;
                        let axis_vector = &nd_euclid?.geom.axis_vectors.vectors_by_id[axis];
                        let drag_origin = Point::ORIGIN; // TODO: change for multi-origin puzzles
                        if prefs.interaction.scale_twist_drag_by_radius {
                            parallel_drag_delta = parallel_drag_delta
                                / (hov.position.rejected_from(axis_vector)? - drag_origin).mag();
                        }
                        Some((hov.normal_3d(), parallel_drag_delta))
                    })();
                    if let Some((surface_normal, parallel_drag_delta)) = partial_twist {
                        sim.update_nd_euclid_partial_twist(
                            surface_normal,
                            parallel_drag_delta,
                            animation_prefs,
                        );
                    }
                }

                DragState::Canceled => (),
            }
        } else {
            // Update hover states, only when not in the middle of a drag.
            // IIFE to mimic try_block
            self.puzzle_hover_state = (|| {
                let vertex_3d_positions = self.renderer.puzzle_vertex_3d_positions.get()?;
                self.compute_sticker_hover_state(&vertex_3d_positions, prefs, styles, sim)
            })();
            self.gizmo_hover_state = (|| {
                let vertex_3d_positions = self.renderer.gizmo_vertex_3d_positions.get()?;
                self.compute_gizmo_hover_state(&vertex_3d_positions)
            })();
        }

        // Update camera.
        self.camera.target_size = target_size;
    }

    /// Returns the camera to use for drawing for one frame.
    pub fn transient_camera(&self, sim: &Mutex<PuzzleSimulation>) -> NdEuclidCamera {
        let mut cam = self.camera.clone();

        if let Some(t) = sim.lock().special_anim_t() {
            use std::f32::consts::{PI, TAU};

            let ndim = self.geom.ndim();
            let angle = (t * TAU) as Float;

            // Adjust view angle.
            let mut offset = pga::Motor::from_angle_in_axis_plane(0, 2, angle);
            let mut meta_offset = pga::Motor::from_angle_in_axis_plane(0, 1, -1.0);
            if ndim >= 4 {
                offset *= pga::Motor::from_angle_in_axis_plane(1, 3, angle);
                meta_offset *= pga::Motor::from_angle_in_axis_plane(2, 3, 1.0);
            }
            if ndim != 4 {
                meta_offset *= pga::Motor::from_angle_in_axis_plane(0, 1, 0.5 * angle);
            }
            offset = meta_offset.transform(&offset);
            cam.rot_by(offset);

            // Adjust piece explode
            let control_amount = 1.0 - (2.0 * t - 1.0).powf(12.0);
            let new_piece_explode = (t * PI).sin()
                * match ndim {
                    3 => 0.8,
                    _ => 0.0,
                };
            cam.view_preset.value.piece_explode = hypermath::util::lerp(
                cam.view_preset.value.piece_explode,
                new_piece_explode,
                control_amount,
            );

            if ndim >= 4 {
                let new_sticker_shrink = (t * PI).sin() * 0.5;
                cam.view_preset.value.sticker_shrink = hypermath::util::lerp(
                    cam.view_preset.value.sticker_shrink,
                    new_sticker_shrink,
                    control_amount,
                );
            }
        }

        cam
    }

    /// Computes the new puzzle hover state using the latest cursor position.
    #[must_use]
    fn compute_sticker_hover_state(
        &self,
        vertex_3d_positions: &[cgmath::Vector4<f32>],
        prefs: &Preferences,
        styles: &PuzzleStyleStates,
        sim: &Mutex<PuzzleSimulation>,
    ) -> Option<NdEuclidPuzzleHoverState> {
        let sim = sim.lock();
        let puzzle = sim.puzzle_type();

        let cursor_pos = self.cursor_pos?;

        let interactable = styles.interactable_mask(prefs);

        let sticker_ranges = self
            .geom
            .mesh
            .sticker_ranges
            .iter()
            .map(|(sticker, mesh_range)| {
                (puzzle.stickers[sticker].piece, Some(sticker), mesh_range)
            });

        let empty_internals_list = PerPiece::new();
        let internals_ranges = if self.camera.prefs().show_internals {
            &self.geom.mesh.piece_internals_ranges
        } else {
            &empty_internals_list
        }
        .iter()
        .map(|(piece, tri_range)| (piece, None, tri_range));

        itertools::chain(sticker_ranges, internals_ranges)
            .filter(|(piece, sticker, _mesh_range)| match sticker {
                Some(sticker) => interactable.stickers.contains(*sticker),
                None => interactable.piece_internals.contains(*piece),
            })
            .flat_map(|(piece, sticker, &mesh_range)| {
                self.puzzle_triangle_hovers(
                    &sim,
                    cursor_pos,
                    piece,
                    sticker,
                    mesh_range,
                    vertex_3d_positions,
                )
            })
            .max_by_float_key(|hov| hov.z)
    }

    /// Computes the new gizmo hover state using the latest cursor position.
    #[must_use]
    fn compute_gizmo_hover_state(
        &self,
        vertex_3d_positions: &[cgmath::Vector4<f32>],
    ) -> Option<GizmoHoverState> {
        let cursor_pos = self.cursor_pos?;

        self.geom
            .mesh
            .gizmo_ranges
            .iter()
            .filter_map(|(gizmo, &mesh_range)| {
                self.gizmo_triangle_hover(cursor_pos, gizmo, mesh_range, vertex_3d_positions)
            })
            .max_by_float_key(|hov| hov.z)
    }

    /// Applies a twist to the puzzle based on the current mouse position.
    pub fn do_click_twist(
        &self,
        sim: &mut PuzzleSimulation,
        layers: Option<LayerMask>,
        mut direction: RotDir,
        prefs: &InteractionPreferences,
    ) {
        if let Some(hov) = &self.gizmo_hover_state {
            if hov.backface && prefs.reverse_backface_gizmo_clicks {
                direction = -direction;
            }
            let Some((gizmo_name, twists)) = (self.geom.get_gizmo_twist)(
                hov.gizmo_face,
                layers.clone(),
                direction,
                sim.puzzle(),
            ) else {
                return;
            };

            sim.do_event(ReplayEvent::GizmoClick {
                time: Some(hyperpuzzle::Timestamp::now()),
                layers,
                target: gizmo_name,
                reverse: direction == RotDir::Ccw,
            });
            sim.do_event(ReplayEvent::Twists(twists.into()));
        }
    }

    /// Applies a recenter to the camera based on the current mouse position.
    ///
    /// - If `piece` is true, then pieces are considered as click targets.
    /// - If `gizmo` is true, then gizmos are considered as click targets.
    ///
    /// See [`NdEuclidCamera::animate_recenter()`] for an explanation of
    /// `reverse` and `anti`.
    pub fn do_click_recenter(
        &mut self,
        sim: &PuzzleSimulation,
        piece: bool,
        gizmo: bool,
        reverse: bool,
        anti: bool,
    ) {
        let target_vector = if gizmo
            && let Some(hov) = self.gizmo_hover_state
            && let Ok(&axis) = self.geom.gizmo_axes.get(hov.gizmo_face)
            && let Ok(axis_vector) = self.geom.axis_vectors.vectors_by_id.get(axis)
        {
            axis_vector.clone()
        } else if piece
            && let Some(hov) = &self.puzzle_hover_state
            && let Ok(centroid) = self.geom.piece_centroids.get(hov.piece)
        {
            let piece_transform = &sim
                .unwrap_render_data::<NdEuclidPuzzleStateRenderData>()
                .piece_transforms[hov.piece];
            piece_transform.transform(centroid).into_vector()
        } else {
            return;
        };

        self.camera.animate_recenter(target_vector, reverse, anti);
    }

    /// Completes a mouse drag.
    pub fn confirm_drag(&mut self, sim: &Mutex<PuzzleSimulation>) {
        if let Some(drag) = self.drag_state.take() {
            match drag {
                DragState::ViewRot { .. } => (),
                DragState::PreTwist => (),
                DragState::Twist => sim.lock().confirm_partial_twist(),
                DragState::Canceled => (),
            }
        }
    }
    /// Cancels a mouse drag.
    pub fn cancel_drag(&mut self, sim: &Mutex<PuzzleSimulation>) {
        if let Some(drag) = self.drag_state.replace(DragState::Canceled) {
            match drag {
                DragState::ViewRot { .. } => (),
                DragState::PreTwist => (),
                DragState::Twist => sim.lock().cancel_partial_twist(),
                DragState::Canceled => (),
            }
        }
    }

    /// Returns an approximation of the 3D vector along which the mouse has been
    /// dragged. This may return `None` even while a drag is happening.
    ///
    /// This is supposed to be parallel to the sticker face that the mouse
    /// initially clicked on.
    pub fn drag_delta_3d(&self) -> Option<[Point; 2]> {
        // TODO: where does this method want to live? does it want to exist at all?
        let a = self.puzzle_hover_state()?.position;
        let b = &a + self.parallel_drag_delta()?;
        Some([a, b])
    }

    /// Returns the triangles on the puzzle within `mesh_range` that contain the
    /// screen-space point `cursor_pos`.
    ///
    /// # Panics
    ///
    /// Panics if the puzzle backend isn't supported.
    fn puzzle_triangle_hovers<'a>(
        &'a self,
        puzzle_state: &'a PuzzleSimulation,
        cursor_pos: cgmath::Point2<f32>,
        piece: Piece,
        sticker: Option<Sticker>,
        mesh_range: MeshRange,
        puzzle_vertex_3d_positions: &'a [cgmath::Vector4<f32>],
    ) -> impl 'a + Iterator<Item = NdEuclidPuzzleHoverState> {
        let mesh = &self.geom.mesh;
        let piece_transform = &puzzle_state
            .unwrap_render_data::<NdEuclidPuzzleStateRenderData>()
            .piece_transforms[piece];
        mesh.triangles[mesh_range.triangle_range()]
            .iter()
            .filter_map(move |&vertex_ids| {
                let tri_verts @ [a, b, c] =
                    vertex_ids.map(|i| puzzle_vertex_3d_positions[i as usize]);
                // If the cursor isn't hovering the triangle, then
                // `triangle_hover_barycentric_coordinates()` returns `None`.
                let (barycentric_coords @ [qa, qb, qc], backface) =
                    crate::util::triangle_hover_barycentric_coordinates(
                        cursor_pos, tri_verts, true, true,
                    )?;

                let [pa, pb, pc] = vertex_ids.map(|i| mesh.vertex_position(i));
                let position =
                    piece_transform.transform_point(pa * qa as _ + pb * qb as _ + pc * qc as _);

                let [ua, ub, uc] = vertex_ids.map(|i| mesh.u_tangent(i as _));
                let [va, vb, vc] = vertex_ids.map(|i| mesh.v_tangent(i as _));
                let u_tangent =
                    piece_transform.transform_vector(ua * qa as _ + ub * qb as _ + uc * qc as _);
                let v_tangent =
                    piece_transform.transform_vector(va * qa as _ + vb * qb as _ + vc * qc as _);

                Some(NdEuclidPuzzleHoverState {
                    cursor_pos,
                    z: qa * a.z + qb * b.z + qc * c.z,

                    piece,
                    sticker,

                    vertex_ids,
                    barycentric_coords,
                    backface,

                    position,
                    u_tangent,
                    v_tangent,
                })
            })
    }

    /// Returns the triangle on a gizmo face that contains the screen-space
    /// point `cursor_pos`, or `None` if there is none.
    fn gizmo_triangle_hover(
        &self,
        cursor_pos: cgmath::Point2<f32>,
        gizmo_face: GizmoFace,
        mesh_range: MeshRange,
        gizmo_vertex_3d_positions: &[cgmath::Vector4<f32>],
    ) -> Option<GizmoHoverState> {
        let mesh = &self.geom.mesh;

        mesh.triangles[mesh_range.triangle_range()]
            .iter()
            .find_map(move |&vertex_ids| {
                let tri_verts @ [a, b, c] =
                    vertex_ids.map(|i| gizmo_vertex_3d_positions[i as usize]);
                // If the cursor isn't hovering the triangle, then
                // `triangle_hover_barycentric_coordinates()` returns `None`.
                let allow_frontfaces = self.geom.ndim() != 3 || self.camera.prefs().show_frontfaces;
                let allow_backfaces = self.geom.ndim() != 3 || self.camera.prefs().show_backfaces;
                let (_barycentric_coords @ [qa, qb, qc], backface) =
                    crate::util::triangle_hover_barycentric_coordinates(
                        cursor_pos,
                        tri_verts,
                        allow_frontfaces,
                        allow_backfaces,
                    )?;

                Some(GizmoHoverState {
                    z: qa * a.z + qb * b.z + qc * c.z,

                    gizmo_face,

                    backface,
                })
            })
    }

    fn parallel_drag_delta(&self) -> Option<Vector> {
        let initial_hover_state = self.puzzle_hover_state()?;

        let screen_space_delta = self.cursor_pos? - initial_hover_state.cursor_pos;
        let delta_2d = screen_space_delta;
        // Get the 3D position where the drag started.
        let drag_start = initial_hover_state.position.clone();
        // Get the tangent vectors at that position.
        let [u, v] = [
            &initial_hover_state.u_tangent,
            &initial_hover_state.v_tangent,
        ];
        // Project the tangent vectors onto the screen.
        let u_2d = self.camera.project_vector_to_screen_space(&drag_start, u)?;
        let v_2d = self.camera.project_vector_to_screen_space(&drag_start, v)?;
        // Convert the drag delta into the basis formed using the projected
        // tangent vectors, then use that to reconstruct the 3D vector.
        let screen_to_uv = cgmath::Matrix2::from_cols(u_2d, v_2d).invert()?;
        let delta_uv = screen_to_uv * delta_2d;
        let delta_3d = u * delta_uv.x as _ + v * delta_uv.y as _;

        Some(match delta_3d.normalize() {
            Some(v) => v * delta_2d.magnitude() as _ * crate::TWIST_DRAG_SPEED as _,
            None => vector![],
        })
    }
}

/// State of a mouse drag for an N-dimensional Euclidean puzzle.
#[derive(Debug, Copy, Clone)]
pub enum DragState {
    /// Rotating the camera.
    ViewRot {
        /// Which axis to exchange with X and Y.
        z_axis: u8,
    },
    /// Clicked and dragged on a piece. Once the user has dragged enough to
    /// determine a direction, the drag state will change to
    /// [`DragState::Twist`].
    PreTwist,
    /// Dragging a piece to twist.
    Twist,
    /// Drag canceled; ignore drag inputs until the mouse button is released
    /// again.
    Canceled,
}
