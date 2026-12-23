use std::collections::{BTreeMap, btree_map};
use std::hash::Hash;

use hyperkdl::{DocSchemaProxy, NodeContentsSchemaProxy};
use hypuz_core::notation::Str;
use hypuz_core::{ColorSystem, PaletteColor, PerColor, Rgb};
use indexmap::IndexMap;
use itertools::Itertools;

use super::PresetsList;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ColorScheme(pub IndexMap<Str, PaletteColor>);
impl hyperkdl::NodeContentsSchema for ColorScheme {
    fn from_kdl_node_contents(node: &kdl::KdlNode, ctx: hyperkdl::DeserCtx<'_>) -> Option<Self> {
        let m = hyperkdl::ChildrenMap::<IndexMap<Str, PaletteColor>>::proxy_from_kdl_node_contents(
            node, ctx,
        )?;
        Some(Self(m))
    }

    fn to_kdl_node_with_name(&self, node_name: &str) -> kdl::KdlNode {
        hyperkdl::ChildrenMap::<IndexMap<_, _>>::proxy_to_kdl_node_with_name(&self.0, node_name)
    }
}
impl hyperkdl::DocSchema for ColorScheme {
    fn from_kdl_doc(doc: &kdl::KdlDocument, ctx: hyperkdl::DeserCtx<'_>) -> Option<Self> {
        let m = hyperkdl::ChildrenMap::<IndexMap<Str, PaletteColor>>::proxy_from_kdl_doc(doc, ctx)?;
        Some(Self(m))
    }

    fn to_kdl_doc(&self) -> kdl::KdlDocument {
        hyperkdl::ChildrenMap::<IndexMap<_, _>>::proxy_to_kdl_doc(&self.0)
    }
}
impl ColorScheme {
    pub fn migrate(
        &mut self,
        new_color_names: Option<&PerColor<Str>>,
        mut migrate_color_name: impl FnMut(&str) -> Option<Str>,
    ) {
        self.0 = std::mem::take(&mut self.0)
            .into_iter()
            .map(|(k, v)| (migrate_color_name(&k).unwrap_or(k), v))
            .collect();
        if let Some(new_color_names) = new_color_names {
            crate::enforce_map_keys(&mut self.0, &**new_color_names);
        }
    }
}

#[derive(Debug, Default)]
pub struct ColorSchemePreferences(pub(super) BTreeMap<String, ColorSystemPreferences>);
impl hyperkdl::NodeContentsSchema for ColorSchemePreferences {
    fn from_kdl_node_contents(node: &kdl::KdlNode, ctx: hyperkdl::DeserCtx<'_>) -> Option<Self> {
        hyperkdl::ChildrenMap::<BTreeMap<_, _>>::proxy_from_kdl_node_contents(node, ctx).map(Self)
    }

    fn to_kdl_node_with_name(&self, node_name: &str) -> kdl::KdlNode {
        let mut node = kdl::KdlNode::new(node_name);

        let mut children = kdl::KdlDocument::new();
        for (k, v) in &self.0 {
            if !v.is_default() {
                children.nodes_mut().push(v.to_kdl_node_with_name(k));
            }
        }
        node.set_children(children);

        node
    }
}
impl ColorSchemePreferences {
    pub fn get(&self, color_system: &ColorSystem) -> Option<&ColorSystemPreferences> {
        self.0.get(&color_system.id.to_string())
    }
    pub fn get_mut(&mut self, color_system: &ColorSystem) -> &mut ColorSystemPreferences {
        match self.0.entry(color_system.id.to_string()) {
            btree_map::Entry::Vacant(e) => {
                e.insert(ColorSystemPreferences::from_color_system(color_system))
            }
            btree_map::Entry::Occupied(mut e) => {
                e.get_mut().update_builtin_schemes(color_system);
                e.into_mut()
            }
        }
    }

    pub fn all_color_system_ids(&self) -> impl Iterator<Item = &String> {
        self.0.keys()
    }
}

