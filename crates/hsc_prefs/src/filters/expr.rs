use std::collections::HashSet;
use std::fmt;
use std::str::FromStr;

use hypuz_core::notation::Str;
use hypuz_core::prelude::*;
use itertools::Itertools;

use super::StyleMask;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FilterExpr {
    All,         // *
    None,        // !*
    AllStickers, // $

    Color(String),     // color name
    PieceType(String), // piece type name (without leading `'`)

    And(Vec<FilterExpr>),
    Or(Vec<FilterExpr>),
    Not(Box<FilterExpr>),

    Touched(Box<FilterExpr>), // [X]
    Covered(Box<FilterExpr>), // {X}
}
impl fmt::Display for FilterExpr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write_internal(f, None)
    }
}
impl FilterExpr {
    fn write_internal(
        &self,
        f: &mut fmt::Formatter<'_>,
        parent: Option<ParentExprType>,
    ) -> fmt::Result {
        let needs_parens = match (self.expr_type(), parent) {
            (Some(this), Some(parent)) => this < parent, // compare precedence
            _ => false,
        };

        if needs_parens {
            write!(f, "(")?;
        }
        match self {
            Self::All => write!(f, "*")?,
            Self::None => write!(f, "!*")?,
            Self::AllStickers => write!(f, "$")?,

            Self::Color(c) => write!(f, "{c}")?,
            Self::PieceType(t) => write!(f, "'{t}")?,

            Self::And(exprs) if exprs.is_empty() => write!(f, "*")?,
            Self::Or(exprs) if exprs.is_empty() => write!(f, "!*")?,
            Self::And(exprs) => {
                let mut is_first = true;
                for e in exprs {
                    if !std::mem::take(&mut is_first) {
                        write!(f, " & ")?;
                    }
                    e.write_internal(f, Some(ParentExprType::And))?;
                }
            }
            Self::Or(exprs) => {
                let mut is_first = true;
                for e in exprs {
                    if !std::mem::take(&mut is_first) {
                        write!(f, " | ")?;
                    }
                    e.write_internal(f, Some(ParentExprType::Or))?;
                }
            }
            Self::Not(expr) => {
                write!(f, "!")?;
                expr.write_internal(f, Some(ParentExprType::Not))?;
            }
            Self::Touched(expr) => {
                write!(f, "[")?;
                expr.write_internal(f, None)?;
                write!(f, "]")?;
            }
            Self::Covered(expr) => {
                write!(f, "{{")?;
                expr.write_internal(f, None)?;
                write!(f, "}}")?;
            }
        }
        if needs_parens {
            write!(f, ")")?;
        }

        Ok(())
    }
    fn expr_type(&self) -> Option<ParentExprType> {
        match self {
            Self::And(_) => Some(ParentExprType::And),
            Self::Or(_) => Some(ParentExprType::Or),
            Self::Not(_) => Some(ParentExprType::Not),
            _ => None,
        }
    }

