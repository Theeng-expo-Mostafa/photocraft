//! Native right-hand dockable MS Studio Panel (`window.panel.msStudio`).
//!
//! Clean original implementation (MIT / Apache-2.0) connecting non-blockingly to the
//! local `ms-photocraft-studio` backend (`http://127.0.0.1:8080`) while keeping the
//! PhotoCraft control server (`--control 7878`) and external MCP agents 100% open.

pub(crate) mod arabic;
pub(crate) mod http_worker;
pub(crate) mod models;
mod ui_tabs;
mod chat_ui;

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
    reference_drop_rect: Option<egui::Rect>,
    choose_reference: bool,
    design_project_input: String,
    design_dirty: bool,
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
            reference_drop_rect: None,
            choose_reference: false,
            design_project_input: "default".to_owned(),
            design_dirty: false,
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

    pub(crate) fn dispatch_worker(&mut self, request: WorkerRequest) -> bool {
        if self.busy {
            return false;
        }
        self.busy = self.worker.as_ref().is_some_and(|worker| worker.send(request));
        self.status_banner = if self.busy { None } else { Some((false, "تعذّر تشغيل اتصال الاستوديو".to_owned())) };
        self.bump();
        self.busy
    }

    fn dispatch_extension(&mut self, action: ExtensionAction) {
        self.dispatch_worker(WorkerRequest::Extension { studio_url: self.config.studio_url.clone(), action });
    }

    pub(crate) fn request_sync(&mut self) {
        self.dispatch_worker(WorkerRequest::SyncAll { studio_url: self.config.studio_url.clone(), control_port: self.config.control_port });
    }

    fn can_send_chat(&self) -> bool {
        !self.busy && !self.chat_input.trim().is_empty()
            && (self.reference_path.is_empty() || self.reference_analysis.is_some())
    }

    pub(crate) fn send_chat(&mut self) {
        let prompt = self.chat_input.trim().to_owned();
        if !self.can_send_chat() {
            return;
        }
        let mut api_messages: Vec<Value> = self.messages.iter().map(|m| json!({ "role": m.role, "content": m.content })).collect();
        api_messages.push(json!({ "role": "user", "content": prompt }));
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
        if self.dispatch_worker(WorkerRequest::SendChat { studio_url: self.config.studio_url.clone(), payload }) {
            self.chat_input.clear();
            self.messages.push(ChatMessage { role: "user".to_owned(), content: prompt, tool_trace: Vec::new(), router: String::new(), assets: Vec::new() });
        }
    }

    fn set_reference(&mut self, path: String) {
        self.reference_path = path;
        self.reference_analysis = None;
        self.reference_swatches.clear();
        self.bump();
    }

    pub(crate) fn request_analyze_reference(&mut self) {
        if self.busy || self.reference_path.is_empty() {
            return;
        }
        self.reference_analysis = None;
        self.reference_swatches.clear();
        self.dispatch_worker(WorkerRequest::AnalyzeReference { studio_url: self.config.studio_url.clone(), file_path: self.reference_path.clone() });
    }

    pub(crate) fn request_load_design(&mut self) {
        let target = self.design_project_input.trim();
        if target.is_empty() || target.len() > 80 || target.starts_with('-') || !target.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')) {
            self.status_banner = Some((false, "Use a project slug containing letters, digits, hyphens or underscores".to_owned()));
            self.bump();
            return;
        }
        if self.design_dirty || (target != self.project_slug && (!self.messages.is_empty() || !self.chat_input.trim().is_empty() || !self.reference_path.is_empty())) {
            self.status_banner = Some((false, "Save DESIGN.md and clear the current conversation/reference before loading another project.".to_owned()));
            self.bump();
            return;
        }
        self.dispatch_worker(WorkerRequest::LoadDesignMd { studio_url: self.config.studio_url.clone(), project_slug: target.to_owned() });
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
                self.status_banner = if ok { None } else { Some((false, "Chat request returned an error".to_owned())) };
            }
            WorkerEvent::McpResult { label, ok, summary } => {
                self.status_banner = Some((ok, if ok { format!("OK: {label}") } else { summary }));
            }
            WorkerEvent::ReferenceAnalyzed { ok, summary, raw_data, swatches } => {
                self.reference_analysis = if ok { raw_data } else { None };
                self.reference_swatches = if ok { swatches } else { Vec::new() };
                self.status_banner = Some((ok, summary));
            }
            WorkerEvent::DesignLoaded { project_slug, ok, content, error } => {
                if ok {
                    self.design_md = content;
                    self.project_slug = project_slug.clone();
                    self.design_project_input = project_slug.clone();
                    self.design_dirty = false;
                    self.status_banner = Some((true, format!("Loaded DESIGN.md ({project_slug})")));
                } else if let Some(err) = error {
                    self.status_banner = Some((false, err));
                }
            }
            WorkerEvent::ExtensionResult { action, status, data, message } => self.apply_extension_result(action, status, data, message),
            WorkerEvent::DesignSaved { ok, message } => {
                if ok {
                    self.design_dirty = false;
                }
                self.status_banner = Some((ok, message));
            }
            WorkerEvent::TasteSaved { ok, message } => {
                self.status_banner = Some((ok, message));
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
    if std::mem::take(&mut state.choose_reference) {
        pick_reference(app);
    }
}

