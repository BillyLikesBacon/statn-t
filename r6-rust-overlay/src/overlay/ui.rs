use crate::overlay::loader::{
    discover_processed_matches, find_latest_match, load_processed_match, OverlayMatchData,
    OverlayPlayerDamage,
};
use crate::overlay::settings::OverlaySettings;
use eframe::egui;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};

pub struct DamageOverlayApp {
    settings: OverlaySettings,
    settings_path: PathBuf,
    available_matches: Vec<PathBuf>,
    current_match: Option<OverlayMatchData>,
    show_settings: bool,
    show_back_view: bool,
    whole_lobby_tab: bool,
    notify_rx: Option<mpsc::Receiver<PathBuf>>,
    _watcher: Option<RecommendedWatcher>,
    running: Option<Arc<AtomicBool>>,
}

impl DamageOverlayApp {
    pub fn new(settings_path: PathBuf) -> Self {
        let mut settings = OverlaySettings::load(&settings_path);
        let available_matches = discover_processed_matches(Path::new(&settings.output_root));

        let mut current_match = None;
        let latest_path = Path::new(&settings.output_root).join("latest_processed.json");
        if latest_path.exists() {
            if let Ok(txt) = std::fs::read_to_string(&latest_path) {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) {
                    if let Some(mdir) = v.get("match_dir").and_then(|s| s.as_str()) {
                        let p = PathBuf::from(mdir);
                        if p.exists() {
                            settings.selected_match = Some(p.display().to_string());
                            current_match = load_processed_match(&p).ok();
                        }
                    }
                }
            }
        }
        if current_match.is_none() {
            if let Some(latest) = find_latest_match(&available_matches) {
                settings.selected_match = Some(latest.display().to_string());
                current_match = load_processed_match(&latest).ok();
            }
        }
        if let Some(ref m) = current_match {
            settings.selected_round = m.rounds.last().cloned();
        }

        let (tx, rx) = mpsc::channel::<PathBuf>();
        let watch_root = PathBuf::from(&settings.output_root);
        let watcher = if watch_root.is_dir() {
            notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
                if let Ok(ev) = res {
                    for p in ev.paths {
                        if p.file_name().and_then(|s| s.to_str()) == Some("latest_processed.json") {
                            let _ = tx.send(p);
                        }
                    }
                }
            })
            .ok()
            .and_then(|mut w| {
                w.watch(&watch_root, RecursiveMode::NonRecursive)
                    .ok()
                    .map(|_| w)
            })
        } else {
            None
        };

        Self {
            settings,
            settings_path,
            available_matches,
            current_match,
            show_settings: false,
            show_back_view: false,
            whole_lobby_tab: true,
            notify_rx: Some(rx),
            _watcher: watcher,
            running: None,
        }
    }

    pub fn with_running(mut self, running: Arc<AtomicBool>) -> Self {
        self.running = Some(running);
        self
    }

    fn hotkey_pressed(&self, ctx: &egui::Context) -> bool {
        let key = match self.settings.toggle_hotkey.as_str() {
            "F8" => egui::Key::F8,
            "F10" => egui::Key::F10,
            _ => egui::Key::F9,
        };
        ctx.input(|i| i.key_pressed(key))
    }
}

