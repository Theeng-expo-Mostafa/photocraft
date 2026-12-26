//! The four smart tabs rendered inside the right-hand MS Studio Panel column.

use egui::{Color32, RichText, ScrollArea, Ui, Vec2};
use serde_json::json;

use super::MsStudioState;
use super::arabic::shape_arabic;
use super::models::{BrandProfile, ChatEngineKind, WorkerRequest};

/// Renders Tab 1: Chat & Agent + Reference forensics + DESIGN.md + Save Taste & Recipe.
pub(super) fn draw_chat_tab(state: &mut MsStudioState, ui: &mut Ui) {
    draw_quick_tools(state, ui);
    ui.separator();

    ScrollArea::vertical().id_salt("ms_studio_chat_scroll").max_height((ui.available_height() - 108.0).max(120.0)).auto_shrink([false, false]).show(ui, |ui| {
        if state.messages.is_empty() {
            ui.weak(shape_arabic("ابدأ محادثة مع الوكيل أو استخدم الأزرار السريعة بالأعلى."));
        }
        for msg in &state.messages {
            let is_user = msg.role == "user";
            let role_label = if is_user { "أنت" } else { "الوكيل" };
            let fill = if is_user { Color32::from_rgb(38, 56, 78) } else { Color32::from_rgb(38, 41, 46) };
            egui::Frame::new().fill(fill).corner_radius(egui::CornerRadius::same(6)).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.small(RichText::new(shape_arabic(role_label)).strong());
                ui.label(shape_arabic(&msg.content));
                for trace in &msg.tool_trace {
                    ui.small(RichText::new(trace).color(Color32::from_rgb(140, 200, 160)));
                }
            });
            ui.add_space(4.0);
        }
    });

    ui.separator();
    ui.horizontal(|ui| {
        ui.label(shape_arabic("المحرك:"));
        ui.small(state.config.preset_id.as_str());
    });
    let resp =
        ui.add(egui::TextEdit::multiline(&mut state.chat_input).desired_rows(2).desired_width(f32::INFINITY).hint_text("Type prompt (Arabic or English)..."));
    let send_clicked = ui
        .horizontal(|ui| {
            let send = ui.add_enabled(!state.busy && !state.chat_input.trim().is_empty(), egui::Button::new(shape_arabic("إرسال"))).clicked();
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
        if ui.small_button(shape_arabic("تحليل مرجع")).clicked() {
            state.show_ref_input = !state.show_ref_input;
            state.bump();
        }
        if ui.small_button(shape_arabic("ملف DESIGN.md")).clicked() {
            state.show_design_editor = !state.show_design_editor;
            if state.show_design_editor {
                state.request_load_design();
            }
            state.bump();
        }
        if ui.small_button(shape_arabic("حفظ الذوق كوصفة")).clicked() {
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

/// Renders Tab 2: Dynamic Recipes (11+) and .atn Actions (4+) fetched from `/api/brain`.
pub(super) fn draw_recipes_tab(state: &mut MsStudioState, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut state.filter_query).desired_width(ui.available_width() - 62.0).hint_text("Filter..."));
        if ui.small_button(shape_arabic("تحديث")).clicked() {
            state.request_sync();
        }
    });
    ui.add_space(4.0);
    let query = state.filter_query.trim().to_ascii_lowercase();
    let recipes = state.brain.recipes.clone();
    let actions = state.brain.actions.clone();
    ScrollArea::vertical().id_salt("ms_studio_recipes_scroll").auto_shrink([false, false]).show(ui, |ui| {
        ui.strong(format!("{} ({})", shape_arabic("الوصفات الجاهزة"), recipes.len()));
        ui.add_space(2.0);
        if recipes.is_empty() {
            ui.weak(shape_arabic("لا توجد وصفات محمّلة — تأكد من تشغيل الخادم."));
        }
        for recipe in &recipes {
            if !query.is_empty() && !recipe.name.to_ascii_lowercase().contains(&query) && !recipe.description.to_ascii_lowercase().contains(&query) {
                continue;
            }
            egui::Frame::new().fill(Color32::from_rgb(38, 41, 46)).corner_radius(egui::CornerRadius::same(5)).inner_margin(egui::Margin::same(6)).show(
                ui,
                |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.strong(&recipe.name);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add_enabled(!state.busy, egui::Button::new(shape_arabic("تشغيل"))).clicked() {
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
                        ui.small(&recipe.description);
                    }
                },
            );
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
                    if ui.add_enabled(!state.busy, egui::Button::new(shape_arabic("تشغيل"))).clicked() {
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
                    if ui.add_enabled(!state.busy, egui::Button::new(shape_arabic("إضافة نص"))).clicked() {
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
    egui::Frame::new().fill(Color32::from_rgb(38, 41, 46)).corner_radius(egui::CornerRadius::same(5)).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let title = if profile.label.is_empty() { &profile.key } else { &profile.label };
            ui.strong(title);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(!state.busy, egui::Button::new(shape_arabic("تطبيق"))).clicked() {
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
    let width = ui.available_width().max(120.0);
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
        ui.separator();
        ui.strong(shape_arabic("محرك المحادثة"));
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
            ChatEngineKind::OpenCode => {
                ui.small("OpenCode Server URL:");
                ui.add(egui::TextEdit::singleline(&mut state.config.opencode_url).desired_width(f32::INFINITY));
            }
        }
    });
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
    if cleaned.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&cleaned[0..2], 16).ok()?;
    let g = u8::from_str_radix(&cleaned[2..4], 16).ok()?;
    let b = u8::from_str_radix(&cleaned[4..6], 16).ok()?;
    Some(Color32::from_rgb(r, g, b))
}
