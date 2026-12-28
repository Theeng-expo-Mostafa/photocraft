//! Conversation presenter: keep composing, reading, and attachment controls independent.

use egui::{Align, Color32, Key, KeyboardShortcut, Layout, Modifiers, RichText, ScrollArea, Ui, Vec2};
use serde_json::Value;

use super::MsStudioState;
use super::arabic::shape_arabic;
use super::models::{AssetItem, ChatMessage, ExtensionAction};
use super::ui_tabs::{asset_title, parse_hex_color};
use crate::theme::{Tokens, arabic_bold, arabic_regular};

/// Size all regions before drawing. ScrollArea starts at the available rect's
/// minimum point, so it must not be used to stack bounded regions bottom-up.
pub(super) fn draw_chat_tab(state: &mut MsStudioState, ui: &mut Ui) -> egui::Response {
    let tool_open = state.show_ref_input || state.show_design_editor || state.show_taste_form;
    let spacing = ui.spacing().item_spacing.y;
    let send_height = ui.spacing().interact_size.y.max(30.0);
    let width = ui.available_width().max(0.0);
    let gaps = (if tool_open { 4.0 } else { 3.0 }) * spacing;
    let remaining = (ui.available_height() - send_height - gaps).max(0.0);
    let composer_height = (remaining * 0.25).clamp(36.0, 96.0).min(remaining);
    let remaining = remaining - composer_height;
    let toolbar_height = (remaining * 0.30).clamp(36.0, 60.0).min(remaining);
    let remaining = remaining - toolbar_height;
    let editor_height = if tool_open { (remaining * 0.60).min(180.0) } else { 0.0 };
    let history_height = remaining - editor_height;

    ui.with_layout(Layout::top_down(Align::Min), |ui| {
        bounded_region(ui, width, history_height, |ui| conversation(state, ui));
        bounded_region(ui, width, toolbar_height, |ui| {
            ScrollArea::vertical().id_salt("ms_studio_tool_bar").max_height(toolbar_height)
                .min_scrolled_height(0.0).auto_shrink([false, false])
                .show(ui, |ui| tool_bar(state, ui));
        });
        if tool_open {
            bounded_region(ui, width, editor_height, |ui| tool_area(state, ui));
        }
        let enter = bounded_region(ui, width, composer_height, |ui| composer(state, ui));
        let send = send_row(state, ui);
        if send.clicked() || enter {
            state.send_chat();
        }
        send
    }).inner
}

fn bounded_region<R>(ui: &mut Ui, width: f32, height: f32, draw: impl FnOnce(&mut Ui) -> R) -> R {
    let size = Vec2::new(width, height);
    ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
        // Keep the allocated slot even when the contents are shorter.
        ui.set_min_size(size);
        ui.set_clip_rect(ui.clip_rect().intersect(ui.max_rect()));
        draw(ui)
    }).inner
}

fn send_row(state: &mut MsStudioState, ui: &mut Ui) -> egui::Response {
    let tokens = Tokens::get(ui.ctx());
    // Allocate the button at its measured height rather than inside a wrapped
    // row whose initial interaction height can be shorter than the button.
    let width = ui.available_width().max(0.0);
    ui.add_enabled(
        state.can_send_chat(),
        egui::Button::new(RichText::new(shape_arabic("إرسال")).color(tokens.primary_text))
            .fill(tokens.primary_bg).min_size(Vec2::new(width, 30.0)),
    ).on_hover_text("Enter to send; Shift+Enter for a new line")
}

fn composer(state: &mut MsStudioState, ui: &mut Ui) -> bool {
    let height = ui.available_height().max(0.0);
    ScrollArea::vertical().id_salt("ms_studio_composer_text")
        .max_height(height).min_scrolled_height(0.0).auto_shrink([false, true])
        .show(ui, |ui| {
            let id = ui.make_persistent_id("ms_studio_prompt");
            let focused = ui.memory(|memory| memory.has_focus(id));
            let enter = focused && ui.input_mut(take_send_key);
            let response = ui.add(
                egui::TextEdit::multiline(&mut state.chat_input).id(id)
                    .font(arabic_regular(14.0)).desired_rows(2).desired_width(f32::INFINITY)
                    .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
                    .hint_text(shape_arabic("اكتب رسالتك • Enter للإرسال")),
            );
            if response.changed() {
                state.bump();
            }
            enter
        }).inner
}

// Shift+Enter belongs to TextEdit; key repeats must not send a second request.
fn take_send_key(input: &mut egui::InputState) -> bool {
    let mut send = false;
    input.events.retain(|event| {
        if let egui::Event::Key { key: Key::Enter, pressed: true, modifiers, repeat, .. } = event
            && *modifiers == Modifiers::NONE
        {
            send |= !*repeat;
            false
        } else {
            true
        }
    });
    send
}

