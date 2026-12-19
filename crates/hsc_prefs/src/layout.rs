#[derive(
    Debug, Default, Clone, PartialEq, Eq, Hash, hyperkdl_derive::NodeContents, hyperkdl_derive::Doc,
)]
#[kdl(field_default = child)]
pub struct Layout {
    /// Dock state, serialized as a string because it uses types that are only
    /// defined in the `hyperspeedcube` crate.
    ///
    /// Also, it should be possible to make breaking changes to the dock state
    /// schema without breaking preferences.
    #[kdl(optional)]
    pub dock_state: Option<String>,

    /// Sidebar style.
    #[kdl(proxy = hyperkdl::SingleArgument<hyperkdl::StringProxy>)]
    pub sidebar_style: SidebarStyle,

    /// Sidebar utility, serializes as a string because it uses types that are
    /// only defined in the `hyperspeedcube` crate.
    #[kdl(optional)]
    pub sidebar_utility: Option<String>,
}

#[derive(strum::Display, strum::EnumString, Debug, Default, Copy, Clone, PartialEq, Eq, Hash)]
#[strum(serialize_all = "snake_case")]
pub enum SidebarStyle {
    Disabled,
    IconsOnly,
    #[default]
    IconsAndText,
}

impl SidebarStyle {
    pub fn is_shown(self) -> bool {
        self != SidebarStyle::Disabled
    }

    #[must_use]
    pub fn toggle_labels(self) -> Self {
        match self {
            SidebarStyle::Disabled => SidebarStyle::Disabled,
            SidebarStyle::IconsOnly => SidebarStyle::IconsAndText,
            SidebarStyle::IconsAndText => SidebarStyle::IconsOnly,
        }
    }
}
