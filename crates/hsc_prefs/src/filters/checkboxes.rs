use hypuz_core::prelude::*;
use itertools::Itertools;

use super::{FilterExpr, StyleMask};

/// Checkbox-based representation for a filter expression.
///
/// There is a 3-state checkbox for each color ("must have" vs. "must not have"
/// vs. "don't care") and a 2-state checkbox for each piece type (include vs.
/// exclude).
///
/// Not all filter expressions can be represented using checkboxes, but all
/// checkbox configurations can be losslessly converted to/from text-based
/// filter expressions.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct FilterCheckboxes {
    pub colors: PerColor<Option<bool>>,
    pub piece_types: PerPieceType<Option<bool>>,
}

impl FilterCheckboxes {
    pub fn eval(&self, puz: &Puzzle) -> StyleMask {
        let mut pieces = PieceMask::new_full(puz.pieces.len());

        // Filter by piece type. `None` and `Some(true)` are both treated as
        // included; only `Some(false)` excludes a piece type.
        for (piece_type, &state) in self.piece_types.iter().take(puz.piece_types.len()) {
            if state == Some(false) {
                for piece in puz.pieces.iter_keys() {
                    if pieces.contains(piece) && puz.pieces[piece].piece_type == piece_type {
                        pieces.remove(piece);
                    }
                }
            }
        }

        // Filter by color.
        for (color, &state) in self.colors.iter().take(puz.colors.len()) {
            if let Some(wants_color) = state {
                for piece in puz.pieces.iter_keys() {
                    if pieces.contains(piece) && puz.piece_has_color(piece, color) != wants_color {
                        pieces.remove(piece);
                    }
                }
            }
        }

        StyleMask::from_piece_mask(puz, pieces)
    }

    /// Normalizes non-canonical state. Piece types are two-state in practice:
    /// `None` means included and `Some(false)` means excluded, so `Some(true)`
    /// is canonicalized to `None`.
    pub fn normalize(&mut self) {
        for state in self.piece_types.iter_values_mut() {
            if *state == Some(true) {
                *state = None;
            }
        }
    }

    fn included_piece_type_mask(&self) -> PieceTypeMask {
        PieceTypeMask::from_iter(
            self.piece_types.len(),
            self.piece_types.iter_filter(|_, &s| s != Some(false)),
        )
    }

    pub fn to_filter_expr(&self, ctx: &impl FilterCheckboxesCtx) -> FilterExpr {
        let colors_with_state = |state| self.colors.iter_filter(move |_, &s| s == state);

        let mut big_intersection = vec![];

        // Colors
        let has_true = colors_with_state(Some(true)).next().is_some();
        let has_false = colors_with_state(Some(false)).next().is_some();

        if has_true {
            let presence = FilterExpr::And(
                colors_with_state(Some(true))
                    .map(|c| FilterExpr::Touched(Box::new(ctx.color_expr(c))))
                    .collect(),
            );
            big_intersection.push(presence);
        }

        if has_false {
            let absence = if colors_with_state(Some(false)).count() == self.colors.len() {
                // All colors are excluded.
                FilterExpr::Covered(Box::new(FilterExpr::Not(Box::new(FilterExpr::AllStickers))))
            } else {
                let excluded =
                    FilterExpr::Not(Box::new(FilterExpr::Touched(Box::new(FilterExpr::Or(
                        colors_with_state(Some(false))
                            .map(|c| ctx.color_expr(c))
                            .collect(),
                    )))));
                let allowed = FilterExpr::Covered(Box::new(FilterExpr::Or(
                    self.colors
                        .iter_filter(|_, &s| s != Some(false))
                        .map(|c| ctx.color_expr(c))
                        .collect(),
                )));
                if excluded.to_string().len() <= allowed.to_string().len() {
                    excluded
                } else {
                    allowed
                }
            };
            big_intersection.push(absence);
        }

        // Piece types
        if self.piece_types.iter_values().any(|&s| s == Some(false)) {
            let piece_type_mask = self.included_piece_type_mask();
            let ret =
                optimized_piece_type_expr(ctx, ctx.piece_type_hierarchy(), "", &piece_type_mask);
            if let Some(expr) = ret.include {
                big_intersection.push(expr);
            } else {
                big_intersection.push(FilterExpr::None);
            }
        }

        FilterExpr::And(big_intersection).simplify(false)
    }

