//! Renders the tabs inside the native MS Studio Panel.

use egui::{Color32, RichText, ScrollArea, Ui, Vec2};
use serde_json::json;

use super::MsStudioState;
use super::arabic::shape_arabic;
use super::models::{AssetItem, BrandProfile, ChatEngineKind, ExtensionAction, McpServerConfig, SecretSettings, WorkerRequest};

#[derive(Default)]
pub(super) struct AssetForm {
    pub query: String,
    pub category: String,
}

#[derive(Default)]
pub(super) struct SettingsForm {
    profile: usize,
    pub auth_token: String,
    pub decision_model: String,
    pub gemini_api_key: String,
    pub pexels_api_key: String,
    pub pixabay_api_key: String,
    pub mcp_id: String,
    pub mcp_label: String,
    pub mcp_transport: String,
    pub mcp_command: String,
    pub mcp_args: String,
    pub mcp_url: String,
}

const PROVIDER_PROFILES: [(&str, &str, &str); 4] = [
    ("local-claude", "Local Claude (~/.claude)", ""),
    ("opencode-go", "OpenCode Go", "https://opencode.ai/inference/go/anthropic"),
    ("opencode-console", "OpenCode Console", "https://opencode.ai/inference/anthropic"),
    ("openrouter", "OpenRouter", "https://openrouter.ai/api"),
];

impl SettingsForm {
    pub(super) fn profile(&self) -> &'static str {
        PROVIDER_PROFILES[self.profile].0
    }

    pub(super) fn clear_secrets(&mut self) {
        self.auth_token.clear();
        self.decision_model.clear();
        self.gemini_api_key.clear();
        self.pexels_api_key.clear();
        self.pixabay_api_key.clear();
    }
}

/// Renders Tab 1: Chat & Agent + Reference forensics + DESIGN.md + Save Taste & Recipe.
pub(super) fn draw_chat_tab(state: &mut MsStudioState, ui: &mut Ui) {
    let mut insert_asset = None;
    ScrollArea::vertical()
        .id_salt("ms_studio_chat_scroll")
        .max_height((ui.available_height() - 116.0).max(60.0))
        .stick_to_bottom(true)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if state.messages.is_empty() {
                ui.weak(shape_arabic("ابدأ محادثة مع الوكيل"));
            }
            for (index, msg) in state.messages.iter().enumerate() {
                ui.push_id(index, |ui| {
                    let user = msg.role == "user";
                    let role = if user { "أنت" } else { "الوكيل" };
                    let fill = if user { Color32::from_rgb(20, 55, 48) } else { Color32::from_rgb(24, 28, 36) };
                    if user {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                            chat_bubble(ui, msg, role, fill, &mut insert_asset, state.busy);
                        });
                    } else {
                        chat_bubble(ui, msg, role, fill, &mut insert_asset, state.busy);
                    }
                });
                ui.add_space(4.0);
            }
        });
    if let Some(asset) = insert_asset {
        state.dispatch_extension(ExtensionAction::InsertAsset { asset, remove_background: false });
    }

    ui.separator();
    ScrollArea::vertical().id_salt("ms_studio_composer").auto_shrink([false, true]).show(ui, |ui| {
        draw_quick_tools(state, ui);
        draw_composer(state, ui);
    });
}

fn chat_bubble(ui: &mut Ui, msg: &super::models::ChatMessage, role: &str, fill: Color32, insert_asset: &mut Option<AssetItem>, busy: bool) {
    egui::Frame::new().fill(fill).stroke(egui::Stroke::new(1.0, Color32::from_rgb(42, 47, 58))).corner_radius(8).inner_margin(egui::Margin::same(9)).show(
        ui,
        |ui| {
            ui.set_max_width((ui.available_width() * 0.86).max(60.0));
            ui.vertical(|ui| {
                ui.label(heading(role));
                ui.label(RichText::new(shape_arabic(&msg.content)).font(crate::theme::arabic_regular(12.0)).color(Color32::WHITE));
                ui.horizontal_wrapped(|ui| {
                    if !msg.router.is_empty() {
                        badge(ui, &msg.router);
                    }
                    for trace in &msg.tool_trace {
                        badge(ui, trace);
                    }
                });
                for asset in &msg.assets {
                    studio_card(ui, |ui| {
                        ui.horizontal(|ui| {
                            asset_icon(ui);
                            ui.label(heading(asset_title(asset)));
                        });
                        if ui.add_enabled(!busy, primary_button("إدراج كـ Layer")).clicked() {
                            *insert_asset = Some(asset.clone());
                        }
                    });
                }
            });
        },
    );
}