/// Gradient from the global color palette.
#[derive(
    Debug,
    Default,
    Copy,
    Clone,
    PartialEq,
    Eq,
    Hash,
    strum::Display,
    strum::EnumString,
    strum::EnumIter,
)]
pub enum PaletteGradient {
    #[strum(serialize = "Light Rainbow")]
    LightRainbow,
    #[default]
    Rainbow,
    #[strum(serialize = "Dark Rainbow")]
    DarkRainbow,
    #[strum(serialize = "Darker Rainbow")]
    DarkerRainbow,
    Turbo,
    Spectral,
    Cool,
    Warm,
    Plasma,
    Viridis,
    Cividis,
}
impl PaletteGradient {
    /// Returns whether the gradient is cyclic (ends at the same place it
    /// starts).
    fn is_cyclic(self) -> bool {
        use PaletteGradient::*;
        match self {
            LightRainbow | Rainbow | DarkRainbow | DarkerRainbow => true,
            _ => false,
        }
    }
    /// Samples the gradient at `index` in the range `0..=total`.
    pub fn eval_rational(self, index: usize, mut total: usize) -> Rgb {
        if total == 0 {
            total = 1;
        }

        let limit = match self.is_cyclic() {
            true => total,      // Exclude endpoints on cyclic gradient
            false => total - 1, // Include endpoints on non-cyclic gradient
        };

        self.eval_continuous(index.clamp(0, limit) as f64 / total as f64)
    }
    /// Samples the gradient at a point from 0.0 to 1.0.
    pub fn eval_continuous(self, t: f64) -> Rgb {
        fn eval(g: colorous::Gradient, t: f64) -> Rgb {
            let rgb = g.eval_continuous(t).as_array();
            Rgb { rgb }
        }

        match self {
            Self::Rainbow => eval(colorous::SINEBOW, t),
            Self::Turbo => eval(colorous::TURBO, t),
            Self::Spectral => eval(colorous::SPECTRAL, t),
            Self::Cool => eval(colorous::COOL, t),
            Self::Warm => eval(colorous::WARM, t),
            Self::Plasma => eval(colorous::PLASMA, t),
            Self::Viridis => eval(colorous::VIRIDIS, t),
            Self::Cividis => eval(colorous::CIVIDIS, t),

            Self::LightRainbow => {
                let rainbow = Self::Rainbow.eval_continuous(t);
                Rgb::mix(Rgb::WHITE, rainbow, 0.9)
            }
            Self::DarkRainbow => {
                let rainbow = Self::Rainbow.eval_continuous(t);
                Rgb::mix(Rgb::BLACK, rainbow, 0.4)
            }
            Self::DarkerRainbow => {
                let rainbow = Self::Rainbow.eval_continuous(t);
                Rgb::mix(Rgb::BLACK, rainbow, 0.2)
            }
        }
    }
    /// Returns a [`PaletteColor`] for the gradient
    pub fn color_at(self, index: usize, total: usize) -> PaletteColor {
        PaletteColor::Gradient {
            gradient_name: self.to_string(),
            index,
            total,
        }
    }
    pub fn color_at_end(self) -> PaletteColor {
        PaletteColor::Gradient {
            gradient_name: self.to_string(),
            index: usize::MAX,
            total: usize::MAX,
        }
    }
}

#[derive(Debug, Default, hyperkdl_derive::NodeContents, hyperkdl_derive::Doc)]
#[kdl(default, field_default = child)]
pub struct GlobalColorPalette {
    pub custom_colors: PresetsList<Rgb>,
    #[kdl(
        proxy = hyperkdl::ChildrenMap<_>,
        postprocess = crate::postprocess_enforce_builtin_map_keys("color_palette.builtin_colors"),
    )]
    pub builtin_colors: IndexMap<String, Rgb>,
    #[kdl(
        proxy = hyperkdl::ChildrenMap<_, hyperkdl::ArgList>,
        postprocess = crate::postprocess_enforce_builtin_map_keys_with_proxy::<_, hyperkdl::ArgList>("color_palette.builtin_color_sets"),
    )]
    pub builtin_color_sets: IndexMap<String, Vec<Rgb>>,
}
impl GlobalColorPalette {
    pub fn has(&self, color: &PaletteColor) -> bool {
        match color {
            // Skip sampling the gradient
            PaletteColor::Gradient { gradient_name, .. } => {
                gradient_name.parse::<PaletteGradient>().is_ok()
            }

            // No way to make the other cases faster
            _ => self.get(color).is_some(),
        }
    }

    pub fn get_set(&self, set_name: &str) -> Option<&Vec<Rgb>> {
        self.builtin_color_sets.get(set_name)
    }

