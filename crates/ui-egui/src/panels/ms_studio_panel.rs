//! Native right-hand dockable MS Studio Panel (`window.panel.msStudio`).
//!
//! Clean original implementation (MIT / Apache-2.0) connecting non-blockingly to the
//! local `ms-photocraft-studio` backend (`http://127.0.0.1:8080`) while keeping the
//! PhotoCraft control server (`--control 7878`) and external MCP agents 100% open.

pub(crate) mod arabic;
pub(crate) mod http_worker;
pub(crate) mod models;
mod ui_tabs;

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use serde_json::{Value, json};

use crate::PhotocraftApp;
use arabic::shape_arabic;
use http_worker::HttpWorker;
use models::{BrainData, ChatMessage, ChatPreset, ConnectionConfig, HealthStatus, StudioTab, WorkerEvent, WorkerRequest, default_chat_presets};

/// The panel's stable id in the dock and `window.panel.*` commands.
pub(crate) const PANEL: &str = "msStudio";

/// Runtime UI state for the MS Studio Panel.
pub(crate) struct MsStudioState {
    pub(crate) tab: StudioTab,
    pub(crate) config: ConnectionConfig,
    pub(crate) studio_online: bool,
    pub(crate) control_online: bool,
    pub(crate) health: HealthStatus,
    pub(crate) brain: BrainData,
    pub(crate) presets: Vec<ChatPreset>,
    pub(crate) messages: Vec<ChatMessage>,
    pub(crate) chat_input: String,
    pub(crate) filter_query: String,
    pub(crate) active_brand: String,
    pub(crate) project_slug: String,
    pub(crate) design_md: String,
    pub(crate) reference_path: String,
    pub(crate) reference_analysis: Option<Value>,
    pub(crate) reference_swatches: Vec<String>,
    pub(crate) taste_recipe_name: String,
    pub(crate) taste_lesson_text: String,
    pub(crate) show_ref_input: bool,
    pub(crate) show_design_editor: bool,
    pub(crate) show_taste_form: bool,
    pub(crate) status_banner: Option<(bool, String)>,
    pub(crate) busy: bool,
    pub(crate) revision: u64,
    worker: Option<HttpWorker>,
    initial_sync_sent: bool,
}

impl Default for MsStudioState {
    fn default() -> Self {
        Self {
            tab: StudioTab::Chat,
            config: ConnectionConfig::initial(),
            studio_online: false,
            control_online: false,
            health: HealthStatus::default(),
            brain: BrainData::default(),
            presets: default_chat_presets(),
            messages: Vec::new(),
            chat_input: String::new(),
            filter_query: String::new(),
            active_brand: String::new(),
            project_slug: "default".to_owned(),
            design_md: String::new(),
            reference_path: String::new(),
            reference_analysis: None,
            reference_swatches: Vec::new(),
            taste_recipe_name: String::new(),
            taste_lesson_text: String::new(),
            show_ref_input: false,
            show_design_editor: false,
            show_taste_form: false,
            status_banner: None,
            busy: false,
            revision: 0,
            worker: None,
            initial_sync_sent: false,
        }
    }
}

impl MsStudioState {
    pub(crate) fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    fn ensure_worker(&mut self, ctx: &egui::Context) {
        if self.worker.is_none() {
            self.worker = Some(HttpWorker::spawn(ctx.clone()));
        }
    }

    pub(crate) fn dispatch_worker(&mut self, request: WorkerRequest) {
        if let Some(worker) = &self.worker {
            self.busy = true;
            worker.send(request);
            self.bump();
        }
    }

    pub(crate) fn request_sync(&mut self) {
        self.dispatch_worker(WorkerRequest::SyncAll { studio_url: self.config.studio_url.clone(), control_port: self.config.control_port });
    }

