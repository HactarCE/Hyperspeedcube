use std::collections::HashMap;
use std::sync::Arc;

use hsc_draw::{StyleMask, StyleValues};
use hsc_prefs::{Preferences, PresetRef};
use hypermath::FloatMinMaxIteratorExt;
use hyperpuzzle::prelude::*;
use itertools::Itertools;

/// Returns a closure that updates the given style state.
#[macro_export]
macro_rules! style_update_fn {
    ($($field:ident = $value:expr),* $(,)?) => {
        (|mut styles| {
            $(styles.$field = $value;)*
            styles
        })
    };
}

/// Style (selected, hovered, hidden, etc.) for each style target in a puzzle.
#[derive(Debug)]
pub struct PuzzleStyleStates {
    /// Puzzle that the styles are for.
    puzzle: Arc<Puzzle>,
    /// Sets of style targets with the same style state.
    style_sets: HashMap<StyleState, StyleMask>,

    cached_hovered_piece: Option<Piece>,
    cached_hovered_sticker: Option<Sticker>,
    cached_blocking_pieces: (PieceMask, f32),
}
impl PuzzleStyleStates {
    /// Constructs a new `PuzzleStyleStates` with all stickers and internals in
    /// the default style.
    pub fn new(puzzle: Arc<Puzzle>) -> Self {
        let piece_count = puzzle.pieces.len();
        let sticker_count = puzzle.stickers.len();
        Self {
            puzzle,
            style_sets: HashMap::from_iter([(
                StyleState::default(),
                StyleMask::new_full(piece_count, sticker_count),
            )]),

            cached_hovered_piece: None,
            cached_hovered_sticker: None,
            cached_blocking_pieces: (PieceMask::new_empty(piece_count), 0.0),
        }
    }

    /// Returns the style mask covering the stickers and internals of the given
    /// pieces.
    fn mask_for_pieces(&self, pieces: &PieceMask) -> StyleMask {
        let mut stickers = StickerMask::new_empty(self.puzzle.stickers.len());
        for piece in pieces.iter() {
            for &sticker in &self.puzzle.pieces[piece].stickers {
                stickers.insert(sticker);
            }
        }
        StyleMask {
            stickers,
            piece_internals: pieces.clone(),
        }
    }

    /// Returns the style mask covering a single sticker.
    fn mask_for_sticker(&self, sticker: Sticker) -> StyleMask {
        StyleMask {
            stickers: StickerMask::from_element(self.puzzle.stickers.len(), sticker),
            piece_internals: PieceMask::new_empty(self.puzzle.pieces.len()),
        }
    }

    pub fn set_base_styles(&mut self, pieces: &PieceMask, base: Option<PresetRef>) {
        let mask = self.mask_for_pieces(pieces);
        self.set_states(&mask, style_update_fn!(base = base.clone()));
    }

    /// Returns whether all stickers and internals have the same base style.
    pub fn all_equal(&self) -> bool {
        self.style_sets.keys().map(|state| &state.base).all_equal()
    }

    /// Modifies the states of a set of style targets, given their current
    /// state.
    ///
    /// `modify_state` is expected to be a pure function.
    ///
    /// This is equivalent to the following pseudocode:
    ///
    /// ```ignore
    /// for target in target_mask {
    ///     let old_state = self.get_style_state(target);
    ///     let new_state = modify_state(old_state);
    ///     self.set_style_state(new_state)
    /// }
    /// ```
    pub fn set_states(
        &mut self,
        target_mask: &StyleMask,
        modify_state: impl Fn(StyleState) -> StyleState,
    ) {
        // Early exit
        if target_mask.is_empty() {
            return;
        }

        self.set_states_with_opposite(target_mask, modify_state, |style| style);
    }

    /// Sets the hovered piece.
    pub fn set_hovered_piece(&mut self, piece: Option<Piece>) {
        if self.cached_hovered_piece == piece {
            return;
        }
        self.cached_hovered_piece = piece;

        let target = match piece {
            Some(piece) => {
                self.mask_for_pieces(&PieceMask::from_element(self.puzzle.pieces.len(), piece))
            }
            None => StyleMask::new_empty(self.puzzle.pieces.len(), self.puzzle.stickers.len()),
        };
        self.set_states_with_opposite(
            &target,
            style_update_fn!(hovered_piece = true),
            style_update_fn!(hovered_piece = false),
        );
    }

