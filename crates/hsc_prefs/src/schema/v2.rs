use std::collections::BTreeMap;

use hypuz_core::PaletteColor;
use hypuz_core::notation::Str;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

pub use crate::{
    AnimationPreferences, FilterPieceSet, ImageGeneratorPreferences, InfoPreferences,
    InteractionPreferences, Layout, PieceStyle, StylePreferences, ViewPreferences,
};

/// Preferences file version. This **MUST** be incremented whenever breaking
/// changes are made to the preferences file format.
pub const PREFS_FILE_VERSION: i128 = 2;

#[derive(Serialize, Deserialize, Debug, Default, Clone)]
#[serde(default)]
pub struct Preferences {
    pub online_mode: bool,
    pub check_for_updates: bool,

    pub eula: bool,

    pub layout: PresetsList<Layout>,

    pub info: InfoPreferences,

    pub image_generator: ImageGeneratorPreferences,

    pub animation: PresetsList<AnimationPreferences>,
    pub interaction: InteractionPreferences,
    pub styles: StylePreferences,
    #[serde(alias = "custom_styles")] // v2.0.0-zeta.3 or earlier
    pub filter_styles: PresetsList<PieceStyle>,

    pub view_2d: PresetsList<ViewPreferences>,
    pub view_3d: PresetsList<ViewPreferences>,
    pub view_4d: PresetsList<ViewPreferences>,

    pub color_palette: GlobalColorPalette,
    /// Color scheme preferences for each color system.
    pub color_schemes: BTreeMap<String, ColorSystemPreferences>,

    /// Filter preferences for each puzzle.
    pub filters: BTreeMap<String, PuzzleFilterPreferences>,

    pub show_experimental_puzzles: bool,
}

#[derive(Serialize, Deserialize, Debug, Default, Clone)]
#[serde(default)]
pub struct PresetsList<T: Default> {
    #[serde(skip_serializing_if = "str::is_empty")]
    pub last_loaded: String,
    /// List of user presets.
    pub presets: IndexMap<String, T>,
}

#[derive(Serialize, Deserialize, Debug, Default, Clone)]
#[serde(default)]
pub struct GlobalColorPalette {
    pub custom_colors: IndexMap<String, hypuz_core::Rgb>,
    pub builtin_colors: IndexMap<String, hypuz_core::Rgb>,
    pub builtin_color_sets: IndexMap<String, Vec<hypuz_core::Rgb>>,
}

pub type ColorSystemPreferences = PresetsList<ColorScheme>;

pub type ColorScheme = IndexMap<Str, PaletteColor>;

#[derive(Serialize, Deserialize, Debug, Default, Clone)]
#[serde(default)]
pub struct PuzzleFilterPreferences {
    pub presets: IndexMap<String, FilterPreset>,
    pub sequences: IndexMap<String, IndexMap<String, FilterSeqPreset>>,
}

#[derive(Serialize, Deserialize, Debug, Default, Clone)]
#[serde(default)]
pub struct FilterPreset {
    pub rules: Vec<FilterRule>,
    pub fallback_style: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Default, Clone, PartialEq, Eq)]
#[serde(default)]
pub struct FilterRule {
    pub enabled: bool,
    pub style: Option<String>,
    pub set: FilterPieceSet,
}

#[derive(Serialize, Deserialize, Debug, Default, Clone)]
#[serde(default)]
pub struct FilterSeqPreset {
    pub include_previous: bool,
    pub skip: bool,
    #[serde(flatten)]
    pub inner: FilterPreset,
}