    /// Converts `expr` to an equivalent checkbox state, if it can be
    /// represented as one.
    ///
    /// This is a partial inverse of [`Self::to_filter_expr`]. It returns
    /// `None` for expressions that cannot be represented using checkbox state
    /// or that reference unknown colors or piece types.
    pub fn from_filter_expr(expr: &FilterExpr, ctx: &impl FilterCheckboxesCtx) -> Option<Self> {
        fn resolve_piece_type_mask(
            expr: &FilterExpr,
            hierarchy: &PieceTypeHierarchy,
            full_mask: &PieceTypeMask,
        ) -> Option<PieceTypeMask> {
            match expr {
                FilterExpr::All => Some(full_mask.clone()),
                FilterExpr::None => Some(PieceTypeMask::new_empty(full_mask.max_len())),
                FilterExpr::PieceType(path) => match &hierarchy.get(path)?.contents {
                    PieceTypeHierarchyNodeContents::Type(ty) => {
                        Some(PieceTypeMask::from_element(full_mask.max_len(), *ty))
                    }
                    PieceTypeHierarchyNodeContents::Category(cat) => Some(cat.types.clone()),
                },
                FilterExpr::And(exprs) => {
                    let mut ret = full_mask.clone();
                    for e in exprs {
                        ret &= &resolve_piece_type_mask(e, hierarchy, full_mask)?;
                    }
                    Some(ret)
                }
                FilterExpr::Or(exprs) => {
                    let mut ret = PieceTypeMask::new_empty(full_mask.max_len());
                    for e in exprs {
                        ret |= &resolve_piece_type_mask(e, hierarchy, full_mask)?;
                    }
                    Some(ret)
                }
                FilterExpr::Not(e) => {
                    Some(resolve_piece_type_mask(e, hierarchy, full_mask)?.complement())
                }
                _ => None,
            }
        }

        fn color_list(expr: &FilterExpr) -> Option<Vec<&str>> {
            match expr {
                FilterExpr::Color(name) => Some(vec![name.as_str()]),
                FilterExpr::Or(exprs) => {
                    let mut names = Vec::with_capacity(exprs.len());
                    for e in exprs {
                        match e {
                            FilterExpr::Color(name) => names.push(name.as_str()),
                            _ => return None,
                        }
                    }
                    Some(names)
                }
                _ => None,
            }
        }

        fn set_color(colors: &mut PerColor<Option<bool>>, id: Color, value: bool) -> Option<()> {
            match colors[id] {
                None => {
                    colors[id] = Some(value);
                    Some(())
                }
                Some(existing) if existing == value => Some(()),
                Some(_) => None,
            }
        }

        let expr = expr.clone().simplify(false);
        let color_count = ctx.color_count();
        let hierarchy = ctx.piece_type_hierarchy();
        let piece_type_count = hierarchy.types.max_len();
        let full_piece_type_mask = PieceTypeMask::new_full(piece_type_count);

        let mut colors = PerColor::from_iter(std::iter::repeat_n(None, color_count));
        let mut piece_type_mask = full_piece_type_mask.clone();

        let color_by_name = |name: &str| -> Option<Color> {
            Color::iter(color_count).find(|&id| ctx.color_name(id) == name)
        };

        let conjuncts: Vec<&FilterExpr> = match &expr {
            FilterExpr::And(exprs) => exprs.iter().collect(),
            other => vec![other],
        };

        for conjunct in conjuncts {
            if let Some(mask) = resolve_piece_type_mask(conjunct, hierarchy, &full_piece_type_mask)
            {
                piece_type_mask &= &mask;
                continue;
            }

            match conjunct {
                FilterExpr::Touched(inner) => {
                    let names = color_list(inner)?;
                    if names.len() != 1 {
                        return None;
                    }
                    let id = color_by_name(names[0])?;
                    set_color(&mut colors, id, true)?;
                }
                FilterExpr::Not(inner) => {
                    let FilterExpr::Touched(inner) = &**inner else {
                        return None;
                    };
                    for name in color_list(inner)? {
                        let id = color_by_name(name)?;
                        set_color(&mut colors, id, false)?;
                    }
                }
                FilterExpr::Covered(inner) => {
                    let all_colors_excluded = match &**inner {
                        FilterExpr::None => true,
                        FilterExpr::Not(inner) => matches!(&**inner, FilterExpr::AllStickers),
                        _ => false,
                    };
                    if all_colors_excluded {
                        for id in Color::iter(color_count) {
                            set_color(&mut colors, id, false)?;
                        }
                    } else {
                        let names = color_list(inner)?;
                        let mut listed = vec![false; color_count];
                        for name in names {
                            let id = color_by_name(name)?;
                            listed[id.to_index()] = true;
                        }
                        for id in Color::iter(color_count) {
                            if !listed[id.to_index()] {
                                set_color(&mut colors, id, false)?;
                            }
                        }
                    }
                }
                _ => return None,
            }
        }

        let piece_types = PerPieceType::from_iter(PieceType::iter(piece_type_count).map(|ty| {
            if piece_type_mask.contains(ty) {
                None
            } else {
                Some(false)
            }
        }));

        Some(Self {
            colors,
            piece_types,
        })
    }