fn draw_composer(state: &mut MsStudioState, ui: &mut Ui) {
    let resp = ui.add(
        egui::TextEdit::multiline(&mut state.chat_input)
            .font(crate::theme::arabic_regular(12.0))
            .desired_rows(2)
            .desired_width(f32::INFINITY)
            .hint_text(shape_arabic("اكتب رسالتك")),
    );
    let send_clicked = ui
        .horizontal(|ui| {
            let send = ui.add_enabled(!state.busy && !state.chat_input.trim().is_empty(), primary_button("إرسال")).clicked();
            if ui.button(shape_arabic("مسح")).clicked() {
                state.messages.clear();
                state.bump();
            }
            send
        })
        .inner;
    let ctrl_enter = resp.has_focus() && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter));
    if (send_clicked || ctrl_enter) && !state.busy && !state.chat_input.trim().is_empty() {
        state.send_chat();
    }
}

fn draw_quick_tools(state: &mut MsStudioState, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        if ui.small_button(shape_arabic("إرفاق Reference")).clicked() {
            state.show_ref_input = !state.show_ref_input;
            state.bump();
        }
        if ui.small_button(shape_arabic("DESIGN.md")).clicked() {
            state.show_design_editor = !state.show_design_editor;
            if state.show_design_editor {
                state.request_load_design();
            }
            state.bump();
        }
        if ui.small_button(shape_arabic("حفظ الذوق")).clicked() {
            state.show_taste_form = !state.show_taste_form;
            state.bump();
        }
    });

    if state.show_ref_input {
        draw_reference_box(state, ui);
    }
    if state.show_design_editor {
        draw_design_box(state, ui);
    }
    if state.show_taste_form {
        draw_taste_box(state, ui);
    }
}

fn draw_reference_box(state: &mut MsStudioState, ui: &mut Ui) {
    egui::Frame::new().fill(Color32::from_rgb(35, 38, 44)).corner_radius(egui::CornerRadius::same(4)).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
        ui.small(shape_arabic("مسار صورة المرجع (60/30/10 + OCR):"));
        ui.add(egui::TextEdit::singleline(&mut state.reference_path).desired_width(f32::INFINITY));
        if ui.add_enabled(!state.busy && !state.reference_path.trim().is_empty(), egui::Button::new(shape_arabic("تشغيل التحليل"))).clicked() {
            state.request_analyze_reference();
        }
        if !state.reference_swatches.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for hex in &state.reference_swatches {
                    if let Some(color) = parse_hex_color(hex) {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
                        ui.painter().rect_filled(rect, egui::CornerRadius::same(3), color);
                    }
                    ui.small(hex);
                }
            });
        }
    });
}

fn draw_design_box(state: &mut MsStudioState, ui: &mut Ui) {
    egui::Frame::new().fill(Color32::from_rgb(35, 38, 44)).corner_radius(egui::CornerRadius::same(4)).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.small(shape_arabic("المشروع:"));
            ui.add(egui::TextEdit::singleline(&mut state.project_slug).desired_width(110.0));
            if ui.small_button(shape_arabic("تحميل")).clicked() {
                state.request_load_design();
            }
            if ui.small_button(shape_arabic("حفظ")).clicked() {
                state.request_save_design();
            }
        });
        ui.add(egui::TextEdit::multiline(&mut state.design_md).desired_rows(4).desired_width(f32::INFINITY));
    });
}