    /// Apply basic simplifications:
    ///
    /// - Flatten nested `&`/`|`
    /// - Cancel nested `!`
    /// - De Morgan's laws
    /// - If `full`: simplify `a & *`, `a & !*`, `a | *`, or `a | !*`
    ///
    /// The non-`full` mode is present in order to maintain lossless conversion
    /// roundtrip from checkboxes to filter expressions and back.
    pub fn simplify(self, full: bool) -> Self {
        match self {
            Self::And(exprs) => {
                Self::simplify_intersection(exprs.into_iter().map(|e| e.simplify(full)), full)
            }
            Self::Or(exprs) => {
                Self::simplify_union(exprs.into_iter().map(|e| e.simplify(full)), full)
            }
            Self::Not(inner) => inner.simplify(full).simplify_complement(full),
            Self::Touched(inner) => match inner.simplify(full) {
                Self::None => Self::None,
                other => Self::Touched(Box::new(other)),
            },
            Self::Covered(inner) => match inner.simplify(full) {
                Self::All | Self::AllStickers => Self::All,
                other => Self::Covered(Box::new(other)),
            },

            other => other, // Can't simplify anything else
        }
    }
    /// Simplifies an intersection of already-simplified expressions.
    fn simplify_intersection(exprs: impl IntoIterator<Item = Self>, full: bool) -> Self {
        let mut operands = vec![];
        for e in exprs {
            match e {
                Self::None if full => return Self::None,
                Self::All if full => (),

                // does not contain `None` or `All`
                Self::And(args) => operands.extend(args),

                other => operands.push(other),
            }
        }
        if operands.is_empty() {
            Self::All
        } else {
            take_exactly_one(operands).unwrap_or_else(Self::And)
        }
    }
    /// Simplifies a union of already-simplified expressions.
    fn simplify_union(exprs: impl IntoIterator<Item = Self>, full: bool) -> Self {
        let mut operands = vec![];
        for e in exprs {
            match e {
                Self::None if full => (),
                Self::All if full => return Self::All,

                // does not contain `None` or `All`
                Self::Or(args) => operands.extend(args),

                other => operands.push(other),
            }
        }
        if operands.is_empty() {
            Self::None
        } else {
            take_exactly_one(operands).unwrap_or_else(Self::Or)
        }
    }
    /// Takes the complement of an already-simplified expression.
    fn simplify_complement(self, full: bool) -> Self {
        match self {
            Self::None => Self::All,
            Self::All => Self::None,

            // De Morgan's laws
            Self::And(exprs) => {
                Self::simplify_union(exprs.into_iter().map(|e| e.simplify_complement(full)), full)
            }
            Self::Or(exprs) => Self::simplify_intersection(
                exprs.into_iter().map(|e| e.simplify_complement(full)),
                full,
            ),
            Self::Not(e) => *e,

            other => Self::Not(Box::new(other)),
        }
    }

    /// Evaluates the filter to a set of surfaces.
    pub fn eval(&self, puz: &Puzzle) -> StyleMask {
        let piece_count = puz.pieces.len();
        let sticker_count = puz.stickers.len();

        match self {
            Self::None => StyleMask::new_empty(puz),
            Self::All => StyleMask::new_full(puz),

            Self::AllStickers => StyleMask {
                stickers: StickerMask::new_full(sticker_count),
                piece_internals: PieceMask::new_empty(piece_count),
            },
            Self::Color(color_name) => {
                // If the color doesn't exist, return an empty mask.
                match puz.colors.names.lookup(color_name) {
                    Some(color) => {
                        let sticker_iter = puz
                            .stickers
                            .iter_filter(|_, sticker_info| sticker_info.color == color);
                        StyleMask {
                            stickers: StickerMask::from_iter(sticker_count, sticker_iter),
                            piece_internals: PieceMask::new_empty(piece_count),
                        }
                    }
                    None => StyleMask::new_empty(puz),
                }
            }
            Self::PieceType(piece_type_name) => {
                // If the piece type doesn't exist, return an empty mask.
                match puz.piece_type_masks.get(piece_type_name) {
                    Some(piece_mask) => StyleMask::from_piece_mask(puz, piece_mask.clone()),
                    None => StyleMask::new_empty(puz),
                }
            }

            Self::And(exprs) => {
                let mut ret = StyleMask::new_full(puz);
                for e in exprs {
                    ret &= &e.eval(puz);
                }
                ret
            }
            Self::Or(exprs) => {
                let mut ret = StyleMask::new_empty(puz);
                for e in exprs {
                    ret |= &e.eval(puz);
                }
                ret
            }
            Self::Not(expr) => expr.eval(puz).complement(),

            Self::Touched(expr) => {
                let inner = expr.eval(puz);
                let piece_iter = inner
                    .stickers
                    .iter()
                    .map(|sticker| puz.stickers[sticker].piece);
                StyleMask::from_pieces(puz, piece_iter)
            }
            Self::Covered(expr) => {
                let inner_stickers = expr.eval(puz).stickers;
                let piece_iter = puz.pieces.iter_filter(|_, piece_info| {
                    piece_info
                        .stickers
                        .iter()
                        .all(|&sticker| inner_stickers.contains(sticker))
                });
                StyleMask::from_pieces(puz, piece_iter)
            }
        }
    }

