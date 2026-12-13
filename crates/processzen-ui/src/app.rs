use eframe::egui;
use processzen_core::ipc::{client, IpcRequest, IpcResponse};
use processzen_core::process::win32::{apply_to_pid, enumerate_processes, read_system_stats, CpuSampler};
use processzen_core::safety::{normalize_process_name, PriorityLevel};
use processzen_core::{AppConfig, ProcessSnapshot, SystemStats};
use std::time::{Duration, Instant};

const BG_WINDOW: egui::Color32 = egui::Color32::from_rgb(21, 21, 21); // #151515
const BG_SURFACE: egui::Color32 = egui::Color32::from_rgb(32, 32, 32); // #202020
const BG_ELEMENT: egui::Color32 = egui::Color32::from_rgb(44, 44, 44); // #2C2C2C
const BORDER_THICK: egui::Color32 = egui::Color32::from_rgb(56, 56, 56); // #383838
const TEXT_PRIMARY: egui::Color32 = egui::Color32::WHITE;
const TEXT_SECONDARY: egui::Color32 = egui::Color32::from_rgb(160, 160, 160);
const ACCENT_BLUE: egui::Color32 = egui::Color32::from_rgb(33, 150, 243); // #2196F3
const ACCENT_BLUE_TINT: egui::Color32 = egui::Color32::from_rgba_premultiplied(10, 44, 72, 200);
const ACCENT_YELLOW: egui::Color32 = egui::Color32::from_rgb(255, 193, 7); // #FFC107
const ACCENT_GREEN: egui::Color32 = egui::Color32::from_rgb(76, 175, 80); // #4CAF50
const CLOSE_RED: egui::Color32 = egui::Color32::from_rgb(232, 17, 35); // #E81123

#[derive(PartialEq, Eq)]
enum ActiveTab {
    Processes,
    Rules,
}

struct AffinityModalState {
    process_name: String,
    pid: Option<u32>,
    cores: Vec<bool>,
}

struct RealtimeConfirmState {
    process_name: String,
    pid: Option<u32>,
}

pub struct ProcessZenForgeApp {
    logo_texture: Option<egui::TextureHandle>,
    cpu_sampler: CpuSampler,
    stats: SystemStats,
    processes: Vec<ProcessSnapshot>,
    config: AppConfig,
    service_online: bool,
    last_refresh: Instant,
    search_query: String,
    hide_protected: bool,
    active_tab: ActiveTab,
    affinity_modal: Option<AffinityModalState>,
    realtime_confirm: Option<RealtimeConfirmState>,
    status_banner: Option<(String, bool)>,
}

impl ProcessZenForgeApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_fluent_dark_theme(&cc.egui_ctx);

        let logo_texture = load_logo_texture(&cc.egui_ctx);
        let mut cpu_sampler = CpuSampler::new();
        let stats = read_system_stats(&mut cpu_sampler);
        let processes = enumerate_processes();
        let (service_online, config) = fetch_service_state();

        Self {
            logo_texture,
            cpu_sampler,
            stats,
            processes,
            config,
            service_online,
            last_refresh: Instant::now(),
            search_query: String::new(),
            hide_protected: false,
            active_tab: ActiveTab::Processes,
            affinity_modal: None,
            realtime_confirm: None,
            status_banner: None,
        }
    }

    fn refresh_all(&mut self) {
        self.stats = read_system_stats(&mut self.cpu_sampler);
        self.processes = enumerate_processes();
        let (online, cfg) = fetch_service_state();
        self.service_online = online;
        if online {
            self.config = cfg;
        }
        self.last_refresh = Instant::now();
    }

    fn save_and_apply_rule(
        &mut self,
        process_name: &str,
        affinity_mask: Option<u64>,
        priority: Option<PriorityLevel>,
        apply_pid: Option<u32>,
    ) {
        if self.service_online {
            match client::send_request(&IpcRequest::UpsertRule {
                process_name: process_name.to_string(),
                affinity_mask,
                priority,
                apply_pid,
            }) {
                Ok(IpcResponse::Ok { message, config }) => {
                    if let Some(cfg) = config {
                        self.config = cfg;
                    }
                    self.refresh_all();
                    self.status_banner = Some((message, false));
                }
                Ok(IpcResponse::Error { message }) => {
                    self.status_banner = Some((message, true));
                }
                Err(e) => {
                    self.service_online = false;
                    self.status_banner = Some((e, true));
                }
                _ => {}
            }
        } else if let Some(pid) = apply_pid {
            match apply_to_pid(pid, process_name, affinity_mask, priority) {
                Ok(()) => {
                    self.refresh_all();
                    self.status_banner = Some((
                        format!("Applied to '{process_name}' directly (Service offline: rule not saved)"),
                        false,
                    ));
                }
                Err(e) => {
                    self.status_banner = Some((e.to_string(), true));
                }
            }
        }
    }
}

