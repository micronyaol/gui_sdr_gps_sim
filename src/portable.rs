//! Portable settings selection and transfer.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};

const APP_ID: &str = "Gui SDR GPS Sim";

fn exe_dir() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|error| format!("Find executable: {error}"))?;
    exe.parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| format!("Executable has no parent directory: {}", exe.display()))
}

pub(crate) fn enabled() -> Result<bool, String> {
    enabled_in(&exe_dir()?)
}

fn enabled_in(exe_dir: &Path) -> Result<bool, String> {
    let marker = exe_dir.join("nonportable");
    match std::fs::metadata(&marker) {
        Ok(metadata) if metadata.is_file() => Ok(false),
        Ok(_) => Err(format!(
            "Portable marker is not a file: {}",
            marker.display()
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(format!(
            "Read portable marker '{}': {error}",
            marker.display()
        )),
    }
}

/// Prepare the settings path before eframe loads application state.
///
/// Existing per-user settings are copied only if no portable settings file
/// already exists. An explicit non-portable selection remains in effect.
///
/// # Errors
/// Returns an error if the selected mode or settings migration cannot be read or written.
pub fn prepare_persistence_path() -> Result<Option<PathBuf>, String> {
    let dir = exe_dir()?;
    if !enabled_in(&dir)? {
        return Ok(None);
    }

    let target = dir.join("app.ron");
    if !target
        .try_exists()
        .map_err(|error| format!("Check settings '{}': {error}", target.display()))?
        && let Some(source) = eframe::storage_dir(APP_ID).map(|path| path.join("app.ron"))
    {
        match std::fs::read(&source) {
            Ok(contents) => {
                let mut temp = tempfile::NamedTempFile::new_in(&dir).map_err(|error| {
                    format!("Create temporary settings in '{}': {error}", dir.display())
                })?;
                temp.write_all(&contents)
                    .and_then(|()| temp.as_file().sync_all())
                    .map_err(|error| format!("Copy settings to '{}': {error}", target.display()))?;
                match temp.persist_noclobber(&target) {
                    Ok(_) => {}
                    Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(error) => {
                        return Err(format!(
                            "Copy settings to '{}': {}",
                            target.display(),
                            error.error
                        ));
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("Read settings '{}': {error}", source.display())),
        }
    }
    log::info!("Portable mode: persisting settings to {}", target.display());
    Ok(Some(target))
}

fn settings_path(portable: bool) -> Result<PathBuf, String> {
    if portable {
        Ok(exe_dir()?.join("app.ron"))
    } else {
        eframe::storage_dir(APP_ID)
            .map(|dir| dir.join("app.ron"))
            .ok_or_else(|| "Cannot locate the per-user settings directory".to_owned())
    }
}

pub(crate) fn save_settings(app: &crate::app::MyApp, portable: bool) -> Result<(), String> {
    let path = settings_path(portable)?;
    write_settings(&path, app)
}

fn write_settings(path: &Path, app: &crate::app::MyApp) -> Result<(), String> {
    let mut values: HashMap<String, String> = match std::fs::read_to_string(path) {
        Ok(contents) => ron::from_str(&contents)
            .map_err(|error| format!("Read settings '{}': {error}", path.display()))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => HashMap::new(),
        Err(error) => return Err(format!("Read settings '{}': {error}", path.display())),
    };
    let app_settings =
        ron::to_string(app).map_err(|error| format!("Serialize application settings: {error}"))?;
    values.insert(eframe::APP_KEY.to_owned(), app_settings);
    let encoded =
        ron::to_string(&values).map_err(|error| format!("Serialize settings: {error}"))?;
    let parent = path
        .parent()
        .ok_or_else(|| format!("Settings path has no parent: {}", path.display()))?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("Create settings directory '{}': {error}", parent.display()))?;
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|error| {
        format!(
            "Create temporary settings in '{}': {error}",
            parent.display()
        )
    })?;
    temp.write_all(encoded.as_bytes())
        .and_then(|()| temp.as_file().sync_all())
        .map_err(|error| format!("Write settings '{}': {error}", path.display()))?;
    temp.persist(path)
        .map_err(|error| format!("Replace settings '{}': {}", path.display(), error.error))?;
    Ok(())
}

pub(crate) fn switch(app: &crate::app::MyApp, portable: bool) -> Result<(), String> {
    let marker = exe_dir()?.join("nonportable");
    save_settings(app, portable)?;
    if portable {
        std::fs::remove_file(&marker).map_err(|error| {
            format!("Remove non-portable marker '{}': {error}", marker.display())
        })?;
    } else {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&marker)
            .map_err(|error| {
                format!("Create non-portable marker '{}': {error}", marker.display())
            })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{enabled_in, write_settings};
    use std::collections::HashMap;

    #[test]
    fn portable_is_default_and_nonportable_marker_disables_it()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        assert!(enabled_in(dir.path()).map_err(std::io::Error::other)?);
        std::fs::write(dir.path().join("nonportable"), "")?;
        assert!(!enabled_in(dir.path()).map_err(std::io::Error::other)?);
        Ok(())
    }

    #[test]
    fn settings_transfer_preserves_application_state() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("app.ron");
        std::fs::write(
            &path,
            r#"{"app":"(sim_static_lat:\"51.50\")","window":"(maximized:true)"}"#,
        )?;
        let values: HashMap<String, String> = ron::from_str(&std::fs::read_to_string(&path)?)?;
        let previous: crate::app::MyApp =
            ron::from_str(values.get(eframe::APP_KEY).ok_or("missing app state")?)?;
        assert_eq!(previous.sim_static_lat, "51.50");

        let app = crate::app::MyApp {
            sim_static_lat: "52.37".to_owned(),
            ..previous
        };
        write_settings(&path, &app).map_err(std::io::Error::other)?;
        let values: HashMap<String, String> = ron::from_str(&std::fs::read_to_string(path)?)?;
        let restored: crate::app::MyApp =
            ron::from_str(values.get(eframe::APP_KEY).ok_or("missing app state")?)?;
        assert_eq!(restored.sim_static_lat, "52.37");
        assert_eq!(
            values.get("window").map(String::as_str),
            Some("(maximized:true)")
        );
        Ok(())
    }
}