fn draw_taste_box(state: &mut MsStudioState, ui: &mut Ui) {
    egui::Frame::new().fill(Color32::from_rgb(35, 38, 44)).corner_radius(egui::CornerRadius::same(4)).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
        ui.small(shape_arabic("اسم الوصفة:"));
        ui.add(egui::TextEdit::singleline(&mut state.taste_recipe_name).desired_width(f32::INFINITY));
        ui.small(shape_arabic("الدرس / الذوق المحفوظ:"));
        ui.add(egui::TextEdit::multiline(&mut state.taste_lesson_text).desired_rows(2).desired_width(f32::INFINITY));
        if ui.add_enabled(!state.busy && !state.taste_recipe_name.trim().is_empty(), egui::Button::new(shape_arabic("حفظ وتعلّم الآن"))).clicked()
        {
            state.request_save_taste();
        }
    });
}

/// Renders the asset browser and cutout tools. Network work is delegated to the shared worker.
pub(super) fn draw_assets_tab(state: &mut MsStudioState, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut state.asset_form.query)
                .desired_width((ui.available_width() - 52.0).max(24.0))
                .hint_text(shape_arabic("ابحث عن عنصر")),
        );
        if search_button(ui, !state.busy).clicked() {
            state.dispatch_extension(ExtensionAction::SearchAssets { query: state.asset_form.query.clone(), category: state.asset_form.category.clone() });
        }
    });
    ui.horizontal_wrapped(|ui| {
        for (label, category) in [("الكل", ""), ("خلفيات", "background"), ("أشخاص", "people"), ("أيقونات", "icons")] {
            let selected = state.asset_form.category == category;
            if ui.add_enabled(!state.busy, egui::Button::selectable(selected, heading(label))).clicked() {
                state.asset_form.category = category.to_owned();
                state.dispatch_extension(ExtensionAction::SearchAssets { query: state.asset_form.query.clone(), category: category.to_owned() });
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        if ui.button(shape_arabic("تفريغ الخلفية (IS-Net أوفلاين)")).clicked() {
            state.dispatch_extension(ExtensionAction::RunSubjectCutout);
        }
        if ui.button(shape_arabic("إزالة العنصر المحدد")).clicked() {
            state.dispatch_extension(ExtensionAction::RemoveObject { payload: json!({}) });
        }
    });
    ui.separator();
    let assets = state.assets.clone();
    ScrollArea::vertical().id_salt("ms_studio_assets_scroll").auto_shrink([false, false]).show(ui, |ui| {
        if assets.is_empty() {
            ui.weak(shape_arabic("اكتب كلمة بحث واضغط بحث لعرض العناصر المتاحة."));
        }
        for asset in &assets {
            studio_card(ui, |ui| {
                ui.horizontal(|ui| {
                    asset_icon(ui);
                    ui.label(heading(asset_title(asset)));
                    if !asset.category.is_empty() {
                        badge(ui, &asset.category);
                    }
                });
                if !asset.path.is_empty() {
                    ui.small(&asset.path);
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(!state.busy, primary_button("إدراج")).clicked() {
                        state.dispatch_extension(ExtensionAction::InsertAsset { asset: asset.clone(), remove_background: false });
                    }
                    if ui.add_enabled(!state.busy, egui::Button::new(heading("إدراج + تفريغ"))).clicked() {
                        state.dispatch_extension(ExtensionAction::InsertAsset { asset: asset.clone(), remove_background: true });
                    }
                });
            });
        }
    });
}