impl eframe::App for ProcessZenForgeApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.last_refresh.elapsed() >= Duration::from_secs(2) {
            self.stats = read_system_stats(&mut self.cpu_sampler);
            self.processes = enumerate_processes();
            self.last_refresh = Instant::now();
        }
        ctx.request_repaint_after(Duration::from_secs(2));

        let outer_frame = egui::Frame::none()
            .fill(BG_WINDOW)
            .rounding(egui::Rounding::same(28.0))
            .stroke(egui::Stroke::new(1.0_f32, BORDER_THICK))
            .inner_margin(egui::Margin::same(18.0));

        egui::CentralPanel::default()
            .frame(outer_frame)
            .show(ctx, |ui| {
                self.render_header(ctx, ui);
                ui.add_space(14.0);
                self.render_stats_cards(ui);
                ui.add_space(14.0);
                self.render_main_surface(ui);
                ui.add_space(8.0);
                self.render_footer(ui);
            });

        self.render_affinity_modal(ctx);
        self.render_realtime_confirm(ctx);
    }
}

impl ProcessZenForgeApp {
    fn render_header(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let header_resp = ui.horizontal(|ui| {
            // 1. Logo Card (matches MainWindow.xaml)
            egui::Frame::none()
                .fill(BG_SURFACE)
                .rounding(egui::Rounding::same(18.0))
                .stroke(egui::Stroke::new(1.0_f32, BORDER_THICK))
                .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if let Some(tex) = &self.logo_texture {
                            ui.image((tex.id(), egui::vec2(28.0, 28.0)));
                        }
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new("ProcessZen")
                                    .strong()
                                    .size(13.0)
                                    .color(TEXT_PRIMARY),
                            );
                            ui.label(
                                egui::RichText::new("FORGE")
                                    .strong()
                                    .size(9.5)
                                    .color(ACCENT_BLUE),
                            );
                        });
                    });
                });

            ui.add_space(6.0);

            // 2. Add Rule button
            if circle_or_pill_button(ui, "➕", "Add custom .exe rule", 44.0).clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Executable", &["exe"])
                    .pick_file()
                {
                    if let Some(name) = path.to_str() {
                        let clean = normalize_process_name(name);
                        let existing_mask = self
                            .config
                            .rules
                            .iter()
                            .find(|r| r.process_name.eq_ignore_ascii_case(&clean))
                            .and_then(|r| r.affinity_mask);
                        self.affinity_modal = Some(AffinityModalState::new(
                            clean,
                            None,
                            self.stats.logical_cores,
                            existing_mask,
                        ));
                    }
                }
            }

            // 3. Rules Tab toggle pill
            let rules_label = if self.active_tab == ActiveTab::Rules {
                format!("◀ Processes")
            } else {
                format!("Rules ({})", self.config.rules.len())
            };
            if pill_button(
                ui,
                &rules_label,
                self.active_tab == ActiveTab::Rules,
                44.0,
            )
            .clicked()
            {
                self.active_tab = if self.active_tab == ActiveTab::Processes {
                    ActiveTab::Rules
                } else {
                    ActiveTab::Processes
                };
            }

            // 4. Center Search Bar (matches MainWindow.xaml)
            let avail = (ui.available_width() - 250.0).max(180.0);
            egui::Frame::none()
                .fill(BG_SURFACE)
                .rounding(egui::Rounding::same(18.0))
                .stroke(egui::Stroke::new(1.0_f32, BORDER_THICK))
                .inner_margin(egui::Margin::symmetric(14.0, 9.0))
                .show(ui, |ui| {
                    ui.set_width(avail);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("🔍").size(15.0).color(TEXT_SECONDARY));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.search_query)
                                .hint_text("Type a name or PID...")
                                .frame(false)
                                .desired_width((avail - 55.0).max(100.0)),
                        );
                        if !self.search_query.is_empty()
                            && ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("✕").size(12.0).color(TEXT_PRIMARY),
                                    )
                                    .fill(BG_ELEMENT)
                                    .rounding(egui::Rounding::same(12.0)),
                                )
                                .clicked()
                        {
                            self.search_query.clear();
                        }
                    });
                });

            // 5. Right controls: Refresh, Minimize, Close
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Close button with red hover
                let close_btn = egui::Button::new(
                    egui::RichText::new("✕").size(15.0).color(TEXT_PRIMARY),
                )
                .min_size(egui::vec2(42.0, 42.0))
                .rounding(egui::Rounding::same(21.0))
                .stroke(egui::Stroke::new(1.0_f32, BORDER_THICK))
                .fill(BG_SURFACE);

                let close_resp = ui.add(close_btn);
                if close_resp.hovered() {
                    ui.painter().rect_filled(
                        close_resp.rect,
                        egui::Rounding::same(21.0),
                        CLOSE_RED,
                    );
                    ui.painter().text(
                        close_resp.rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "✕",
                        egui::FontId::proportional(15.0),
                        TEXT_PRIMARY,
                    );
                }
                if close_resp.clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }

                // Minimize button
                if circle_or_pill_button(ui, "—", "Minimize", 42.0).clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }

                // Refresh button
                if circle_or_pill_button(ui, "🔄", "Refresh process list", 42.0).clicked() {
                    self.refresh_all();
                }
            });
        });

        // Allow dragging the frameless window from empty header space
        let drag_rect = header_resp.response.rect;
        let drag_id = ui.make_persistent_id("window_drag_area");
        let drag_resp = ui.interact(drag_rect, drag_id, egui::Sense::drag());
        if drag_resp.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
    }

    fn render_stats_cards(&self, ui: &mut egui::Ui) {
        let gap = 14.0;
        let card_width = ((ui.available_width() - gap * 2.0) / 3.0).max(160.0);

        ui.horizontal(|ui| {
            stat_card(
                ui,
                card_width,
                ACCENT_BLUE,
                &format!("{:.2} %", self.stats.cpu_percent),
                "CPU USAGE",
            );
            ui.add_space(gap);
            stat_card(
                ui,
                card_width,
                ACCENT_YELLOW,
                &format!("{:.2} GB", self.stats.used_ram_gb),
                &format!("MEMORY (OF {:.0} GB)", self.stats.total_ram_gb),
            );
            ui.add_space(gap);
            stat_card(
                ui,
                card_width,
                ACCENT_GREEN,
                &format!("{}", self.processes.len()),
                "PROCESSES",
            );
        });
    }

    fn render_main_surface(&mut self, ui: &mut egui::Ui) {
        let avail_h = (ui.available_height() - 32.0).max(200.0);
        egui::Frame::none()
            .fill(BG_SURFACE)
            .rounding(egui::Rounding::same(20.0))
            .stroke(egui::Stroke::new(1.0_f32, BORDER_THICK))
            .inner_margin(egui::Margin::same(16.0))
            .show(ui, |ui| {
                ui.set_min_height(avail_h);
                ui.set_max_height(avail_h);

                // Sub-toolbar inside card
                ui.horizontal(|ui| {
                    let title = match self.active_tab {
                        ActiveTab::Processes => "Running Processes",
                        ActiveTab::Rules => "Saved Auto-Enforce Rules",
                    };
                    ui.label(egui::RichText::new(title).strong().size(15.0).color(TEXT_PRIMARY));

                    if self.active_tab == ActiveTab::Processes {
                        ui.add_space(12.0);
                        ui.checkbox(&mut self.hide_protected, "Hide OS protected");
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (dot_color, svc_text) = if self.service_online {
                            if self.config.enforce_enabled {
                                (ACCENT_GREEN, "Service: Auto-Enforce ON")
                            } else {
                                (ACCENT_YELLOW, "Service: Paused")
                            }
                        } else {
                            (CLOSE_RED, "Service: Offline")
                        };

                        if self.service_online {
                            let mut enabled = self.config.enforce_enabled;
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(format!("● {svc_text}"))
                                            .size(12.0)
                                            .color(dot_color),
                                    )
                                    .fill(BG_ELEMENT)
                                    .rounding(egui::Rounding::same(14.0)),
                                )
                                .on_hover_text("Click to toggle background Auto-Enforce")
                                .clicked()
                            {
                                enabled = !enabled;
                                if let Ok(IpcResponse::Ok { message, config }) =
                                    client::send_request(&IpcRequest::SetEnforceEnabled { enabled })
                                {
                                    if let Some(cfg) = config {
                                        self.config = cfg;
                                    }
                                    self.status_banner = Some((message, false));
                                }
                            }
                        } else {
                            ui.colored_label(dot_color, format!("● {svc_text}"));
                        }
                    });
                });

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(4.0);

                match self.active_tab {
                    ActiveTab::Processes => self.render_processes_table(ui),
                    ActiveTab::Rules => self.render_rules_table(ui),
                }
            });
    }

    fn render_processes_table(&mut self, ui: &mut egui::Ui) {
        let query = self.search_query.trim().to_ascii_lowercase();
        let filtered: Vec<ProcessSnapshot> = self
            .processes
            .iter()
            .filter(|p| {
                if self.hide_protected && p.is_protected {
                    return false;
                }
                if query.is_empty() {
                    return true;
                }
                p.name.to_ascii_lowercase().contains(&query) || p.pid.to_string().contains(&query)
            })
            .cloned()
            .collect();

        let mut pending_priority: Option<(String, u32, PriorityLevel)> = None;
        let mut pending_affinity: Option<ProcessSnapshot> = None;

        let col_w = ui.available_width();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("process_table")
                .striped(true)
                .min_col_width(80.0)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    ui.set_min_width(col_w - 16.0);
                    ui.label(egui::RichText::new("PROCESS").strong().size(11.5).color(TEXT_SECONDARY));
                    ui.label(egui::RichText::new("PID").strong().size(11.5).color(TEXT_SECONDARY));
                    ui.label(egui::RichText::new("MEMORY").strong().size(11.5).color(TEXT_SECONDARY));
                    ui.label(egui::RichText::new("PRIORITY").strong().size(11.5).color(TEXT_SECONDARY));
                    ui.label(egui::RichText::new("CPU AFFINITY").strong().size(11.5).color(TEXT_SECONDARY));
                    ui.end_row();

                    for proc in &filtered {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(&proc.name).color(TEXT_PRIMARY));
                            if proc.is_protected {
                                ui.label(
                                    egui::RichText::new("OS")
                                        .size(10.0)
                                        .color(TEXT_SECONDARY),
                                );
                            }
                        });
                        ui.label(egui::RichText::new(proc.pid.to_string()).color(TEXT_SECONDARY));
                        ui.label(egui::RichText::new(format!("{} MB", proc.memory_mb)).color(TEXT_PRIMARY));

                        if proc.is_protected {
                            ui.label(
                                egui::RichText::new(
                                    proc.priority.map(|p| p.as_str()).unwrap_or("-"),
                                )
                                .color(TEXT_SECONDARY),
                            );
                            ui.label(egui::RichText::new("Protected").color(TEXT_SECONDARY));
                        } else {
                            let current = proc.priority.unwrap_or(PriorityLevel::Normal);
                            let mut selected = current;
                            egui::ComboBox::from_id_salt(("prio", proc.pid))
                                .selected_text(current.as_str())
                                .show_ui(ui, |ui| {
                                    for &level in PriorityLevel::ALL {
                                        if ui
                                            .selectable_value(&mut selected, level, level.as_str())
                                            .clicked()
                                            && level != current
                                        {
                                            pending_priority =
                                                Some((proc.name.clone(), proc.pid, level));
                                        }
                                    }
                                });

                            if ui
                                .add(
                                    egui::Button::new("Set Cores")
                                        .fill(BG_ELEMENT)
                                        .stroke(egui::Stroke::new(1.0_f32, BORDER_THICK))
                                        .rounding(egui::Rounding::same(14.0)),
                                )
                                .clicked()
                            {
                                pending_affinity = Some(proc.clone());
                            }
                        }
                        ui.end_row();
                    }
                });
        });

        if let Some((name, pid, prio)) = pending_priority {
            if prio.is_dangerous() {
                self.realtime_confirm = Some(RealtimeConfirmState {
                    process_name: name,
                    pid: Some(pid),
                });
            } else {
                self.save_and_apply_rule(&name, None, Some(prio), Some(pid));
            }
        }

        if let Some(proc) = pending_affinity {
            self.affinity_modal = Some(AffinityModalState::new(
                proc.name,
                Some(proc.pid),
                self.stats.logical_cores,
                proc.affinity_mask,
            ));
        }
    }

    fn render_rules_table(&mut self, ui: &mut egui::Ui) {
        let rules = self.config.rules.clone();
        if rules.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label(
                    egui::RichText::new(
                        "No saved rules yet. Pick a process or click ➕ Add Rule (.exe) above.",
                    )
                    .color(TEXT_SECONDARY),
                );
            });
            return;
        }

        let mut to_remove: Option<String> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("rules_table")
                .striped(true)
                .min_col_width(120.0)
                .spacing([14.0, 8.0])
                .show(ui, |ui| {
                    ui.label(egui::RichText::new("PROCESS").strong().size(11.5).color(TEXT_SECONDARY));
                    ui.label(egui::RichText::new("PRIORITY").strong().size(11.5).color(TEXT_SECONDARY));
                    ui.label(egui::RichText::new("AFFINITY MASK").strong().size(11.5).color(TEXT_SECONDARY));
                    ui.label(egui::RichText::new("ACTION").strong().size(11.5).color(TEXT_SECONDARY));
                    ui.end_row();

                    for rule in &rules {
                        ui.label(&rule.process_name);
                        ui.label(rule.priority.map(|p| p.as_str()).unwrap_or("Unchanged"));
                        ui.label(
                            rule.affinity_mask
                                .map(|m| format!("0x{m:X}"))
                                .unwrap_or_else(|| "Unchanged".to_string()),
                        );
                        if ui
                            .add(
                                egui::Button::new("Remove")
                                    .fill(BG_ELEMENT)
                                    .rounding(egui::Rounding::same(14.0)),
                            )
                            .clicked()
                        {
                            to_remove = Some(rule.process_name.clone());
                        }
                        ui.end_row();
                    }
                });
        });

        if let Some(name) = to_remove {
            if let Ok(IpcResponse::Ok { message, config }) =
                client::send_request(&IpcRequest::RemoveRule { process_name: name })
            {
                if let Some(cfg) = config {
                    self.config = cfg;
                }
                self.status_banner = Some((message, false));
            }
        }
    }

    fn render_footer(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if let Some((msg, is_err)) = &self.status_banner {
                let color = if *is_err { CLOSE_RED } else { ACCENT_BLUE };
                ui.colored_label(color, msg);
            } else {
                ui.label(
                    egui::RichText::new(
                        "Close anytime while gaming — ProcessZen Service enforces your rules in the background.",
                    )
                    .size(11.5)
                    .color(TEXT_SECONDARY),
                );
            }
        });
    }

    fn render_affinity_modal(&mut self, ctx: &egui::Context) {
        let Some(mut modal) = self.affinity_modal.take() else {
            return;
        };

        let mut keep_open = true;
        let mut apply_mask: Option<u64> = None;

        egui::Window::new(format!("Configure cores for {}", modal.process_name))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .frame(
                egui::Frame::none()
                    .fill(BG_WINDOW)
                    .rounding(egui::Rounding::same(24.0))
                    .stroke(egui::Stroke::new(1.0_f32, BORDER_THICK))
                    .inner_margin(egui::Margin::same(20.0)),
            )
            .open(&mut keep_open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if pill_button(ui, "All", false, 32.0).clicked() {
                        modal.cores.fill(true);
                    }
                    if pill_button(ui, "Even", false, 32.0).clicked() {
                        for (i, c) in modal.cores.iter_mut().enumerate() {
                            *c = i % 2 == 0;
                        }
                    }
                    if pill_button(ui, "Odd", false, 32.0).clicked() {
                        for (i, c) in modal.cores.iter_mut().enumerate() {
                            *c = i % 2 != 0;
                        }
                    }
                });

                ui.add_space(12.0);

                // Core Tile Cards matching AffinityWindow.xaml!
                let cols = if modal.cores.len() > 16 { 6 } else { 4 };
                egui::Grid::new("core_tile_grid")
                    .spacing([10.0, 10.0])
                    .show(ui, |ui| {
                        for (idx, active) in modal.cores.iter_mut().enumerate() {
                            if core_tile_card(ui, idx, *active).clicked() {
                                *active = !*active;
                            }
                            if (idx + 1) % cols == 0 {
                                ui.end_row();
                            }
                        }
                    });

                ui.add_space(14.0);

                let selected_count = modal.cores.iter().filter(|&&c| c).count();
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "{selected_count} of {} cores selected",
                            modal.cores.len()
                        ))
                        .color(TEXT_SECONDARY),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let apply_btn = egui::Button::new(
                            egui::RichText::new("Apply & Save Rule")
                                .strong()
                                .color(TEXT_PRIMARY),
                        )
                        .min_size(egui::vec2(140.0, 36.0))
                        .fill(if selected_count > 0 {
                            ACCENT_BLUE
                        } else {
                            BG_ELEMENT
                        })
                        .rounding(egui::Rounding::same(18.0));

                        if ui.add_enabled(selected_count > 0, apply_btn).clicked() {
                            let mut mask: u64 = 0;
                            for (i, &active) in modal.cores.iter().enumerate() {
                                if active && i < 64 {
                                    mask |= 1u64 << i;
                                }
                            }
                            apply_mask = Some(mask);
                        }

                        if pill_button(ui, "Cancel", false, 36.0).clicked() {
                            apply_mask = Some(0);
                        }
                    });
                });
            });

        if let Some(mask) = apply_mask {
            if mask > 0 {
                self.save_and_apply_rule(&modal.process_name, Some(mask), None, modal.pid);
            }
        } else if keep_open {
            self.affinity_modal = Some(modal);
        }
    }

    fn render_realtime_confirm(&mut self, ctx: &egui::Context) {
        let Some(confirm) = self.realtime_confirm.take() else {
            return;
        };

        let mut keep_open = true;
        let mut confirmed = false;
        let mut cancelled = false;

        egui::Window::new("⚠ Realtime Priority Warning")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .frame(
                egui::Frame::none()
                    .fill(BG_WINDOW)
                    .rounding(egui::Rounding::same(22.0))
                    .stroke(egui::Stroke::new(1.0_f32, BORDER_THICK))
                    .inner_margin(egui::Margin::same(18.0)),
            )
            .open(&mut keep_open)
            .show(ctx, |ui| {
                ui.label(format!(
                    "Setting '{}' to Realtime priority can starve Windows input/audio threads and freeze your PC.",
                    confirm.process_name
                ));
                ui.label(
                    egui::RichText::new("Recommendation: Use 'High' priority for games instead.")
                        .color(TEXT_SECONDARY),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new("Use High (Safe)").strong())
                                .fill(ACCENT_BLUE)
                                .rounding(egui::Rounding::same(16.0)),
                        )
                        .clicked()
                    {
                        self.save_and_apply_rule(
                            &confirm.process_name,
                            None,
                            Some(PriorityLevel::High),
                            confirm.pid,
                        );
                        cancelled = true;
                    }
                    if pill_button(ui, "Proceed with Realtime", false, 32.0).clicked() {
                        confirmed = true;
                    }
                    if pill_button(ui, "Cancel", false, 32.0).clicked() {
                        cancelled = true;
                    }
                });
            });

        if confirmed {
            self.save_and_apply_rule(
                &confirm.process_name,
                None,
                Some(PriorityLevel::Realtime),
                confirm.pid,
            );
        } else if !cancelled && keep_open {
            self.realtime_confirm = Some(confirm);
        }
    }
}