    pub fn get(&self, color: &PaletteColor) -> Option<Rgb> {
        match color {
            PaletteColor::Unknown => None,
            PaletteColor::HexCode { rgb } => Some(*rgb),
            PaletteColor::Single { name } => None
                .or_else(|| self.builtin_colors.get(name))
                .or_else(|| Some(&self.custom_colors.get(name)?.value))
                .copied(),
            PaletteColor::Set { set_name, index } => self
                .get_set(set_name)
                .and_then(|set| set.get(*index))
                .copied(),
            PaletteColor::Gradient {
                gradient_name,
                index,
                total,
            } => {
                let gradient = gradient_name.parse::<PaletteGradient>().ok()?;
                Some(gradient.eval_rational(*index, *total))
            }
        }
    }

    /// Modifies a color scheme if necessary to ensure that it is valid for its
    /// color system and the current global palette. Returns whether the color
    /// scheme was modified.
    #[must_use]
    pub fn ensure_color_scheme_is_valid_for_color_system(
        &self,
        scheme: &mut ColorScheme,
        color_system: &ColorSystem,
    ) -> bool {
        // Intentionally use non-short-circuiting `|` for the side effects.
        crate::enforce_map_keys(&mut scheme.0, &**color_system.names.list())
            | hypuz_core::ensure_color_scheme_is_valid(scheme.0.values_mut(), |c| self.has(c))
    }

    #[expect(clippy::type_complexity)]
    pub fn groups_of_sets(
        &self,
        get_group_name: impl Fn(usize) -> String,
    ) -> Vec<(String, Vec<(&String, &[Rgb])>)> {
        self.builtin_color_sets
            .iter()
            .sorted_by_key(|(_, colors)| colors.len())
            .chunk_by(|(_, colors)| colors.len())
            .into_iter()
            .map(|(value, sets)| {
                (
                    get_group_name(value),
                    sets.map(|(name, rgbs)| (name, rgbs.as_slice())).collect(),
                )
            })
            .collect()
    }

    pub fn reload(&mut self, new_values: Self) {
        self.custom_colors
            .reload_user_presets(new_values.custom_colors);
        self.builtin_colors = new_values.builtin_colors;
        self.builtin_color_sets = new_values.builtin_color_sets;
        self.postprocess();
    }

    fn postprocess(&mut self) {
        crate::enforce_builtin_map_keys::<_, hyperkdl::TrivialProxy>(
            &mut self.builtin_colors,
            "color_palette.builtin_colors",
        );
        crate::enforce_builtin_map_keys::<_, hyperkdl::ArgList>(
            &mut self.builtin_color_sets,
            "color_palette.builtin_color_sets",
        );
    }
}

#[derive(Debug, Default, hyperkdl_derive::NodeContents)]
#[kdl(default, field_default = child)]
pub struct ColorSystemPreferences {
    pub schemes: PresetsList<ColorScheme>,
}
impl ColorSystemPreferences {
    /// Creates factory-default preferences for a color system.
    pub fn from_color_system(color_system: &ColorSystem) -> Self {
        let mut ret = Self::default();
        ret.update_builtin_schemes(color_system);
        ret.schemes
            .set_last_loaded(color_system.default_scheme.clone());
        ret
    }
    /// Updates the built-in schemes for the color system.
    ///
    /// Deletes any user color schemes with the same name.
    pub fn update_builtin_schemes(&mut self, color_system: &ColorSystem) {
        self.schemes.set_builtin_presets(
            color_system
                .schemes
                .keys()
                .map(|name| preset_from_color_scheme(color_system, name))
                .collect(),
            color_system.default_scheme.clone(),
        );
    }

    /// Returns whether the color system preferences contains the defaults and
    /// so does not need to be saved.
    fn is_default(&self) -> bool {
        self.schemes.is_default()
    }

    /// Migrates catalog IDs and color names.
    pub fn migrate(
        &mut self,
        new_color_names: Option<&PerColor<Str>>,
        mut migrate_color_name: impl FnMut(&str) -> Option<Str>,
    ) {
        for scheme in self.schemes.iter_all_values_mut() {
            scheme.migrate(new_color_names, &mut migrate_color_name);
        }
    }
}

fn preset_from_color_scheme(color_system: &ColorSystem, name: &str) -> (String, ColorScheme) {
    let value = ColorScheme(
        color_system
            .get_scheme_or_default(name)
            .iter()
            .filter_map(|(id, color)| {
                Some((color_system.names.get(id).ok()?.clone(), color.clone()))
            })
            .collect(),
    );
    (name.to_string(), value)
}