/// Use the existing host file picker rather than opening a second modal event loop.
fn pick_reference(app: &mut PhotocraftApp) {
    let request = craft::host::PickRequest::open("studioReference").title("Choose a reference image")
        .filter("Reference images", &["png", "jpg", "jpeg", "webp", "bmp", "gif"]);
    if let Err(error) = app.ask_file(request, |app, picked| {
        let path = crate::file_dialog::path_strings(&picked).into_iter().next()
            .ok_or_else(|| "Reference requires a local file path".to_owned())?;
        if app.ms_studio.busy {
            return Err("Studio request still running; choose the reference again afterwards".to_owned());
        }
        app.ms_studio.set_reference(path);
        Ok(json!({ "attached": true }))
    }) {
        app.ms_studio.status_banner = Some((false, error));
        app.ms_studio.bump();
    }
}

/// Only the visible reference target consumes the OS drop; normal canvas drops stay unchanged.
pub(crate) fn accept_reference_drop(app: &mut PhotocraftApp, at: Option<egui::Pos2>, files: &[craft::ui::runtime::drag::OsFile]) -> bool {
    if app.ms_studio.tab != StudioTab::Chat || !crate::panel_docking::is_front(app, PANEL)
        || crate::menus::view_cmds::chrome_hiding(app)
        || !at.zip(app.ms_studio.reference_drop_rect).is_some_and(|(at, rect)| rect.contains(at)) {
        return false;
    }
    let state = &mut app.ms_studio;
    if state.busy {
        state.status_banner = Some((false, "Wait for the current request before attaching a reference".to_owned()));
    } else if let [file] = files
        && let Some(path) = file.path.as_deref().and_then(std::path::Path::to_str)
    {
        state.set_reference(path.to_owned());
    } else {
        state.status_banner = Some((false, "Choose one local reference image".to_owned()));
    }
    state.bump();
    true
}

