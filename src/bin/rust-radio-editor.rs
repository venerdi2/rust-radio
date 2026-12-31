use eframe::egui;
use rust_radio::{
    available_languages, expand_tilde, init_environment, save_config, AppPaths, Config, Group,
    Lang, Station,
};
use serde::Deserialize;
use std::{
    fs,
    process::Command,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

const ICON_PLAY: egui::ImageSource<'_> = egui::include_image!("../../assets/play.svg");
const ICON_UP: egui::ImageSource<'_> = egui::include_image!("../../assets/up.svg");
const ICON_DOWN: egui::ImageSource<'_> = egui::include_image!("../../assets/down.svg");
const ICON_DELETE: egui::ImageSource<'_> = egui::include_image!("../../assets/delete.svg");
const ICON_SAVE: egui::ImageSource<'_> = egui::include_image!("../../assets/save.svg");
const ICON_ADD: egui::ImageSource<'_> = egui::include_image!("../../assets/add.svg");
const ICON_FOLDER: egui::ImageSource<'_> = egui::include_image!("../../assets/folder.svg");

#[derive(Debug, Clone, Deserialize)]
struct RbStation {
    name: String,
    url_resolved: String,
    #[serde(default)]
    codec: String,
    #[serde(default)]
    bitrate: u32,
    #[serde(default)]
    countrycode: String,
    #[serde(default)]
    hls: u8,
}

impl RbStation {
    fn is_native_compatible(&self) -> bool {
        if self.hls == 1 {
            return false;
        }
        let lower_url = self.url_resolved.to_lowercase();
        if lower_url.contains(".m3u8") || lower_url.ends_with(".aac") || lower_url.ends_with(".aacp")
        {
            return false;
        }
        matches!(
            self.codec.to_uppercase().as_str(),
            "MP3" | "OGG" | "VORBIS" | "FLAC"
        )
    }
}

#[derive(Default)]
struct SearchState {
    is_loading: bool,
    results: Vec<RbStation>,
    error: Option<String>,
}

fn icon_btn(ui: &mut egui::Ui, icon: egui::ImageSource<'_>, tip: &str, enabled: bool) -> bool {
    let tint = if enabled {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };

    ui.add_enabled(
        enabled,
        egui::Button::image(
            egui::Image::new(icon)
                .fit_to_exact_size(egui::vec2(16.0, 16.0))
                .tint(tint),
        )
        .frame(true),
    )
    .on_hover_text(tip)
    .clicked()
}

struct EditorApp {
    paths: AppPaths,
    cfg: Config,
    lang: Lang,
    available_langs: Vec<String>,
    groups: Vec<Group>,
    status_msg: String,
    selected_group: usize,
    search_query: String,
    search_state: Arc<Mutex<SearchState>>,
}
impl EditorApp {
    fn new(cc: &eframe::CreationContext<'_>, paths: AppPaths, cfg: Config, lang: Lang) -> Self {
        let current_zoom = cc.egui_ctx.pixels_per_point();
        cc.egui_ctx.set_pixels_per_point(current_zoom * 1.25);
        egui_extras::install_image_loaders(&cc.egui_ctx);

        let available_langs = available_languages(&paths.lang_dir);
        let groups = fs::read_to_string(&paths.bookmarks_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();

        let status_msg = lang.status_ready.clone();
        let mut style = (*cc.egui_ctx.style()).clone();
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(8.0, 5.0);

        if style.visuals.dark_mode {
            style.visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(56, 62, 74);
            style.visuals.widgets.inactive.weak_bg_fill = egui::Color32::from_rgb(56, 62, 74);
            style.visuals.widgets.inactive.bg_stroke =
                egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(95, 102, 120));
            style.visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(76, 84, 100);
            style.visuals.widgets.hovered.weak_bg_fill = egui::Color32::from_rgb(76, 84, 100);
            style.visuals.widgets.hovered.bg_stroke =
                egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(140, 150, 175));
        } else {
            style.visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(228, 232, 240);
            style.visuals.widgets.inactive.weak_bg_fill = egui::Color32::from_rgb(228, 232, 240);
            style.visuals.widgets.inactive.bg_stroke =
                egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(180, 188, 202));
            style.visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(210, 216, 228);
            style.visuals.widgets.hovered.weak_bg_fill = egui::Color32::from_rgb(210, 216, 228);
            style.visuals.widgets.hovered.bg_stroke =
                egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(140, 150, 170));
        }

        cc.egui_ctx.set_style(style);

        Self {
            paths,
            cfg,
            lang,
            available_langs,
            groups,
            status_msg,
            selected_group: 0,
            search_query: String::new(),
            search_state: Arc::new(Mutex::new(SearchState::default())),
        }
    }

    fn trigger_search(&self, ctx: &egui::Context) {
        let query = self.search_query.trim().to_string();
        if query.is_empty() {
            return;
        }
        {
            let mut st = self.search_state.lock().unwrap();
            if st.is_loading {
                return;
            }
            st.is_loading = true;
            st.error = None;
        }

        let state_clone = Arc::clone(&self.search_state);
        let ctx_clone = ctx.clone();

        thread::spawn(move || {
            let agent = ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(6))
                .timeout_read(Duration::from_secs(8))
                .build();

            let api_url = concat!(
                "https://",
                "de1.api.radio-browser.info",
                "/json/stations/search"
            );
            
            let resp = agent
                .get(api_url)
                .set("User-Agent", "RustRadio/1.1")
                .query("name", &query)
                .query("limit", "30")
                .query("order", "clickcount")
                .query("reverse", "true")
                .query("hidebroken", "true")
                .call();

            let mut st = state_clone.lock().unwrap();
            st.is_loading = false;

            match resp {
                Ok(r) => match serde_json::from_reader::<_, Vec<RbStation>>(r.into_reader()) {
                    Ok(mut list) => {
                        list.retain(|s| !s.url_resolved.trim().is_empty());
                        st.results = list;
                    }
                    Err(e) => st.error = Some(format!("Parse error: {e}")),
                },
                Err(e) => st.error = Some(format!("Network error: {e}")),
            }
            ctx_clone.request_repaint();
        });
    }

    fn reload_bookmarks_from_cfg(&mut self) {
        let home = std::env::var("HOME").unwrap_or_default();
        self.paths.bookmarks_path = expand_tilde(&self.cfg.bookmarks_path, &home);
        if let Ok(s) = fs::read_to_string(&self.paths.bookmarks_path) {
            if let Ok(parsed) = serde_json::from_str::<Vec<Group>>(&s) {
                self.groups = parsed;
                self.selected_group = 0;
            }
        }
    }

    fn reload_lang_preview(&mut self) {
        let code = if self.cfg.language == "auto" {
            std::env::var("LANG")
                .unwrap_or_else(|_| "en".into())
                .split(['_', '.'])
                .next()
                .unwrap_or("en")
                .to_lowercase()
        } else {
            self.cfg.language.to_lowercase()
        };
        if let Ok(s) = fs::read_to_string(self.paths.lang_dir.join(format!("{code}.toml"))) {
            if let Ok(parsed) = toml::from_str::<Lang>(&s) {
                self.lang = parsed;
                self.status_msg = self.lang.status_ready.clone();
            }
        }
    }

    fn save_all(&mut self) {
        if let Err(e) = save_config(&self.paths.config_file, &self.cfg) {
            self.status_msg = format!("Config Error: {e}");
            return;
        }
        let home = std::env::var("HOME").unwrap_or_default();
        self.paths.bookmarks_path = expand_tilde(&self.cfg.bookmarks_path, &home);

        match serde_json::to_string_pretty(&self.groups) {
            Ok(json) => match fs::write(&self.paths.bookmarks_path, json) {
                Ok(_) => self.status_msg = self.lang.status_saved.clone(),
                Err(e) => self.status_msg = format!("Error: {e}"),
            },
            Err(e) => self.status_msg = format!("JSON Error: {e}"),
        }
    }
}
impl eframe::App for EditorApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let save_btn = egui::Button::image_and_text(
                    egui::Image::new(ICON_SAVE)
                        .fit_to_exact_size(egui::vec2(16.0, 16.0))
                        .tint(egui::Color32::WHITE),
                    egui::RichText::new(&self.lang.save)
                        .color(egui::Color32::WHITE)
                        .strong(),
                )
                .fill(egui::Color32::from_rgb(217, 78, 31));

                if ui.add(save_btn).clicked() {
                    self.save_all();
                }

                if ui
                    .add(egui::Button::image_and_text(
                        egui::Image::new(ICON_ADD)
                            .fit_to_exact_size(egui::vec2(16.0, 16.0))
                            .tint(ui.visuals().text_color()),
                        &self.lang.new_group,
                    ))
                    .clicked()
                {
                    self.groups.push(Group {
                        group: self.lang.new_group.clone(),
                        stations: vec![],
                    });
                    self.selected_group = self.groups.len() - 1;
                }

                ui.label(&self.status_msg);
            });

            ui.separator();

            ui.horizontal(|ui| {
                ui.strong(format!("{}:", self.lang.settings_header));
                ui.label(&self.lang.language_label);
                let prev_lang = self.cfg.language.clone();
                egui::ComboBox::from_id_salt("lang_combo")
                    .selected_text(&self.cfg.language)
                    .width(80.0)
                    .show_ui(ui, |ui| {
                        for code in &self.available_langs {
                            ui.selectable_value(&mut self.cfg.language, code.clone(), code);
                        }
                    });
                if self.cfg.language != prev_lang {
                    self.reload_lang_preview();
                }

                ui.separator();
                ui.checkbox(&mut self.cfg.auto_play, &self.lang.autoplay_label);
                ui.checkbox(&mut self.cfg.notifications, &self.lang.notifications_label);
            });

            ui.horizontal(|ui| {
                ui.label(&self.lang.bookmarks_file_label);
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.cfg.bookmarks_path)
                            .desired_width(420.0),
                    )
                    .lost_focus()
                {
                    self.reload_bookmarks_from_cfg();
                }
                if ui.button(&self.lang.browse_btn).clicked() {
                    if let Some(file) = rfd::FileDialog::new()
                        .add_filter("JSON", &["json"])
                        .pick_file()
                    {
                        self.cfg.bookmarks_path = file.display().to_string();
                        self.reload_bookmarks_from_cfg();
                    }
                }
            });
            ui.add_space(4.0);
        });

        egui::SidePanel::left("groups_panel")
            .min_width(210.0)
            .show(ctx, |ui| {
                ui.heading(&self.lang.groups_header);
                ui.separator();

                let mut swap_groups = None;
                let mut remove_group = None;
                let len = self.groups.len();

                for i in 0..len {
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_btn(ui, ICON_DELETE, &self.lang.tip_delete_group, true) {
                                remove_group = Some(i);
                            }
                            if icon_btn(ui, ICON_DOWN, &self.lang.tip_move_down, i + 1 < len) {
                                swap_groups = Some((i, i + 1));
                            }
                            if icon_btn(ui, ICON_UP, &self.lang.tip_move_up, i > 0) {
                                swap_groups = Some((i, i - 1));
                            }

                            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                let selected = self.selected_group == i;
                                if ui.selectable_label(selected, &self.groups[i].group).clicked() {
                                    self.selected_group = i;
                                }
                            });
                        });
                    });
                }

                if let Some((a, b)) = swap_groups {
                    self.groups.swap(a, b);
                    self.selected_group = b;
                }
                if let Some(idx) = remove_group {
                    self.groups.remove(idx);
                    if self.selected_group >= self.groups.len() && self.selected_group > 0 {
                        self.selected_group -= 1;
                    }
                }
            });
        egui::SidePanel::right("search_panel")
            .min_width(320.0)
            .default_width(350.0)
            .show(ctx, |ui| {
                ui.heading("Radio-Browser");
                ui.horizontal(|ui| {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.search_query)
                            .hint_text(&self.lang.rb_search_hint)
                            .desired_width(210.0),
                    );
                    let enter_pressed =
                        resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

                    if ui.button(&self.lang.rb_search_btn).clicked() || enter_pressed {
                        self.trigger_search(ctx);
                    }
                });

                ui.separator();

                let (is_loading, error, results) = {
                    let st = self.search_state.lock().unwrap();
                    (st.is_loading, st.error.clone(), st.results.clone())
                };

                if is_loading {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(&self.lang.rb_searching);
                    });
                } else if let Some(err) = error {
                    ui.colored_label(egui::Color32::from_rgb(220, 80, 80), err);
                } else if results.is_empty() {
                    ui.weak(&self.lang.rb_empty_hint);
                } else {
                    let mut station_to_add: Option<(usize, Station)> = None;
                    let group_names: Vec<String> =
                        self.groups.iter().map(|g| g.group.clone()).collect();

                    egui::ScrollArea::vertical()
                        .id_salt("rb_results_scroll")
                        .show(ui, |ui| {
                            for rb in &results {
                                ui.group(|ui| {
                                    ui.horizontal(|ui| {
                                        let is_native = rb.is_native_compatible();
                                        let (badge_text, badge_color) = if is_native {
                                            (
                                                format!("• {}", self.lang.rb_native_badge),
                                                egui::Color32::from_rgb(75, 195, 110),
                                            )
                                        } else {
                                            (
                                                "mpv".to_string(),
                                                egui::Color32::from_rgb(230, 175, 65),
                                            )
                                        };

                                        ui.colored_label(
                                            badge_color,
                                            egui::RichText::new(format!("[{badge_text}]")).strong(),
                                        );

                                        let codec_info = if rb.bitrate > 0 {
                                            format!("{} {}k", rb.codec, rb.bitrate)
                                        } else {
                                            rb.codec.clone()
                                        };
                                        let country = if rb.countrycode.is_empty() {
                                            String::new()
                                        } else {
                                            format!(" • {}", rb.countrycode)
                                        };
                                        ui.weak(format!("{codec_info}{country}"));
                                    });

                                    ui.label(egui::RichText::new(rb.name.trim()).strong());

                                    ui.horizontal(|ui| {
                                        if icon_btn(ui, ICON_PLAY, &self.lang.tip_test_stream, true) {
                                            let url = rb.url_resolved.clone();
                                            thread::spawn(move || {
                                                if let Ok(mut child) = Command::new("mpv")
                                                    .args(["--no-video", "--quiet", &url])
                                                    .spawn()
                                                {
                                                    let _ = child.wait();
                                                }
                                            });
                                        }

                                        if !group_names.is_empty() {
                                            let current_grp_name =
                                                &group_names[self.selected_group];
                                            if ui
                                                .button(format!("+ {current_grp_name}"))
                                                .on_hover_text(&self.lang.rb_tip_add_selected)
                                                .clicked()
                                            {
                                                station_to_add = Some((
                                                    self.selected_group,
                                                    Station {
                                                        name: rb.name.trim().to_string(),
                                                        url: rb.url_resolved.clone(),
                                                    },
                                                ));
                                            }

                                           if group_names.len() > 1 {
                                                let btn = egui::Button::image(
                                                    egui::Image::new(ICON_FOLDER)
                                                        .fit_to_exact_size(egui::vec2(16.0, 16.0))
                                                        .tint(ui.visuals().text_color()),
                                                );

                                                let menu_resp = egui::menu::menu_custom_button(ui, btn, |ui| {
                                                    for (g_idx, g_name) in group_names.iter().enumerate() {
                                                        if ui.button(g_name).clicked() {
                                                            station_to_add = Some((
                                                                g_idx,
                                                                Station {
                                                                    name: rb.name.trim().to_string(),
                                                                    url: rb.url_resolved.clone(),
                                                                },
                                                            ));
                                                            ui.close_menu();
                                                        }
                                                    }
                                                });

                                                menu_resp
                                                    .response
                                                    .on_hover_text(&self.lang.rb_tip_choose_group);
                                            }
                                        }
                                    });
                                });
                            }
                        });

                    if let Some((target_grp, new_st)) = station_to_add {
                        if let Some(grp) = self.groups.get_mut(target_grp) {
                            let added_name = new_st.name.clone();
                            let grp_name = grp.group.clone();
                            grp.stations.push(new_st);
                            self.selected_group = target_grp;
                            self.status_msg = self
                                .lang
                                .rb_status_added
                                .replace("{station}", &added_name)
                                .replace("{group}", &grp_name);
                        }
                    }
                }
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            if let Some(grp) = self.groups.get_mut(self.selected_group) {
                ui.horizontal(|ui| {
                    ui.label(&self.lang.group_name);
                    ui.text_edit_singleline(&mut grp.group);

                    if ui
                        .add(egui::Button::image_and_text(
                            egui::Image::new(ICON_ADD)
                                .fit_to_exact_size(egui::vec2(16.0, 16.0))
                                .tint(ui.visuals().text_color()),
                            &self.lang.add_station,
                        ))
                        .clicked()
                    {
                        grp.stations.push(Station {
                            name: "Radio".into(),
                            url: "http://".into(),
                        });
                    }
                });
                ui.separator();

                let mut swap_st = None;
                let mut remove_st = None;
                let st_len = grp.stations.len();

                egui::ScrollArea::vertical()
                    .id_salt("stations_scroll")
                    .show(ui, |ui| {
                        for i in 0..st_len {
                            ui.horizontal(|ui| {
                                if icon_btn(ui, ICON_UP, &self.lang.tip_move_up, i > 0) {
                                    swap_st = Some((i, i - 1));
                                }
                                if icon_btn(ui, ICON_DOWN, &self.lang.tip_move_down, i + 1 < st_len) {
                                    swap_st = Some((i, i + 1));
                                }
                                if icon_btn(ui, ICON_PLAY, &self.lang.tip_test_stream, true) {
                                    let url = grp.stations[i].url.clone();
                                    thread::spawn(move || {
                                        if let Ok(mut child) = Command::new("mpv")
                                            .args(["--no-video", "--quiet", &url])
                                            .spawn()
                                        {
                                            let _ = child.wait();
                                        }
                                    });
                                }
                                ui.add(
                                    egui::TextEdit::singleline(&mut grp.stations[i].name)
                                        .desired_width(160.0),
                                );
                                ui.add(
                                    egui::TextEdit::singleline(&mut grp.stations[i].url)
                                        .desired_width(270.0),
                                );
                                if icon_btn(ui, ICON_DELETE, &self.lang.tip_delete_station, true) {
                                    remove_st = Some(i);
                                }
                            });
                        }
                    });

                if let Some((a, b)) = swap_st {
                    grp.stations.swap(a, b);
                }
                if let Some(idx) = remove_st {
                    grp.stations.remove(idx);
                }
            } else {
                ui.label(&self.lang.select_group_hint);
            }
        });
    }
}

fn main() -> eframe::Result<()> {
    let (paths, cfg, lang) = init_environment();
    let title = lang.editor_title.clone();

    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../assets/rust-radio-editor.png"))
        .unwrap_or_default();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("rust-radio-editor")
            .with_icon(icon)
            .with_inner_size([1180.0, 640.0]),
        persist_window: true,
        ..Default::default()
    };

    eframe::run_native(
        &title,
        options,
        Box::new(|cc| Ok(Box::new(EditorApp::new(cc, paths, cfg, lang)))),
    )
}

