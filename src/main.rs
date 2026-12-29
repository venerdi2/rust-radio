mod audio;

use audio::{AudioPlayer, MPV_SOCK_PATH};
use ksni::{menu::*, Tray, TrayService};
use rust_radio::{init_environment, AppPaths, Group, Lang, LastPlayed};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    process::Command,
    sync::{Arc, Mutex},
    time::Duration,
};

struct RadioTray {
    paths: AppPaths,
    lang: Lang,
    groups: Vec<Group>,
    current_station: Option<String>,
    current_track: Arc<Mutex<Option<String>>>,
    notifications: Arc<Mutex<bool>>,
    last_played: Option<LastPlayed>,
    player: Arc<Mutex<Option<AudioPlayer>>>,
}

impl RadioTray {
    fn stop(&mut self) {
        if let Some(mut p) = self.player.lock().unwrap().take() {
            p.stop();
        }
        self.current_station = None;
        *self.current_track.lock().unwrap() = None;
    }

    fn play(&mut self, name: &str, url: &str) {
        self.stop();

        if let Some(p) = AudioPlayer::play(url, Arc::clone(&self.current_track)) {
            *self.player.lock().unwrap() = Some(p);
            self.current_station = Some(name.to_string());

            let lp = LastPlayed {
                name: name.to_string(),
                url: url.to_string(),
            };
            if let Ok(toml_str) = toml::to_string(&lp) {
                let _ = fs::write(&self.paths.state_file, toml_str);
            }
            self.last_played = Some(lp);
        }
    }

    fn reload(&mut self) {
        let (new_paths, new_cfg, new_lang) = init_environment();
        self.paths = new_paths;
        self.lang = new_lang;
        *self.notifications.lock().unwrap() = new_cfg.notifications;
        if let Ok(data) = fs::read_to_string(&self.paths.bookmarks_path) {
            if let Ok(new_groups) = serde_json::from_str::<Vec<Group>>(&data) {
                self.groups = new_groups;
            }
        }
    }
}

impl Tray for RadioTray {
    fn id(&self) -> String {
        "rust-radio".into()
    }

    fn icon_name(&self) -> String {
        if self.current_station.is_some() {
            "media-playback-start".into()
        } else {
            "rust-radio".into()
        }
    }