/// Renders Tab 2: Dynamic Recipes (11+) and .atn Actions (4+) fetched from `/api/brain`.
pub(super) fn draw_recipes_tab(state: &mut MsStudioState, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut state.filter_query).desired_width((ui.available_width() - 62.0).max(24.0)).hint_text(shape_arabic("ابحث عن وصفة")),
        );
        if ui.small_button(shape_arabic("تحديث")).clicked() {
            state.request_sync();
        }
    });
    ui.add_space(4.0);
    let query = state.filter_query.trim().to_ascii_lowercase();
    let recipes = state.brain.recipes.clone();
    let actions = state.brain.actions.clone();
    ScrollArea::vertical().id_salt("ms_studio_recipes_scroll").auto_shrink([false, false]).show(ui, |ui| {
        ui.label(RichText::new(format!("{} ({})", shape_arabic("الوصفات الجاهزة"), recipes.len())).font(crate::theme::arabic_bold(14.0)));
        ui.add_space(2.0);
        if recipes.is_empty() {
            ui.weak(shape_arabic("لا توجد وصفات محمّلة — تأكد من تشغيل الخادم."));
        }
        for recipe in &recipes {
            if !query.is_empty() && !recipe.name.to_ascii_lowercase().contains(&query) && !recipe.description.to_ascii_lowercase().contains(&query) {
                continue;
            }
            studio_card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(heading(&recipe.name));
                    badge(ui, &format!("{} خطوة", recipe.steps_count));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add_enabled(!state.busy, primary_button("تشغيل")).clicked() {
                            state.dispatch_worker(WorkerRequest::CallMcp {
                                studio_url: state.config.studio_url.clone(),
                                label: recipe.name.clone(),
                                tool: "run_recipe".to_owned(),
                                args: json!({ "recipe_name": recipe.name }),
                            });
                        }
                    });
                });
                if !recipe.description.is_empty() {
                    ui.label(RichText::new(shape_arabic(&recipe.description)).font(crate::theme::arabic_regular(12.0)).color(Color32::LIGHT_GRAY));
                }
            });
            ui.add_space(3.0);
        }
        ui.add_space(8.0);
        ui.strong(format!("{} ({})", shape_arabic("ملفات الأكشن .atn"), actions.len()));
        ui.add_space(2.0);
        for action in &actions {
            if !query.is_empty() && !action.file.to_ascii_lowercase().contains(&query) {
                continue;
            }
            let set_name = if action.suggested_set_name.is_empty() { action.file.clone() } else { action.suggested_set_name.clone() };
            ui.horizontal(|ui| {
                ui.label(&action.file);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled(!state.busy, primary_button("تشغيل")).clicked() {
                        state.dispatch_worker(WorkerRequest::CallMcp {
                            studio_url: state.config.studio_url.clone(),
                            label: action.file.clone(),
                            tool: "run_action".to_owned(),
                            args: json!({ "atn_file": action.file, "set_name": set_name }),
                        });
                    }
                });
            });
        }
    });
}

/// Renders Tab 3: 60/30/10 Brand Profiles (16+) and installed Arabic fonts.
pub(super) fn draw_palettes_tab(state: &mut MsStudioState, ui: &mut Ui) {
    let profiles = state.brain.brand_profiles.clone();
    let fonts = state.brain.fonts.clone();
    ScrollArea::vertical().id_salt("ms_studio_palettes_scroll").auto_shrink([false, false]).show(ui, |ui| {
        ui.strong(format!("{} ({})", shape_arabic("باليتات الألوان 60/30/10"), profiles.len()));
        ui.add_space(4.0);
        for profile in &profiles {
            draw_brand_card(state, ui, profile);
            ui.add_space(4.0);
        }
        ui.add_space(8.0);
        ui.strong(format!("{} ({})", shape_arabic("الخطوط العربية"), fonts.len()));
        ui.add_space(4.0);
        for font in &fonts {
            let pretty = format_font_label(&font.family, &font.style);
            let weight = if font.style.to_ascii_lowercase().contains("bold") { 700 } else { 400 };
            ui.horizontal(|ui| {
                ui.label(&pretty);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled(!state.busy, primary_button("إضافة نص")).clicked() {
                        state.dispatch_worker(WorkerRequest::CallMcp {
                            studio_url: state.config.studio_url.clone(),
                            label: pretty.clone(),
                            tool: "add_styled_text_layer".to_owned(),
                            args: json!({
                                "text": "عنوان عربي تجريبي",
                                "font": font.family,
                                "weight": weight,
                                "direction": "rtl",
                                "language": "ar",
                                "size": 64
                            }),
                        });
                    }
                });
            });
        }
    });
}