    pub(crate) fn send_chat(&mut self) {
        let prompt = self.chat_input.trim().to_owned();
        if prompt.is_empty() {
            return;
        }
        self.chat_input.clear();
        self.messages.push(ChatMessage { role: "user".to_owned(), content: prompt, tool_trace: Vec::new() });
        let api_messages: Vec<Value> = self.messages.iter().map(|m| json!({ "role": m.role, "content": m.content })).collect();
        let mut payload = json!({
            "engine": self.config.engine.as_api_str(),
            "provider": self.config.provider,
            "model": self.config.model,
            "baseUrl": self.config.base_url,
            "apiKey": self.config.api_key,
            "opencodeUrl": self.config.opencode_url,
            "projectSlug": self.project_slug,
            "designMd": self.design_md,
            "messages": api_messages,
        });
        if let Some(ref_data) = &self.reference_analysis {
            payload["referenceAnalysis"] = ref_data.clone();
        }
        self.dispatch_worker(WorkerRequest::SendChat { studio_url: self.config.studio_url.clone(), payload });
    }

    pub(crate) fn request_analyze_reference(&mut self) {
        self.dispatch_worker(WorkerRequest::AnalyzeReference { studio_url: self.config.studio_url.clone(), file_path: self.reference_path.clone() });
    }

    pub(crate) fn request_load_design(&mut self) {
        self.dispatch_worker(WorkerRequest::LoadDesignMd { studio_url: self.config.studio_url.clone(), project_slug: self.project_slug.clone() });
    }

    pub(crate) fn request_save_design(&mut self) {
        self.dispatch_worker(WorkerRequest::SaveDesignMd {
            studio_url: self.config.studio_url.clone(),
            project_slug: self.project_slug.clone(),
            content: self.design_md.clone(),
        });
    }

    pub(crate) fn request_save_taste(&mut self) {
        let brand = if self.active_brand.trim().is_empty() { "dark_emerald_neon" } else { self.active_brand.trim() };
        let project = if self.project_slug.trim().is_empty() { "studio_workspace" } else { self.project_slug.trim() };
        let lesson = self.taste_lesson_text.trim();
        let payload = json!({
            "recipeName": self.taste_recipe_name.trim(),
            "description": lesson,
            "lessonText": lesson,
            "projectSlug": project,
            "brandProfile": brand,
            "designMdUpdate": self.design_md.trim(),
            "steps": [{ "tool": "get_state", "params": {} }],
        });
        self.dispatch_worker(WorkerRequest::SaveTaste { studio_url: self.config.studio_url.clone(), payload });
    }

    fn apply_event(&mut self, event: WorkerEvent) {
        self.busy = false;
        match event {
            WorkerEvent::SyncComplete { studio_online, control_online, health, brain, presets, error } => {
                self.studio_online = studio_online;
                self.control_online = control_online;
                if let Some(h) = health {
                    self.health = h;
                }
                if let Some(b) = brain {
                    self.brain = b;
                }
                if let Some(p) = presets
                    && !p.is_empty()
                {
                    self.presets = p;
                }
                if let Some(err) = error {
                    self.status_banner = Some((false, err));
                } else if studio_online {
                    self.status_banner = Some((true, format!("Connected ({} tools)", self.health.tool_count)));
                }
            }
            WorkerEvent::ChatReply { ok, reply, tool_trace, preflight_note } => {
                let mut content = reply;
                if let Some(note) = preflight_note
                    && !note.is_empty()
                {
                    content = format!("{content}\n\n[preflight] {note}");
                }
                self.messages.push(ChatMessage { role: "assistant".to_owned(), content, tool_trace });
                if !ok {
                    self.status_banner = Some((false, "Chat request returned an error".to_owned()));
                }
            }
            WorkerEvent::McpResult { label, ok, summary } => {
                self.status_banner = Some((ok, if ok { format!("OK: {label}") } else { summary }));
            }
            WorkerEvent::ReferenceAnalyzed { ok, summary, raw_data, swatches } => {
                self.reference_analysis = raw_data;
                self.reference_swatches = swatches;
                self.status_banner = Some((ok, summary));
            }
            WorkerEvent::DesignLoaded { project_slug, ok, content, error } => {
                if ok {
                    self.design_md = content;
                    self.status_banner = Some((true, format!("Loaded DESIGN.md ({project_slug})")));
                } else if let Some(err) = error {
                    self.status_banner = Some((false, err));
                }
            }
            WorkerEvent::DesignSaved { ok, message } | WorkerEvent::TasteSaved { ok, message } => {
                self.status_banner = Some((ok, message));
                if ok {
                    self.request_sync();
                }
            }
        }
        self.bump();
    }
}