fn draw_panel(state: &mut MsStudioState, ui: &mut egui::Ui) {
    use crate::theme::{Tokens, arabic_bold};
    use egui::{Color32, RichText};

    let tokens = Tokens::get(ui.ctx());
    // The conversation uses the app theme. Preserve the established palette of the legacy tabs.
    let chat = state.tab == StudioTab::Chat;
    let background = if chat { tokens.dock } else { Color32::from_rgb(18, 22, 29) };
    egui::Frame::new().fill(background).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
        if !chat {
            *ui.visuals_mut() = egui::Visuals::dark();
        }
        ui.set_min_size(ui.available_size());
        draw_header(state, ui);
        if !state.studio_online && !cfg!(target_arch = "wasm32") {
            draw_offline_notice(state, ui);
        }
        if let Some((ok, text)) = &state.status_banner {
            let fill = if chat { tokens.card } else if *ok { Color32::from_rgb(22, 59, 48) } else { Color32::from_rgb(64, 45, 38) };
            let text_color = if chat { tokens.text } else { Color32::WHITE };
            let border = if chat { if *ok { tokens.accent_border } else { tokens.danger } } else { fill };
            let status = if *ok { "تم" } else { "تنبيه" };
            egui::Frame::new().fill(fill).stroke(egui::Stroke::new(1.0, border)).corner_radius(8).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("ms_studio_status").max_height(44.0).min_scrolled_height(0.0).auto_shrink([false, true]).show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(format!("{} · {}", shape_arabic(status), shape_arabic(text))).font(arabic_bold(12.0)).color(text_color)).wrap().selectable(true));
                });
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
        state.reference_drop_rect = None;
        match state.tab {
            StudioTab::Chat => { chat_ui::draw_chat_tab(state, ui); },
            StudioTab::Assets => ui_tabs::draw_assets_tab(state, ui),
            StudioTab::Recipes => ui_tabs::draw_recipes_tab(state, ui),
            StudioTab::Palettes => ui_tabs::draw_palettes_tab(state, ui),
            StudioTab::Settings => ui_tabs::draw_settings_tab(state, ui),
        }
    });
}