impl eframe::App for DamageOverlayApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(ref r) = self.running {
            if !r.load(Ordering::SeqCst) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
        }
        // Check for new processed round notifications from watcher
        if let Some(ref rx) = self.notify_rx {
            while let Ok(latest_path) = rx.try_recv() {
                if let Ok(txt) = std::fs::read_to_string(&latest_path) {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) {
                        if let Some(mdir) = v.get("match_dir").and_then(|s| s.as_str()) {
                            let p = PathBuf::from(mdir);
                            if let Ok(m) = load_processed_match(&p) {
                                self.settings.selected_match = Some(p.display().to_string());
                                self.settings.selected_round = m.rounds.last().cloned();
                                self.current_match = Some(m);
                                self.available_matches = discover_processed_matches(Path::new(
                                    &self.settings.output_root,
                                ));
                                self.settings.save(&self.settings_path);
                            }
                        }
                    }
                }
            }
        }

        if self.hotkey_pressed(ctx) {
            self.settings.visible = !self.settings.visible;
            self.settings.save(&self.settings_path);
        }

        if !self.settings.visible {
            return;
        }

        let panel_bg = egui::Color32::from_rgba_unmultiplied(18, 20, 23, self.settings.panel_alpha);

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(panel_bg)
                    .rounding(2.0)
                    .inner_margin(egui::Margin::symmetric(10.0, 7.0))
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        egui::Color32::from_rgb(36, 40, 48),
                    )),
            )
            .show(ctx, |ui| {
                // Allow dragging the borderless window by its background
                let drag_resp =
                    ui.interact(ui.max_rect(), ui.id().with("drag_bg"), egui::Sense::drag());
                if drag_resp.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }

                // Header: ROUND X   DAMAGE   [settings]
                let round_label = self
                    .settings
                    .selected_round
                    .as_deref()
                    .unwrap_or("NO ROUND")
                    .to_uppercase();

                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Damage Report")
                            .size(12.5)
                            .strong()
                            .color(egui::Color32::WHITE),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button(if self.show_settings { "x" } else { "=" })
                            .clicked()
                        {
                            self.show_settings = !self.show_settings;
                        }
                        ui.label(
                            egui::RichText::new(&round_label)
                                .size(10.5)
                                .strong()
                                .color(egui::Color32::from_rgb(180, 185, 195)),
                        );
                    });
                });

                // Tabs: YOUR FIGHTS | WHOLE LOBBY
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(
                            !self.whole_lobby_tab,
                            egui::RichText::new("YOUR FIGHTS").size(9.5),
                        )
                        .clicked()
                    {
                        self.whole_lobby_tab = false;
                    }
                    if ui
                        .selectable_label(
                            self.whole_lobby_tab,
                            egui::RichText::new("WHOLE LOBBY").size(9.5),
                        )
                        .clicked()
                    {
                        self.whole_lobby_tab = true;
                    }
                });

                if self.show_settings {
                    ui.separator();
                    self.render_settings_panel(ui);
                }

                ui.separator();

                if let Some(ref m) = self.current_match {
                    let round_id = self
                        .settings
                        .selected_round
                        .as_deref()
                        .or_else(|| m.rounds.first().map(|s| s.as_str()));

                    if let Some(rid) = round_id {
                        if let Some(rdata) = m.round_data.get(rid) {
                            let max_dmg = rdata
                                .team_a
                                .iter()
                                .chain(rdata.team_b.iter())
                                .map(|p| p.damage)
                                .fold(0.0f64, f64::max);

                            let avail = ui.available_size();
                            let bottom_bar_h = 24.0_f32;
                            let col_hdr_h = 16.0_f32;

                            // Column header: OUTGOING | DMG CONVERTED | INCOMING
                            ui.horizontal(|ui| {
                                ui.set_width(avail.x);
                                ui.label(
                                    egui::RichText::new("OUTGOING")
                                        .size(9.0)
                                        .strong()
                                        .color(egui::Color32::from_rgb(130, 136, 148)),
                                );
                                ui.with_layout(
                                    egui::Layout::centered_and_justified(
                                        egui::Direction::LeftToRight,
                                    ),
                                    |ui| {
                                        ui.label(
                                            egui::RichText::new("DMG CONVERTED")
                                                .size(9.0)
                                                .strong()
                                                .color(egui::Color32::from_rgb(130, 136, 148)),
                                        );
                                    },
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            egui::RichText::new("INCOMING")
                                                .size(9.0)
                                                .strong()
                                                .color(egui::Color32::from_rgb(130, 136, 148)),
                                        );
                                    },
                                );
                            });

                            let all_players: Vec<&OverlayPlayerDamage> = rdata
                                .team_a
                                .iter()
                                .chain(rdata.team_b.iter())
                                .filter(|p| {
                                    if self.whole_lobby_tab {
                                        true
                                    } else {
                                        p.damage > 0.0 || p.damage_received > 0.0
                                    }
                                })
                                .take(10)
                                .collect();

                            let row_count = all_players.len().max(1) as f32;
                            let row_h = ((avail.y - bottom_bar_h - col_hdr_h - 6.0) / row_count)
                                .clamp(28.0, 44.0);
                            let sil_h = (row_h - 4.0).clamp(24.0, 38.0);
                            let sil_w = sil_h * (68.0_f32 / 82.0_f32);

                            for p in all_players {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(avail.x, row_h - 2.0),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        // LEFT: Outgoing damage + KILLED + outgoing silhouette
                                        ui.vertical(|ui| {
                                            ui.set_width(44.0);
                                            ui.label(
                                                egui::RichText::new(format!("{:.0}", p.damage))
                                                    .size(13.0)
                                                    .monospace()
                                                    .strong()
                                                    .color(egui::Color32::WHITE),
                                            );
                                            if p.killed_in_round {
                                                ui.label(
                                                    egui::RichText::new("KILLED").size(8.0).color(
                                                        egui::Color32::from_rgb(215, 95, 105),
                                                    ),
                                                );
                                            }
                                        });
                                        let out_regs = if self.show_back_view {
                                            &p.outgoing_body_hits.back_regions
                                        } else {
                                            &p.outgoing_body_hits.front_regions
                                        };
                                        draw_scaled_silhouette(
                                            ui,
                                            "",
                                            out_regs,
                                            p.outgoing_body_hits.inferred_headshots,
                                            sil_w,
                                            sil_h,
                                        );

                                        // CENTER: Operator / Weapon / Player Name
                                        ui.with_layout(
                                            egui::Layout::centered_and_justified(
                                                egui::Direction::TopDown,
                                            ),
                                            |ui| {
                                                let weapon_lbl = p
                                                    .primary_weapon
                                                    .as_deref()
                                                    .or(p.operator.as_deref())
                                                    .unwrap_or("—");
                                                ui.label(
                                                    egui::RichText::new(weapon_lbl)
                                                        .size(9.5)
                                                        .color(egui::Color32::from_rgb(
                                                            140, 146, 158,
                                                        )),
                                                );
                                                ui.label(
                                                    egui::RichText::new(&p.display_name)
                                                        .size(11.0)
                                                        .strong()
                                                        .color(egui::Color32::WHITE),
                                                );
                                            },
                                        );

                                        // RIGHT: Incoming silhouette + incoming damage
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.vertical(|ui| {
                                                    ui.set_width(44.0);
                                                    ui.label(
                                                        egui::RichText::new(format!(
                                                            "{:.0}",
                                                            p.damage_received
                                                        ))
                                                        .size(13.0)
                                                        .monospace()
                                                        .strong()
                                                        .color(egui::Color32::from_rgb(
                                                            220, 110, 120,
                                                        )),
                                                    );
                                                });
                                                let in_regs = if self.show_back_view {
                                                    &p.body_hits.back_regions
                                                } else {
                                                    &p.body_hits.front_regions
                                                };
                                                draw_scaled_silhouette(
                                                    ui,
                                                    "",
                                                    in_regs,
                                                    p.body_hits.inferred_headshots,
                                                    sil_w,
                                                    sil_h,
                                                );
                                            },
                                        );
                                    },
                                );
                                let (sep_rect, _) = ui.allocate_exact_size(
                                    egui::vec2(avail.x, 1.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect_filled(
                                    sep_rect,
                                    0.0,
                                    egui::Color32::from_rgb(36, 39, 46),
                                );
                            }

                            ui.separator();
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("TEAM TOTALS")
                                        .size(11.0)
                                        .strong()
                                        .color(egui::Color32::from_rgb(160, 170, 185)),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{:.0} / {:.0}",
                                                rdata.team_a_total, rdata.team_b_total
                                            ))
                                            .size(12.0)
                                            .strong()
                                            .color(egui::Color32::from_rgb(235, 240, 248)),
                                        );
                                    },
                                );
                            });
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("Intensity:")
                                        .size(9.0)
                                        .color(egui::Color32::from_rgb(120, 130, 145)),
                                );
                                let swatches = [
                                    ("0", egui::Color32::from_rgb(55, 62, 74)),
                                    ("<30", egui::Color32::from_rgb(155, 70, 70)),
                                    ("30-60", egui::Color32::from_rgb(200, 55, 55)),
                                    ("60+", egui::Color32::from_rgb(235, 40, 40)),
                                ];
                                for (lbl, col) in swatches {
                                    let (rect, _) = ui.allocate_exact_size(
                                        egui::vec2(8.0, 8.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().rect_filled(rect, 1.0, col);
                                    ui.label(
                                        egui::RichText::new(lbl)
                                            .size(9.0)
                                            .color(egui::Color32::from_rgb(140, 148, 160)),
                                    );
                                }
                            });
                        } else {
                            ui.label("Round data unavailable");
                        }
                    } else {
                        ui.label("No rounds found");
                    }
                } else {
                    ui.label(
                        egui::RichText::new("No processed match loaded")
                            .size(11.0)
                            .color(egui::Color32::from_rgb(160, 165, 175)),
                    );
                }
            });
    }
}

