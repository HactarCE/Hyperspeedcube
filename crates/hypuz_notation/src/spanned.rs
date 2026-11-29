//! Notation structures with attached span information.
//!
//! Use these when you want to map notation elements to the original input
//! string, such as for highlighting moves as they are performed.

use std::ops::{Deref, DerefMut};

use chumsky::Parser;

pub use crate::common::*;
use crate::{Features, LayerFeatures, ParseError, Span, Spanned, Str, unspanned};

/// Result type returned by parse functions that support error recovery.
pub type ParseResult<'a, T> = chumsky::ParseResult<T, ParseError<'a>>;

/// Resolves a span to a string.
fn src(source: &str, span: Span) -> Str {
    source[span.into_range()].into()
}

/// Parses a string containing puzzle notation into a list of [`Node`]s with
/// attached span information.
pub fn parse_notation(s: &str, features: Features) -> ParseResult<'_, NodeList> {
    crate::parse::node_list_with_features(features).parse(s)
}

/// Parses a string containing a single [`Node`] of puzzle notation with
/// attached span information.
pub fn parse_notation_node(s: &str, features: Features) -> ParseResult<'_, Spanned<Node>> {
    crate::parse::node_with_features(features).parse(s)
}

/// Parses a string containing a [`LayerPrefix`] with attached span information.
pub fn parse_layer_prefix(
    s: &str,
    features: LayerFeatures,
) -> Result<LayerPrefix, Vec<ParseError<'_>>> {
    crate::parse::layer_prefix_with_features(features)
        .parse(s)
        .into_result()
}

/// List of notation elements.
#[derive(Debug, Default, Clone)]
pub struct NodeList(pub Vec<Spanned<Node>>);