    /// Migrates color names in a filter expression string without fully parsing
    /// it.
    pub fn migrate(
        filter_expr_string: &str,
        mut migrate_color_name: impl FnMut(&str) -> Option<Str>,
        mut migrate_piece_type_name: impl FnMut(&str) -> Option<Str>,
    ) -> String {
        let mut out = String::with_capacity(filter_expr_string.len());
        let mut i = 0;
        loop {
            let rest = &filter_expr_string[i..];
            let Some(c) = rest.chars().next() else { break };
            if c == '\'' {
                let end = rest[1..]
                    .find(|c: char| c.is_whitespace() || parser::OPERATORS.contains(c) || c == '\'')
                    .map_or(filter_expr_string.len(), |offset| i + 1 + offset);
                out.push('\'');
                let old_name = &filter_expr_string[i + 1..end];
                let new_name = migrate_piece_type_name(&old_name);
                out.push_str(new_name.as_deref().unwrap_or(old_name));
                i = end;
            } else if hypuz_core::notation::charsets::is_family_char(c) {
                let end = i + rest
                    .find(|c: char| !hypuz_core::notation::charsets::is_family_char(c))
                    .unwrap_or(rest.len());
                let old_name = &filter_expr_string[i..end];
                let new_name = migrate_color_name(old_name);
                out.push_str(new_name.as_deref().unwrap_or(old_name));
                i = end;
            } else {
                out.push(c);
                i += c.len_utf8();
            }
        }
        out
    }

    /// Returns an error if the filter is invalid for the given puzzle.
    pub fn validate(&self, puz: &Puzzle) -> Result<(), String> {
        let mut references = HashSet::new();
        self.accumulate_references(&mut references);
        references.retain(|s| match s.strip_prefix('\'') {
            Some(piece_type_name) => !puz.piece_type_masks.contains_key(piece_type_name),
            None => !puz.colors.names.contains_name(s),
        });

        if references.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "unknown references: {:?}",
                references.into_iter().sorted().collect_vec(),
            ))
        }
    }
    fn accumulate_references(&self, references: &mut HashSet<String>) {
        match self {
            Self::None | Self::All | Self::AllStickers => (),
            Self::Color(c) => {
                references.insert(c.clone());
            }
            Self::PieceType(t) => {
                references.insert(format!("'{t}"));
            }
            Self::And(exprs) | Self::Or(exprs) => {
                for e in exprs.iter() {
                    e.accumulate_references(references);
                }
            }
            Self::Not(e) | Self::Touched(e) | Self::Covered(e) => {
                e.accumulate_references(references);
            }
        }
    }
}

impl FromStr for FilterExpr {
    type Err = !;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(parser::parse(s))
    }
}