impl AffinityModalState {
    fn new(process_name: String, pid: Option<u32>, core_count: usize, initial_mask: Option<u64>) -> Self {
        let count = core_count.clamp(1, 64);
        let mask = initial_mask.filter(|&m| m > 0).unwrap_or(u64::MAX);
        let cores = (0..count).map(|i| (mask & (1u64 << i)) != 0).collect();
        Self {
            process_name,
            pid,
            cores,
        }
    }
}

fn stat_card(
    ui: &mut egui::Ui,
    width: f32,
    bar_color: egui::Color32,
    value: &str,
    label: &str,
) {
    egui::Frame::none()
        .fill(BG_SURFACE)
        .rounding(egui::Rounding::same(20.0))
        .stroke(egui::Stroke::new(1.0_f32, BORDER_THICK))
        .inner_margin(egui::Margin::symmetric(18.0, 14.0))
        .show(ui, |ui| {
            ui.set_min_width(width - 38.0);
            ui.set_max_width(width - 38.0);
            ui.set_height(56.0);
            ui.horizontal(|ui| {
                // Vertical accent bar (matches MainWindow.xaml)
                let (rect, _) = ui.allocate_exact_size(egui::vec2(6.0, 42.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, egui::Rounding::same(3.0), bar_color);
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new(value).strong().size(24.0).color(TEXT_PRIMARY));
                    ui.label(
                        egui::RichText::new(label)
                            .strong()
                            .size(11.0)
                            .color(TEXT_SECONDARY),
                    );
                });
            });
        });
}