impl DamageOverlayApp {
    fn render_settings_panel(&mut self, ui: &mut egui::Ui) {
        ui.vertical(|ui| {
            // Match selector
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Match:").size(11.0));
                if ui.small_button("Refresh").clicked() {
                    self.available_matches =
                        discover_processed_matches(Path::new(&self.settings.output_root));
                }
                let current_label = self
                    .current_match
                    .as_ref()
                    .map(|m| m.match_id.chars().take(12).collect::<String>())
                    .unwrap_or_else(|| "Select".to_string());
                egui::ComboBox::from_id_salt("match_select")
                    .selected_text(current_label)
                    .show_ui(ui, |ui| {
                        for mpath in &self.available_matches {
                            let label = mpath
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or("Match");
                            let selected =
                                self.settings.selected_match.as_deref() == mpath.to_str();
                            if ui.selectable_label(selected, label).clicked() {
                                self.settings.selected_match = Some(mpath.display().to_string());
                                self.current_match = load_processed_match(mpath).ok();
                                self.settings.selected_round = self
                                    .current_match
                                    .as_ref()
                                    .and_then(|m| m.rounds.first().cloned());
                                self.settings.save(&self.settings_path);
                            }
                        }
                    });
            });

            // Round selector
            if let Some(ref m) = self.current_match {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Round:").size(11.0));
                    let cur_r = self
                        .settings
                        .selected_round
                        .clone()
                        .unwrap_or_else(|| "Select".to_string());
                    egui::ComboBox::from_id_salt("round_select")
                        .selected_text(&cur_r)
                        .show_ui(ui, |ui| {
                            for r in &m.rounds {
                                let sel = self.settings.selected_round.as_deref() == Some(r);
                                if ui.selectable_label(sel, r).clicked() {
                                    self.settings.selected_round = Some(r.clone());
                                    self.settings.save(&self.settings_path);
                                }
                            }
                        });
                });
            }

            // Hotkey selector
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Hotkey:").size(11.0));
                for hk in ["F8", "F9", "F10"] {
                    if ui
                        .selectable_label(self.settings.toggle_hotkey == hk, hk)
                        .clicked()
                    {
                        self.settings.toggle_hotkey = hk.to_string();
                        self.settings.save(&self.settings_path);
                    }
                }
            });
        });
    }
}