fn draw_brand_card(state: &mut MsStudioState, ui: &mut Ui, profile: &BrandProfile) {
    studio_card(ui, |ui| {
        ui.horizontal(|ui| {
            let title = if profile.label.is_empty() { &profile.key } else { &profile.label };
            ui.label(heading(title));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(!state.busy, primary_button("تطبيق")).clicked() {
                    state.active_brand = profile.key.clone();
                    state.dispatch_worker(WorkerRequest::CallMcp {
                        studio_url: state.config.studio_url.clone(),
                        label: title.to_owned(),
                        tool: "photocraft_call".to_owned(),
                        args: json!({
                            "command": "edit.fill",
                            "params": { "color": profile.palette603010.primary_60 }
                        }),
                    });
                }
            });
        });
        draw_palette_bar(ui, &profile.palette603010.primary_60, &profile.palette603010.secondary_30, &profile.palette603010.accent_10);
        ui.small(format!("{} | {} | {}", profile.palette603010.primary_60, profile.palette603010.secondary_30, profile.palette603010.accent_10));
    });
}

fn draw_palette_bar(ui: &mut Ui, c60: &str, c30: &str, c10: &str) {
    let width = ui.available_width().max(1.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 10.0), egui::Sense::hover());
    let w60 = width * 0.6;
    let w30 = width * 0.3;
    let p = ui.painter();
    p.rect_filled(egui::Rect::from_min_size(rect.min, Vec2::new(w60, 10.0)), egui::CornerRadius::same(2), parse_hex_color(c60).unwrap_or(Color32::DARK_GRAY));
    p.rect_filled(
        egui::Rect::from_min_size(egui::pos2(rect.min.x + w60, rect.min.y), Vec2::new(w30, 10.0)),
        egui::CornerRadius::same(2),
        parse_hex_color(c30).unwrap_or(Color32::GRAY),
    );
    p.rect_filled(
        egui::Rect::from_min_size(egui::pos2(rect.min.x + w60 + w30, rect.min.y), Vec2::new(width - w60 - w30, 10.0)),
        egui::CornerRadius::same(2),
        parse_hex_color(c10).unwrap_or(Color32::LIGHT_GRAY),
    );
}