fn core_tile_card(ui: &mut egui::Ui, core_idx: usize, active: bool) -> egui::Response {
    let size = egui::vec2(96.0, 78.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());

    let fill = if active {
        ACCENT_BLUE_TINT
    } else if resp.hovered() {
        BG_ELEMENT
    } else {
        BG_SURFACE
    };
    let stroke = if active {
        egui::Stroke::new(1.5_f32, ACCENT_BLUE)
    } else {
        egui::Stroke::new(1.0_f32, BORDER_THICK)
    };

    let painter = ui.painter();
    painter.rect(rect, egui::Rounding::same(18.0), fill, stroke);

    painter.text(
        egui::pos2(rect.center().x, rect.top() + 20.0),
        egui::Align2::CENTER_CENTER,
        "CORE",
        egui::FontId::proportional(10.0),
        TEXT_SECONDARY,
    );
    painter.text(
        egui::pos2(rect.center().x, rect.center().y + 10.0),
        egui::Align2::CENTER_CENTER,
        format!("{core_idx}"),
        egui::FontId::proportional(22.0),
        if active { TEXT_PRIMARY } else { TEXT_SECONDARY },
    );

    if active {
        let badge_center = egui::pos2(rect.right() - 15.0, rect.top() + 15.0);
        painter.circle_filled(badge_center, 8.0, ACCENT_BLUE);
        painter.text(
            badge_center,
            egui::Align2::CENTER_CENTER,
            "✓",
            egui::FontId::proportional(11.0),
            TEXT_PRIMARY,
        );
    }

    resp
}

