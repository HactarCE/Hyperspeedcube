use eyre::Result;

pub fn load() -> Result<String> {
    Ok(std::fs::read_to_string(hsc_paths::prefs_file()?)?)
}

pub fn save(prefs_string: &str) -> Result<()> {
    let path = hsc_paths::prefs_file()?;
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    std::fs::write(path, prefs_string)?;
    Ok(())
}

pub fn backup_prefs_file() {
    if let Ok(path) = hsc_paths::prefs_file() {
        hsc_paths::move_to_backup_file(path);
    }
}