    /// Sets the hovered sticker.
    pub fn set_hovered_sticker(&mut self, sticker: Option<Sticker>) {
        if self.cached_hovered_sticker == sticker {
            return;
        }
        self.cached_hovered_sticker = sticker;

        let target = match sticker {
            Some(sticker) => self.mask_for_sticker(sticker),
            None => StyleMask::new_empty(self.puzzle.pieces.len(), self.puzzle.stickers.len()),
        };
        self.set_states_with_opposite(
            &target,
            style_update_fn!(hovered_sticker = true),
            style_update_fn!(hovered_sticker = false),
        );
    }

    pub fn set_blocking_pieces(&mut self, pieces: PieceMask, blocking_amount: f32) {
        let new_cache_value = (pieces.clone(), blocking_amount);
        if self.cached_blocking_pieces == new_cache_value {
            return;
        }
        self.cached_blocking_pieces = new_cache_value;

        // TODO: make crate-wide function for f32<->u8 conversion
        let amt = (blocking_amount * 255.0) as u8;
        let target = self.mask_for_pieces(&pieces);
        self.set_states_with_opposite(
            &target,
            style_update_fn!(blocking_amount = amt),
            style_update_fn!(blocking_amount = 0),
        );
    }

    /// Modifies the states of all style targets, given their current state,
    /// depending on whether they are in the set.
    ///
    /// `modify_state_in_set` and `modify_state_not_in_set` are expected to be
    /// pure functions.
    ///
    /// This is equivalent to the following pseudocode:
    ///
    /// ```ignore
    /// for target in self.all_targets() {
    ///     let old_state = self.get_style_state(target);
    ///     let new_state = if target_mask.contains(target) {
    ///         modify_state_in_set(old_state);
    ///     } else {
    ///         modify_state_not_in_set(old_state);
    ///     }
    ///     self.set_style_state(new_state)
    /// }
    /// ```
    pub fn set_states_with_opposite(
        &mut self,
        target_mask: &StyleMask,
        modify_state_in_set: impl Fn(StyleState) -> StyleState,
        modify_state_not_in_set: impl Fn(StyleState) -> StyleState,
    ) {
        debug_assert_eq!(
            target_mask.stickers.max_len(),
            self.puzzle.stickers.len(),
            "sticker count mismatch"
        );
        debug_assert_eq!(
            target_mask.piece_internals.max_len(),
            self.puzzle.pieces.len(),
            "piece count mismatch"
        );

        let inv_target = target_mask.complement();

        for (old_state, old_mask) in std::mem::take(&mut self.style_sets) {
            let new_state_in_set = modify_state_in_set(old_state.clone());
            let new_state_not_in_set = modify_state_not_in_set(old_state);
            if new_state_in_set != new_state_not_in_set {
                let mask_in_set = old_mask.clone() & target_mask;
                let mask_not_in_set = old_mask & &inv_target;
                self.raw_set_states(mask_in_set, new_state_in_set);
                self.raw_set_states(mask_not_in_set, new_state_not_in_set);
            } else {
                self.raw_set_states(old_mask, new_state_in_set);
            }
        }
    }

    fn raw_set_states(&mut self, mask: StyleMask, state: StyleState) {
        if !mask.is_empty() {
            match self.style_sets.entry(state) {
                std::collections::hash_map::Entry::Occupied(mut e) => {
                    *e.get_mut() |= &mask;
                }
                std::collections::hash_map::Entry::Vacant(e) => {
                    e.insert(mask);
                }
            }
        }
    }

    /// Returns the set of style targets that are interactable (can be hovered
    /// with the cursor).
    pub fn interactable_mask(&self, prefs: &Preferences) -> StyleMask {
        self.style_sets
            .iter()
            .filter(|(style_state, _)| style_state.interactable(prefs))
            .map(|(_style_state, mask)| mask)
            .fold(
                StyleMask::new_empty(self.puzzle.pieces.len(), self.puzzle.stickers.len()),
                |a, b| a | b,
            )
    }

    /// Returns the style values for each set of style targets.
    pub fn values(&self, prefs: &Preferences, outline_scale: f32) -> Vec<(StyleValues, StyleMask)> {
        self.style_sets
            .iter()
            .map(|(style_state, mask)| (style_state.values(prefs, outline_scale), mask.clone()))
            .collect()
    }
}

