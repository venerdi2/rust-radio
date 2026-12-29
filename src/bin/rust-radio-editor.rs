use eframe::egui;
use rust_radio::{
    available_languages, expand_tilde, init_environment, save_config, AppPaths, Config, Group,
    Lang, Station,
};
use std::{fs, process::Command};

const ICON_PLAY: egui::ImageSource<'_> = egui::include_image!("../../assets/play.svg");
const ICON_UP: egui::ImageSource<'_> = egui::include_image!("../../assets/up.svg");
const ICON_DOWN: egui::ImageSource<'_> = egui::include_image!("../../assets/down.svg");
const ICON_DELETE: egui::ImageSource<'_> = egui::include_image!("../../assets/delete.svg");
const ICON_SAVE: egui::ImageSource<'_> = egui::include_image!("../../assets/save.svg");
const ICON_ADD: egui::ImageSource<'_> = egui::include_image!("../../assets/add.svg");

fn icon_btn(ui: &mut egui::Ui, icon: egui::ImageSource<'_>, tip: &str) -> bool {
    ui.add(
        egui::Button::image(
            egui::Image::new(icon)
                .fit_to_exact_size(egui::vec2(16.0, 16.0))
                .tint(ui.visuals().text_color()),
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
        }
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
                    egui::RichText::new(&self.lang.save).color(egui::Color32::WHITE).strong(),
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
                    .add(egui::TextEdit::singleline(&mut self.cfg.bookmarks_path).desired_width(420.0))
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
            .min_width(250.0)
            .show(ctx, |ui| {
                ui.heading(&self.lang.groups_header);
                ui.separator();

                let mut swap_groups = None;
                let mut remove_group = None;
                let len = self.groups.len();

                for i in 0..len {
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_btn(ui, ICON_DELETE, "Elimina gruppo") {
                                remove_group = Some(i);
                            }
                            if i + 1 < len && icon_btn(ui, ICON_DOWN, "Sposta giù") {
                                swap_groups = Some((i, i + 1));
                            }
                            if i > 0 && icon_btn(ui, ICON_UP, "Sposta su") {
                                swap_groups = Some((i, i - 1));
                            }

                            // Il nome del gruppo occupa tutto lo spazio rimanente a sinistra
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

                egui::ScrollArea::vertical().show(ui, |ui| {
                    for i in 0..st_len {
                        ui.horizontal(|ui| {
                            if i > 0 && icon_btn(ui, ICON_UP, "Sposta su") {
                                swap_st = Some((i, i - 1));
                            }
                            if i + 1 < st_len && icon_btn(ui, ICON_DOWN, "Sposta giù") {
                                swap_st = Some((i, i + 1));
                            }
                            if icon_btn(ui, ICON_PLAY, "Testa stream con mpv") {
                                let _ = Command::new("mpv")
                                    .args(["--no-video", "--quiet", &grp.stations[i].url])
                                    .spawn();
                            }
                            ui.add(
                                egui::TextEdit::singleline(&mut grp.stations[i].name)
                                    .desired_width(180.0),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut grp.stations[i].url)
                                    .desired_width(340.0),
                            );
                            if icon_btn(ui, ICON_DELETE, "Elimina stazione") {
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

    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../assets/rust-radio.png"))
        .unwrap_or_default();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("rust-radio-editor")
            .with_icon(icon)
            .with_inner_size([960.0, 620.0]),
        persist_window: true,
        ..Default::default()
    };

    eframe::run_native(
        &title,
        options,
        Box::new(|cc| Ok(Box::new(EditorApp::new(cc, paths, cfg, lang)))),
    )
}

