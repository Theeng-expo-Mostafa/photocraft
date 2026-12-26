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
use models::{
    AssetItem, BrainData, ChatMessage, ChatPreset, ConnectionConfig, ExtensionAction, ExtensionActionKind, ExtensionStatus, HealthStatus, McpServerConfig,
    StudioTab, WorkerEvent, WorkerRequest, default_chat_presets,
};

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
    asset_form: ui_tabs::AssetForm,
    assets: Vec<AssetItem>,
    settings_form: ui_tabs::SettingsForm,
    mcp_servers: Vec<McpServerConfig>,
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
            asset_form: ui_tabs::AssetForm::default(),
            assets: Vec::new(),
            settings_form: ui_tabs::SettingsForm::default(),
            mcp_servers: Vec::new(),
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
        if self.busy {
            return;
        }
        if let Some(worker) = &self.worker {
            self.busy = worker.send(request);
            if !self.busy {
                self.status_banner = Some((false, "تعذّر تشغيل اتصال الاستوديو".to_owned()));
            }
            self.bump();
        }
    }

    fn dispatch_extension(&mut self, action: ExtensionAction) {
        self.dispatch_worker(WorkerRequest::Extension { studio_url: self.config.studio_url.clone(), action });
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
        self.messages.push(ChatMessage { role: "user".to_owned(), content: prompt, tool_trace: Vec::new(), router: String::new(), assets: Vec::new() });
        let api_messages: Vec<Value> = self.messages.iter().map(|m| json!({ "role": m.role, "content": m.content })).collect();
        let mut payload = json!({
            "engine": self.config.engine.as_api_str(),
            "provider": self.config.provider,
            "model": self.config.model,
            "baseUrl": self.config.base_url,
            "apiKey": self.config.api_key,
            "opencodeUrl": self.config.opencode_url,
            "providerProfile": self.settings_form.profile(),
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
                    self.status_banner = None;
                }
            }
            WorkerEvent::ChatReply { ok, reply, tool_trace, router, assets, preflight_note } => {
                let mut content = reply;
                if let Some(note) = preflight_note
                    && !note.is_empty()
                {
                    content = format!("{content}\n\n[preflight] {note}");
                }
                self.messages.push(ChatMessage { role: "assistant".to_owned(), content, tool_trace, router, assets });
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
            WorkerEvent::ExtensionResult { action, status, data, message } => self.apply_extension_result(action, status, data, message),
            WorkerEvent::DesignSaved { ok, message } | WorkerEvent::TasteSaved { ok, message } => {
                self.status_banner = Some((ok, message));
                if ok {
                    self.request_sync();
                }
            }
        }
        self.bump();
    }

    fn apply_extension_result(&mut self, action: ExtensionActionKind, status: ExtensionStatus, data: Option<Value>, message: String) {
        if status != ExtensionStatus::Ok {
            if action == ExtensionActionKind::ListMcpServers
                && let Some(servers) = data.and_then(|data| read_list(data, &["servers", "mcpServers"]))
            {
                self.mcp_servers = servers;
            }
            self.status_banner = Some((false, message));
            return;
        }
        let changed = match action {
            ExtensionActionKind::SearchAssets => data
                .and_then(|data| read_list(data, &["assets", "results"]))
                .map(|assets| {
                    self.assets = assets;
                })
                .is_some(),
            ExtensionActionKind::ListMcpServers => data
                .and_then(|data| read_list(data, &["servers", "mcpServers"]))
                .map(|servers| {
                    self.mcp_servers = servers;
                })
                .is_some(),
            ExtensionActionKind::AddMcpServer | ExtensionActionKind::DeleteMcpServer | ExtensionActionKind::ToggleMcpServer => {
                self.dispatch_extension(ExtensionAction::ListMcpServers);
                true
            }
            ExtensionActionKind::SaveSecrets => {
                self.settings_form.clear_secrets();
                true
            }
            _ => true,
        };
        self.status_banner = Some(if changed { (true, message) } else { (false, "استجابة الخادم غير صالحة".to_owned()) });
    }
}

fn read_list<T: serde::de::DeserializeOwned>(data: Value, keys: &[&str]) -> Option<Vec<T>> {
    let list = if data.is_array() { &data } else { keys.iter().find_map(|key| data.get(*key))? };
    serde_json::from_value(list.clone()).ok()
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

    draw_panel(state, ui);
}