    pub fn to_string(&self, ctx: &impl FilterCheckboxesCtx) -> String {
        self.to_filter_expr(ctx).to_string()
    }
}

/// Context needed to evaluate filter checkboxes to a style mask or convert
/// between checkboxes and text-based filter expressions.
pub trait FilterCheckboxesCtx {
    /// Returns the name of a color.
    fn color_name(&self, id: Color) -> &str;
    /// Returns the number of colors.
    fn color_count(&self) -> usize;
    /// Returns the piece type hierarchy.
    fn piece_type_hierarchy(&self) -> &PieceTypeHierarchy;

    /// Returns a [`FilterExpr`] representing all the stickers of a single
    /// color.
    fn color_expr(&self, id: Color) -> FilterExpr {
        FilterExpr::Color(self.color_name(id).to_string())
    }
    /// Returns a [`FilterExpr`] representing all the surfaces of all the pieces
    /// of a single piece type or subtree in the piece type hierarchy.
    fn piece_type_expr(&self, name: &str) -> FilterExpr {
        FilterExpr::PieceType(name.to_string())
    }
}

impl FilterCheckboxesCtx for Puzzle {
    fn color_name(&self, id: Color) -> &str {
        &self.colors.names[id]
    }
    fn color_count(&self) -> usize {
        self.colors.len()
    }
    fn piece_type_hierarchy(&self) -> &PieceTypeHierarchy {
        &self.piece_type_hierarchy
    }
}

impl FilterCheckboxesCtx for (&PerColor<&str>, &PieceTypeHierarchy) {
    fn color_name(&self, id: Color) -> &str {
        self.0.get(id).copied().unwrap_or_default()
    }
    fn color_count(&self) -> usize {
        self.0.len()
    }
    fn piece_type_hierarchy(&self) -> &PieceTypeHierarchy {
        self.1
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct FilterIncludeOrExclude {
    /// Expression representing the piece types within the subtree that are
    /// **excluded**.
    include: Option<FilterExpr>,
    /// Expression representing the piece types within the subtree that are
    /// **included**.
    exclude: Option<FilterExpr>,
}

fn optimized_piece_type_expr(
    ctx: &impl FilterCheckboxesCtx,
    subtree: &PieceTypeHierarchy,
    path_prefix: &str,
    mask: &PieceTypeMask,
) -> FilterIncludeOrExclude {
    let whole_category_expr = match path_prefix {
        "" => FilterExpr::All,
        _ => ctx.piece_type_expr(path_prefix),
    };

    let intersection = subtree.types.clone() & mask;
    if intersection.is_empty() {
        return FilterIncludeOrExclude {
            include: None,
            exclude: Some(whole_category_expr),
        };
    }
    if intersection == subtree.types {
        return FilterIncludeOrExclude {
            include: Some(whole_category_expr),
            exclude: None,
        };
    }

    let mut includes = vec![];
    let mut excludes = vec![];

    for (name, node) in &subtree.nodes {
        let path = match path_prefix {
            "" => name.clone(),
            _ => format!("{path_prefix}/{name}"),
        };

        match &node.contents {
            PieceTypeHierarchyNodeContents::Category(cat) => {
                let result = optimized_piece_type_expr(ctx, cat, &path, mask);
                includes.extend(result.include);
                excludes.extend(result.exclude);
            }
            PieceTypeHierarchyNodeContents::Type(ty) => {
                let expr = ctx.piece_type_expr(&path);
                if mask.contains(*ty) {
                    includes.push(expr);
                } else {
                    excludes.push(expr);
                }
            }
        }
    }

    let include_ret;
    let exclude_ret;
    if excludes.len() >= includes.len() {
        include_ret = FilterExpr::Or(includes);
        exclude_ret = FilterExpr::And(vec![
            whole_category_expr,
            FilterExpr::Not(Box::new(include_ret.clone())),
        ]);
    } else {
        let mut factors = excludes
            .into_iter()
            .map(|expr| FilterExpr::Not(Box::new(expr)))
            .collect_vec();
        exclude_ret = FilterExpr::And(factors.clone());
        factors.insert(0, whole_category_expr);
        include_ret = FilterExpr::And(factors);
    };

    FilterIncludeOrExclude {
        include: Some(include_ret),
        exclude: Some(exclude_ret),
    }
}
