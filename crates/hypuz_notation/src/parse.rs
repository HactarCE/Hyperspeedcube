use std::str::FromStr;

use chumsky::prelude::*;

use crate::spanned::*;
use crate::{Features, LayerFeatures, Span};

/// Error produced while parsing puzzle notation.
///
/// Multiple errors may be produced during the same parse.
pub type ParseError<'src> = Rich<'src, char, SimpleSpan>;
type ParseState = extra::SimpleState<()>;
type ParseExtra<'src> = extra::Full<ParseError<'src>, ParseState, Features>;

/// Trait alias for parser.
pub(crate) trait NotationParser<'src, O>:
    Clone + Parser<'src, &'src str, O, ParseExtra<'src>>
{
}
impl<'src, O, T> NotationParser<'src, O> for T where
    T: Clone + Parser<'src, &'src str, O, ParseExtra<'src>>
{
}

pub(crate) fn node_list_with_features<'src>(
    features: Features,
) -> impl NotationParser<'src, NodeList> {
    node_list().with_ctx(features)
}

pub(crate) fn node_with_features<'src>(
    features: Features,
) -> impl NotationParser<'src, Spanned<Node>> {
    recovered_node().with_ctx(features)
}

pub(crate) fn layer_prefix_with_features<'src>(
    features: LayerFeatures,
) -> impl NotationParser<'src, LayerPrefix> {
    let features = Features {
        layers: features,
        ..Default::default()
    };
    layer_prefix().with_ctx(features)
}

fn node_list<'src>() -> impl NotationParser<'src, NodeList> {
    recovered_node()
        .separated_by(text::whitespace().at_least(1))
        .collect()
        .padded()
        .map(NodeList)
}

/// Characters that may end a node inside a group, in addition to whitespace and
/// the end of the input.
const NESTED_NODE_TERMINATORS: &str = ")]},:";

/// Parser for a node that recovers from errors, for use at the top level of an
/// input.
fn recovered_node<'src>() -> impl NotationParser<'src, Spanned<Node>> {
    node()
        .then_ignore(node_boundary(""))
        .recover_with(via_parser(error_node("")))
}

/// Zero-width parser that succeeds at the end of a node.
///
/// A node must be followed by whitespace, the end of the input, or one of
/// `terminators`. Anything else is an error, which lets the whole node be
/// consumed by [`error_node()`].
fn node_boundary<'src>(terminators: &'static str) -> impl NotationParser<'src, ()> {
    choice((
        end(),
        any()
            .filter(move |c: &char| c.is_whitespace() || terminators.contains(*c))
            .rewind()
            .ignored(),
    ))
}

/// Recovery parser that consumes invalid input and produces a [`Node::Error`].
///
/// Balanced delimiter blocks are consumed as a unit so that, for example, `[F
/// -> U]` is reported as one error instead of several. Otherwise a run of
/// non-whitespace characters is consumed. A run must not start with one of
/// `terminators`, since that character may belong to an enclosing construct.
fn error_node<'src>(terminators: &'static str) -> impl NotationParser<'src, Spanned<Node>> {
    let delimited = choice((
        nested_delimiters('[', ']', [('(', ')'), ('{', '}')], |_| ()),
        nested_delimiters('(', ')', [('[', ']'), ('{', '}')], |_| ()),
        nested_delimiters('{', '}', [('[', ']'), ('(', ')')], |_| ()),
    ));

    let word = any()
        .filter(move |c: &char| !c.is_whitespace() && !terminators.contains(*c))
        .then(any().filter(|c: &char| !c.is_whitespace()).repeated())
        .ignored();

    choice((delimited, word)).map(|()| Node::Error).spanned()
}