/// Renders Tab 4: Connection health (8080 & 7878) + chat engine switcher presets.
pub(super) fn draw_settings_tab(state: &mut MsStudioState, ui: &mut Ui) {
    ScrollArea::vertical().id_salt("ms_studio_settings_scroll").auto_shrink([false, false]).show(ui, |ui| {
        studio_card(ui, |ui| {
            ui.strong(shape_arabic("حالة الاتصال"));
            status_row(ui, "Studio Panel", state.studio_online);
            status_row(ui, &format!("PhotoCraft Control ({})", state.config.control_port), state.control_online);
            if state.studio_online {
                ui.small(format!("Mode: {} | Tools: {} | RSS: {:.0} MB", state.health.mode, state.health.tool_count, state.health.memory.rss_mb));
            }
            ui.add_space(4.0);
            ui.small(shape_arabic("رابط لوحة الاستوديو:"));
            ui.add(egui::TextEdit::singleline(&mut state.config.studio_url).desired_width(f32::INFINITY));
            if ui.button(shape_arabic("إعادة الاتصال وتحديث البيانات")).clicked() {
                state.request_sync();
            }
        });
        ui.add_space(5.0);
        ui.strong(shape_arabic("محرك المحادثة"));
        ui.horizontal_wrapped(|ui| {
            for (label, engine) in
                [("Claude Agent SDK", ChatEngineKind::ClaudeAgent), ("Vercel AI SDK", ChatEngineKind::VercelAi), ("Local Studio", ChatEngineKind::LocalMcp)]
            {
                if ui.selectable_label(state.config.engine == engine, label).clicked() {
                    if let Some(preset) = state.presets.iter().find(|preset| ChatEngineKind::from_api_str(&preset.engine) == engine) {
                        state.config.apply_preset(preset);
                    } else {
                        state.config.engine = engine;
                        state.config.preset_id = engine.as_api_str().to_owned();
                    }
                    if engine == ChatEngineKind::ClaudeAgent {
                        apply_claude_profile(state);
                    }
                    state.bump();
                }
            }
        });
        let presets = state.presets.clone();
        for preset in &presets {
            let selected = state.config.preset_id == preset.id;
            if ui.selectable_label(selected, &preset.label).clicked() {
                state.config.apply_preset(preset);
                state.bump();
            }
        }
        ui.add_space(4.0);
        match state.config.engine {
            ChatEngineKind::LocalMcp => {
                ui.weak(shape_arabic("مجاني 100% — يربط مباشرةً بأدوات MCP المحلية."));
            }
            ChatEngineKind::VercelAi => {
                ui.small("Model:");
                ui.add(egui::TextEdit::singleline(&mut state.config.model).desired_width(f32::INFINITY));
                ui.small("Base URL (optional):");
                ui.add(egui::TextEdit::singleline(&mut state.config.base_url).desired_width(f32::INFINITY));
                ui.small("API Key:");
                ui.add(egui::TextEdit::singleline(&mut state.config.api_key).password(true).desired_width(f32::INFINITY));
            }
            ChatEngineKind::ClaudeAgent => draw_provider_settings(state, ui),
            ChatEngineKind::OpenCode => {
                ui.small("OpenCode Server URL");
                ui.add(egui::TextEdit::singleline(&mut state.config.opencode_url).desired_width(f32::INFINITY));
            }
        }
        ui.separator();
        ui.strong(shape_arabic("مفاتيح الاتصال"));
        let form = &mut state.settings_form;
        for (label, value) in [
            ("ANTHROPIC_AUTH_TOKEN", &mut form.auth_token),
            ("DECISION_MODEL", &mut form.decision_model),
            ("GEMINI_API_KEY", &mut form.gemini_api_key),
            ("PEXELS_API_KEY", &mut form.pexels_api_key),
            ("PIXABAY_API_KEY", &mut form.pixabay_api_key),
        ] {
            ui.small(label);
            ui.add(egui::TextEdit::singleline(value).password(true).desired_width(f32::INFINITY));
        }
        let has_secret = [&form.auth_token, &form.decision_model, &form.gemini_api_key, &form.pexels_api_key, &form.pixabay_api_key]
            .iter()
            .any(|value| !value.trim().is_empty());
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(!state.busy, egui::Button::new(heading("اختبار الاتصال"))).clicked() {
                let (profile, _, base_url) = PROVIDER_PROFILES[state.settings_form.profile];
                state.dispatch_extension(ExtensionAction::TestClaudeAgent { profile: profile.to_owned(), base_url: base_url.to_owned() });
            }
            if ui.add_enabled(!state.busy && has_secret, primary_button("حفظ بأمان")).clicked() {
                let form = &state.settings_form;
                let secrets = SecretSettings {
                    anthropic_auth_token: nonempty(&form.auth_token),
                    decision_model: nonempty(&form.decision_model),
                    gemini_api_key: nonempty(&form.gemini_api_key),
                    pexels_api_key: nonempty(&form.pexels_api_key),
                    pixabay_api_key: nonempty(&form.pixabay_api_key),
                };
                state.dispatch_extension(ExtensionAction::SaveSecrets { secrets });
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.strong(shape_arabic("خوادم MCP خارجية"));
            if ui.small_button(shape_arabic("تحديث القائمة")).clicked() {
                state.dispatch_extension(ExtensionAction::ListMcpServers);
            }
        });
        let form = &mut state.settings_form;
        ui.add(egui::TextEdit::singleline(&mut form.mcp_id).hint_text("MCP server ID").desired_width(f32::INFINITY));
        ui.add(egui::TextEdit::singleline(&mut form.mcp_label).hint_text(shape_arabic("اسم الخادم")).desired_width(f32::INFINITY));
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("ms_mcp_transport")
                .selected_text(if form.mcp_transport == "http" { "Remote (http)" } else { "Local (stdio)" })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut form.mcp_transport, "stdio".to_owned(), "Local (stdio)");
                    ui.selectable_value(&mut form.mcp_transport, "http".to_owned(), "Remote (http)");
                });
        });
        if form.mcp_transport == "http" {
            ui.add(egui::TextEdit::singleline(&mut form.mcp_url).hint_text("https://server.example/mcp").desired_width(f32::INFINITY));
        } else {
            ui.add(egui::TextEdit::singleline(&mut form.mcp_command).hint_text("command").desired_width(f32::INFINITY));
            ui.add(egui::TextEdit::singleline(&mut form.mcp_args).hint_text("args separated by spaces").desired_width(f32::INFINITY));
        }
        let id = form.mcp_id.trim();
        let remote = form.mcp_transport == "http";
        let valid_target = if remote {
            form.mcp_url.trim().starts_with("https://") || form.mcp_url.trim().starts_with("http://")
        } else {
            !form.mcp_command.trim().is_empty()
        };
        let valid_id = !id.is_empty() && id.len() <= 60 && id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'));
        if ui.add_enabled(!state.busy && valid_id && valid_target, primary_button("إضافة خادم MCP")).clicked() {
            let server = McpServerConfig {
                id: id.to_owned(),
                label: form.mcp_label.trim().to_owned(),
                transport: if remote { "http" } else { "stdio" }.to_owned(),
                command: if remote { String::new() } else { form.mcp_command.trim().to_owned() },
                args: if remote { Vec::new() } else { form.mcp_args.split_whitespace().map(str::to_owned).collect() },
                url: if remote { form.mcp_url.trim().to_owned() } else { String::new() },
                enabled: true,
            };
            state.dispatch_extension(ExtensionAction::AddMcpServer { server });
        }
        for server in state.mcp_servers.clone() {
            ui.push_id(&server.id, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let mut enabled = server.enabled;
                    let name = if server.label.is_empty() { &server.id } else { &server.label };
                    if ui.add_enabled(!state.busy, egui::Checkbox::new(&mut enabled, shape_arabic(name))).changed() {
                        state.dispatch_extension(ExtensionAction::ToggleMcpServer { id: server.id.clone(), enabled });
                    }
                    if !server.transport.is_empty() {
                        badge(ui, &server.transport);
                    }
                    if ui.add_enabled(!state.busy, egui::Button::new(shape_arabic("حذف"))).clicked() {
                        state.dispatch_extension(ExtensionAction::DeleteMcpServer { id: server.id.clone() });
                    }
                });
            });
        }
    });
}