fn tool_bar(state: &mut MsStudioState, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        if ui.selectable_label(state.show_ref_input, shape_arabic("إرفاق مرجع")).clicked() {
            state.show_ref_input = !state.show_ref_input;
            state.show_design_editor = false;
            state.show_taste_form = false;
            state.bump();
        }
        if ui.selectable_label(state.show_design_editor, "DESIGN.md").clicked() {
            state.show_design_editor = !state.show_design_editor;
            if state.show_design_editor && state.design_md.is_empty() && !state.design_dirty && !state.busy {
                state.request_load_design();
            }
            state.show_ref_input = false;
            state.show_taste_form = false;
            state.bump();
        }
        if ui.selectable_label(state.show_taste_form, shape_arabic("حفظ الذوق")).clicked() {
            state.show_taste_form = !state.show_taste_form;
            state.show_ref_input = false;
            state.show_design_editor = false;
            state.bump();
        }
        if ui.add_enabled(!state.busy && !state.messages.is_empty(), egui::Button::new(shape_arabic("مسح المحادثة"))).clicked() {
            state.messages.clear();
            state.bump();
        }
    });
    if !state.reference_path.is_empty() {
        ui.add(egui::Label::new(RichText::new(reference_status(state)).small()).wrap());
    }
}

fn reference_status(state: &MsStudioState) -> String {
    let name = std::path::Path::new(&state.reference_path).file_name().and_then(|name| name.to_str()).unwrap_or("Reference");
    let status = if state.reference_analysis.is_some() { "تم التحليل" } else { "بانتظار التحليل" };
    format!("{name} · {}", shape_arabic(status))
}

fn tool_area(state: &mut MsStudioState, ui: &mut Ui) {
    let height = ui.available_height().max(0.0);
    ScrollArea::vertical().id_salt("ms_studio_tool_editor")
        .max_height(height).min_scrolled_height(0.0).auto_shrink([false, true])
        .show(ui, |ui| {
            if state.show_ref_input {
                reference_editor(state, ui);
            } else if state.show_design_editor {
                design_editor(state, ui);
            } else if state.show_taste_form {
                taste_editor(state, ui);
            }
        });
}

fn conversation(state: &mut MsStudioState, ui: &mut Ui) {
    let mut insert_asset = None;
    ScrollArea::vertical().id_salt("ms_studio_chat_scroll")
        .max_height(ui.available_height().max(0.0)).min_scrolled_height(0.0)
        .auto_shrink([false, false]).stick_to_bottom(true)
        .show(ui, |ui| {
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                if state.messages.is_empty() {
                    ui.weak(shape_arabic("ابدأ محادثة مع الوكيل أو أرفق مرجعًا"));
                }
                for (index, message) in state.messages.iter().enumerate() {
                    ui.push_id(index, |ui| {
                        message_card(ui, message, &mut insert_asset, state.busy);
                    });
                    ui.add_space(6.0);
                }
            });
        });
    if let Some(asset) = insert_asset {
        state.dispatch_extension(ExtensionAction::InsertAsset { asset, remove_background: false });
    }
}

fn message_card(ui: &mut Ui, message: &ChatMessage, insert_asset: &mut Option<AssetItem>, busy: bool) {
    let tokens = Tokens::get(ui.ctx());
    let user = message.role == "user";
    let fill = if user { tokens.field } else { tokens.card };
    let role = if user { "أنت" } else { "الوكيل" };
    egui::Frame::new().fill(fill).stroke(egui::Stroke::new(1.0, tokens.card_border))
        .corner_radius(tokens.radius_lg as u8).inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(shape_arabic(role)).font(arabic_bold(13.0)).color(tokens.text));
            ui.add(egui::Label::new(RichText::new(shape_arabic(&message.content)).font(arabic_regular(14.0)).color(tokens.text)).wrap().selectable(true));
            tool_trace(ui, message);
            for asset in &message.assets {
                ui.label(asset_title(asset));
                if ui.add_enabled(!busy, egui::Button::new(shape_arabic("إدراج كـ Layer"))).clicked() {
                    *insert_asset = Some(asset.clone());
                }
            }
        });
}

fn tool_trace(ui: &mut Ui, message: &ChatMessage) {
    if message.router.is_empty() && message.tool_trace.is_empty() {
        return;
    }
    egui::CollapsingHeader::new(format!("{} · {}", shape_arabic("الأدوات والمزوّد"), message.tool_trace.len()))
        .id_salt("response_trace").show(ui, |ui| {
            if !message.router.is_empty() {
                ui.add(egui::Label::new(&message.router).wrap().selectable(true));
            }
            for trace in &message.tool_trace {
                ui.add(egui::Label::new(trace).wrap().selectable(true));
            }
        });
}

fn reference_editor(state: &mut MsStudioState, ui: &mut Ui) {
    let response = ui.add_enabled(!state.busy, egui::Button::new(shape_arabic("اختار صورة أو اسحبها هنا")).min_size(Vec2::new(ui.available_width(), 34.0)));
    state.reference_drop_rect = Some(response.rect.intersect(ui.clip_rect()));
    if response.clicked() {
        state.choose_reference = true;
    }
    if !state.reference_path.is_empty() {
        ui.add(egui::Label::new(reference_status(state)).wrap());
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(!state.busy, egui::Button::new(shape_arabic("تحليل المرجع"))).clicked() {
                state.request_analyze_reference();
            }
            if ui.add_enabled(!state.busy, egui::Button::new(shape_arabic("إزالة المرجع"))).clicked() {
                state.set_reference(String::new());
            }
        });
    }
    if let Some(analysis) = &state.reference_analysis {
        reference_details(ui, analysis);
    }
}

