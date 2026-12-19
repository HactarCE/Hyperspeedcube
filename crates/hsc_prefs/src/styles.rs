use std::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign};

use hypuz_core::{Piece, PieceMask, Puzzle, Rgb, StickerMask};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Default, Clone)]
#[serde(default)]
pub struct StylePreferences {
    pub dark_background_color: Rgb,
    pub light_background_color: Rgb,
    pub internals_color: Rgb,
    pub blocking_outline_color: Rgb, // TODO: move to its own style, maybe?
    pub blocking_outline_size: f32,  // TODO: otherwise, add this to prefs UI

    pub basic: PieceStyle,
    pub gripped: PieceStyle,
    pub ungripped: PieceStyle,
    pub hovered_piece: PieceStyle,
    pub selected_piece: PieceStyle,
    pub blind: PieceStyle,
}

#[derive(Serialize, Deserialize, Debug, Default, Copy, Clone, PartialEq)]
#[serde(default)]
pub struct PieceStyle {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interactable: Option<bool>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub face_opacity: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub face_color: Option<StyleColorMode>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline_opacity: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline_size: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline_color: Option<StyleColorMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline_lighting: Option<bool>,
}

#[derive(
    Serialize, Deserialize, Debug, Default, Copy, Clone, PartialEq, Eq, Hash, strum::Display,
)]
#[serde(tag = "mode")]
pub enum StyleColorMode {
    #[default]
    #[serde(rename = "sticker")]
    FromSticker,
    #[serde(rename = "fixed")]
    FixedColor {
        #[serde(default)]
        color: Rgb,
    },
    #[serde(rename = "rainbow")]
    Rainbow,
}
impl StyleColorMode {
    /// Modifies the color mode as needed to ensure that all stickers have the
    /// same color. This is useful if outlines may overlap, or if blindfolded
    /// mode is enabled.
    pub fn make_same_if(&mut self, bld: bool) {
        if bld && *self == Self::FromSticker {
            *self = Self::FixedColor { color: Rgb::BLACK };
        }
    }

    /// Returns whether the color mode is safe for the given blindsolving mode.
    pub fn is_bld_safe(self, bld: bool) -> bool {
        match self {
            StyleColorMode::FromSticker => !bld,
            StyleColorMode::FixedColor { .. } => true,
            StyleColorMode::Rainbow => true,
        }
    }

    /// Returns the fixed color if there is one.
    #[must_use]
    pub fn fixed_color(self) -> Option<Rgb> {
        match self {
            StyleColorMode::FromSticker => None,
            StyleColorMode::FixedColor { color } => Some(color),
            StyleColorMode::Rainbow => None,
        }
    }

    #[must_use]
    pub fn map_fixed_color(mut self, f: impl FnOnce(Rgb) -> Rgb) -> Self {
        if let StyleColorMode::FixedColor { color } = &mut self {
            *color = f(*color);
        }
        self
    }

    /// Returns whether the style is animated.
    pub fn is_animated(self) -> bool {
        match self {
            StyleColorMode::FromSticker | StyleColorMode::FixedColor { .. } => false,
            StyleColorMode::Rainbow => true,
        }
    }
}

/// Set of style targets: individual stickers and pieces' internals.
///
/// The two halves are independent, so a piece's stickers and its internals may
/// have different styles. `piece_internals` is a set of pieces, where each bit
/// represents all non-sticker surfaces of one piece.
///
/// This is the result of evaluating a [`crate::FilterExpr`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StyleMask {
    /// Styled stickers.
    pub stickers: StickerMask,
    /// Pieces whose internals are styled.
    pub piece_internals: PieceMask,
}

impl StyleMask {
    /// Constructs an empty mask.
    pub fn new_empty(puz: &Puzzle) -> Self {
        Self::new_empty_from_counts(puz.pieces.len(), puz.stickers.len())
    }
    /// Constructs a mask containing all style targets.
    pub fn new_full(puz: &Puzzle) -> Self {
        Self::new_full_from_counts(puz.pieces.len(), puz.stickers.len())
    }
    /// Constructs an empty mask, given the number of pieces and stickers in a
    /// puzzle.
    pub fn new_empty_from_counts(piece_count: usize, sticker_count: usize) -> Self {
        Self {
            stickers: StickerMask::new_empty(sticker_count),
            piece_internals: PieceMask::new_empty(piece_count),
        }
    }
    /// Constructs a mask containing all style targets, given the number of
    /// pieces and stickers in a puzzle.
    pub fn new_full_from_counts(piece_count: usize, sticker_count: usize) -> Self {
        Self {
            stickers: StickerMask::new_full(sticker_count),
            piece_internals: PieceMask::new_full(piece_count),
        }
    }
    /// Constructs a mask containing all surfaces of the given pieces.
    pub fn from_pieces(puz: &Puzzle, pieces: impl IntoIterator<Item = Piece>) -> Self {
        Self::from_piece_mask(puz, PieceMask::from_iter(puz.pieces.len(), pieces))
    }
    /// Constructs a mask containing all surfaces of the given pieces.
    pub fn from_piece_mask(puz: &Puzzle, pieces: PieceMask) -> Self {
        let mut stickers = StickerMask::new_empty(puz.stickers.len());
        for piece in &pieces {
            for &sticker in &puz.pieces[piece].stickers {
                stickers.insert(sticker);
            }
        }

        Self {
            stickers,
            piece_internals: pieces,
        }
    }
    /// Returns whether the mask is empty.
    pub fn is_empty(&self) -> bool {
        self.stickers.is_empty() && self.piece_internals.is_empty()
    }
    /// Returns the complement of the mask.
    #[must_use]
    pub fn complement(&self) -> Self {
        Self {
            stickers: !&self.stickers,
            piece_internals: !&self.piece_internals,
        }
    }

    /// Returns whether the mask can be losslessly represented as a set of
    /// pieces rather than a set of surfaces.
    pub fn is_simple_piece_mask(&self, puz: &Puzzle) -> bool {
        puz.stickers.iter().all(|(sticker, sticker_info)| {
            self.stickers.contains(sticker) == self.piece_internals.contains(sticker_info.piece)
        })
    }
}

impl BitAndAssign<&Self> for StyleMask {
    fn bitand_assign(&mut self, rhs: &Self) {
        self.stickers &= &rhs.stickers;
        self.piece_internals &= &rhs.piece_internals;
    }
}

impl BitAnd<&Self> for StyleMask {
    type Output = Self;

    fn bitand(mut self, rhs: &Self) -> Self::Output {
        self &= rhs;
        self
    }
}

impl BitOrAssign<&Self> for StyleMask {
    fn bitor_assign(&mut self, rhs: &Self) {
        self.stickers |= &rhs.stickers;
        self.piece_internals |= &rhs.piece_internals;
    }
}

impl BitOr<&Self> for StyleMask {
    type Output = Self;

    fn bitor(mut self, rhs: &Self) -> Self::Output {
        self |= rhs;
        self
    }
}
