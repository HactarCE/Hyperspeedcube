#[derive(Debug, Default, Clone, hyperkdl_derive::NodeContents)]
#[kdl(default, field_default = child)]
pub struct InfoPreferences {
    pub keybinds_reference: KeybindsReferencePreferences,

    pub modifier_toggles: bool,
}

#[derive(Debug, Default, Copy, Clone, hyperkdl_derive::NodeContents)]
#[kdl(default, field_default = child)]
pub struct KeybindsReferencePreferences {
    pub function: bool,
    pub navigation: bool,
    pub numpad: bool,

    pub opacity: f32,

    pub max_font_size: f32,
}