fn reference_details(ui: &mut Ui, analysis: &Value) {
    if let (Some(width), Some(height)) = (analysis["width"].as_u64(), analysis["height"].as_u64()) {
        ui.label(format!("{width} × {height} px"));
    }
    if let Some(zone) = analysis["suggested_safe_zone"].as_str() {
        ui.add(egui::Label::new(format!("{}: {zone}", shape_arabic("منطقة الأمان المقترحة"))).wrap());
    }
    if let Some(palette) = analysis["palette_60_30_10"].as_object() {
        for (key, label) in [("primary_60", "Primary"), ("secondary_30", "Secondary"), ("accent_10", "Accent")] {
            if let Some(hex) = palette.get(key).and_then(Value::as_str) {
                swatch_row(ui, label, hex, palette.get("measured_shares_pct").and_then(|shares| shares[key].as_f64()));
            }
        }
    }
    if let Some(profile) = analysis["suggested_brand_profile"].as_object() {
        ui.collapsing(shape_arabic("هوية العلامة المقترحة"), |ui| {
            for (key, value) in profile {
                ui.add(egui::Label::new(format!("{key}: {value}")).wrap());
            }
        });
    }
    if let Some(ocr) = analysis.get("ocr") {
        ocr_details(ui, ocr);
    }
    ui.add(egui::Label::new(RichText::new(shape_arabic("تحليل الألوان والنصوص فقط، ليس تحليلًا بصريًا كاملًا.")).color(Tokens::get(ui.ctx()).text_dim)).wrap());
}

fn swatch_row(ui: &mut Ui, label: &str, hex: &str, share: Option<f64>) {
    ui.horizontal_wrapped(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 3, parse_hex_color(hex).unwrap_or(Color32::TRANSPARENT));
        let share = share.map(|value| format!(" · {value:.1}% measured")).unwrap_or_default();
        ui.small(format!("{label}: {hex}{share}"));
    });
}

fn ocr_details(ui: &mut Ui, ocr: &Value) {
    if ocr["skipped"].as_bool() == Some(true) {
        ui.weak(shape_arabic("لم يُنفّذ استخراج النصوص"));
    } else if ocr["ok"].as_bool() != Some(true) {
        ui.add(egui::Label::new(format!("{}: {}", shape_arabic("تعذّر استخراج النصوص"), ocr["error"].as_str().unwrap_or("No text result"))).wrap());
    } else {
        egui::CollapsingHeader::new(shape_arabic("النص المستخرج")).show(ui, |ui| {
            ui.add(egui::Label::new(shape_arabic(ocr["full_text"].as_str().unwrap_or(""))).wrap().selectable(true));
        });
    }
}

fn design_editor(state: &mut MsStudioState, ui: &mut Ui) {
    ui.add(egui::Label::new(format!("{}: {}", shape_arabic("المشروع الحالي"), state.project_slug)).wrap());
    ui.add_enabled(!state.busy, egui::TextEdit::singleline(&mut state.design_project_input).hint_text(shape_arabic("معرّف المشروع")).desired_width(f32::INFINITY));
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(!state.busy, egui::Button::new(shape_arabic("تحميل"))).clicked() {
            state.request_load_design();
        }
        if ui.add_enabled(!state.busy && state.design_dirty, egui::Button::new(shape_arabic("حفظ"))).clicked() {
            state.request_save_design();
        }
    });
    let response = ui.add_enabled(!state.busy, egui::TextEdit::multiline(&mut state.design_md)
        .desired_rows(4).desired_width(f32::INFINITY).hint_text("DESIGN.md"));
    if response.changed() {
        state.design_dirty = true;
        state.bump();
    }
    if state.design_dirty {
        ui.weak(shape_arabic("تعديلات غير محفوظة"));
    }
}

fn taste_editor(state: &mut MsStudioState, ui: &mut Ui) {
    ui.add(egui::Label::new(format!("{}: {}", shape_arabic("المشروع الحالي"), state.project_slug)).wrap());
    ui.label(shape_arabic("اسم الوصفة"));
    ui.add(egui::TextEdit::singleline(&mut state.taste_recipe_name).desired_width(f32::INFINITY));
    ui.label(shape_arabic("الدرس / الذوق المحفوظ"));
    ui.add(egui::TextEdit::multiline(&mut state.taste_lesson_text).desired_rows(3).desired_width(f32::INFINITY));
    if ui.add_enabled(!state.busy && !state.taste_recipe_name.trim().is_empty() && !state.taste_lesson_text.trim().is_empty(),
        egui::Button::new(shape_arabic("حفظ وتعلّم الآن"))).clicked() {
        state.request_save_taste();
    }
}