fn render_team_column(
    ui: &mut egui::Ui,
    title: &str,
    accent: egui::Color32,
    players: &[OverlayPlayerDamage],
    max_dmg: f64,
    col_w: f32,
    row_h: f32,
) {
    ui.label(egui::RichText::new(title).size(9.5).strong().color(accent));
    let name_w = (col_w * 0.34).clamp(64.0, 110.0);
    let max_sil_w = ((col_w - name_w - 14.0) / 2.0).max(24.0);
    let max_sil_h = (row_h - 4.0).max(28.0);
    let aspect = 68.0_f32 / 82.0_f32;
    let sil_h = max_sil_h.min(max_sil_w / aspect);
    let sil_w = sil_h * aspect;

    for p in players.iter().take(5) {
        let is_top = max_dmg > 0.0 && (p.damage - max_dmg).abs() < 0.01;
        let name_color = if is_top {
            egui::Color32::from_rgb(235, 238, 244)
        } else {
            egui::Color32::from_rgb(185, 192, 204)
        };
        ui.allocate_ui_with_layout(
            egui::vec2(col_w, row_h - 2.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.vertical(|ui| {
                    ui.set_width(name_w);
                    ui.label(
                        egui::RichText::new(&p.display_name)
                            .size(10.5)
                            .color(name_color),
                    );
                    ui.label(
                        egui::RichText::new(format!("{:.0}", p.damage))
                            .size(12.0)
                            .monospace()
                            .strong()
                            .color(name_color),
                    );
                });
                draw_scaled_silhouette(
                    ui,
                    "F",
                    &p.body_hits.front_regions,
                    p.body_hits.inferred_headshots,
                    sil_w,
                    sil_h,
                );
                ui.add_space(3.0);
                draw_scaled_silhouette(ui, "B", &p.body_hits.back_regions, 0, sil_w, sil_h);
            },
        );
        let (sep_rect, _) = ui.allocate_exact_size(egui::vec2(col_w, 1.0), egui::Sense::hover());
        ui.painter()
            .rect_filled(sep_rect, 0.0, egui::Color32::from_rgb(36, 40, 48));
    }
}

