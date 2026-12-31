use rust_radio::audio::{AudioPlayer, MPV_SOCK_PATH};

use ksni::{menu::*, Tray, TrayService};
use rust_radio::{init_environment, AppPaths, Group, Lang, LastPlayed};
use notify_rust::{Hint, Notification, Timeout};
use std::{
    collections::VecDeque,
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    process::Command,
    sync::{Arc, Mutex},
    time::Duration,
};

fn current_time_hhmm() -> String {
    #[repr(C)]
    struct Tm {
        tm_sec: i32,
        tm_min: i32,
        tm_hour: i32,
        tm_mday: i32,
        tm_mon: i32,
        tm_year: i32,
        tm_wday: i32,
        tm_yday: i32,
        tm_isdst: i32,
        tm_gmtoff: isize,
        tm_zone: *const i8,
    }

    extern "C" {
        fn time(t: *mut isize) -> isize;
        fn localtime_r(timep: *const isize, result: *mut Tm) -> *mut Tm;
    }

    unsafe {
        let now = time(std::ptr::null_mut());
        let mut tm = std::mem::zeroed::<Tm>();
        if !localtime_r(&now, &mut tm).is_null() {
            format!("{:02}:{:02}", tm.tm_hour, tm.tm_min)
        } else {
            String::new()
        }
    }
}

struct RadioTray {
    paths: AppPaths,
    lang: Lang,
    groups: Vec<Group>,
    current_station: Option<String>,
    current_track: Arc<Mutex<Option<String>>>,
    recent_tracks: Arc<Mutex<VecDeque<String>>>,
    notifications: Arc<Mutex<bool>>,
    last_played: Option<LastPlayed>,
    player: Arc<Mutex<Option<AudioPlayer>>>,
    volume: u32,
    tray_handle: Option<ksni::Handle<Self>>,
}

impl RadioTray {
        fn set_and_save_volume(&mut self, vol: u32) {
        self.volume = vol.min(100);
        if let Some(p) = self.player.lock().unwrap().as_mut() {
            p.set_volume(self.volume);
        }
        let mut lp = self.last_played.clone().unwrap_or_default();
        lp.volume = self.volume;
        if let Ok(toml_str) = toml::to_string(&lp) {
            let _ = fs::write(&self.paths.state_file, toml_str);
        }
        self.last_played = Some(lp);
    }

    fn stop(&mut self) {
        if let Some(mut p) = self.player.lock().unwrap().take() {
            p.stop();
        }
        self.current_station = None;
        *self.current_track.lock().unwrap() = None;
    }

