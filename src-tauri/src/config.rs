use std::{fs, path::Path, sync::Mutex};

use serde::{Deserialize, Serialize};

use crate::{
    error::{AppError, Kind, Result},
    forge::ForgeKind,
};

/// Serialises read-modify-write cycles on the config file.
#[derive(Default)]
pub struct ConfigLock(pub Mutex<()>);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub folders: Vec<String>,
    pub accounts: Vec<Account>,
    pub language: Option<String>,
    /// Asks GitHub once a day whether a newer version is out.
    pub check_updates: bool,
    /// Where the notes about projects are; see `notes`.
    pub notes_folder: Option<String>,
    /// For those who use Budak only for Git.
    pub show_projects: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            folders: Vec::new(),
            accounts: Vec::new(),
            language: None,
            check_updates: true,
            notes_folder: None,
            show_projects: true,
        }
    }
}

/// Never contains the token; see `secrets`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub kind: ForgeKind,
    pub base_url: String,
    pub login: String,
}

pub fn load(path: &Path) -> Result<Config> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|e| AppError::new(Kind::Invalid, format!("{}: {e}", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(e.into()),
    }
}

pub fn save(path: &Path, config: &Config) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_vec_pretty(config).map_err(|e| AppError::new(Kind::Other, e.to_string()))?;
    // Write then rename, so a crash cannot leave a half-written file.
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/config.json");
        assert!(load(&path).unwrap().folders.is_empty());
        let config = Config {
            folders: vec!["/code".into()],
            ..Config::default()
        };
        save(&path, &config).unwrap();
        save(&path, &config).unwrap();
        assert_eq!(load(&path).unwrap().folders, ["/code"]);
    }

    #[test]
    fn opens_files_of_older_versions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(
            &path,
            r#"{"folders":["/code"],"accounts":[],"language":"tr","checkUpdates":false}"#,
        )
        .unwrap();
        let config = load(&path).unwrap();
        assert_eq!((config.folders.len(), config.check_updates), (1, false));
        assert_eq!((config.notes_folder, config.show_projects), (None, true));
    }
}