/// Polls background worker updates each frame without blocking the canvas.
pub(crate) fn tick(app: &mut PhotocraftApp, ctx: &egui::Context) {
    let state = &mut app.ms_studio;
    let Some(worker) = &state.worker else {
        return;
    };
    let events = worker.drain();
    let had_events = !events.is_empty();
    for event in events {
        state.apply_event(event);
    }
    if had_events || state.busy {
        ctx.request_repaint();
    }
}

/// Renders the MS Studio Panel inside its right-hand dock slot.
pub(crate) fn body(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    let state = &mut app.ms_studio;
    state.ensure_worker(ui.ctx());
    if !state.initial_sync_sent && !cfg!(target_arch = "wasm32") {
        state.initial_sync_sent = true;
        state.request_sync();
    }

    ui.vertical(|ui| {
        draw_header(state, ui);
        if !state.studio_online && !cfg!(target_arch = "wasm32") {
            draw_offline_notice(state, ui);
        } else if let Some((ok, text)) = &state.status_banner {
            let color = if *ok { egui::Color32::from_rgb(120, 220, 155) } else { egui::Color32::from_rgb(245, 130, 120) };
            ui.colored_label(color, shape_arabic(text));
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            tab_button(ui, &mut state.tab, StudioTab::Chat, "المحادثة");
            tab_button(ui, &mut state.tab, StudioTab::Recipes, "الوصفات");
            tab_button(ui, &mut state.tab, StudioTab::Palettes, "الألوان");
            tab_button(ui, &mut state.tab, StudioTab::Settings, "الإعدادات");
        });
        ui.separator();
        match state.tab {
            StudioTab::Chat => ui_tabs::draw_chat_tab(state, ui),
            StudioTab::Recipes => ui_tabs::draw_recipes_tab(state, ui),
            StudioTab::Palettes => ui_tabs::draw_palettes_tab(state, ui),
            StudioTab::Settings => ui_tabs::draw_settings_tab(state, ui),
        }
    });
}

fn draw_header(state: &mut MsStudioState, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.strong("MS Studio Panel");
        if state.busy {
            ui.spinner();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let badge = if state.studio_online { shape_arabic("متصل 8080") } else { shape_arabic("غير متصل 8080") };
            let color = if state.studio_online { egui::Color32::from_rgb(46, 204, 113) } else { egui::Color32::from_rgb(231, 76, 60) };
            ui.colored_label(color, badge);
        });
    });
}

fn draw_offline_notice(state: &mut MsStudioState, ui: &mut egui::Ui) {
    egui::Frame::new().fill(egui::Color32::from_rgb(66, 36, 36)).corner_radius(egui::CornerRadius::same(5)).inner_margin(egui::Margin::same(6)).show(
        ui,
        |ui| {
            ui.set_width(ui.available_width());
            ui.colored_label(
                egui::Color32::from_rgb(255, 195, 185),
                shape_arabic("خادم الاستوديو على 127.0.0.1:8080 غير متاح حالياً — شغّل launch-photocraft-mcp.bat"),
            );
            if ui.small_button(shape_arabic("إعادة المحاولة")).clicked() {
                state.request_sync();
            }
        },
    );
}

fn tab_button(ui: &mut egui::Ui, active: &mut StudioTab, target: StudioTab, arabic_label: &str) {
    if ui.selectable_label(*active == target, shape_arabic(arabic_label)).clicked() {
        *active = target;
    }
}

/// Content version hash so the dock repaints live when panel state updates.
pub(crate) fn version(app: &PhotocraftApp, ctx: &egui::Context) -> u64 {
    let state = &app.ms_studio;
    let mut hasher = DefaultHasher::new();
    state.tab.hash(&mut hasher);
    state.studio_online.hash(&mut hasher);
    state.control_online.hash(&mut hasher);
    state.busy.hash(&mut hasher);
    state.revision.hash(&mut hasher);
    state.messages.len().hash(&mut hasher);
    state.chat_input.len().hash(&mut hasher);
    state.filter_query.len().hash(&mut hasher);
    state.design_md.len().hash(&mut hasher);
    state.reference_path.len().hash(&mut hasher);
    if state.busy {
        ctx.cumulative_pass_nr().hash(&mut hasher);
    }
    hasher.finish()
}