fn draw_provider_settings(state: &mut MsStudioState, ui: &mut Ui) {
    ui.small(shape_arabic("ملف مزود Claude Agent SDK"));
    let old = state.settings_form.profile;
    egui::ComboBox::from_id_salt("ms_provider_profile").selected_text(PROVIDER_PROFILES[old].1).show_ui(ui, |ui| {
        for (index, (_, name, _)) in PROVIDER_PROFILES.iter().enumerate() {
            ui.selectable_value(&mut state.settings_form.profile, index, *name);
        }
    });
    if state.settings_form.profile != old {
        apply_claude_profile(state);
    }
    if !state.config.base_url.is_empty() {
        ui.small(&state.config.base_url);
    }
}

fn apply_claude_profile(state: &mut MsStudioState) {
    let (profile, _, url) = PROVIDER_PROFILES[state.settings_form.profile];
    state.config.provider = profile.to_owned();
    state.config.base_url = url.to_owned();
    state.config.model.clear();
    state.config.api_key.clear();
}

fn heading(text: &str) -> RichText {
    RichText::new(shape_arabic(text)).font(crate::theme::arabic_bold(12.5)).color(Color32::WHITE)
}

fn primary_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(heading(text).color(Color32::from_rgb(9, 32, 28))).fill(Color32::from_rgb(16, 185, 129)).corner_radius(8)
}