fn node<'src>() -> impl NotationParser<'src, Spanned<Node>> {
    recursive(|node| {
        let node = node
            .then_ignore(node_boundary(NESTED_NODE_TERMINATORS))
            .recover_with(via_parser(error_node(NESTED_NODE_TERMINATORS)));

        let node_list = node
            .separated_by(text::whitespace().at_least(1))
            .collect()
            .padded()
            .map(NodeList);

        let commutator_or_conjugate = node_list
            .clone()
            .then(
                choice((
                    just(',').to(BinaryGroupKind::Commutator),
                    just(':').to(BinaryGroupKind::Conjugate),
                ))
                .spanned(),
            )
            .then(node_list.clone())
            .delimited_by(just('['), just(']'))
            .map(|((lhs, kind), rhs)| RepeatableNode::BinaryGroup {
                kind,
                contents: [lhs, rhs],
            })
            .labelled("commutator notation group");

        let group = group_kind()
            .spanned()
            .then(node_list.delimited_by(just('('), just(')')).spanned())
            .labelled("parenthetical group");

        let rotation = just('@')
            .to_span()
            .then(family(0))
            .then(constraint_set().spanned().or_not())
            .map(|((at_sign, family), constraints)| Rotation {
                at_sign,
                family,
                constraints,
            })
            .map(RepeatableNode::Rotation)
            .contextual()
            .configure(|_, ctx: &Features| ctx.generalized_rotations)
            .labelled("rotation");

        let move_ = layer_prefix()
            .spanned()
            .then(family(1))
            .then(constraint_set().spanned().or_not())
            .map(|((layers, family), constraints)| Move {
                layers,
                family,
                constraints,
            })
            .map(RepeatableNode::Move)
            .labelled("move");

        let repeatable_node = choice((
            rotation,
            group.map(|(kind, nodes)| RepeatableNode::Group {
                kind,
                contents: nodes,
            }),
            commutator_or_conjugate,
            move_,
        ))
        .spanned()
        .then(multiplier().spanned())
        .map(|(inner, multiplier)| Node::Repeatable { inner, multiplier });

        choice((
            just('.').to(Node::Pause),
            megaminx_scramble_move().map(Node::MegaminxScrambleMove),
            // Try Square-1 notation before groups so that recovery in group
            // contents cannot reinterpret valid Square-1 moves.
            sq1_move().map(Node::Sq1Move),
            repeatable_node,
        ))
        .spanned()
    })
}

fn megaminx_scramble_move<'src>() -> impl NotationParser<'src, MegaminxScrambleMove> {
    choice((
        just("R++").to(MegaminxScrambleMove::Rpp),
        just("R--").to(MegaminxScrambleMove::Rmm),
        just("D++").to(MegaminxScrambleMove::Dpp),
        just("D--").to(MegaminxScrambleMove::Dmm),
    ))
    .labelled("Megaminx scramble move")
    .contextual()
    .configure(|_, ctx: &Features| ctx.megaminx)
}

fn sq1_move<'src>() -> impl NotationParser<'src, Sq1Move> {
    choice((
        just('/').to(Sq1Move::Slash),
        sint()
            .padded()
            .then_ignore(just(','))
            .then(sint().padded())
            .delimited_by(just('('), just(')'))
            .map(|(u, d)| Sq1Move::UD { u, d }),
    ))
    .labelled("Square-1 move")
    .contextual()
    .configure(|_, ctx: &Features| ctx.sq1)
}

fn constraint_set<'src>() -> impl NotationParser<'src, ConstraintSet> {
    constraint()
        .spanned()
        .separated_by(just(',').padded())
        .collect()
        .padded()
        .delimited_by(just('{'), just('}'))
        .map(Vec::into_boxed_slice)
        .map(|constraints| ConstraintSet { constraints })
        .contextual()
        .configure(|_, ctx: &Features| ctx.transform_constraints)
}

fn constraint<'src>() -> impl NotationParser<'src, Constraint> {
    choice((
        family(1)
            .then_ignore(just("->").padded())
            .then(family(1))
            .map(|(a, b)| Constraint::FromTo([a, b])),
        family(1)
            .then_ignore(just("<>").padded())
            .then(family(1))
            .map(|(a, b)| Constraint::Swap([a, b])),
        family(1).map(Constraint::Fix),
    ))
}

fn family<'src>(min_len: usize) -> impl NotationParser<'src, Span> {
    any()
        .filter(|&c| crate::charsets::is_family_char(c))
        .repeated()
        .at_least(min_len)
        .to_span()
}

