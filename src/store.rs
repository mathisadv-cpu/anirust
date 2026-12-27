//! Liste personnelle et réglages, enregistrés en JSON dans %APPDATA%\AniRust.
use crate::model::Media;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    Watching,
    Completed,
    Paused,
    Dropped,
    Planning,
}

impl Status {
    pub const ALL: [Status; 5] = [Status::Watching, Status::Planning, Status::Completed, Status::Paused, Status::Dropped];
    pub fn label(self) -> &'static str {
        match self {
            Status::Watching => "En cours",
            Status::Completed => "Terminé",
            Status::Paused => "En pause",
            Status::Dropped => "Abandonné",
            Status::Planning => "À voir",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    pub media: Media,
    pub status: Status,
    /// Sur 10 ; 0 = pas encore noté.
    #[serde(default)]
    pub score: f32,
    #[serde(default)]
    pub progress: u32,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub started: String,
    #[serde(default)]
    pub finished: String,
    #[serde(default)]
    pub updated: i64,
}

impl Entry {
    pub fn new(media: Media, status: Status) -> Entry {
        let mut e = Entry {
            media,
            status: Status::Planning,
            score: 0.0,
            progress: 0,
            favorite: false,
            notes: String::new(),
            started: String::new(),
            finished: String::new(),
            updated: 0,
        };
        e.set_status(status);
        e
    }

    fn touch(&mut self) {
        self.updated = chrono::Utc::now().timestamp();
    }

    pub fn set_status(&mut self, status: Status) {
        self.status = status;
        let today = today();
        if matches!(status, Status::Watching | Status::Completed) && self.started.is_empty() {
            self.started = today.clone();
        }
        if status == Status::Completed {
            if let Some(n) = self.media.episodes {
                self.progress = n;
            }
            if self.finished.is_empty() {
                self.finished = today;
            }
        } else {
            self.finished.clear();
        }
        self.touch();
    }

    /// Change la progression et fait suivre le statut (commencé, terminé).
    pub fn set_progress(&mut self, n: u32) {
        let n = self.media.episodes.map_or(n, |max| n.min(max));
        let forward = n > self.progress;
        self.progress = n;
        if self.media.episodes == Some(n) && n > 0 {
            self.set_status(Status::Completed);
        } else if (forward && self.status != Status::Watching) || self.status == Status::Completed {
            self.set_status(Status::Watching);
        }
        self.touch();
    }

    /// Épisodes déjà diffusés mais pas encore vus.
    pub fn behind(&self, now: i64) -> u32 {
        self.media.aired(now).unwrap_or(0).saturating_sub(self.progress)
    }
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub english_titles: bool,
    pub auto_update: bool,
    pub notifications: bool,
    pub hide_spoilers: bool,
    /// Dernier épisode signalé pour chaque animé.
    pub notified: BTreeMap<i64, u32>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { english_titles: false, auto_update: true, notifications: true, hide_spoilers: true, notified: BTreeMap::new() }
    }
}

pub struct Store {
    dir: PathBuf,
    pub entries: BTreeMap<i64, Entry>,
    pub settings: Settings,
    pub dirty: bool,
}

/// Dossiers (données, cache). ANIRUST_DATA les remplace pour les essais.
pub fn dirs() -> (PathBuf, PathBuf) {
    if let Some(d) = std::env::var_os("ANIRUST_DATA") {
        let d = PathBuf::from(d);
        return (d.clone(), d.join("cache"));
    }
    let base = |k: &str| std::env::var_os(k).map_or_else(std::env::temp_dir, PathBuf::from).join("AniRust");
    (base("APPDATA"), base("LOCALAPPDATA").join("cache"))
}

/// Écrit dans un fichier voisin puis le renomme : une coupure ne tronque jamais la liste.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p)?;
    }
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut f = fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    fs::rename(&tmp, path)
}

fn load<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let bytes = fs::read(path).ok()?;
    match serde_json::from_slice(&bytes) {
        Ok(v) => Some(v),
        Err(_) => {
            // On garde le fichier illisible au lieu de l'écraser au prochain enregistrement.
            let _ = fs::rename(path, path.with_extension(format!("illisible-{}.json", chrono::Utc::now().timestamp())));
            None
        }
    }
}

impl Store {
    pub fn open(dir: PathBuf) -> Store {
        let entries: Vec<Entry> = load(&dir.join("liste.json")).or_else(|| load(&dir.join("liste.sauvegarde.json"))).unwrap_or_default();
        Store {
            entries: entries.into_iter().map(|e| (e.media.id, e)).collect(),
            settings: load(&dir.join("reglages.json")).unwrap_or_default(),
            dir,
            dirty: false,
        }
    }

    pub fn json(&self) -> Vec<u8> {
        serde_json::to_vec_pretty(&self.entries.values().collect::<Vec<_>>()).unwrap_or_default()
    }

    pub fn save(&mut self) -> std::io::Result<()> {
        write_atomic(&self.dir.join("liste.json"), &self.json())?;
        write_atomic(&self.dir.join("reglages.json"), &serde_json::to_vec_pretty(&self.settings).unwrap_or_default())?;
        self.dirty = false;
        Ok(())
    }

    /// Copie de la liste avant une opération qui la modifie en masse.
    pub fn backup(&self) -> std::io::Result<()> {
        write_atomic(&self.dir.join("liste.sauvegarde.json"), &self.json())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(eps: Option<u32>) -> Entry {
        Entry::new(Media { id: 1, episodes: eps, ..Default::default() }, Status::Planning)
    }

    #[test]
    fn progress_drives_status() {
        let mut e = entry(Some(3));
        e.set_progress(1);
        assert_eq!(e.status, Status::Watching);
        assert!(!e.started.is_empty());
        e.set_progress(9);
        assert_eq!((e.progress, e.status), (3, Status::Completed));
        assert!(!e.finished.is_empty());
        e.set_progress(2);
        assert_eq!(e.status, Status::Watching);
        assert!(e.finished.is_empty());
    }

    #[test]
    fn unknown_length_never_completes() {
        let mut e = entry(None);
        e.set_progress(500);
        assert_eq!((e.progress, e.status), (500, Status::Watching));
    }

    #[test]
    fn save_reload_and_corruption() {
        let dir = std::env::temp_dir().join(format!("anirust-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut st = Store::open(dir.clone());
        let e = entry(Some(12));
        st.entries.insert(1, e.clone());
        st.backup().unwrap();
        st.save().unwrap();
        assert_eq!(Store::open(dir.clone()).entries[&1], e);
        fs::write(dir.join("liste.json"), b"{casse").unwrap();
        assert_eq!(Store::open(dir.clone()).entries[&1], e);
        assert!(fs::read_dir(&dir).unwrap().any(|f| f.unwrap().file_name().to_string_lossy().contains("illisible")));
        fs::remove_dir_all(dir).unwrap();
    }
}