fn draw_header(state: &MsStudioState, ui: &mut egui::Ui) {
    use crate::theme::{Tokens, arabic_bold};
    use egui::{Color32, RichText};

    let tokens = Tokens::get(ui.ctx());
    let chat = state.tab == StudioTab::Chat;
    let background = if chat { tokens.card } else { Color32::from_rgb(24, 28, 36) };
    let border = if chat { tokens.card_border } else { Color32::from_rgb(42, 47, 58) };
    let text_color = if chat { tokens.text } else { Color32::WHITE };
    egui::Frame::new()
        .fill(background)
        .stroke(egui::Stroke::new(1.0, border))
        .corner_radius(8)
        .inner_margin(egui::Margin::same(9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("MS Studio Panel").font(arabic_bold(15.0)).color(text_color));
                if state.busy {
                    ui.spinner();
                }
            });
            ui.horizontal_wrapped(|ui| {
                let (label, color) =
                    if state.studio_online { ("متصل", Color32::from_rgb(52, 211, 153)) } else { ("غير متصل", Color32::from_rgb(251, 146, 134)) };
                let (dot, _) = ui.allocate_exact_size(egui::vec2(10.0, 14.0), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 3.0, color);
                ui.label(RichText::new(shape_arabic(label)).font(arabic_bold(12.0)).color(if chat { text_color } else { color }));
                if state.studio_online {
                    ui.label(RichText::new(shape_arabic(&format!("{} أداة", state.health.tool_count))).color(if chat { tokens.text_dim } else { Color32::LIGHT_GRAY }));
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
    state.design_project_input.hash(&mut hasher);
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
    fn failed_dispatch_keeps_draft_and_does_not_append_message() {
        let mut state = MsStudioState { chat_input: "keep this draft".to_owned(), ..Default::default() };
        state.send_chat();
        assert_eq!(state.chat_input, "keep this draft");
        assert!(state.messages.is_empty());
        assert!(state.status_banner.is_some_and(|(ok, _)| !ok));
    }

    #[test]
    fn successful_chat_reply_replaces_previous_error() {
        let mut state = MsStudioState::default();
        for ok in [false, true] {
            state.apply_event(WorkerEvent::ChatReply {
                ok, reply: "reply".to_owned(), tool_trace: Vec::new(), router: String::new(), assets: Vec::new(), preflight_note: None,
            });
            assert_eq!(state.status_banner.is_none(), ok);
        }
        assert_eq!(state.messages.len(), 2);
    }

    #[test]
    fn replacing_or_failing_reference_cannot_leak_stale_analysis() {
        let mut state = MsStudioState::default();
        state.set_reference("first.png".to_owned());
        state.apply_event(WorkerEvent::ReferenceAnalyzed { ok: true, summary: "ready".to_owned(), raw_data: Some(json!({"width": 20})), swatches: vec!["#112233".to_owned()] });
        state.set_reference("second.png".to_owned());
        assert!(state.reference_analysis.is_none());
        state.chat_input = "describe this".to_owned();
        assert!(!state.can_send_chat(), "an unanalyzed replacement cannot be silently ignored");
        state.apply_event(WorkerEvent::ReferenceAnalyzed { ok: false, summary: "failed".to_owned(), raw_data: Some(json!({"width": 20})), swatches: vec!["#112233".to_owned()] });
        assert!(state.reference_analysis.is_none() && state.reference_swatches.is_empty());
        state.set_reference(String::new());
        assert!(state.can_send_chat());
    }

    #[test]
    fn composer_shift_enter_inserts_line_and_enter_attempts_send() {
        use std::{cell::RefCell, rc::Rc};
        use egui_kittest::kittest::Queryable;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let state = Rc::new(RefCell::new(MsStudioState::default()));
        let ui_state = Rc::clone(&state);
        let mut harness = egui_kittest::Harness::builder().with_context(ctx).with_size(egui::vec2(350.0, 440.0)).build_ui(move |ui| {
            chat_ui::draw_chat_tab(&mut ui_state.borrow_mut(), ui);
        });
        harness.run_steps(2);
        harness.query_all_by_role(egui::accesskit::Role::MultilineTextInput).next().expect("chat composer").click();
        harness.run_steps(2);
        harness.event(egui::Event::Text("line one".to_owned()));
        harness.run_steps(2);
        harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Enter);
        harness.run_steps(2);
        assert_eq!(state.borrow().chat_input, "line one\n");
        harness.key_press(egui::Key::Enter);
        harness.run_steps(2);
        let state = state.borrow();
        assert_eq!(state.chat_input, "line one\n", "failed dispatch must preserve draft and plain Enter must not add a line");
        assert!(state.status_banner.as_ref().is_some_and(|(ok, _)| !ok), "Enter attempted to dispatch");
    }

    #[test]
    fn send_row_remains_inside_short_dock_with_long_reply_and_open_tool() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut state = MsStudioState {
            chat_input: "a long draft ".repeat(100),
            show_design_editor: true,
            design_md: "Long design guidance ".repeat(100),
            messages: vec![ChatMessage { role: "assistant".to_owned(), content: "Long mixed response العربية ".repeat(60),
                tool_trace: vec!["OK: studio_preflight_with_a_very_long_tool_identifier".to_owned()], router: "claude-agent:local-claude".to_owned(), assets: Vec::new() }],
            ..Default::default()
        };
        for width in [240.0, 350.0] {
            for busy in [false, true] {
                state.busy = busy;
                let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 340.0));
                let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
                let mut send_rect = None;
                let _ = ctx.run_ui(input, |ui| { send_rect = Some(chat_ui::draw_chat_tab(&mut state, ui).rect); });
                let rect = send_rect.expect("Send row rendered");
                assert!(screen.contains_rect(rect), "Send is outside the dock: {rect:?}");
            }
        }
    }

    #[test]
    fn reference_drop_target_and_send_are_visible_in_short_dock() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut state = MsStudioState { show_ref_input: true, ..Default::default() };
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(240.0, 340.0));
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut send_rect = None;
        let _ = ctx.run_ui(input, |ui| { send_rect = Some(chat_ui::draw_chat_tab(&mut state, ui).rect); });
        let target = state.reference_drop_rect.expect("reference attachment target rendered");
        let send = send_rect.expect("Send rendered");
        assert!(target.width() > 0.0 && target.height() > 0.0 && screen.contains_rect(target), "reference target must be visible: {target:?}");
        assert!(screen.contains_rect(send) && target.bottom() <= send.top(), "attachment must not overlap Send");
    }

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