    fn title(&self) -> String {
        match &self.current_station {
            Some(name) => format!("{}: {name}", self.lang.listening),
            None => self.lang.stopped.clone(),
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut items: Vec<MenuItem<Self>> = Vec::new();

        let status_label = match &self.current_station {
            Some(name) => format!("▶ {name}"),
            None => format!("■ {}", self.lang.no_station),
        };
        items.push(
            StandardItem {
                label: status_label,
                enabled: false,
                ..Default::default()
            }
            .into(),
        );

        if let Some(track) = self.current_track.lock().unwrap().as_ref() {
            items.push(
                StandardItem {
                    label: format!("♪ {track}"),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
        }

        if let Some(lp) = &self.last_played {
            if self.current_station.as_deref() != Some(&lp.name) {
                let name = lp.name.clone();
                let url = lp.url.clone();
                items.push(
                    StandardItem {
                        label: format!("↻ {}: {name}", self.lang.resume),
                        activate: Box::new(move |tray: &mut Self| tray.play(&name, &url)),
                        ..Default::default()
                    }
                    .into(),
                );
            }
        }

        items.push(MenuItem::Separator);

        for g in &self.groups {
            let sub = g
                .stations
                .iter()
                .map(|s| {
                    let name = s.name.clone();
                    let url = s.url.clone();
                    StandardItem {
                        label: s.name.clone(),
                        activate: Box::new(move |tray: &mut Self| tray.play(&name, &url)),
                        ..Default::default()
                    }
                    .into()
                })
                .collect();

            items.push(
                SubMenu {
                    label: g.group.clone(),
                    submenu: sub,
                    ..Default::default()
                }
                .into(),
            );
        }

        items.push(MenuItem::Separator);

        items.push(
            StandardItem {
                label: self.lang.manage_app.clone(),
                activate: Box::new(|_| {
                    std::thread::spawn(|| {
                        if let Ok(mut child) = Command::new("rust-radio-editor").spawn() {
                            let _ = child.wait();
                        }
                    });
                }),
                ..Default::default()
            }
            .into(),
        );

        items.push(
            StandardItem {
                label: self.lang.reload.clone(),
                activate: Box::new(|tray: &mut Self| tray.reload()),
                ..Default::default()
            }
            .into(),
        );

        items.push(MenuItem::Separator);

        items.push(
            StandardItem {
                label: self.lang.stop.clone(),
                activate: Box::new(|tray: &mut Self| tray.stop()),
                ..Default::default()
            }
            .into(),
        );
        
        items.push(
            SubMenu {
                label: self.lang.about.clone(),
                submenu: vec![
                    StandardItem {
                        label: format!("RustRadio v{}", env!("CARGO_PKG_VERSION")),
                        enabled: false,
                        ..Default::default()
                    }
                    .into(),
                    StandardItem {
                        label: "https://github.com/venerdi2/rust-radio".into(),
                        activate: Box::new(|_| {
                            std::thread::spawn(|| {
                                if let Ok(mut child) = Command::new("xdg-open")
                                    .arg("https://github.com/venerdi2/rust-radio")
                                    .spawn()
                                {
                                    let _ = child.wait();
                                }
                            });
                        }),
                        ..Default::default()
                    }
                    .into(),
                ],
                ..Default::default()
            }
            .into(),
        );



        items.push(
            StandardItem {
                label: self.lang.quit.clone(),
                activate: Box::new(|tray: &mut Self| {
                    tray.stop();
                    std::process::exit(0);
                }),
                ..Default::default()
            }
            .into(),
        );

        items
    }
}

fn main() {
    let (paths, cfg, lang) = init_environment();

    let data = fs::read_to_string(&paths.bookmarks_path)
        .unwrap_or_else(|e| panic!("Cannot read {:?}: {e}", paths.bookmarks_path));
    let groups: Vec<Group> =
        serde_json::from_str(&data).expect("Invalid JSON format in bookmarks file");

    let last_played = fs::read_to_string(&paths.state_file)
        .ok()
        .and_then(|s| toml::from_str::<LastPlayed>(&s).ok())
        .filter(|lp| !lp.url.is_empty());

    let track_arc = Arc::new(Mutex::new(None));
    let notify_arc = Arc::new(Mutex::new(cfg.notifications));
    let player_arc = Arc::new(Mutex::new(None));

    let mut app = RadioTray {
        paths,
        lang,
        groups,
        current_station: None,
        current_track: Arc::clone(&track_arc),
        notifications: Arc::clone(&notify_arc),
        last_played: last_played.clone(),
        player: Arc::clone(&player_arc),
    };

    if cfg.auto_play {
        if let Some(lp) = last_played {
            app.play(&lp.name, &lp.url);
        }
    }

    let service = TrayService::new(app);
    let handle = service.handle();

    let track_state = Arc::clone(&track_arc);
    let notify_flag = Arc::clone(&notify_arc);
    let player_state = Arc::clone(&player_arc);

        std::thread::spawn(move || {
        let mut last_title = String::new();
        loop {
            std::thread::sleep(Duration::from_secs(2));

            let still_alive = {
                let mut guard = player_state.lock().unwrap();
                match guard.as_mut() {
                    Some(p) => {
                        if p.is_alive() {
                            true
                        } else {
                            *guard = None;
                            AudioPlayer::notify_error("Stream failed or disconnected.");
                            false
                        }
                    }
                    None => false,
                }
            };

            if !still_alive {
                if !last_title.is_empty() {
                    last_title.clear();
                    *track_state.lock().unwrap() = None;
                }
                handle.update(|_| {});
                continue;
            }

            // 1. Se è attivo mpv, interroga il socket IPC per aggiornare track_state
            if let Ok(mut stream) = UnixStream::connect(MPV_SOCK_PATH) {
                let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                let _ = stream.write_all(b"{\"command\": [\"get_property\", \"media-title\"]}\n");
                let mut line = String::new();
                if BufReader::new(&stream).read_line(&mut line).is_ok() {
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&line) {
                        if let Some(title) = val["data"].as_str() {
                            let clean = title.trim();
                            if !clean.is_empty() && !clean.starts_with("http") {
                                *track_state.lock().unwrap() = Some(clean.to_string());
                            }
                        }
                    }
                }
            }

            // 2. Controlla se il brano è cambiato (sia da motore Nativo ICY che da mpv)
            let current = track_state.lock().unwrap().clone();
            if let Some(title) = current {
                if title != last_title {
                    last_title = title.clone();
                    handle.update(|_| {});

                    if *notify_flag.lock().unwrap() {
                        if let Err(e) = notify_rust::Notification::new()
                            .appname("RustRadio")
                            .summary("RustRadio")
                            .body(&title)
                            .icon("rust-radio")
                            .show()
                        {
                            eprintln!("Errore notifica DBus: {e}");
                        }
                    }
                }
            }
        }
    });

    if let Err(e) = service.run() {
        eprintln!("Errore servizio tray: {e}");
    }
}

