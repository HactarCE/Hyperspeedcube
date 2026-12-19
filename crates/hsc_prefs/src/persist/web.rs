use eyre::eyre;
use serde::Serialize;

const PREFS_KEY: &str = "hyperspeedcube_preferences";

#[derive(thiserror::Error, Debug, Copy, Clone, PartialEq, Eq)]
pub enum PrefsError {
    #[error("unable to access browser local storage")]
    CannotAccessLocalStorage,
    #[error("no saved preferences")]
    NoSavedPreferences,
}

pub fn user_config_source() -> Result<String, PrefsError> {
    local_storage()?
        .get_item(PREFS_KEY)
        .ok()
        .flatten()
        .ok_or(PrefsError::NoSavedPreferences)
}

pub fn save(prefs_string: &str) -> Result<()> {
    local_storage()?
        .set_item(PREFS_KEY, prefs_string)
        .map_err(|e| eyre!(format!("{e:?}")))
}

pub fn backup_prefs_file() {
    log::warn!("Cannot backup preferences on web")
}

fn local_storage() -> Result<web_sys::Storage, PrefsError> {
    web_sys::window()
        .unwrap()
        .local_storage()
        .unwrap()
        .ok_or(PrefsError::CannotAccessLocalStorage)
}