impl Deref for NodeList {
    type Target = Vec<Spanned<Node>>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for NodeList {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl FromIterator<Spanned<Node>> for NodeList {
    fn from_iter<T: IntoIterator<Item = Spanned<Node>>>(iter: T) -> Self {
        Self(iter.into_iter().collect())
    }
}

impl NodeList {
    /// Converts to [`unspanned::NodeList`].
    pub fn to_unspanned(&self, source: &str) -> unspanned::NodeList {
        unspanned::NodeList(
            self.0
                .iter()
                .map(|node| node.to_unspanned(source))
                .collect(),
        )
    }

    /// Parses a notation node from a string.
    pub fn from_str(s: &'_ str, features: Features) -> Result<Self, Vec<ParseError<'_>>> {
        crate::parse::node_list_with_features(features)
            .parse(s)
            .into_result()
    }
}

/// Notation element with attached span information.
#[derive(Debug, Clone)]
pub enum Node {
    /// Notation element that can be repeated.
    Repeatable {
        /// The notation element that is repeated.
        inner: Spanned<RepeatableNode>,
        /// Multiplier.
        ///
        /// If there is no multiplier, then this is `1` with an empty span
        /// immediately after the node.
        multiplier: Spanned<Multiplier>,
    },
    /// Pause, written using `.`.
    Pause,
    /// Square-1 move.
    Sq1Move(Sq1Move),
    /// WCA Megaminx scrambling move.
    MegaminxScrambleMove(MegaminxScrambleMove),
    /// Parse error.
    Error,
}

impl Node {
    /// Converts to [`unspanned::Node`].
    pub fn to_unspanned(&self, source: &str) -> unspanned::Node {
        match self {
            Node::Repeatable { inner, multiplier } => match &**inner {
                RepeatableNode::Group { kind, contents } => {
                    unspanned::Node::Group(unspanned::Group {
                        kind: **kind,
                        contents: contents.to_unspanned(source),
                        multiplier: **multiplier,
                    })
                }
                RepeatableNode::BinaryGroup { kind, contents } => {
                    let [lhs, rhs] = &contents;
                    unspanned::Node::BinaryGroup(unspanned::BinaryGroup {
                        kind: **kind,
                        lhs: lhs.to_unspanned(source),
                        rhs: rhs.to_unspanned(source),
                        multiplier: **multiplier,
                    })
                }
                RepeatableNode::Rotation(rotation) => {
                    unspanned::Node::Rotation(rotation.to_unspanned(**multiplier, source))
                }
                RepeatableNode::Move(mv) => {
                    unspanned::Node::Move(mv.to_unspanned(**multiplier, source))
                }
            },
            Node::Pause => unspanned::Node::Pause,
            Node::Sq1Move(sq1_move) => unspanned::Node::Sq1Move(*sq1_move),
            Node::MegaminxScrambleMove(megaminx_scramble_move) => {
                unspanned::Node::MegaminxScrambleMove(*megaminx_scramble_move)
            }
            Node::Error => unspanned::Node::Error,
        }
    }
}

/// Notation element that can be repeated.
#[derive(Debug, Clone)]
pub enum RepeatableNode {
    /// List of nodes surrounded by `()`.
    Group {
        /// Kind of group.
        ///
        /// The span corresponds to the character before the opening `(`. For a
        /// simple group, this has an empty span.
        kind: Spanned<GroupKind>,
        /// Nodes inside the group.
        contents: Spanned<NodeList>,
    },
    /// Two lists of nodes surrounded by `[]` with a symbol between them. This
    /// is used for conjugate & commutator notation.
    BinaryGroup {
        /// Kind of group.
        ///
        /// The span corresponds to the `,` or `:` separating the two lists.
        kind: Spanned<BinaryGroupKind>,
        /// Nodes inside each half of the group.
        contents: [NodeList; 2],
    },
    /// Rotation using `@`, such as `@U{ R->F }`.
    Rotation(Rotation),
    /// Move, such as `x` or `IR2` or `{1..-1}U{ R->F }`
    Move(Move),
}

/// Rotation using `@`, such as `@U{ R->F }`.
#[derive(Debug, Clone)]
pub struct Rotation {
    /// Span of the `@` symbol.
    pub at_sign: Span,
    /// Span of the move family, which may be empty.
    ///
    /// Example: `U` in the rotation `@U{ R->F }`
    pub family: Span,
    /// Span of the constraints transform, if present.
    ///
    /// Example: `{R->F, I->P}` in the rotation `@U{R->F, I->P}`.
    pub constraints: Option<Spanned<ConstraintSet>>,
}

impl Rotation {
    /// Converts to [`unspanned::Rotation`].
    pub fn to_unspanned(&self, multiplier: Multiplier, source: &str) -> unspanned::Rotation {
        unspanned::Rotation {
            transform: unspanned::Transform {
                family: src(source, self.family),
                constraints: self.constraints.as_ref().map(|c| c.to_unspanned(source)),
            },
            multiplier,
        }
    }
}

/// Move, such as `x` or `IR2` or `{1..-1}U{ R->F }`
#[derive(Debug, Clone)]
pub struct Move {
    /// Layer prefix.
    ///
    /// For an empty layer prefix, this has an empty span.
    ///
    /// Example `{1..-1}` in the move `{1..-1}U{ R->F }`
    pub layers: Spanned<LayerPrefix>,
    /// Span of the move family, which must not be empty.
    ///
    /// Example: `U` in the move `{1..-1}U{ R->F }`
    pub family: Span,
    /// Span of the constraints set, if present.
    ///
    /// Example: `{R->F, I->P}` in the move `{1..-1}U{R->F, I->P}`
    pub constraints: Option<Spanned<ConstraintSet>>,
}

impl Move {
    /// Converts to [`unspanned::Move`].
    pub fn to_unspanned(&self, multiplier: Multiplier, source: &str) -> unspanned::Move {
        unspanned::Move {
            layers: self.layers.to_unspanned(),
            transform: unspanned::Transform {
                family: src(source, self.family),
                constraints: self.constraints.as_ref().map(|c| c.to_unspanned(source)),
            },
            multiplier,
        }
    }
}

/// Constraint set, which may be used to specify a rotation or move.
#[derive(Debug, Default, Clone, PartialEq, Eq, Hash)]
pub struct ConstraintSet {
    /// Constraints in the constraint set.
    pub constraints: Box<[Spanned<Constraint>]>,
}

impl ConstraintSet {
    /// Converts to [`unspanned::ConstraintSet`].
    pub fn to_unspanned(&self, source: &str) -> unspanned::ConstraintSet {
        unspanned::ConstraintSet {
            constraints: self
                .constraints
                .iter()
                .map(|c| c.to_unspanned(source))
                .collect(),
        }
    }
}

/// Constraint, which may be used as part of a constraint set to specify a
/// rotation or move.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Constraint {
    /// Constraint that the transform must take one reference point to another.
    FromTo([Span; 2]),
    /// Constraint that the transform must swap two reference points.
    Swap([Span; 2]),
    /// Constraint that the transform must keep a reference point fixed.
    Fix(Span),
}

impl Constraint {
    /// Converts to [`unspanned::Constraint`].
    pub fn to_unspanned(&self, source: &str) -> unspanned::Constraint {
        match self {
            Constraint::FromTo([a, b]) => {
                unspanned::Constraint::FromTo([src(source, *a), src(source, *b)])
            }
            Constraint::Swap([a, b]) => {
                unspanned::Constraint::Swap([src(source, *a), src(source, *b)])
            }
            Constraint::Fix(a) => unspanned::Constraint::Fix(src(source, *a)),
        }
    }
}

/// Layer prefix for a move.
#[derive(Debug, Clone)]
pub struct LayerPrefix {
    /// Span of the preceding `~` indicating to invert the layer set, if there
    /// is one.
    pub invert: Option<Span>,
    /// Contents of the layer set, if it is nonempty.
    pub contents: Option<Spanned<LayerPrefixContents>>,
}

impl LayerPrefix {
    /// Converts to [`unspanned::LayerPrefix`].
    pub fn to_unspanned(&self) -> unspanned::LayerPrefix {
        unspanned::LayerPrefix {
            invert: self.invert.is_some(),
            contents: self.contents.as_ref().map(|c| c.to_unspanned()),
        }
    }

    /// Parses a layer prefix from a string.
    pub fn from_str(s: &str, features: LayerFeatures) -> Result<Self, Vec<ParseError<'_>>> {
        crate::parse::layer_prefix_with_features(features)
            .parse(s)
            .into_result()
    }
}

/// Contents of a layer prefix for a move.
#[derive(Debug, Clone)]
pub enum LayerPrefixContents {
    /// Single positive layer.
    ///
    /// Example: `3`
    Single(Layer),
    /// Positive layer range.
    ///
    /// Example: `3-4`
    Range([Spanned<Layer>; 2]),
    /// Layer set, which supports negative numbers.
    ///
    /// Example: `{1..-2,6}`
    Set(Vec<Spanned<LayerSetElement>>),
}

impl LayerPrefixContents {
    /// Converts to [`unspanned::LayerPrefixContents`].
    pub fn to_unspanned(&self) -> unspanned::LayerPrefixContents {
        match self {
            LayerPrefixContents::Single(i) => unspanned::LayerPrefixContents::Single(*i),
            LayerPrefixContents::Range([i, j]) => {
                unspanned::LayerPrefixContents::Range(LayerRange::new(**i, **j))
            }
            LayerPrefixContents::Set(elements) => {
                unspanned::LayerPrefixContents::Set(unspanned::LayerSet {
                    elements: elements.iter().map(|e| e.to_unspanned()).collect(),
                })
            }
        }
    }
}

/// Element of a layer set.
#[derive(Debug, Copy, Clone)]
pub enum LayerSetElement {
    /// Signed layer in a layer set.
    Single(SignedLayer),
    /// Signed layer in a layer set.
    ///
    /// Example: `1..-2`
    Range([Spanned<SignedLayer>; 2]),
}

impl LayerSetElement {
    /// Converts to [`unspanned::LayerSetElement`].
    pub fn to_unspanned(&self) -> unspanned::LayerSetElement {
        match self {
            LayerSetElement::Single(i) => unspanned::LayerSetElement::Single(*i),
            LayerSetElement::Range([i, j]) => unspanned::LayerSetElement::Range([**i, **j]),
        }
    }
}
