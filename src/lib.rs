use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize, Clone)]
pub struct Station {
    pub name: String,
    pub url: String,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Group {
    pub group: String,
    pub stations: Vec<Station>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    pub bookmarks_path: String,
    pub auto_play: bool,
    pub language: String,
    pub notifications: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            bookmarks_path: "~/.config/rust-radio/bookmarks.json".into(),
            auto_play: false,
            language: "auto".into(),
            notifications: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct LastPlayed {
    pub name: String,
    pub url: String,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Lang {
    // Tray
    pub listening: String,
    pub stopped: String,
    pub no_station: String,
    pub resume: String,
    pub manage_app: String,
    pub reload: String,
    pub stop: String,
    pub quit: String,
    #[serde(default = "default_about")]
    pub about: String,
    // Editor & Settings
    pub editor_title: String,
    pub save: String,
    pub new_group: String,
    pub groups_header: String,
    pub group_name: String,
    pub add_station: String,
    pub select_group_hint: String,
    pub status_ready: String,
    pub status_saved: String,
    pub settings_header: String,
    pub language_label: String,
    pub autoplay_label: String,
    pub bookmarks_file_label: String,
    pub browse_btn: String,
    pub notifications_label: String,
}

fn default_about() -> String {
    "About".to_string()
}

impl Default for Lang {
    fn default() -> Self {
        Self {
            listening: "Listening to".into(),
            stopped: "RustRadio (Stopped)".into(),
            no_station: "No active station".into(),
            resume: "Resume".into(),
            manage_app: "Stations & Settings...".into(),
            reload: "Reload bookmarks".into(),
            stop: "Stop".into(),
            quit: "Quit".into(),
            editor_title: "RustRadio - Stations & Settings".into(),
            save: "Save all".into(),
            new_group: "New Group".into(),
            groups_header: "Groups".into(),
            group_name: "Group Name:".into(),
            add_station: "Add Station".into(),
            select_group_hint: "Select or create a group on the left.".into(),
            status_ready: "Ready.".into(),
            status_saved: "Saved! Click 'Reload bookmarks' in the tray.".into(),
            settings_header: "Settings".into(),
            language_label: "Language:".into(),
            autoplay_label: "Auto-play last station on startup".into(),
            bookmarks_file_label: "Bookmarks JSON:".into(),
            browse_btn: "Browse...".into(),
            notifications_label: "Desktop notifications on track change".into(),
            about: "About".into(),
        }
    }
}

impl Lang {
    pub fn italian() -> Self {
        Self {
            listening: "In ascolto".into(),
            stopped: "RustRadio (Fermo)".into(),
            no_station: "Nessuna radio attiva".into(),
            resume: "Riprendi".into(),
            manage_app: "Stazioni e Impostazioni...".into(),
            reload: "Ricarica segnalibri".into(),
            stop: "Stop".into(),
            quit: "Esci".into(),
            editor_title: "RustRadio - Stazioni e Impostazioni".into(),
            save: "Salva tutto".into(),
            new_group: "Nuovo Gruppo".into(),
            groups_header: "Gruppi".into(),
            group_name: "Nome Gruppo:".into(),
            add_station: "Aggiungi Stazione".into(),
            select_group_hint: "Seleziona o crea un gruppo a sinistra.".into(),
            status_ready: "Pronto.".into(),
            status_saved: "Salvato! Premi 'Ricarica segnalibri' nella tray.".into(),
            settings_header: "Impostazioni".into(),
            language_label: "Lingua:".into(),
            autoplay_label: "Avvia automaticamente l'ultima radio".into(),
            bookmarks_file_label: "File Segnalibri (JSON):".into(),
            browse_btn: "Sfoglia...".into(),
            notifications_label: "Notifiche desktop al cambio brano".into(),
            about: "Informazioni".into(),
        }
    }
}

pub struct AppPaths {
    pub config_dir: PathBuf,
    pub config_file: PathBuf,
    pub state_file: PathBuf,
    pub lang_dir: PathBuf,
    pub bookmarks_path: PathBuf,
}

pub fn expand_tilde(path_str: &str, home: &str) -> PathBuf {
    if let Some(stripped) = path_str.strip_prefix("~/") {
        Path::new(home).join(stripped)
    } else {
        PathBuf::from(path_str)
    }
}

pub fn save_config(config_file: &Path, cfg: &Config) -> Result<(), String> {
    let toml_str = toml::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    let header = "# RustRadio configuration\n\n";
    fs::write(config_file, format!("{header}{toml_str}")).map_err(|e| e.to_string())
}

pub fn available_languages(lang_dir: &Path) -> Vec<String> {
    let mut langs = vec!["auto".to_string()];
    if let Ok(entries) = fs::read_dir(lang_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) == Some("toml") {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    langs.push(stem.to_string());
                }
            }
        }
    }
    langs.sort();
    langs.dedup();
    langs
}

pub fn init_environment() -> (AppPaths, Config, Lang) {
    let home = std::env::var("HOME").expect("HOME environment variable not found");
    let config_dir = Path::new(&home).join(".config/rust-radio");
    let config_file = config_dir.join("config.toml");
    let state_file = config_dir.join("state.toml");
    let lang_dir = config_dir.join("lang");

    let _ = fs::create_dir_all(&lang_dir);

    let en_file = lang_dir.join("en.toml");
    if !en_file.exists() {
        if let Ok(s) = toml::to_string_pretty(&Lang::default()) {
            let _ = fs::write(&en_file, s);
        }
    }
    let it_file = lang_dir.join("it.toml");
    if !it_file.exists() {
        if let Ok(s) = toml::to_string_pretty(&Lang::italian()) {
            let _ = fs::write(&it_file, s);
        }
    }

    let cfg = fs::read_to_string(&config_file)
        .ok()
        .and_then(|c| toml::from_str::<Config>(&c).ok())
        .unwrap_or_else(|| {
            let default_cfg = Config::default();
            let _ = save_config(&config_file, &default_cfg);
            default_cfg
        });

    let bookmarks_path = expand_tilde(&cfg.bookmarks_path, &home);

    if !bookmarks_path.exists() {
        if let Some(parent) = bookmarks_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let old_bookmarks = Path::new(&home).join(".config/radiotray-ng/bookmarks.json");
        if old_bookmarks.exists() {
            let _ = fs::copy(&old_bookmarks, &bookmarks_path);
        } else {
            let sample = r#"[{"group": "Italia", "stations": [{"name": "Rai Radio 1", "url": "http://rai.it"}]}]"#;
            let _ = fs::write(&bookmarks_path, sample);
        }
    }

    let code = if cfg.language == "auto" {
        std::env::var("LANG")
            .unwrap_or_else(|_| "en".into())
            .split(['_', '.'])
            .next()
            .unwrap_or("en")
            .to_lowercase()
    } else {
        cfg.language.to_lowercase()
    };

    let lang = fs::read_to_string(lang_dir.join(format!("{code}.toml")))
        .ok()
        .and_then(|s| toml::from_str::<Lang>(&s).ok())
        .unwrap_or_default();

    let paths = AppPaths {
        config_dir,
        config_file,
        state_file,
        lang_dir,
        bookmarks_path,
    };

    (paths, cfg, lang)
}

