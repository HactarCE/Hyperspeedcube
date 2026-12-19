use std::fmt;
use std::str::FromStr;

use hypuz_core::Rgb;

#[derive(Debug, Default, Clone, hyperkdl_derive::NodeContents)]
#[kdl(default, field_default = child)]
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

#[derive(
    Debug, Default, Copy, Clone, PartialEq, hyperkdl_derive::NodeContents, hyperkdl_derive::Doc,
)]
#[kdl(field_default = child)]
pub struct PieceStyle {
    #[kdl(optional)]
    pub interactable: Option<bool>,

    #[kdl(optional)]
    pub face_opacity: Option<f32>,
    #[kdl(optional)]
    pub face_color: Option<StyleColorMode>,

    #[kdl(optional)]
    pub outline_opacity: Option<f32>,
    #[kdl(optional)]
    pub outline_size: Option<f32>,
    #[kdl(optional)]
    pub outline_color: Option<StyleColorMode>,
    #[kdl(optional)]
    pub outline_lighting: Option<bool>,
}

#[derive(Debug, Default, Copy, Clone, PartialEq, Eq, Hash)]
pub enum StyleColorMode {
    #[default]
    FromSticker,
    FixedColor {
        color: Rgb,
    },
    Rainbow,
}
hyperkdl::impl_node_contents_schema_via_proxy!(
    StyleColorMode,
    hyperkdl::SingleArgument<hyperkdl::StringProxy>,
);
impl fmt::Display for StyleColorMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StyleColorMode::FromSticker => write!(f, "sticker"),
            StyleColorMode::FixedColor { color } => write!(f, "{color}"),
            StyleColorMode::Rainbow => write!(f, "rainbow"),
        }
    }
}
impl FromStr for StyleColorMode {
    type Err = StyleColorModeParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s.starts_with('#') {
            Ok(Self::FixedColor { color: s.parse()? })
        } else {
            match s {
                "sticker" => Ok(StyleColorMode::FromSticker),
                "rainbow" => Ok(StyleColorMode::Rainbow),
                _ => Err(StyleColorModeParseError::Unknown),
            }
        }
    }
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

#[derive(thiserror::Error, Debug)]
pub enum StyleColorModeParseError {
    #[error("unknown style color mode")]
    Unknown,
    #[error("error parsing color: {0}")]
    Rgb(#[from] hypuz_core::RgbParseError),
}