/// Style state for a style target (a sticker or a piece's internals).
#[derive(Debug, Default, Clone, PartialEq, Eq, Hash)]
pub struct StyleState {
    pub base: Option<PresetRef>,

    pub blind: bool,
    pub gripped: bool,
    pub ungripped: bool,
    pub hovered_piece: bool,
    pub hovered_sticker: bool,
    pub selected_piece: bool,
    pub selected_sticker: bool,
    pub blocking_amount: u8,
}
impl StyleState {
    /// Returns whether a style target with this style state is interactable
    /// (can be hovered with the cursor).
    fn interactable(&self, prefs: &Preferences) -> bool {
        let base = prefs.base_style(&self.base).interactable;
        let ugp = self.ungripped.then_some(false);
        ugp.or(base).unwrap_or(true)
    }

    /// Returns the numeric values for drawing a style target with this style
    /// state.
    fn values(&self, prefs: &Preferences, outline_scale: f32) -> StyleValues {
        let styles = &prefs.styles;

        let basic = styles.basic;
        let base = prefs.base_style(&self.base);
        let bld = self.blind.then_some(styles.blind);
        let gp = self.gripped.then_some(styles.gripped);
        let ugp = self.ungripped.then_some(styles.ungripped);
        let hp = self.hovered_piece.then_some(styles.hovered_piece);
        let hs = self.hovered_sticker.then_some(styles.hovered_piece); // may be different in the future
        let sp = self.selected_piece.then_some(styles.selected_piece);
        let ss = self.selected_sticker.then_some(styles.selected_piece); // may be different in the future

        fn min(xs: impl IntoIterator<Item = Option<f32>>) -> Option<f32> {
            xs.into_iter().flatten().min_float()
        }
        fn max(xs: impl IntoIterator<Item = Option<f32>>) -> Option<f32> {
            xs.into_iter().flatten().max_float()
        }
        fn first_or_default<T: Default>(xs: impl IntoIterator<Item = Option<T>>) -> T {
            xs.into_iter().find_map(|x| x).unwrap_or_default()
        }

        let color_order = [hs, hp, ss, sp, ugp, gp, bld, Some(base)];
        let opacity_order = [hs, hp, ss, sp, gp, bld, Some(base)]; // `ugp` and `def` is handled separately
        let size_order = [hs, hp, ss, sp, ugp, gp, bld, Some(base)];

        fn f32_to_u8(f: f32) -> u8 {
            (f.clamp(0.0, 1.0) * 255.0) as u8
        }

        // Apply styles in order from highest priority to lowest priority. Use
        // `.is_bld_safe()` to ensure that we do not reveal information about
        // blindfolded stickers.
        StyleValues {
            face_opacity: f32_to_u8(
                min([
                    ugp.and_then(|s| s.face_opacity),
                    max(opacity_order.map(|s| s?.face_opacity)),
                ])
                .or(base.face_opacity)
                .unwrap_or(basic.face_opacity.unwrap_or_default()),
            ),
            face_color: first_or_default(
                color_order.map(|s| s?.face_color.filter(|c| c.is_bld_safe(self.blind))),
            ),

            outline_opacity: f32_to_u8(
                min([
                    ugp.and_then(|s| s.outline_opacity),
                    max(opacity_order.map(|s| s?.outline_opacity)),
                ])
                .or(base.outline_opacity)
                .unwrap_or(basic.outline_opacity.unwrap_or_default()),
            ),
            outline_color: first_or_default(
                color_order.map(|s| s?.outline_color.filter(|c| c.is_bld_safe(self.blind))),
            )
            .map_fixed_color(|c| {
                // TODO: blocking pieces animation is invisible when using
                // `StyleColorMode::FromSticker`
                hyperpuzzle::Rgb::mix(
                    c,
                    styles.blocking_outline_color,
                    self.blocking_amount as f32 / 255.0,
                )
            }),
            outline_lighting: first_or_default(color_order.map(|s| s?.outline_lighting)),

            outline_size: outline_scale
                * hypermath::util::lerp(
                    first_or_default(size_order.map(|s| s?.outline_size)),
                    styles.blocking_outline_size,
                    self.blocking_amount as f32 / 255.0,
                ),
        }
    }
}