fn search_button(ui: &mut Ui, enabled: bool) -> egui::Response {
    let text = shape_arabic("بحث");
    let response = ui.add_enabled(enabled, egui::Button::new(RichText::new(&text).color(Color32::TRANSPARENT)).min_size(Vec2::splat(28.0)));
    let center = response.rect.center() - egui::vec2(2.0, 2.0);
    let stroke = egui::Stroke::new(1.5, ui.style().interact(&response).fg_stroke.color);
    ui.painter().circle_stroke(center, 4.0, stroke);
    ui.painter().line_segment([center + egui::vec2(3.0, 3.0), center + egui::vec2(7.0, 7.0)], stroke);
    response.on_hover_text(text)
}

fn asset_icon(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
    let stroke = egui::Stroke::new(1.25, Color32::from_rgb(167, 243, 208));
    ui.painter().rect_stroke(rect.shrink(1.0), 3, stroke, egui::StrokeKind::Inside);
    ui.painter().circle_filled(rect.min + egui::vec2(5.0, 5.0), 1.0, stroke.color);
    ui.painter().add(egui::Shape::line(
        [egui::vec2(3.0, 12.0), egui::vec2(7.0, 8.0), egui::vec2(9.0, 10.0), egui::vec2(12.0, 7.0), egui::vec2(14.0, 10.0)]
            .map(|offset| rect.min + offset)
            .to_vec(),
        stroke,
    ));
}

fn asset_title(asset: &AssetItem) -> &str {
    if !asset.name.is_empty() {
        &asset.name
    } else if !asset.id.is_empty() {
        &asset.id
    } else {
        "عنصر"
    }
}

fn status_row(ui: &mut Ui, label: &str, online: bool) {
    let color = if online { Color32::from_rgb(46, 204, 113) } else { Color32::from_rgb(231, 76, 60) };
    let text = if online { shape_arabic("متصل") } else { shape_arabic("غير متصل") };
    ui.horizontal(|ui| {
        ui.colored_label(color, "●");
        ui.label(label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.colored_label(color, text);
        });
    });
}

fn studio_card(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(Color32::from_rgb(24, 28, 36))
        .stroke(egui::Stroke::new(1.0, Color32::from_rgb(42, 47, 58)))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::same(9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui);
        });
}

fn badge(ui: &mut Ui, label: &str) {
    egui::Frame::new()
        .fill(Color32::from_rgb(34, 43, 52))
        .stroke(egui::Stroke::new(1.0, Color32::from_rgb(55, 66, 76)))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin { left: 6, right: 6, top: 2, bottom: 2 })
        .show(ui, |ui| {
            ui.label(heading(label).size(11.0));
        });
}

fn nonempty(value: &str) -> Option<String> {
    (!value.trim().is_empty()).then(|| value.trim().to_owned())
}

fn format_font_label(family: &str, style: &str) -> String {
    let spaced = family.chars().enumerate().fold(String::with_capacity(family.len() + 4), |mut acc, (i, ch)| {
        if i > 0 && ch.is_uppercase() && acc.chars().last().is_some_and(char::is_lowercase) {
            acc.push(' ');
        }
        acc.push(ch);
        acc
    });
    if style.is_empty() || spaced.to_ascii_lowercase().contains(&style.to_ascii_lowercase()) { spaced } else { format!("{spaced} {style}") }
}

fn parse_hex_color(hex: &str) -> Option<Color32> {
    let cleaned = hex.trim().trim_start_matches('#');
    if cleaned.len() != 6 || !cleaned.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&cleaned[0..2], 16).ok()?;
    let g = u8::from_str_radix(&cleaned[2..4], 16).ok()?;
    let b = u8::from_str_radix(&cleaned[4..6], 16).ok()?;
    Some(Color32::from_rgb(r, g, b))
}