fn draw_panel(state: &mut MsStudioState, ui: &mut egui::Ui) {
    use crate::theme::arabic_bold;
    use egui::{Color32, RichText};

    egui::Frame::new().fill(Color32::from_rgb(18, 22, 29)).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
        *ui.visuals_mut() = egui::Visuals::dark();
        ui.set_min_size(ui.available_size());
        draw_header(state, ui);
        if !state.studio_online && !cfg!(target_arch = "wasm32") {
            draw_offline_notice(state, ui);
        }
        if let Some((ok, text)) = &state.status_banner {
            let fill = if *ok { Color32::from_rgb(22, 59, 48) } else { Color32::from_rgb(64, 45, 38) };
            egui::Frame::new().fill(fill).corner_radius(8).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                ui.label(RichText::new(shape_arabic(text)).font(arabic_bold(12.0)).color(Color32::WHITE));
            });
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for (tab, label) in [
                (StudioTab::Chat, "المحادثة"),
                (StudioTab::Assets, "العناصر والأدوات"),
                (StudioTab::Recipes, "الوصفات"),
                (StudioTab::Palettes, "الألوان والخطوط"),
                (StudioTab::Settings, "الإضافات والإعدادات"),
            ] {
                let text = RichText::new(shape_arabic(label)).font(arabic_bold(12.0));
                if ui.selectable_label(state.tab == tab, text).clicked() && state.tab != tab {
                    state.tab = tab;
                    if tab == StudioTab::Settings && state.studio_online && state.mcp_servers.is_empty() {
                        state.dispatch_extension(ExtensionAction::ListMcpServers);
                    }
                    state.bump();
                }
            }
        });
        ui.separator();
        match state.tab {
            StudioTab::Chat => ui_tabs::draw_chat_tab(state, ui),
            StudioTab::Assets => ui_tabs::draw_assets_tab(state, ui),
            StudioTab::Recipes => ui_tabs::draw_recipes_tab(state, ui),
            StudioTab::Palettes => ui_tabs::draw_palettes_tab(state, ui),
            StudioTab::Settings => ui_tabs::draw_settings_tab(state, ui),
        }
    });
}

fn draw_header(state: &MsStudioState, ui: &mut egui::Ui) {
    use crate::theme::arabic_bold;
    use egui::{Color32, RichText};

    egui::Frame::new()
        .fill(Color32::from_rgb(24, 28, 36))
        .stroke(egui::Stroke::new(1.0, Color32::from_rgb(42, 47, 58)))
        .corner_radius(8)
        .inner_margin(egui::Margin::same(9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("MS Studio Panel").font(arabic_bold(15.0)).color(Color32::WHITE));
                if state.busy {
                    ui.spinner();
                }
            });
            ui.horizontal_wrapped(|ui| {
                let (label, color) =
                    if state.studio_online { ("متصل", Color32::from_rgb(52, 211, 153)) } else { ("غير متصل", Color32::from_rgb(251, 146, 134)) };
                let (dot, _) = ui.allocate_exact_size(egui::vec2(10.0, 14.0), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 3.0, color);
                ui.label(RichText::new(shape_arabic(label)).font(arabic_bold(12.0)).color(color));
                if state.studio_online {
                    ui.label(RichText::new(shape_arabic(&format!("{} أداة", state.health.tool_count))).color(Color32::LIGHT_GRAY));
                }
            });
        });
}

fn draw_offline_notice(state: &mut MsStudioState, ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        ui.label(shape_arabic("خادم الاستوديو غير متاح حالياً"));
        if ui.add_enabled(!state.busy, egui::Button::new(shape_arabic("إعادة المحاولة"))).clicked() {
            state.request_sync();
        }
    });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_each_tab_when_the_backend_needs_an_upgrade() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut state = MsStudioState::default();
        state.apply_event(WorkerEvent::ExtensionResult {
            action: ExtensionActionKind::SearchAssets,
            status: ExtensionStatus::BackendUpgradeRequired,
            data: None,
            message: "الميزة جاهزة — حدّث الخادم الخلفي لتفعيلها".to_owned(),
        });
        for tab in [StudioTab::Chat, StudioTab::Assets, StudioTab::Recipes, StudioTab::Palettes, StudioTab::Settings] {
            state.tab = tab;
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320.0, 700.0))), ..Default::default() };
            let mut output = ctx.run_ui(input, |ui| draw_panel(&mut state, ui));
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty(), "No shapes for {tab:?}");
            assert_eq!(state.tab, tab);
        }
    }
}