fn draw_scaled_silhouette(
    ui: &mut egui::Ui,
    label: &str,
    regions: &std::collections::HashMap<String, f64>,
    headshots: usize,
    sil_w: f32,
    sil_h: f32,
) {
    let size = egui::vec2(sil_w, sil_h);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let ox = rect.min.x;
    let oy = rect.min.y;
    let sx = sil_w / 68.0_f32;
    let sy = sil_h / 82.0_f32;

    painter.text(
        egui::pos2(ox + 1.0, oy + 1.0),
        egui::Align2::LEFT_TOP,
        label,
        egui::FontId::proportional((8.5 * sy).max(7.0)),
        egui::Color32::from_rgb(110, 118, 130),
    );

    let neck = egui::Rect::from_min_size(
        egui::pos2(ox + 31.0 * sx, oy + 14.0 * sy),
        egui::vec2(6.0 * sx, 4.0 * sy),
    );
    painter.rect_filled(neck, 0.0, egui::Color32::from_rgb(44, 49, 58));

    let boxes: &[(&str, f32, f32, f32, f32)] = &[
        ("head", 26.0, 1.0, 16.0, 13.0),
        ("upper_torso", 22.0, 18.0, 24.0, 20.0),
        ("lower_torso", 24.0, 39.0, 20.0, 13.0),
        ("left_arm", 12.0, 18.0, 9.0, 28.0),
        ("right_arm", 47.0, 18.0, 9.0, 28.0),
        ("left_leg", 23.0, 53.0, 10.0, 27.0),
        ("right_leg", 35.0, 53.0, 10.0, 27.0),
    ];

    for &(name, bx, by, bw, bh) in boxes {
        let dmg = regions.get(name).copied().unwrap_or(0.0);
        let fill = if name == "head" && headshots > 0 {
            egui::Color32::from_rgb(217, 56, 56)
        } else if dmg >= 60.0 {
            egui::Color32::from_rgb(217, 56, 56)
        } else if dmg >= 30.0 {
            egui::Color32::from_rgb(184, 59, 59)
        } else if dmg > 0.0 {
            egui::Color32::from_rgb(140, 59, 59)
        } else {
            egui::Color32::from_rgb(44, 49, 58)
        };
        let r = egui::Rect::from_min_size(
            egui::pos2(ox + bx * sx, oy + by * sy),
            egui::vec2(bw * sx, bh * sy),
        );
        painter.rect_filled(r, 0.5, fill);
        let font_sz = (8.5 * sy).max(7.0);
        if dmg > 0.0 {
            painter.text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                format!("{:.0}", dmg),
                egui::FontId::monospace(font_sz),
                egui::Color32::WHITE,
            );
        } else if name == "head" && headshots > 0 {
            painter.text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                "HS",
                egui::FontId::monospace(font_sz),
                egui::Color32::WHITE,
            );
        }
    }
}

pub fn run_overlay_window(output_root: &Path, running: Arc<AtomicBool>) -> eframe::Result<()> {
    let settings_path = PathBuf::from("overlay_settings.json");
    let mut settings = OverlaySettings::load(&settings_path);
    settings.output_root = output_root.display().to_string();
    settings.save(&settings_path);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([settings.width, settings.height])
            .with_min_inner_size([500.0, 460.0])
            .with_position([settings.pos_x, settings.pos_y])
            .with_decorations(false)
            .with_transparent(true)
            .with_window_level(egui::WindowLevel::AlwaysOnTop)
            .with_resizable(true),
        ..Default::default()
    };

    eframe::run_native(
        "R6 Damage Overlay",
        options,
        Box::new(move |_cc| {
            Ok(Box::new(
                DamageOverlayApp::new(settings_path).with_running(running),
            ))
        }),
    )
}
