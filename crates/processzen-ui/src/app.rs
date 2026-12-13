use eframe::egui;
use processzen_core::ipc::{client, IpcRequest, IpcResponse};
use processzen_core::process::win32::{apply_to_pid, enumerate_processes, read_system_stats, CpuSampler};
use processzen_core::safety::{normalize_process_name, PriorityLevel};
use processzen_core::{AppConfig, ProcessSnapshot, SystemStats};
use std::time::{Duration, Instant};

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

        let mut cpu_sampler = CpuSampler::new();
        let stats = read_system_stats(&mut cpu_sampler);
        let processes = enumerate_processes();
        let (service_online, config) = fetch_service_state();

        Self {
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
                    self.status_banner = Some((
                        format!("Applied to '{process_name}' directly (Service offline: rule not persisted)"),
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
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.last_refresh.elapsed() >= Duration::from_secs(2) {
            self.stats = read_system_stats(&mut self.cpu_sampler);
            self.processes = enumerate_processes();
            self.last_refresh = Instant::now();
        }
        ctx.request_repaint_after(Duration::from_secs(2));

        egui::TopBottomPanel::top("header_bar").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading("⚡ ProcessZen Forge");
                ui.add_space(12.0);

                ui.label(format!("CPU: {:.1}%", self.stats.cpu_percent));
                ui.separator();
                ui.label(format!(
                    "RAM: {:.1} / {:.1} GB",
                    self.stats.used_ram_gb, self.stats.total_ram_gb
                ));
                ui.separator();
                ui.label(format!("Processes: {}", self.processes.len()));

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let badge_color = if self.service_online {
                        egui::Color32::from_rgb(52, 211, 153)
                    } else {
                        egui::Color32::from_rgb(248, 113, 113)
                    };
                    let badge_text = if self.service_online {
                        "● Service Active"
                    } else {
                        "● Service Offline"
                    };
                    ui.colored_label(badge_color, badge_text);

                    if self.service_online {
                        let mut enabled = self.config.enforce_enabled;
                        if ui.checkbox(&mut enabled, "Auto-Enforce").changed() {
                            if let Ok(IpcResponse::Ok { message, config }) =
                                client::send_request(&IpcRequest::SetEnforceEnabled { enabled })
                            {
                                if let Some(cfg) = config {
                                    self.config = cfg;
                                }
                                self.status_banner = Some((message, false));
                            }
                        }
                    }
                });
            });
            ui.add_space(6.0);
        });

        egui::TopBottomPanel::bottom("footer_bar").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if let Some((msg, is_err)) = &self.status_banner {
                    let color = if *is_err {
                        egui::Color32::from_rgb(248, 113, 113)
                    } else {
                        egui::Color32::from_rgb(96, 165, 250)
                    };
                    ui.colored_label(color, msg);
                } else {
                    ui.weak("Close window anytime — ProcessZen Service enforces rules in the background.");
                }
            });
            ui.add_space(4.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(self.active_tab == ActiveTab::Processes, "Processes")
                    .clicked()
                {
                    self.active_tab = ActiveTab::Processes;
                }
                if ui
                    .selectable_label(
                        self.active_tab == ActiveTab::Rules,
                        format!("Saved Rules ({})", self.config.rules.len()),
                    )
                    .clicked()
                {
                    self.active_tab = ActiveTab::Rules;
                }

                ui.separator();

                if ui.button("➕ Add Rule (.exe)").clicked() {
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

                if ui.button("🔄 Refresh").clicked() {
                    self.refresh_all();
                }
            });

            ui.separator();

            match self.active_tab {
                ActiveTab::Processes => self.render_processes_tab(ui),
                ActiveTab::Rules => self.render_rules_tab(ui),
            }
        });

        self.render_affinity_modal(ctx);
        self.render_realtime_confirm(ctx);
    }
}

