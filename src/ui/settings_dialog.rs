//! Окно настроек: качество AVIF и три шаблона путей.
//!
//! Растягиваемая модалка через [`super::modals::resizable_modal_shell`];
//! изменения возвращаются в `App` флагом `true` в кадре изменения, чтобы
//! приложение сохранило настройки. Бизнес-логики здесь нет: только
//! редактирование полей [`AppSettings`].

use egui::{
    CornerRadius, CursorIcon, FontId, Frame, Label, Margin, RichText, ScrollArea, Sense, Stroke,
    StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::app::{AppSettings, PATH_TEMPLATE_NAMES, PathTemplate};
use crate::model::{PathKind, PathRouting, PathShape};
use crate::theme::{BUTTON_HEIGHT, CONTROL_RADIUS, FontRole, PANEL_RADIUS, palette};

use super::modals::{SETTINGS_DIALOG_ID, modal_title_bar, resizable_modal_shell};
use super::widgets::{field_label, flat_combo_scope, keyboard_activated, paint_focus_ring};

/// Размер поверхности окна настроек по умолчанию (px).
pub(crate) const SETTINGS_DIALOG_DEFAULT_SIZE: [f32; 2] = [560.0, 460.0];
/// Минимальный размер поверхности окна настроек (px).
pub(crate) const SETTINGS_DIALOG_MIN_SIZE: [f32; 2] = [420.0, 340.0];

/// Показывает окно настроек; возвращает `true`, если настройки изменились в этом кадре.
///
/// Закрытие — крестик, `Esc` или клик по затемнению (`*open = false`).
/// Качество AVIF ограничивается диапазоном 1..=100, шаблоны путей
/// редактируются на месте в `settings.path_templates`.
pub fn show_settings_dialog(
    ctx: &egui::Context,
    open: &mut bool,
    settings: &mut AppSettings,
) -> bool {
    if !*open {
        return false;
    }
    let mut close = false;
    let mut changed = false;
    let response = resizable_modal_shell(
        ctx,
        SETTINGS_DIALOG_ID,
        SETTINGS_DIALOG_DEFAULT_SIZE,
        vec2(SETTINGS_DIALOG_MIN_SIZE[0], SETTINGS_DIALOG_MIN_SIZE[1]),
        |ui| {
            modal_title_bar(ui, "Настройки", &mut close);
            ui.add_space(14.0);
            let scroll_max = ui.available_height().max(80.0);
            ScrollArea::vertical()
                .id_salt("gridmap_settings_body")
                .auto_shrink([false, false])
                .max_height(scroll_max)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing = Vec2::ZERO;

                    section_title(ui, "Изображения");
                    ui.add_space(4.0);
                    note(
                        ui,
                        "Качество AVIF для новых импортов (1–100, по умолчанию 75). Применяется к новым изображениям; уже закодированные не перекодируются, оригиналы в .gridmap не пишутся.",
                    );
                    ui.add_space(10.0);
                    field_label(ui, "Качество AVIF");
                    ui.add_space(6.0);
                    let old_quality = settings.avif_quality;
                    let mut quality = old_quality.clamp(1, 100);
                    let _ = quality_slider(ui, &mut quality);
                    if quality != old_quality {
                        settings.avif_quality = quality;
                        changed = true;
                    }
                    ui.add_space(6.0);
                    note(ui, "1 — минимальный размер файла, 100 — максимальное качество.");

                    ui.add_space(14.0);
                    separator(ui);
                    ui.add_space(14.0);

                    section_title(ui, "Шаблоны путей");
                    ui.add_space(4.0);
                    note(
                        ui,
                        "Три шаблона для инструмента «Путь со стрелкой». Активный шаблон выбирается на панели инструмента; параметры сохраняются между запусками.",
                    );
                    let active = settings.selected_path_template;
                    for (index, template) in settings.path_templates.iter_mut().enumerate() {
                        ui.add_space(10.0);
                        template_card(ui, index, template, active == index, &mut changed);
                    }
                });
        },
    );
    if close || response.should_close() {
        *open = false;
    }
    changed
}

fn section_title(ui: &mut Ui, text: &str) {
    let p = palette();
    ui.add(
        Label::new(
            RichText::new(text)
                .font(FontId::new(13.5, FontRole::SansBold.family()))
                .color(p.text),
        )
        .wrap(),
    );
}

fn note(ui: &mut Ui, text: &str) {
    let p = palette();
    ui.add(
        Label::new(
            RichText::new(text)
                .font(FontId::new(11.0, FontRole::Sans.family()))
                .color(p.field_note),
        )
        .wrap(),
    );
}

