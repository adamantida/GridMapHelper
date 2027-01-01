//! Модальное подтверждение удаления объектов полотна.
//!
//! `App` вызывает [`show_delete_confirmation`] каждый кадр после отрисовки полотна
//! и плавающих панелей. Подтверждение (`Enter`/`Space` без повтора или кнопка)
//! выполняет [`super::input::confirm_pending_delete`], отмена (`Esc` или кнопка) —
//! [`super::input::cancel_pending_delete`]. Клавиши меню, активировавшие пункт
//! «Удалить…», потребляются в `handle_canvas_input_egui`, поэтому один `Enter` на
//! пункте меню только открывает диалог и не подтверждает его в том же кадре.

use egui::{
    Align2, Color32, Context, CornerRadius, Frame, Id, Key, Margin, Order, Sense, Shadow, Stroke,
};

use crate::app::tab::AtlasTab;
use crate::theme::FontRole;
use crate::theme::palette::{ATLAS_MASTER, CONTROL_RADIUS, PANEL_RADIUS};

use super::input::{CanvasState, InputOutcome, cancel_pending_delete, confirm_pending_delete};
use super::text::{self, TextStyle, TextWrap};

fn modal_button(ui: &mut egui::Ui, width: f32, label: &str, danger: bool) -> bool {
    let p = &ATLAS_MASTER;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 32.0), Sense::click());
    let hovered = response.hovered();
    let clicked = response.clicked_by(egui::PointerButton::Primary);
    let painter = ui.painter();
    let (fill, stroke, text_color) = if danger {
        (
            if hovered {
                p.danger_soft
            } else {
                Color32::TRANSPARENT
            },
            p.danger_border,
            if hovered {
                p.danger_hover
            } else {
                p.danger_text
            },
        )
    } else {
        (
            if hovered {
                p.panel_3
            } else {
                Color32::TRANSPARENT
            },
            p.line_strong,
            p.text,
        )
    };
    painter.rect_filled(rect, CONTROL_RADIUS, fill);
    painter.rect_stroke(
        rect,
        CONTROL_RADIUS,
        Stroke::new(1.0, stroke),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontRole::SansBold.font_id(12.0),
        text_color,
    );
    clicked
}

fn key_confirm_or_cancel(ctx: &Context) -> (bool, bool) {
    if ctx.egui_wants_keyboard_input() {
        // Фокус в текстовом поле (например, в инспекторе): Enter/Space/Esc
        // принадлежат полю ввода, а не скрытому подтверждению удаления.
        return (false, false);
    }
    ctx.input(|input| {
        let mut escape = false;
        let mut enter = false;
        for event in &input.events {
            if let egui::Event::Key {
                key,
                pressed: true,
                repeat: false,
                ..
            } = event
            {
                match key {
                    Key::Escape => escape = true,
                    Key::Enter | Key::Space => enter = true,
                    _ => {}
                }
            }
        }
        (escape, enter)
    })
}

/// Показывает модальное подтверждение удаления (`state.pending_delete`) по центру окна.
///
/// Заголовок переносится максимум на две строки с многоточием и не выходит за
/// ширину диалога; высота диалога учитывает фактическую высоту заголовка и текста.
/// `Esc` — отмена, `Enter`/`Space` (без повтора) — подтверждение, кнопки — мышью.
/// Возвращает результат подтверждения/отмены для `App`; если ожидающего удаления
/// нет — пустой результат.
pub fn show_delete_confirmation(
    ctx: &Context,
    tab: &mut AtlasTab,
    state: &mut CanvasState,
) -> InputOutcome {
    let Some(pending) = state.pending_delete.clone() else {
        return InputOutcome::default();
    };
    let p = &ATLAS_MASTER;
    let bounds = ctx.content_rect();
    let width = 392.0;
    let content_width = width - 40.0;
    let title_style = TextStyle::new(FontRole::SansBold, 16.0, 1.25, 0.0, false);
    let title_galley = text::layout_text(
        ctx,
        &pending.title,
        title_style,
        1.0,
        p.text,
        TextWrap::clamped(content_width, 2),
    );
    let title_height = title_galley.size().y;
    let message_style = TextStyle::new(FontRole::Sans, 12.5, 1.45, 0.0, false);
    let message_galley = text::layout_text(
        ctx,
        &pending.message,
        message_style,
        1.0,
        p.text_2,
        TextWrap::width(content_width),
    );
    let message_height = message_galley.size().y;
    let height = 20.0 + title_height + 10.0 + message_height + 20.0 + 32.0 + 20.0;
    let top_left = egui::pos2(
        (bounds.center().x - width * 0.5).max(bounds.left() + 8.0),
        (bounds.center().y - height * 0.5).max(bounds.top() + 8.0),
    );
    let _ = egui::Area::new(Id::unique("gridmap_delete_confirmation_scrim"))
        .order(Order::Foreground)
        .fixed_pos(bounds.min)
        .movable(false)
        .interactable(false)
        .constrain(false)
        .show(ctx, |ui| {
            ui.painter().rect_filled(bounds, 0.0, p.scrim);
        });
    let mut confirm = false;
    let mut cancel = false;
    let area = egui::Area::new(Id::unique("gridmap_delete_confirmation"))
        .order(Order::Foreground)
        .fixed_pos(top_left)
        .movable(false)
        .interactable(true)
        .constrain(false);
    area.show(ctx, |ui| {
        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
        let frame = Frame::new()
            .fill(p.panel_2)
            .stroke(Stroke::new(1.0, p.line))
            .corner_radius(CornerRadius::same(PANEL_RADIUS as u8))
            .inner_margin(Margin::same(20))
            .shadow(Shadow {
                offset: [0, 6],
                blur: 16,
                spread: 0,
                color: p.floating_shadow,
            });
        frame.show(ui, |ui| {
            ui.set_min_width(content_width);
            ui.set_max_width(content_width);
            let (title_rect, _) =
                ui.allocate_exact_size(egui::vec2(content_width, title_height), Sense::hover());
            ui.painter()
                .galley(title_rect.left_top(), title_galley.clone(), p.text);
            ui.add_space(10.0);
            let (msg_rect, _) =
                ui.allocate_exact_size(egui::vec2(content_width, message_height), Sense::hover());
            ui.painter()
                .galley(msg_rect.left_top(), message_galley.clone(), p.text_2);
            ui.add_space(20.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(10.0, 0.0);
                let button_width = (content_width - 10.0) * 0.5;
                if modal_button(ui, button_width, &pending.cancel_label, false) {
                    cancel = true;
                }
                if modal_button(ui, button_width, &pending.confirm_label, true) {
                    confirm = true;
                }
            });
        });
    });
    if cancel {
        return cancel_pending_delete(state);
    }
    if confirm {
        return confirm_pending_delete(tab, state);
    }
    // В кадре, где pending_delete только что создан обработчиком ввода меню
    // (Enter/Space по «Удалить…»), подтверждение требует отдельного действия.
    if state.pending_delete_fresh {
        state.pending_delete_fresh = false;
        return InputOutcome::default();
    }
    let (escape, enter) = key_confirm_or_cancel(ctx);
    if escape {
        return cancel_pending_delete(state);
    }
    if enter {
        return confirm_pending_delete(tab, state);
    }
    InputOutcome::default()
}