impl ProcessZenForgeApp {
    fn render_processes_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("Search:");
            ui.add(
                egui::TextEdit::singleline(&mut self.search_query)
                    .hint_text("Process name or PID...")
                    .desired_width(240.0),
            );
            ui.checkbox(&mut self.hide_protected, "Hide protected OS processes");
        });
        ui.add_space(6.0);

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

        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Grid::new("process_table")
                .striped(true)
                .min_col_width(80.0)
                .show(ui, |ui| {
                    ui.strong("Process");
                    ui.strong("PID");
                    ui.strong("RAM");
                    ui.strong("Priority");
                    ui.strong("CPU Affinity");
                    ui.end_row();

                    for proc in &filtered {
                        ui.horizontal(|ui| {
                            ui.label(&proc.name);
                            if proc.is_protected {
                                ui.weak("[Protected]");
                            }
                        });
                        ui.label(proc.pid.to_string());
                        ui.label(format!("{} MB", proc.memory_mb));

                        if proc.is_protected {
                            ui.weak(proc.priority.map(|p| p.as_str()).unwrap_or("-"));
                            ui.weak("Locked");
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

                            if ui.button("Cores").clicked() {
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

    fn render_rules_tab(&mut self, ui: &mut egui::Ui) {
        let rules = self.config.rules.clone();
        if rules.is_empty() {
            ui.weak("No saved rules yet. Pick a process or click 'Add Rule (.exe)' above.");
            return;
        }

        let mut to_remove: Option<String> = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Grid::new("rules_table")
                .striped(true)
                .min_col_width(110.0)
                .show(ui, |ui| {
                    ui.strong("Process");
                    ui.strong("Priority");
                    ui.strong("Affinity Mask");
                    ui.strong("Action");
                    ui.end_row();

                    for rule in &rules {
                        ui.label(&rule.process_name);
                        ui.label(rule.priority.map(|p| p.as_str()).unwrap_or("Unchanged"));
                        ui.label(
                            rule.affinity_mask
                                .map(|m| format!("0x{m:X}"))
                                .unwrap_or_else(|| "Unchanged".to_string()),
                        );
                        if ui.button("🗑 Remove").clicked() {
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

    fn render_affinity_modal(&mut self, ctx: &egui::Context) {
        let Some(mut modal) = self.affinity_modal.take() else {
            return;
        };

        let mut keep_open = true;
        let mut apply_mask: Option<u64> = None;

        egui::Window::new(format!("CPU Affinity — {}", modal.process_name))
            .collapsible(false)
            .resizable(false)
            .open(&mut keep_open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("All").clicked() {
                        modal.cores.fill(true);
                    }
                    if ui.button("Even").clicked() {
                        for (i, c) in modal.cores.iter_mut().enumerate() {
                            *c = i % 2 == 0;
                        }
                    }
                    if ui.button("Odd").clicked() {
                        for (i, c) in modal.cores.iter_mut().enumerate() {
                            *c = i % 2 != 0;
                        }
                    }
                });
                ui.separator();

                egui::Grid::new("core_grid").num_columns(4).show(ui, |ui| {
                    for (idx, active) in modal.cores.iter_mut().enumerate() {
                        ui.checkbox(active, format!("Core {idx}"));
                        if (idx + 1) % 4 == 0 {
                            ui.end_row();
                        }
                    }
                });

                ui.separator();
                let selected_count = modal.cores.iter().filter(|&&c| c).count();
                ui.label(format!(
                    "{selected_count} of {} cores selected",
                    modal.cores.len()
                ));

                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(selected_count > 0, egui::Button::new("Apply & Save Rule"))
                        .clicked()
                    {
                        let mut mask: u64 = 0;
                        for (i, &active) in modal.cores.iter().enumerate() {
                            if active && i < 64 {
                                mask |= 1u64 << i;
                            }
                        }
                        apply_mask = Some(mask);
                    }
                    if ui.button("Cancel").clicked() {
                        apply_mask = Some(0); // sentinel to close without saving
                    }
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

        egui::Window::new("⚠️ Warning: Realtime Priority")
            .collapsible(false)
            .resizable(false)
            .open(&mut keep_open)
            .show(ctx, |ui| {
                ui.label(format!(
                    "Setting '{}' to Realtime priority can starve Windows mouse/keyboard/audio threads and freeze your PC.",
                    confirm.process_name
                ));
                ui.weak("Recommendation: Use 'High' priority for games instead.");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Use High (Safe)").clicked() {
                        self.save_and_apply_rule(
                            &confirm.process_name,
                            None,
                            Some(PriorityLevel::High),
                            confirm.pid,
                        );
                        cancelled = true;
                    }
                    if ui.button("Proceed with Realtime").clicked() {
                        confirmed = true;
                    }
                    if ui.button("Cancel").clicked() {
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

fn fetch_service_state() -> (bool, AppConfig) {
    match client::send_request(&IpcRequest::GetConfig) {
        Ok(IpcResponse::Config { config }) => (true, config),
        _ => (false, AppConfig::default()),
    }
}

fn apply_fluent_dark_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = egui::Color32::from_rgb(18, 20, 26);
    visuals.panel_fill = egui::Color32::from_rgb(18, 20, 26);
    visuals.faint_bg_color = egui::Color32::from_rgb(27, 31, 41);
    visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(35, 40, 52);
    visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(49, 57, 74);
    visuals.selection.bg_fill = egui::Color32::from_rgb(59, 130, 246);
    ctx.set_visuals(visuals);
}