fn group_kind<'src>() -> impl NotationParser<'src, GroupKind> {
    one_of(crate::charsets::GROUP_PREFIX_CHARS)
        .try_map(|c, span| match c {
            '!' => Ok(GroupKind::Macro),
            '&' => Ok(GroupKind::Simultaneous),
            '^' => Ok(GroupKind::Niss),
            _ => Err(Rich::custom(span, format!("unknown group prefix: {c}"))),
        })
        .or_not()
        .map(Option::unwrap_or_default)
}

fn layer_prefix<'src>() -> impl NotationParser<'src, LayerPrefix> {
    let signed_layer_range = choice((
        signed_layer_range().map(|(i, j)| LayerSetElement::Range([i, j])),
        unsigned_layer_range()
            .contextual()
            .configure(|_, ctx: &Features| ctx.layers.hsc1_layer_ranges)
            .map(|(i, j)| LayerSetElement::Range([i, j])),
        sint().map(LayerSetElement::Single),
    ))
    .spanned()
    .separated_by(just(',').padded())
    .collect()
    .padded()
    .delimited_by(just('{'), just('}'))
    .contextual()
    .configure(|_, ctx: &Features| ctx.layers.layer_sets);

    let tilde = just('~')
        .to_span()
        .contextual()
        .configure(|_, ctx: &Features| ctx.layers.inverted_layers);

    let layer_prefix_contents = choice((
        signed_layer_range.map(LayerPrefixContents::Set),
        unsigned_layer_range().map(|(i, j)| LayerPrefixContents::Range([i, j])),
        uint().map(LayerPrefixContents::Single),
    ));

    tilde
        .or_not()
        .then(layer_prefix_contents.spanned().or_not())
        .map(|(invert, contents)| LayerPrefix { invert, contents })
}

fn multiplier<'src>() -> impl NotationParser<'src, Multiplier> {
    uint().or_not().then(just('\'').ignored().or_not()).try_map(
        |(i, negate): (Option<i32>, Option<()>), span| match negate {
            Some(()) => match i.unwrap_or(1).checked_neg() {
                Some(i) => Ok(Multiplier(i)),
                None => Err(Rich::custom(span, "integer overflow")),
            },
            None => Ok(Multiplier(i.unwrap_or(1))),
        },
    )
}

/// Signed layer range, using `..` between the range endpoints.
fn signed_layer_range<'src, I: FromSignedInt>()
-> impl NotationParser<'src, (Spanned<I>, Spanned<I>)> {
    sint()
        .spanned()
        .then_ignore(just(".."))
        .then(sint().spanned())
}

/// Unsigned layer range, using `-` between the range endpoints.
fn unsigned_layer_range<'src, U: FromUnsignedInt>()
-> impl NotationParser<'src, (Spanned<U>, Spanned<U>)> {
    uint()
        .spanned()
        .then_ignore(just('-'))
        .then(uint().spanned())
}

/// Unsigned integer parser
fn uint<'src, U: FromUnsignedInt>() -> impl NotationParser<'src, U> {
    // allow leading zeros
    one_of('0'..='9')
        .repeated()
        .at_least(1)
        .to_slice()
        .try_map_with(|s: &str, e| {
            s.parse::<U>()
                .map_err(|err| Rich::custom(e.span(), err.to_string()))
        })
}

/// Signed integer parser
fn sint<'src, I: FromSignedInt>() -> impl NotationParser<'src, I> {
    // allow leading zeros
    just('-')
        .or_not()
        .ignore_then(one_of('0'..='9').repeated().at_least(1))
        .to_slice()
        .try_map_with(|s: &str, e| {
            s.parse::<I>()
                .map_err(|err| Rich::custom(e.span(), err.to_string()))
        })
}

trait FromUnsignedInt: FromStr<Err: ToString> {}
impl FromUnsignedInt for i32 {}
impl FromUnsignedInt for Layer {}
impl FromUnsignedInt for SignedLayer {}

trait FromSignedInt: FromStr<Err: ToString> {}
impl FromSignedInt for i32 {}
impl FromSignedInt for SignedLayer {}