fn separator(ui: &mut Ui) {
    let p = palette();
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter()
        .hline(rect.x_range(), rect.center().y, Stroke::new(1.0, p.line));
}

/// Рамка одного шаблона пути: название, вид, форма, прохождение и направление.
fn template_card(
    ui: &mut Ui,
    index: usize,
    template: &mut PathTemplate,
    active: bool,
    changed: &mut bool,
) {
    let p = palette();
    const KIND_IDS: [&str; 3] = [
        "gridmap_settings_t0_kind",
        "gridmap_settings_t1_kind",
        "gridmap_settings_t2_kind",
    ];
    const SHAPE_IDS: [&str; 3] = [
        "gridmap_settings_t0_shape",
        "gridmap_settings_t1_shape",
        "gridmap_settings_t2_shape",
    ];
    const ROUTING_IDS: [&str; 3] = [
        "gridmap_settings_t0_routing",
        "gridmap_settings_t1_routing",
        "gridmap_settings_t2_routing",
    ];
    Frame::new()
        .fill(p.panel)
        .stroke(Stroke::new(1.0, p.line))
        .corner_radius(CornerRadius::same(PANEL_RADIUS as u8))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.add(Label::new(
                    RichText::new(PATH_TEMPLATE_NAMES[index])
                        .font(FontId::new(12.5, FontRole::SansBold.family()))
                        .color(p.text),
                ));
                if active {
                    Frame::new()
                        .fill(p.accent_soft)
                        .stroke(Stroke::new(1.0, p.accent_border))
                        .corner_radius(CornerRadius::same(CONTROL_RADIUS as u8))
                        .inner_margin(Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.add(Label::new(
                                RichText::new("активный")
                                    .font(FontId::new(10.5, FontRole::SansMedium.family()))
                                    .color(p.accent_bright),
                            ));
                        });
                }
            });
            ui.add_space(8.0);
            let width = ui.available_width();
            let gap = 8.0;
            let col = ((width - gap * 2.0) / 3.0).max(90.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.vertical(|ui| {
                    ui.set_width(col);
                    field_label(ui, "Вид");
                    ui.add_space(4.0);
                    if let Some(value) = option_combo(
                        ui,
                        KIND_IDS[index],
                        &[
                            (PathKind::Road, "Дорога"),
                            (PathKind::Trail, "Тропа"),
                            (PathKind::Secret, "Тайная тропа"),
                        ],
                        template.kind,
                    ) {
                        template.kind = value;
                        *changed = true;
                    }
                });
                ui.vertical(|ui| {
                    ui.set_width(col);
                    field_label(ui, "Форма");
                    ui.add_space(4.0);
                    if let Some(value) = option_combo(
                        ui,
                        SHAPE_IDS[index],
                        &[
                            (PathShape::Curved, "Изгибистая"),
                            (PathShape::Flex, "Гибкая"),
                            (PathShape::Angular, "Угловая"),
                        ],
                        template.shape,
                    ) {
                        template.shape = value;
                        *changed = true;
                    }
                });
                ui.vertical(|ui| {
                    ui.set_width(col);
                    field_label(ui, "Прохождение");
                    ui.add_space(4.0);
                    if let Some(value) = option_combo(
                        ui,
                        ROUTING_IDS[index],
                        &[
                            (PathRouting::Over, "По картинке"),
                            (PathRouting::Around, "В обход"),
                        ],
                        template.routing,
                    ) {
                        template.routing = value;
                        *changed = true;
                    }
                });
            });
            ui.add_space(8.0);
            if toggle_switch(ui, "В обе стороны", template.bidirectional) {
                template.bidirectional = !template.bidirectional;
                *changed = true;
            }
        });
}

/// Комбобокс выбора одного значения из фиксированного списка; возвращает новое значение.
fn option_combo<T: Copy + PartialEq>(
    ui: &mut Ui,
    id_salt: &str,
    options: &[(T, &str)],
    current: T,
) -> Option<T> {
    let selected_text = options
        .iter()
        .find(|(value, _)| *value == current)
        .map(|(_, label)| *label)
        .unwrap_or(options.first().map(|(_, label)| *label).unwrap_or(""));
    let width = ui.available_width();
    let mut chosen = current;
    flat_combo_scope(ui, BUTTON_HEIGHT, |ui| {
        egui::ComboBox::from_id_salt(id_salt)
            .selected_text(selected_text)
            .width(width)
            .show_ui(ui, |ui| {
                for (value, label) in options {
                    ui.selectable_value(&mut chosen, *value, *label);
                }
            });
    });
    (chosen != current).then_some(chosen)
}

