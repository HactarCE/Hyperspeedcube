use hypuz_core::prelude::*;

use super::{FilterCheckboxes, FilterCheckboxesCtx, FilterExpr, PresetRef, StyleMask};

#[derive(Debug, Default, Clone)]
pub struct FilterRule {
    pub enabled: bool,
    pub style: Option<PresetRef>,
    /// Filter expression representing the set of affected surfaces.
    ///
    /// If this is modified, you **must** call
    /// [`Self::update_checkboxes_from_expr()`].
    pub expr: String,
    /// Cached checkbox representation of `expr`.
    cached_checkboxes: CachedFilterCheckboxes,
    /// Whether to show checkboxes if possible (defaults to `true`).
    pub show_checkboxes: bool,
}
impl PartialEq for FilterRule {
    fn eq(&self, other: &Self) -> bool {
        self.enabled == other.enabled && self.style == other.style && self.expr == other.expr
    }
}
impl Eq for FilterRule {}
impl FilterRule {
    /// Constructs a new empty enabled rule.
    pub fn new() -> Self {
        Self {
            enabled: true,
            style: None,
            expr: FilterExpr::All.to_string(),
            cached_checkboxes: CachedFilterCheckboxes::Uncomputed,
            show_checkboxes: true,
        }
    }

    pub fn eval(&self, puz: &Puzzle) -> StyleMask {
        self.expr
            .parse::<FilterExpr>()
            .unwrap_or_else(|e: !| e) // TODO: .into_ok()
            .eval(puz)
    }

    /// Marks the checkboxes as needing to be recomputed from the filter
    /// expression.
    pub fn update_checkboxes_from_expr(&mut self) {
        self.cached_checkboxes = CachedFilterCheckboxes::Uncomputed;
    }
    /// Updates the filter expression to match the checkboxes.
    pub fn update_expr_from_checkboxes(&mut self, ctx: &impl FilterCheckboxesCtx) {
        if let CachedFilterCheckboxes::Cached(checkboxes) = &self.cached_checkboxes {
            self.expr = checkboxes.to_string(ctx);
        }
    }

    /// Recomputes the cached checkboxes if they have not been computed yet.
    fn ensure_checkboxes_computed(&mut self, ctx: &impl FilterCheckboxesCtx) {
        if matches!(self.cached_checkboxes, CachedFilterCheckboxes::Uncomputed) {
            let expr = self.expr.parse().unwrap_or_else(|e: !| e); // TODO: .into_ok()
            self.cached_checkboxes = match FilterCheckboxes::from_filter_expr(&expr, ctx) {
                Some(checkboxes) => CachedFilterCheckboxes::Cached(checkboxes),
                None => CachedFilterCheckboxes::InvalidAsCheckboxes,
            };
        }
    }

    /// Returns the filter expression as checkboxes, if the expression can be
    /// represented as checkboxes.
    ///
    /// If this is modified, you **must** call
    /// [`Self::update_expr_from_checkboxes()`].
    pub fn as_checkboxes(
        &mut self,
        ctx: &impl FilterCheckboxesCtx,
    ) -> Option<&mut FilterCheckboxes> {
        self.ensure_checkboxes_computed(ctx);
        match &mut self.cached_checkboxes {
            CachedFilterCheckboxes::Cached(checkboxes) => Some(checkboxes),
            CachedFilterCheckboxes::Uncomputed | CachedFilterCheckboxes::InvalidAsCheckboxes => {
                None
            }
        }
    }

    pub(super) fn to_schema(&self) -> KdlFilterRule {
        KdlFilterRule {
            enabled: self.enabled,
            style: self.style.as_ref().map(|preset_ref| preset_ref.raw_name()),
            expr: self.expr.clone(),
            show_checkboxes: self.show_checkboxes,
        }
    }
    pub(super) fn from_schema(value: KdlFilterRule) -> Self {
        Self {
            enabled: value.enabled,
            style: value.style.as_deref().map(PresetRef::new_unlinked),
            expr: value.expr,
            cached_checkboxes: CachedFilterCheckboxes::Uncomputed,
            show_checkboxes: value.show_checkboxes,
        }
    }
}

/// Cached checkbox representation of a filter rule's expression text.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
enum CachedFilterCheckboxes {
    /// Checkboxes have not been computed from the expression text yet.
    #[default]
    Uncomputed,
    /// The expression text is equivalent to these checkboxes.
    Cached(FilterCheckboxes),
    /// The expression text cannot be represented as checkboxes.
    InvalidAsCheckboxes,
}

/// Struct used to serialize/deserialize [`FilterRule`].
#[derive(Debug, Default, hyperkdl_derive::Node)]
#[kdl(name = "rule", field_default = property)]
pub(crate) struct KdlFilterRule {
    pub enabled: bool,
    #[kdl(optional)]
    pub style: Option<String>,
    pub expr: String,
    pub show_checkboxes: bool,
}