    fn play(&mut self, name: &str, url: &str) {
        self.stop();

        if let Some(p) = AudioPlayer::play(url, Arc::clone(&self.current_track), self.volume) {
            *self.player.lock().unwrap() = Some(p);
            self.current_station = Some(name.to_string());

            let lp = LastPlayed {
                name: name.to_string(),
                url: url.to_string(),
                volume: self.volume,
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
            "rust-radio-tray-play".into()
        } else {
            "rust-radio-tray".into()
        }
    }

    fn title(&self) -> String {
        match &self.current_station {
            Some(name) => format!("{}: {name} ({}%)", self.lang.listening, self.volume),
            None => format!("{} ({}%)", self.lang.stopped, self.volume),
        }
    }

    fn scroll(&mut self, delta: i32, dir: &str) {
        if dir != "vertical" || delta == 0 {
            return;
        }
        let next = if delta < 0 {
            (self.volume + 5).min(100)
        } else {
            self.volume.saturating_sub(5)
        };
        self.set_and_save_volume(next);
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

        let tracks = self.recent_tracks.lock().unwrap();
        for (i, entry) in tracks.iter().enumerate() {
            let prefix = if i == 0 { "♪" } else { "   •" };
            let clean_title = if entry.starts_with('[') {
                entry
                    .split_once("] ")
                    .map(|(_, t)| t.to_string())
                    .unwrap_or_else(|| entry.clone())
            } else {
                entry.clone()
            };
            let notice = self.lang.copied_to_clipboard.clone();

            items.push(
                StandardItem {
                    label: format!("{prefix} {entry}"),
                    activate: Box::new(move |_| {
                        copy_to_clipboard(&clean_title, &notice);
                    }),
                    ..Default::default()
                }
                .into(),
            );
        }
        drop(tracks);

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
        
        let vol_presets = vec![100, 75, 50, 25, 0];
        let vol_items: Vec<MenuItem<Self>> = vol_presets
            .iter()
            .map(|&v| {
                let check = if self.volume == v { "● " } else { "   " };
                let label = if v == 0 {
                    format!("{check}0% (Mute)")
                } else {
                    format!("{check}{v}%")
                };
                StandardItem {
                    label,
                    activate: Box::new(move |tray: &mut Self| tray.set_and_save_volume(v)),
                    ..Default::default()
                }
                .into()
            })
            .collect();

        items.push(
            SubMenu {
                label: format!("🔊 {}: {}%", self.lang.volume_label, self.volume),
                submenu: vol_items,
                ..Default::default()
            }
            .into(),
        );
        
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

fn copy_to_clipboard(text: &str, notice: &str) {
    let text = text.to_string();
    let notice = notice.to_string();
    std::thread::spawn(move || {
        if let Ok(mut clipboard) = arboard::Clipboard::new() {
            if clipboard.set_text(&text).is_ok() {
                let _ = Notification::new()
                    .appname("RustRadio")
                    .summary(&notice)
                    .body(&text)
                    .icon("rust-radio")
                    .hint(Hint::Transient(true))
                    .timeout(Timeout::Milliseconds(2500))
                    .show();

                // Mantiene vivo l'owner della clipboard su X11/Wayland
                std::thread::sleep(Duration::from_secs(3));
            }
        }
    });
}

fn main() {
    let (paths, cfg, lang) = init_environment();

    let data = fs::read_to_string(&paths.bookmarks_path)
        .unwrap_or_else(|e| panic!("Cannot read {:?}: {e}", paths.bookmarks_path));
    let groups: Vec<Group> =
        serde_json::from_str(&data).expect("Invalid JSON format in bookmarks file");

    let last_played = fs::read_to_string(&paths.state_file)
        .ok()
        .and_then(|s| toml::from_str::<LastPlayed>(&s).ok());

    let initial_volume = last_played.as_ref().map(|lp| lp.volume).unwrap_or(80);

    let track_arc = Arc::new(Mutex::new(None));
    let recent_arc = Arc::new(Mutex::new(VecDeque::with_capacity(3)));
    let notify_arc = Arc::new(Mutex::new(cfg.notifications));
    let player_arc = Arc::new(Mutex::new(None));

    let mut app = RadioTray {
        paths,
        lang,
        groups,
        current_station: None,
        current_track: Arc::clone(&track_arc),
        recent_tracks: Arc::clone(&recent_arc),
        notifications: Arc::clone(&notify_arc),
        last_played: last_played.clone(),
        player: Arc::clone(&player_arc),
        volume: initial_volume,
        tray_handle: None,
    };

    if cfg.auto_play {
        if let Some(lp) = &last_played {
            if !lp.url.is_empty() {
                app.play(&lp.name, &lp.url);
            }
        }
    }

    let service = TrayService::new(app);
    let handle = service.handle();
    let handle_clone = handle.clone();
    handle.update(move |tray| {
        tray.tray_handle = Some(handle_clone);
    });

    let track_state = Arc::clone(&track_arc);
    let recent_state = Arc::clone(&recent_arc);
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

                    let timestamp = current_time_hhmm();
                    let entry = if timestamp.is_empty() {
                        title.clone()
                    } else {
                        format!("[{timestamp}] {title}")
                    };
                    
                    {
                        let mut recent = recent_state.lock().unwrap();
                        if recent.len() == 3 {
                            recent.pop_back();
                        }
                        recent.push_front(entry);
                    }

                   if *notify_flag.lock().unwrap() {
                        if let Err(e) = Notification::new()
                            .appname("RustRadio")
                            .summary("RustRadio")
                            .body(&title)
                            .icon("rust-radio")
                            .hint(Hint::Transient(true))
                            .timeout(Timeout::Milliseconds(4000))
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