/// Плоский переключатель «В обе стороны» справа от подписи.
fn toggle_switch(ui: &mut Ui, label: &str, value: bool) -> bool {
    let p = palette();
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click());
    let response = response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Двунаправленная стрелка: наконечники с обоих концов");
    let hovered = response.hovered();
    let focused = response.has_focus();
    let clicked = response.clicked() || keyboard_activated(ui, &response);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, value, label));
    let painter = ui.painter().with_clip_rect(rect.expand(3.0));
    let font = FontId::new(12.0, FontRole::SansMedium.family());
    let galley = painter.layout_no_wrap(label.to_owned(), font, p.text);
    painter.galley(
        pos2(rect.left(), rect.center().y - galley.size().y * 0.5),
        galley,
        p.text,
    );
    let switch_rect =
        egui::Rect::from_center_size(pos2(rect.right() - 18.0, rect.center().y), vec2(36.0, 20.0));
    let radius = CornerRadius::same(10);
    let fill = if value {
        p.accent
    } else if hovered {
        p.line_strong
    } else {
        p.panel_3
    };
    painter.rect_filled(switch_rect, radius, fill);
    painter.rect_stroke(
        switch_rect,
        radius,
        Stroke::new(1.0, if value { p.accent } else { p.line_strong }),
        StrokeKind::Inside,
    );
    let knob_x = if value {
        switch_rect.right() - 10.0
    } else {
        switch_rect.left() + 10.0
    };
    painter.circle_filled(
        pos2(knob_x, switch_rect.center().y),
        7.0,
        if value { p.accent_ink } else { p.text },
    );
    if focused {
        paint_focus_ring(&painter, switch_rect.expand(2.0), 12.0);
    }
    clicked
}

/// Плоский ползунок качества AVIF 1..=100; возвращает `true` при изменении значения.
fn quality_slider(ui: &mut Ui, value: &mut u8) -> bool {
    let p = palette();
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 24.0), Sense::click_and_drag());
    let response = response.on_hover_text("Качество AVIF (1–100)");
    let value_width = 42.0;
    let track_left = rect.left() + 4.0;
    let track_right = (rect.right() - value_width - 10.0).max(track_left + 40.0);
    let center_y = rect.center().y;
    let mut new_value = i32::from(*value);
    if (response.dragged() || response.clicked())
        && let Some(pos) = response.interact_pointer_pos()
    {
        let t = ((pos.x - track_left) / (track_right - track_left).max(1.0)).clamp(0.0, 1.0);
        new_value = (1.0 + t * 99.0).round() as i32;
    }
    if response.has_focus() {
        let (left, right) = ui.input(|input| {
            (
                input.key_pressed(egui::Key::ArrowLeft),
                input.key_pressed(egui::Key::ArrowRight),
            )
        });
        if left {
            new_value -= 1;
        }
        if right {
            new_value += 1;
        }
    }
    let new_value = new_value.clamp(1, 100) as u8;
    let changed = new_value != *value;
    if changed {
        *value = new_value;
    }
    let a11y_value = f64::from(*value);
    response.widget_info(|| egui::WidgetInfo::slider(true, a11y_value, "Качество AVIF"));
    let painter = ui.painter().with_clip_rect(rect.expand(3.0));
    painter.line_segment(
        [pos2(track_left, center_y), pos2(track_right, center_y)],
        Stroke::new(4.0, p.line_strong),
    );
    let t = (f32::from(*value) - 1.0) / 99.0;
    let thumb_x = track_left + (track_right - track_left) * t.clamp(0.0, 1.0);
    painter.line_segment(
        [pos2(track_left, center_y), pos2(thumb_x, center_y)],
        Stroke::new(4.0, p.accent),
    );
    painter.circle_filled(pos2(thumb_x, center_y), 6.0, p.accent);
    painter.circle_stroke(pos2(thumb_x, center_y), 6.0, Stroke::new(1.5, p.bg));
    let text = value.to_string();
    let font = FontId::new(11.0, FontRole::MonoBold.family());
    let galley = painter.layout_no_wrap(text, font, p.text_2);
    painter.galley(
        pos2(
            rect.right() - galley.size().x,
            center_y - galley.size().y * 0.5,
        ),
        galley,
        p.text_2,
    );
    if response.has_focus() {
        painter.circle_stroke(pos2(thumb_x, center_y), 9.0, Stroke::new(2.0, p.focus_ring));
    }
    changed
}