fn take_exactly_one<T>(mut v: Vec<T>) -> Result<T, Vec<T>> {
    if v.len() == 1 {
        v.pop().ok_or(v)
    } else {
        Err(v)
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum ParentExprType {
    Or = 0, // lowest precedence
    And = 1,
    Not = 2, // highest precedence
}

/// Infallible parser for the filter expression language. It is designed to
/// always produce something reasonable and never produce an error.
mod parser {
    use chumsky::prelude::*;

    use super::*;

    pub(super) const OPERATORS: &str = "!~&|*$[]{}()";

    fn is_ignored_char(c: char) -> bool {
        !c.is_whitespace()
            && !OPERATORS.contains(c)
            && c != '\''
            && !(c.is_alphanumeric() || c == '_')
    }

    pub(super) fn parse(s: &str) -> FilterExpr {
        parser().parse(s).into_output().unwrap_or(FilterExpr::None)
    }

    fn parser<'src>() -> impl Parser<'src, &'src str, FilterExpr, extra::Err<Rich<'src, char>>> {
        recursive(|expr| {
            let padding = any()
                .filter(|&c: &char| c.is_whitespace() || is_ignored_char(c))
                .ignored()
                .repeated();

            let atom = {
                let parens = just('(')
                    .padded_by(padding)
                    .ignore_then(expr.clone())
                    .then_ignore(just(')').padded_by(padding).or_not());

                let touched = just('[')
                    .padded_by(padding)
                    .ignore_then(expr.clone())
                    .then_ignore(just(']').padded_by(padding).or_not())
                    .map(|e| FilterExpr::Touched(Box::new(e)));

                let covered = just('{')
                    .padded_by(padding)
                    .ignore_then(expr.clone())
                    .then_ignore(just('}').padded_by(padding).or_not())
                    .map(|e| FilterExpr::Covered(Box::new(e)));

                let color = any()
                    .filter(|&c: &char| c.is_alphanumeric() || c == '_')
                    .repeated()
                    .at_least(1)
                    .to_slice()
                    .map(|name: &str| FilterExpr::Color(name.to_owned()))
                    .padded_by(padding);

                let piece_type = just('\'')
                    .ignore_then(
                        any()
                            .filter(|&c: &char| {
                                !c.is_whitespace() && !OPERATORS.contains(c) && c != '\''
                            })
                            .repeated()
                            .at_least(1)
                            .to_slice(),
                    )
                    .map(|name: &str| FilterExpr::PieceType(name.to_owned()))
                    .padded_by(padding);

                choice((
                    parens,
                    touched,
                    covered,
                    just('*').to(FilterExpr::All).padded_by(padding),
                    just('$').to(FilterExpr::AllStickers).padded_by(padding),
                    piece_type,
                    color,
                ))
            };

            let unary = choice((just('!'), just('~')))
                .padded_by(padding)
                .ignored()
                .repeated()
                .collect::<Vec<_>>()
                .then(atom)
                .map(|(negations, mut atom)| {
                    for _ in negations {
                        atom = FilterExpr::Not(Box::new(atom));
                    }
                    atom
                });

            let intersection = unary
                .clone()
                .then(
                    just('&')
                        .padded_by(padding)
                        .ignore_then(unary.or_not())
                        .repeated()
                        .collect::<Vec<_>>(),
                )
                .map(|(first, rest)| {
                    let mut factors = vec![first];
                    factors.extend(rest.into_iter().flatten());
                    fold_and(factors)
                });

            intersection
                .clone()
                .then(
                    just('|')
                        .padded_by(padding)
                        .ignore_then(intersection.or_not())
                        .repeated()
                        .collect::<Vec<_>>(),
                )
                .map(|(first, rest)| {
                    let mut terms = vec![first];
                    terms.extend(rest.into_iter().flatten());
                    fold_or(terms)
                })
        })
        .then_ignore(any().repeated())
        .or_not()
        .map(|expr| expr.unwrap_or(FilterExpr::All))
    }

    fn fold_and(mut factors: Vec<FilterExpr>) -> FilterExpr {
        match factors.len() {
            0 => FilterExpr::All,
            1 => factors.pop().expect("checked length"),
            _ => FilterExpr::And(factors),
        }
    }
    fn fold_or(mut terms: Vec<FilterExpr>) -> FilterExpr {
        match terms.len() {
            0 => FilterExpr::None,
            1 => terms.pop().expect("checked length"),
            _ => FilterExpr::Or(terms),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filters::*;

    fn parse(s: &str) -> FilterExpr {
        s.parse::<FilterExpr>().unwrap_or_else(|e: !| e) // TODO: .into_ok()
    }

    #[test]
    fn test_filter_expressions() {
        let colors = PerColor::from_iter(["A", "B", "C", "D", "E", "F"]);
        let piece_types = PerPieceType::from_iter(["p0", "p1", "p2", "p3", "p4", "p5"]);
        let mut hierarchy = PieceTypeHierarchy::new(6);
        for (id, &name) in &piece_types {
            hierarchy.set_piece_type_id(name, id).unwrap();
        }
        let s = |cb: &FilterCheckboxes| cb.to_string(&(&colors, &hierarchy));

        let mut init = FilterCheckboxes::default();
        init.colors.resize(colors.len()).unwrap();
        init.piece_types.resize(piece_types.len()).unwrap();

        let mut checkboxes;

        checkboxes = init.clone();
        assert_eq!("*", s(&checkboxes));
        checkboxes.colors[Color(0)] = Some(true);
        assert_eq!("[A]", s(&checkboxes));
        checkboxes.colors[Color(1)] = Some(true);
        assert_eq!("[A] & [B]", s(&checkboxes));
        checkboxes.colors[Color(2)] = Some(true);
        assert_eq!("[A] & [B] & [C]", s(&checkboxes));
        checkboxes.colors[Color(3)] = Some(true);
        assert_eq!("[A] & [B] & [C] & [D]", s(&checkboxes));
        checkboxes.colors[Color(4)] = Some(true);
        assert_eq!("[A] & [B] & [C] & [D] & [E]", s(&checkboxes));
        checkboxes.colors[Color(5)] = Some(true);
        assert_eq!("[A] & [B] & [C] & [D] & [E] & [F]", s(&checkboxes));

        checkboxes.colors[Color(0)] = Some(false);
        assert_eq!("[B] & [C] & [D] & [E] & [F] & ![A]", s(&checkboxes));
        checkboxes.colors[Color(1)] = Some(false);
        assert_eq!("[C] & [D] & [E] & [F] & ![A | B]", s(&checkboxes));
        checkboxes.colors[Color(2)] = Some(false);
        assert_eq!("[D] & [E] & [F] & {D | E | F}", s(&checkboxes));
        checkboxes.colors[Color(3)] = Some(false);
        assert_eq!("[E] & [F] & {E | F}", s(&checkboxes));
        checkboxes.colors[Color(4)] = None;
        assert_eq!("[F] & {E | F}", s(&checkboxes));
        checkboxes.colors[Color(5)] = None;
        assert_eq!("{E | F}", s(&checkboxes));
        checkboxes.colors[Color(5)] = Some(false);
        assert_eq!("{E}", s(&checkboxes));

        checkboxes.piece_types[PieceType(0)] = Some(false);
        assert_eq!("{E} & * & !'p0", s(&checkboxes));
        checkboxes.piece_types[PieceType(1)] = Some(false);
        assert_eq!("{E} & * & !'p0 & !'p1", s(&checkboxes));
        checkboxes.piece_types[PieceType(2)] = Some(false);
        assert_eq!("{E} & ('p3 | 'p4 | 'p5)", s(&checkboxes));
        checkboxes.piece_types[PieceType(3)] = Some(false);
        assert_eq!("{E} & ('p4 | 'p5)", s(&checkboxes));
        checkboxes.piece_types[PieceType(4)] = Some(false);
        assert_eq!("{E} & 'p5", s(&checkboxes));
        checkboxes.piece_types[PieceType(5)] = Some(false);
        assert_eq!("{E} & !*", s(&checkboxes));
    }

    #[test]
    fn test_filter_expression_checkbox_examples() {
        let colors = PerColor::from_iter(["R", "L", "U", "D", "F", "B"]);
        let hierarchy = PieceTypeHierarchy::new(0);
        let s = |cb: &FilterCheckboxes| cb.to_string(&(&colors, &hierarchy));

        let mut init = FilterCheckboxes::default();
        init.colors.resize(colors.len()).unwrap();

        let mut checkboxes = init.clone();
        checkboxes.colors[Color(0)] = Some(true); // R
        checkboxes.colors[Color(1)] = Some(true); // L
        checkboxes.colors[Color(2)] = Some(false); // U
        checkboxes.colors[Color(3)] = Some(false); // D
        assert_eq!("[R] & [L] & ![U | D]", s(&checkboxes));

        checkboxes = init.clone();
        checkboxes.colors[Color(0)] = Some(true);
        checkboxes.colors[Color(1)] = Some(true);
        assert_eq!("[R] & [L]", s(&checkboxes));

        checkboxes = init.clone();
        checkboxes.colors[Color(2)] = Some(false);
        checkboxes.colors[Color(3)] = Some(false);
        assert_eq!("![U | D]", s(&checkboxes));

        checkboxes = init.clone();
        assert_eq!("*", s(&checkboxes));

        checkboxes = init.clone();
        checkboxes.colors.fill(Some(false));
        assert_eq!("{!$}", s(&checkboxes));
    }

    #[test]
    fn test_formula_expr_parser() {
        let s1 = "  A & (B | !'c & [D|E]) & ~~H";
        let s2 = "A & (B | (!'c & [D | E])) & !!H";

        let expr1 = parse(s1);
        let expr2 = parse(s2);
        println!("Testing {s1:?} = {s2:?}");
        assert_eq!(expr1, expr2);
        println!("Testing {s2:?} identity");
        assert_eq!("A & (B | !'c & [D | E]) & !!H", expr2.to_string());
        println!("Testing {s2:?} simplifies");
        assert_eq!(
            "A & (B | !'c & [D | E]) & H",
            expr2.simplify(true).to_string()
        );

        assert_eq!("A | B & !'c", parse("(A | (B & (!'c)))").to_string());
        assert_eq!(parse("A | B & !'c"), parse("A | (B & !'c)"),);
        assert_ne!(parse("A & B"), parse("A | B"));
    }

    #[test]
    fn test_formula_expr_parser_recovery() {
        assert_eq!("*", parse("").to_string());
        assert_eq!("[A]", parse("[A").to_string());
        assert_eq!("{A | B}", parse("{A | B").to_string());
        assert_eq!("A & B", parse("(A & B").to_string());
        assert_eq!("A", parse("A &").to_string());
        assert_eq!("A", parse("A |").to_string());
        assert_eq!("[A]", parse("[A & ]").to_string());
        assert_eq!("[A]", parse("[A | ]").to_string());
        assert_eq!("A", parse("A ) & B").to_string());
        assert_eq!("A", parse("@A").to_string());
    }

    #[test]
    fn test_filter_expr_simplify() {
        assert_eq!("A", parse("* & A").simplify(true).to_string());
        assert_eq!("!*", parse("!* | !*").simplify(true).to_string());
        assert_eq!("*", parse("{$}").simplify(true).to_string());
        assert_eq!("*", parse("{*}").simplify(true).to_string());
        assert_eq!("!*", parse("[!*]").simplify(true).to_string());
        assert_eq!("A", parse("!(!A)").simplify(true).to_string());
    }

    #[test]
    fn test_filter_checkboxes_roundtrip() {
        let colors = PerColor::from_iter(["A", "B", "C"]);
        let piece_types = PerPieceType::from_iter(["p0", "p1", "p2"]);
        let mut hierarchy = PieceTypeHierarchy::new(3);
        for (id, &name) in &piece_types {
            hierarchy.set_piece_type_id(name, id).unwrap();
        }
        let ctx = (&colors, &hierarchy);

        let color_states = [None, Some(true), Some(false)];
        let piece_type_states = [None, Some(false)];
        for (c0, c1, c2, p0, p1, p2) in itertools::iproduct!(
            color_states,
            color_states,
            color_states,
            piece_type_states,
            piece_type_states,
            piece_type_states
        ) {
            let checkboxes = FilterCheckboxes {
                colors: PerColor::from_iter([c0, c1, c2]),
                piece_types: PerPieceType::from_iter([p0, p1, p2]),
            };
            let text = checkboxes.to_string(&ctx);
            let parsed = parse(&text);
            let back = FilterCheckboxes::from_filter_expr(&parsed, &ctx)
                .unwrap_or_else(|| panic!("failed to convert {text:?}"));

            assert_eq!(back, checkboxes, "text: {text:?}");
            assert_eq!(back.to_string(&ctx), text);
        }
    }

    #[test]
    fn test_filter_checkboxes_categories_and_some_true() {
        let colors = PerColor::from_iter(["A", "B"]);
        let mut hierarchy = PieceTypeHierarchy::new(3);
        hierarchy.set_piece_type_id("cat/a", PieceType(0)).unwrap();
        hierarchy.set_piece_type_id("cat/b", PieceType(1)).unwrap();
        hierarchy.set_piece_type_id("other", PieceType(2)).unwrap();
        let ctx = (&colors, &hierarchy);
        let parse_ctx = |s: &str| FilterCheckboxes::from_filter_expr(&parse(s), &ctx);

        let mut checkboxes = FilterCheckboxes {
            colors: PerColor::from_iter([None, None]),
            piece_types: PerPieceType::from_iter([None, Some(false), None]),
        };
        let text = checkboxes.to_string(&ctx);
        let back = parse_ctx(&text).unwrap();
        assert_eq!(back, checkboxes);
        assert_eq!(back.to_string(&ctx), text);

        let back = parse_ctx("'cat").unwrap();
        assert_eq!(
            back.piece_types,
            PerPieceType::from_iter([None, None, Some(false)])
        );
        let back = parse_ctx("!'cat & 'other").unwrap();
        assert_eq!(
            back.piece_types,
            PerPieceType::from_iter([Some(false), Some(false), None])
        );
        let back = parse_ctx("'cat/a | 'other").unwrap();
        assert_eq!(
            back.piece_types,
            PerPieceType::from_iter([None, Some(false), None])
        );

        // `Some(true)` piece types are treated as included, and normalized.
        checkboxes.piece_types = PerPieceType::from_iter([Some(true), Some(true), None]);
        assert_eq!(checkboxes.to_string(&ctx), "*");
        checkboxes.normalize();
        assert_eq!(
            checkboxes.piece_types,
            PerPieceType::from_iter([None, None, None])
        );
    }

    #[test]
    fn test_from_filter_expr() {
        let colors = PerColor::from_iter(["A", "B", "C"]);
        let piece_types = PerPieceType::from_iter(["p0", "p1"]);
        let mut hierarchy = PieceTypeHierarchy::new(2);
        for (id, &name) in &piece_types {
            hierarchy.set_piece_type_id(name, id).unwrap();
        }
        let ctx = (&colors, &hierarchy);
        let convert = |s: &str| FilterCheckboxes::from_filter_expr(&parse(s), &ctx);

        let cb = convert("[A] & [B] & ![C]").unwrap();
        assert_eq!(
            cb.colors,
            PerColor::from_iter([Some(true), Some(true), Some(false)])
        );
        assert_eq!(cb.piece_types, PerPieceType::from_iter([None, None]));

        let cb = convert("{A | B}").unwrap();
        assert_eq!(cb.colors, PerColor::from_iter([None, None, Some(false)]));

        let cb = convert("{!$}").unwrap();
        assert_eq!(
            cb.colors,
            PerColor::from_iter([Some(false), Some(false), Some(false)])
        );

        let cb = convert("!'p0 & 'p1").unwrap();
        assert_eq!(cb.piece_types, PerPieceType::from_iter([Some(false), None]));

        // Empty selection preserves explicit color constraints.
        let cb = convert("[A] & !*").unwrap();
        assert_eq!(cb.colors, PerColor::from_iter([Some(true), None, None]));
        assert_eq!(
            cb.piece_types,
            PerPieceType::from_iter([Some(false), Some(false)])
        );
        let cb = convert("!*").unwrap();
        assert_eq!(cb.colors, PerColor::from_iter([None, None, None]));
        assert_eq!(
            cb.piece_types,
            PerPieceType::from_iter([Some(false), Some(false)])
        );

        // Color constraints survive alongside an empty piece-type mask, and
        // the text is lossless for that state too.
        let cb = FilterCheckboxes {
            colors: PerColor::from_iter([Some(true), Some(false), None]),
            piece_types: PerPieceType::from_iter([Some(false), Some(false)]),
        };
        let text = cb.to_string(&ctx);
        assert_eq!(text, "[A] & ![B] & !*");
        assert_eq!(
            FilterCheckboxes::from_filter_expr(&parse(&text), &ctx),
            Some(cb)
        );

        for bad in [
            "A",
            "$",
            "[A | B]",
            "[A] | 'p0",
            "!{A}",
            "[A] & ![A]",
            "[Z]",
            "'unknown",
            "[A & B]",
        ] {
            assert_eq!(convert(bad), None, "expected rejection for {bad:?}");
        }
    }
}