fn circle_or_pill_button(
    ui: &mut egui::Ui,
    text: &str,
    tooltip: &str,
    size: f32,
) -> egui::Response {
    ui.add(
        egui::Button::new(egui::RichText::new(text).size(15.0).color(TEXT_PRIMARY))
            .min_size(egui::vec2(size, size))
            .fill(BG_SURFACE)
            .stroke(egui::Stroke::new(1.0_f32, BORDER_THICK))
            .rounding(egui::Rounding::same(size / 2.0)),
    )
    .on_hover_text(tooltip)
}

fn pill_button(ui: &mut egui::Ui, text: &str, active: bool, height: f32) -> egui::Response {
    ui.add(
        egui::Button::new(egui::RichText::new(text).size(13.0).color(TEXT_PRIMARY))
            .min_size(egui::vec2(72.0, height))
            .fill(if active { ACCENT_BLUE } else { BG_SURFACE })
            .stroke(egui::Stroke::new(1.0_f32, if active { ACCENT_BLUE } else { BORDER_THICK }))
            .rounding(egui::Rounding::same(height / 2.0)),
    )
}

fn load_logo_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let bytes = include_bytes!("../../../assets/ProcessZen.png");
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color_image = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture("processzen_logo", color_image, egui::TextureOptions::LINEAR))
}

fn fetch_service_state() -> (bool, AppConfig) {
    match client::send_request(&IpcRequest::GetConfig) {
        Ok(IpcResponse::Config { config }) => (true, config),
        _ => (false, AppConfig::default()),
    }
}

fn apply_fluent_dark_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = BG_WINDOW;
    visuals.panel_fill = BG_WINDOW;
    visuals.faint_bg_color = BG_ELEMENT;
    visuals.widgets.inactive.bg_fill = BG_ELEMENT;
    visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(58, 58, 58);
    visuals.selection.bg_fill = ACCENT_BLUE;
    ctx.set_visuals(visuals);
}
