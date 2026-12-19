use std::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign};

use hypuz_core::{Piece, PieceMask, Puzzle, StickerMask};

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
