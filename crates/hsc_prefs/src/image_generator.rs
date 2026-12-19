use std::path::PathBuf;

#[derive(Debug, Default, Clone, PartialEq, hyperkdl_derive::NodeContents)]
#[kdl(field_default = child)]
pub struct ImageGeneratorPreferences {
    #[kdl(optional)]
    pub dir: Option<PathBuf>,
    #[kdl(default)]
    pub filename: String,

    #[kdl(default)]
    pub width: u32,
    #[kdl(default)]
    pub height: u32,
}
