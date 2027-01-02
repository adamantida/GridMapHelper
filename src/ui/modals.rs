//! Модальные окна и всплывающие элементы: подтверждения, ошибки, тосты,
//! пустое состояние атласа и справочные окна «Горячие клавиши» / «О программе».
//!
//! Бизнес-логики здесь нет: диалог подтверждения только возвращает выбранное
//! действие, а `app` (Task 11) применяет `ConfirmAction` и закрывает состояние.

use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Label, Layout, Margin,
    Painter, Pos2, Rect, Response, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder,
    Vec2, pos2, vec2,
};

use crate::app::{ConfirmDialog, RecoveryChoice, RecoveryEntry, SavedModalSizes, Toast, ToastKind};
use crate::canvas::ExportScale;
use crate::model::Project;
use crate::theme::{
    BUTTON_HEIGHT, CONTROL_RADIUS, FLOATING_RADIUS, FontRole, PANEL_RADIUS, palette, with_alpha,
};

use super::top_bar::{UiIcon, paint_ui_icon};
use super::widgets::{field_label, keyboard_activated, paint_focus_ring};

/// Размер поверхности окна «Горячие клавиши» по умолчанию (px).
pub(crate) const SHORTCUTS_DIALOG_DEFAULT_SIZE: [f32; 2] = [560.0, 360.0];
/// Минимальный размер поверхности окна «Горячие клавиши» (px).
pub(crate) const SHORTCUTS_DIALOG_MIN_SIZE: [f32; 2] = [380.0, 240.0];
/// Размер поверхности окна «О программе» по умолчанию (px).
pub(crate) const ABOUT_DIALOG_DEFAULT_SIZE: [f32; 2] = [448.0, 260.0];
/// Минимальный размер поверхности окна «О программе» (px).
pub(crate) const ABOUT_DIALOG_MIN_SIZE: [f32; 2] = [320.0, 180.0];
/// Размер поверхности окна экспорта PNG по умолчанию (px).
pub(crate) const EXPORT_DIALOG_DEFAULT_SIZE: [f32; 2] = [440.0, 320.0];
/// Минимальный размер поверхности окна экспорта PNG (px).
pub(crate) const EXPORT_DIALOG_MIN_SIZE: [f32; 2] = [360.0, 240.0];
/// Размер поверхности окна восстановления по умолчанию (px).
pub(crate) const RECOVERY_DIALOG_DEFAULT_SIZE: [f32; 2] = [540.0, 360.0];
/// Минимальный размер поверхности окна восстановления (px).
pub(crate) const RECOVERY_DIALOG_MIN_SIZE: [f32; 2] = [380.0, 260.0];

/// Идентификаторы модалок, размеры которых сохраняются в настройках.
const SAVE_DIALOG_ID: &str = "gridmap_save_dialog";
const SHORTCUTS_DIALOG_ID: &str = "gridmap_shortcuts_dialog";
const ABOUT_DIALOG_ID: &str = "gridmap_about_dialog";
pub(crate) const SETTINGS_DIALOG_ID: &str = "gridmap_settings_dialog";
const EXPORT_DIALOG_ID: &str = "gridmap_export_dialog";
const RECOVERY_DIALOG_ID: &str = "gridmap_recovery_dialog";

/// Результат диалога экспорта PNG.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ExportDialogAction {
    /// Действия нет (окно закрыто или ещё не подтверждено).
    #[default]
    None,
    /// Пользователь нажал «Экспортировать».
    Export,
    /// Пользователь отменил экспорт (кнопка, крестик, `Esc`, клик по затемнению).
    Cancel,
}

/// Действие на экране приветствия при отсутствии открытых вкладок.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WelcomeAction {
    /// Действия нет.
    #[default]
    None,
    /// «Новый атлас» — создать пустую вкладку.
    NewAtlas,
    /// «Тест» — открыть демо-атлас «Земли Семи Ветров» в новой вкладке.
    OpenTest,
}

/// Выбор пользователя в диалоге подтверждения.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConfirmChoice {
    /// Основное действие (`ConfirmDialog::confirm_label`).
    Confirm,
    /// Сохранение перед закрытием (`ConfirmDialog::save_label`).
    Save,
    /// Отмена, `Esc` или клик по затемнению.
    Cancel,
}

/// Описание модального окна ошибки.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorDialog {
    /// Заголовок окна.
    pub title: String,
    /// Основной текст ошибки.
    pub message: String,
    /// Необязательные технические подробности (моноширинный блок с прокруткой).
    pub details: Option<String>,
    /// Подпись кнопки закрытия.
    pub close_label: String,
}

impl ErrorDialog {
    /// Создаёт окно ошибки с кнопкой «Понятно».
    pub fn new(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
            details: None,
            close_label: "Понятно".to_owned(),
        }
    }

    /// Добавляет технические подробности.
    pub fn with_details(mut self, details: impl Into<String>) -> Self {
        self.details = Some(details.into());
        self
    }
}

/// Текст пустого состояния атласа.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmptyState {
    /// Заголовок.
    pub title: &'static str,
    /// Подсказка под заголовком.
    pub hint: &'static str,
}

/// Заголовок пустого атласа.
pub const EMPTY_ATLAS_TITLE: &str = "Атлас пока пуст";
/// Подсказка пустого атласа.
pub const EMPTY_ATLAS_HINT: &str = "Добавьте изображение или загрузите готовый атлас — локации появятся в рамках, а между их точками можно будет провести пути.";

/// Пустое состояние атласа: в проекте нет ни локаций, ни путей, ни заметок.
pub fn empty_state(project: &Project) -> Option<EmptyState> {
    if project.locations.is_empty() && project.paths.is_empty() && project.notes.is_empty() {
        Some(EmptyState {
            title: EMPTY_ATLAS_TITLE,
            hint: EMPTY_ATLAS_HINT,
        })
    } else {
        None
    }
}

/// Возвращает `true`, если показан пустой экран (проект пуст).
///
/// Рисует подсказку по центру доступной области `ui`, не перехватывая ввод.
/// Вызывается из `App`/полотна поверх пустого центрального региона.
pub fn show_empty_state(ui: &mut Ui, project: &Project) -> bool {
    let Some(state) = empty_state(project) else {
        return false;
    };
    let p = palette();
    let rect = ui.max_rect();
    let painter = ui.painter().with_clip_rect(rect);
    let width = (rect.width() - 72.0).clamp(220.0, 430.0);
    let title_font = FontId::new(17.0, FontRole::SansBold.family());
    let hint_font = FontId::new(12.5, FontRole::Sans.family());
    let title = painter.layout_no_wrap(state.title.to_owned(), title_font, p.text);
    let hint = painter.layout(state.hint.to_owned(), hint_font, p.muted, width);
    let title_size = title.size();
    let hint_size = hint.size();
    let emblem = 34.0;
    let gap = 14.0;
    let total = emblem + gap + title_size.y + 8.0 + hint_size.y;
    let top = rect.center().y - total * 0.5;
    let center = pos2(rect.center().x, top + emblem * 0.5);
    paint_map_icon(&painter, center, emblem, p.accent);
    let title_pos = pos2(rect.center().x - title_size.x * 0.5, top + emblem + gap);
    painter.galley(title_pos, title, p.text);
    let hint_pos = pos2(
        rect.center().x - hint_size.x * 0.5,
        title_pos.y + title_size.y + 8.0,
    );
    painter.galley(hint_pos, hint, p.muted);
    true
}

/// Центрированный экран приветствия при отсутствии открытых вкладок.
///
/// Рисует эмблему-карту, заголовок «Атлас Мастера», подсказку и две кнопки:
/// основную «Новый атлас» и вторичную «Тест». Возвращает выбранное действие;
/// вкладки и приложение создаёт/открывает `App`.
pub fn show_welcome_screen(ui: &mut Ui) -> WelcomeAction {
    let rect = ui.max_rect();
    if rect.width() < 300.0 || rect.height() < 160.0 {
        return WelcomeAction::None;
    }
    let p = palette();
    let center_x = rect.center().x;
    let title_font = FontRole::SerifBold.font_id(28.0);
    let hint_font = FontId::new(13.0, FontRole::Sans.family());
    let title = ui
        .painter()
        .layout_no_wrap("Атлас Мастера".to_owned(), title_font, p.text);
    let title_size = title.size();
    let hint_text = "Создайте новый атлас или откройте демо-атлас, чтобы начать работу.";
    let hint_width = (rect.width() - 48.0).clamp(200.0, 460.0);
    let hint = ui
        .painter()
        .layout(hint_text.to_owned(), hint_font, p.text_2, hint_width);
    let hint_size = hint.size();
    let emblem_box = 88.0;
    let gap_title = 16.0;
    let gap_hint = 10.0;
    let gap_buttons = 24.0;
    let button_height = 40.0;
    let total = emblem_box
        + gap_title
        + title_size.y
        + gap_hint
        + hint_size.y
        + gap_buttons
        + button_height;
    let gap = 12.0;
    let available = (rect.width() - 48.0).max(0.0);
    let button_width = ((available - gap) / 2.0).clamp(120.0, 172.0);
    let total_width = button_width * 2.0 + gap;
    let content_width = total_width.max(hint_size.x).max(title_size.x);
    const WELCOME_PAD: f32 = 24.0;
    if total + WELCOME_PAD * 2.0 > rect.height() || content_width + WELCOME_PAD * 2.0 > rect.width()
    {
        return WelcomeAction::None;
    }
    let painter = ui.painter().with_clip_rect(rect);
    let top = (rect.center().y - total * 0.5).max(rect.top() + WELCOME_PAD);
    let emblem_center = pos2(center_x, top + emblem_box * 0.5);
    painter.circle_stroke(emblem_center, 42.0, Stroke::new(1.0, p.line_strong));
    painter.circle_filled(emblem_center, 40.0, p.accent_soft);
    paint_map_icon(&painter, emblem_center, 54.0, p.accent_bright);
    let title_pos = pos2(center_x - title_size.x * 0.5, top + emblem_box + gap_title);
    painter.galley(title_pos, title, p.text);
    let hint_top = title_pos.y + title_size.y + gap_hint;
    let hint_pos = pos2(center_x - hint_size.x * 0.5, hint_top);
    painter.galley(hint_pos, hint, p.text_2);
    let button_y = hint_top + hint_size.y + gap_buttons;
    let left = center_x - total_width * 0.5;
    let new_rect = Rect::from_min_size(pos2(left, button_y), vec2(button_width, button_height));
    let test_rect = Rect::from_min_size(
        pos2(left + button_width + gap, button_y),
        vec2(button_width, button_height),
    );
    let new_clicked = welcome_button(
        ui,
        new_rect,
        "Новый атлас",
        WelcomeButtonKind::Primary,
        "gridmap_welcome_new_atlas",
    );
    let test_clicked = welcome_button(
        ui,
        test_rect,
        "Тест",
        WelcomeButtonKind::SecondaryAccent,
        "gridmap_welcome_open_test",
    );
    if new_clicked {
        WelcomeAction::NewAtlas
    } else if test_clicked {
        WelcomeAction::OpenTest
    } else {
        WelcomeAction::None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WelcomeButtonKind {
    Primary,
    SecondaryAccent,
}

fn welcome_button(
    ui: &mut Ui,
    rect: Rect,
    label: &str,
    kind: WelcomeButtonKind,
    id_salt: &'static str,
) -> bool {
    let p = palette();
    let response = ui
        .interact(rect, Id::unique(id_salt), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();
    let focused = response.has_focus();
    let clicked = response.clicked() || keyboard_activated(ui, &response);
    if response.clicked() {
        response.request_focus();
    }
    let radius = CornerRadius::same((CONTROL_RADIUS + 1.0) as u8);
    let (fill, stroke, stroke_width, text_color) = match kind {
        WelcomeButtonKind::Primary => (
            if pressed {
                p.accent_pressed
            } else if hovered {
                p.accent_bright
            } else {
                p.accent
            },
            p.accent,
            1.0,
            p.accent_ink,
        ),
        WelcomeButtonKind::SecondaryAccent => (
            if pressed {
                p.panel_3
            } else if hovered {
                p.accent_soft
            } else {
                Color32::TRANSPARENT
            },
            if hovered || focused {
                p.accent_bright
            } else {
                p.accent_border
            },
            1.0,
            p.accent_bright,
        ),
    };
    let painter = ui.painter().with_clip_rect(rect.expand(4.0));
    if fill != Color32::TRANSPARENT {
        painter.rect_filled(rect, radius, fill);
    }
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(stroke_width, stroke),
        StrokeKind::Inside,
    );
    if focused {
        paint_focus_ring(&painter, rect, CONTROL_RADIUS + 1.0);
    }
    let label_galley = painter.layout_no_wrap(
        label.to_owned(),
        FontId::new(13.0, FontRole::SansBold.family()),
        text_color,
    );
    painter.galley(
        rect.center() - label_galley.size() * 0.5,
        label_galley,
        text_color,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label.to_owned()));
    clicked
}

/// Мягкая тень плавающих поверхностей и тостов: offset [0, 6], blur 16.
pub(super) fn floating_shadow() -> egui::Shadow {
    egui::Shadow {
        offset: [0, 6],
        blur: 16,
        spread: 0,
        color: palette().floating_shadow,
    }
}

/// Вид плоской кнопки диалога или калькулятора.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FlatButtonKind {
    Primary,
    Secondary,
    Danger,
}

/// Рисует плоскую кнопку без градиентов и свечений.
///
/// Primary — заливка `accent`/`accent_ink`, hover `accent_bright`, pressed
/// `accent_pressed`; Secondary — прозрачная с рамкой `line_strong`; Danger —
/// рамка `danger_border` и текст `danger_text`.
pub(super) fn flat_button(
    ui: &mut Ui,
    label: &str,
    kind: FlatButtonKind,
    width: f32,
    enabled: bool,
) -> Response {
    let p = palette();
    let font = FontId::new(12.5, FontRole::SansMedium.family());
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, BUTTON_HEIGHT), sense);
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let (fill, stroke, text_color) = if !enabled {
        (p.panel, p.line, p.faint)
    } else {
        match kind {
            FlatButtonKind::Primary => (
                if pressed {
                    p.accent_pressed
                } else if hovered {
                    p.accent_bright
                } else {
                    p.accent
                },
                p.accent,
                p.accent_ink,
            ),
            FlatButtonKind::Secondary => (
                if pressed {
                    p.panel_3
                } else if hovered {
                    p.surface_hover
                } else {
                    Color32::TRANSPARENT
                },
                p.line_strong,
                if hovered || pressed { p.text } else { p.text_2 },
            ),
            FlatButtonKind::Danger => (
                if pressed {
                    with_alpha(p.danger, 64)
                } else if hovered {
                    p.danger_soft
                } else {
                    Color32::TRANSPARENT
                },
                p.danger_border,
                if hovered || pressed {
                    p.danger_hover
                } else {
                    p.danger_text
                },
            ),
        }
    };
    let radius = CornerRadius::same(CONTROL_RADIUS as u8);
    let painter = ui.painter().with_clip_rect(rect.expand(4.0));
    painter.rect_filled(rect, radius, fill);
    if !enabled || kind != FlatButtonKind::Primary {
        painter.rect_stroke(rect, radius, Stroke::new(1.0, stroke), StrokeKind::Inside);
    }
    if enabled && response.has_focus() {
        paint_focus_ring(&painter, rect, CONTROL_RADIUS);
    }
    let galley = painter.layout_no_wrap(label.to_owned(), font, text_color);
    painter.galley(rect.center() - galley.size() * 0.5, galley, text_color);
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Нажатие кнопки мышью, Enter или Space при клавиатурном фокусе.
pub(super) fn activated(ui: &Ui, response: &Response) -> bool {
    response.clicked() || keyboard_activated(ui, response)
}

/// Показывает модальное подтверждение и возвращает выбор пользователя.
///
/// `None` — пользователь ещё ничего не выбрал в этом кадре. `Esc`, клик по
/// затемнению и кнопка отмены дают [`ConfirmChoice::Cancel`]. Кнопка сохранения
/// показывается только при `dialog.save_label.is_some()`.
pub fn show_confirm_dialog(ctx: &egui::Context, dialog: &ConfirmDialog) -> Option<ConfirmChoice> {
    let response = modal_shell(ctx, "gridmap_confirm_dialog", 382.0, |ui| {
        modal_header(ui, &dialog.title, &dialog.message);
        ui.add_space(20.0);
        let mut choice = None;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if let Some(save_label) = &dialog.save_label {
                let response = modal_button(ui, save_label, FlatButtonKind::Primary);
                if activated(ui, &response) {
                    choice = Some(ConfirmChoice::Save);
                }
            }
            let response = modal_button(ui, &dialog.confirm_label, FlatButtonKind::Danger);
            if activated(ui, &response) {
                choice = Some(ConfirmChoice::Confirm);
            }
            let response = modal_button(ui, &dialog.cancel_label, FlatButtonKind::Secondary);
            if activated(ui, &response) {
                choice = Some(ConfirmChoice::Cancel);
            }
        });
        choice
    });
    if let Some(choice) = response.inner {
        Some(choice)
    } else if response.should_close() {
        Some(ConfirmChoice::Cancel)
    } else {
        None
    }
}

/// Показывает модальное окно ошибки; возвращает `true`, когда пользователь его закрыл.
///
/// Закрытие — кнопка `close_label`, `Esc` или клик по затемнению. `App` по `true`
/// очищает сохранённый `ErrorDialog`.
pub fn show_error_dialog(ctx: &egui::Context, dialog: &ErrorDialog) -> bool {
    let p = palette();
    let response = modal_shell(ctx, "gridmap_error_dialog", 382.0, |ui| {
        modal_header(ui, &dialog.title, &dialog.message);
        if let Some(details) = &dialog.details {
            ui.add_space(12.0);
            Frame::new()
                .fill(p.input_bg)
                .stroke(Stroke::new(1.0, p.line))
                .corner_radius(CornerRadius::same(CONTROL_RADIUS as u8))
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical()
                        .id_salt("gridmap_error_details")
                        .max_height(140.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.add(
                                Label::new(
                                    RichText::new(details.as_str())
                                        .font(FontId::new(11.0, FontRole::Mono.family()))
                                        .color(p.text_2),
                                )
                                .wrap(),
                            );
                        });
                });
        }
        ui.add_space(20.0);
        let mut closed = false;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let response = modal_button(ui, &dialog.close_label, FlatButtonKind::Primary);
            if activated(ui, &response) {
                closed = true;
            }
        });
        closed
    });
    response.inner || response.should_close()
}

/// Общий каркас модального окна: scrim, плоская поверхность, рамка, тень и ширина.
fn modal_shell<R>(
    ctx: &egui::Context,
    id: &'static str,
    width: f32,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::ModalResponse<R> {
    let p = palette();
    egui::Modal::new(Id::unique(id))
        .backdrop_color(p.scrim)
        .frame(
            Frame::new()
                .fill(p.panel_2)
                .stroke(Stroke::new(1.0, p.line))
                .corner_radius(CornerRadius::same(FLOATING_RADIUS as u8))
                .shadow(floating_shadow())
                .inner_margin(Margin::same(24)),
        )
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                add_contents(ui)
            })
            .inner
        })
}

/// Каркас растягиваемой модальной поверхности: scrim, плоская поверхность,
/// рамка, тень и ручка изменения размера в правом нижнем углу.
///
/// Размер хранится в памяти egui по id модалки (в пределах сессии),
/// ограничен `min_size..=screen - 32 px`. Содержимое получает внутренний
/// отступ 24 px и доступную ширину/высоту поверхности. Модалка остаётся
/// центрированной, поэтому при перетаскивании ручки размер меняется
/// симметрично (угол следует за курсором: `+2 × drag_delta`). Если
/// содержимое требует больше высоты, чем заданный размер (например, при
/// закреплённых уведомлениях), поверхность автоматически увеличивается до
/// фактического содержимого в пределах экрана.
pub(super) fn resizable_modal_shell<R>(
    ctx: &egui::Context,
    id: &'static str,
    default_size: impl Into<Vec2>,
    min_size: Vec2,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::ModalResponse<R> {
    let p = palette();
    let min_size = vec2(min_size.x.max(160.0), min_size.y.max(120.0));
    let default_size = default_size.into();
    let max_size = (ctx.content_rect().size() - vec2(32.0, 32.0)).max(min_size);
    let size_key = Id::unique(id).with("size");
    let handle_id = Id::unique(id).with("resize_handle");
    let stored = ctx
        .data(|data| data.get_temp::<Vec2>(size_key))
        .unwrap_or(default_size);
    let mut size = vec2(
        stored.x.clamp(min_size.x, max_size.x),
        stored.y.clamp(min_size.y, max_size.y),
    );
    egui::Modal::new(Id::unique(id))
        .backdrop_color(p.scrim)
        .frame(
            Frame::new()
                .fill(p.panel_2)
                .stroke(Stroke::new(1.0, p.line))
                .corner_radius(CornerRadius::same(FLOATING_RADIUS as u8))
                .shadow(floating_shadow())
                .inner_margin(Margin::same(0)),
        )
        .show(ctx, |ui| {
            let origin = ui.available_rect_before_wrap().min;
            let content_rect = Rect::from_min_size(origin, size);
            let response = ui.scope_builder(UiBuilder::new().max_rect(content_rect), |ui| {
                Frame::new()
                    .inner_margin(Margin::same(24))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.set_min_height(ui.available_height());
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            add_contents(ui)
                        })
                        .inner
                    })
                    .inner
            });
            let inner = response.inner;
            let used = response.response.rect.size();
            let actual_size = vec2(
                size.x.max(used.x).min(max_size.x),
                size.y.max(used.y).min(max_size.y),
            );
            let rect = Rect::from_min_size(origin, actual_size);
            let handle_rect = Rect::from_min_size(rect.max - vec2(22.0, 22.0), vec2(22.0, 22.0));
            let handle_response = ui
                .interact(handle_rect, handle_id, Sense::click_and_drag())
                .on_hover_cursor(CursorIcon::ResizeNwSe);
            if handle_response.dragged() {
                let delta = handle_response.drag_delta() * 2.0;
                size.x = (actual_size.x + delta.x).clamp(min_size.x, max_size.x);
                size.y = (actual_size.y + delta.y).clamp(min_size.y, max_size.y);
                ctx.data_mut(|data| data.insert_temp(size_key, size));
                ctx.request_repaint();
            }
            let painter = ui.painter().with_clip_rect(rect);
            let grip_color = if handle_response.hovered() || handle_response.dragged() {
                p.text
            } else {
                p.muted
            };
            paint_resize_grip(&painter, rect, grip_color);
            inner
        })
}

/// Видимая ручка изменения размера в правом нижнем углу поверхности.
pub(super) fn paint_resize_grip(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = Stroke::new(1.0, color);
    let right = rect.right() - 2.0;
    let bottom = rect.bottom() - 2.0;
    for index in 0..3 {
        // Линии в пределах 9 px от угла: вся видимая ручка попадает в зону
        // захвата угла `Window` (resize_grab_radius_corner = 10 px).
        let size = 2.0 + index as f32 * 2.5;
        painter.line_segment(
            [pos2(right - size, bottom), pos2(right, bottom - size)],
            stroke,
        );
    }
}

/// Общий заголовок модалок подтверждения и ошибки: линейная иконка, заголовок и сообщение.
fn modal_header(ui: &mut Ui, title: &str, message: &str) {
    let p = palette();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (icon_rect, _) = ui.allocate_exact_size(vec2(18.0, 22.0), Sense::hover());
        paint_alert_icon(ui.painter(), icon_rect.center(), 16.0, p.danger_text);
        ui.add(
            Label::new(
                RichText::new(title)
                    .font(FontId::new(17.0, FontRole::SansBold.family()))
                    .color(p.text),
            )
            .wrap(),
        );
    });
    ui.add_space(8.0);
    ui.add(
        Label::new(
            RichText::new(message)
                .font(FontId::new(12.5, FontRole::Sans.family()))
                .color(p.text_2),
        )
        .wrap(),
    );
}

/// Заголовок справочного окна с кнопкой закрытия (линейный крестик 16 px).
pub(super) fn modal_title_bar(ui: &mut Ui, title: &str, close: &mut bool) {
    let p = palette();
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
    let close_rect =
        Rect::from_center_size(pos2(rect.right() - 14.0, rect.center().y), vec2(28.0, 28.0));
    let close_response = ui
        .interact(
            close_rect,
            ui.scope_id().with("modal_close"),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Закрыть");
    let painter = ui.painter().with_clip_rect(rect.expand(3.0));
    let hovered = close_response.hovered();
    if hovered {
        painter.rect_filled(
            close_rect,
            CornerRadius::same(CONTROL_RADIUS as u8),
            p.surface_hover,
        );
    }
    if close_response.has_focus() {
        paint_focus_ring(&painter, close_rect, CONTROL_RADIUS);
    }
    paint_ui_icon(
        &painter,
        close_rect.center(),
        16.0,
        UiIcon::Close,
        if hovered { p.text } else { p.muted },
    );
    let galley = painter.layout_no_wrap(
        title.to_owned(),
        FontId::new(17.0, FontRole::SansBold.family()),
        p.text,
    );
    painter.galley(
        pos2(rect.left(), rect.center().y - galley.size().y * 0.5),
        galley,
        p.text,
    );
    if activated(ui, &close_response) {
        *close = true;
    }
}

/// Показывает тосты в верхней части окна (по центру, под панелью документа).
///
/// Тосты не перехватывают ввод; временем жизни управляет `App`.
pub fn show_toasts(ctx: &egui::Context, toasts: &[Toast]) {
    if toasts.is_empty() {
        return;
    }
    egui::Area::new(Id::unique("gridmap_toasts"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_TOP, vec2(0.0, 88.0))
        .interactable(false)
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            for toast in toasts {
                toast_widget(ui, toast);
            }
        });
}

/// Подсказка поверх окна, пока пользователь перетаскивает файлы в приложение.
///
/// Рисуется слоем Tooltip без интерактивной области, поэтому не перехватывает
/// drop и не мешает работе с окном. Возвращает `true`, пока файлы над окном.
pub fn show_drop_overlay(ctx: &egui::Context) -> bool {
    let hovered = ctx.input(|input| input.raw.hovered_files.len());
    if hovered == 0 {
        return false;
    }
    let p = palette();
    let rect = ctx.content_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        Id::unique("gridmap_drop_overlay"),
    ));
    painter.rect_filled(rect, CornerRadius::ZERO, p.scrim);
    let panel = Rect::from_center_size(
        rect.center(),
        vec2((rect.width() - 96.0).clamp(360.0, 620.0), 196.0),
    );
    painter.rect_filled(
        panel,
        CornerRadius::same(FLOATING_RADIUS as u8),
        with_alpha(p.panel_2, 236),
    );
    let border_rect = panel.shrink(1.0);
    let corners = [
        border_rect.left_top(),
        border_rect.right_top(),
        border_rect.right_bottom(),
        border_rect.left_bottom(),
        border_rect.left_top(),
    ];
    let dash_stroke = Stroke::new(1.5, p.accent);
    for shape in egui::Shape::dashed_line(&corners, dash_stroke, 7.0, 5.0) {
        painter.add(shape);
    }
    let title = painter.layout_no_wrap(
        "Отпустите, чтобы добавить изображения".to_owned(),
        FontId::new(17.0, FontRole::SansBold.family()),
        p.text,
    );
    let hint = painter.layout_no_wrap(
        "PNG, JPEG, WebP, GIF, BMP, SVG, AVIF · до 40 МБ на файл".to_owned(),
        FontId::new(12.5, FontRole::Sans.family()),
        p.text_2,
    );
    let title_h = title.size().y;
    let hint_h = hint.size().y;
    let gap = 12.0;
    let total_h = title_h + gap + hint_h;
    let top = panel.center().y - total_h * 0.5;
    painter.galley(
        pos2(panel.center().x - title.size().x * 0.5, top),
        title,
        p.text,
    );
    painter.galley(
        pos2(panel.center().x - hint.size().x * 0.5, top + title_h + gap),
        hint,
        p.text_2,
    );
    true
}

/// Справочное окно «Горячие клавиши»; возвращает `true`, пока окно открыто.
pub fn show_shortcuts_dialog(ctx: &egui::Context, open: &mut bool) -> bool {
    if !*open {
        return false;
    }
    let mut close = false;
    let response = resizable_modal_shell(
        ctx,
        "gridmap_shortcuts_dialog",
        SHORTCUTS_DIALOG_DEFAULT_SIZE,
        vec2(SHORTCUTS_DIALOG_MIN_SIZE[0], SHORTCUTS_DIALOG_MIN_SIZE[1]),
        |ui| {
            modal_title_bar(ui, "Горячие клавиши", &mut close);
            ui.add_space(16.0);
            let scroll_max = ui.available_height().max(48.0);
            egui::ScrollArea::vertical()
                .id_salt("gridmap_shortcuts_body")
                .auto_shrink([false, false])
                .max_height(scroll_max)
                .show(ui, |ui| {
                    ui.columns(2, |columns| {
                        for column in columns.iter_mut() {
                            column.spacing_mut().item_spacing.y = 6.0;
                        }
                        for (index, (keys, label)) in SHORTCUTS.iter().enumerate() {
                            shortcut_row(&mut columns[index % 2], keys, label);
                        }
                    });
                });
        },
    );
    if close || response.should_close() {
        *open = false;
    }
    *open
}

/// Окно «О программе»; возвращает `true`, пока окно открыто.
pub fn show_about_dialog(ctx: &egui::Context, open: &mut bool) -> bool {
    if !*open {
        return false;
    }
    let p = palette();
    let mut close = false;
    let response = resizable_modal_shell(
        ctx,
        "gridmap_about_dialog",
        ABOUT_DIALOG_DEFAULT_SIZE,
        vec2(ABOUT_DIALOG_MIN_SIZE[0], ABOUT_DIALOG_MIN_SIZE[1]),
        |ui| {
            modal_title_bar(ui, "О программе", &mut close);
            ui.add_space(16.0);
            let scroll_max = ui.available_height().max(48.0);
            egui::ScrollArea::vertical()
            .id_salt("gridmap_about_body")
            .auto_shrink([false, false])
            .max_height(scroll_max)
            .show(ui, |ui| {
        ui.add(
            Label::new(
                RichText::new("GridMapHelper")
                    .font(FontId::new(15.0, FontRole::SansBold.family()))
                    .color(p.text),
            )
            .wrap(),
        );
        ui.add_space(6.0);
        ui.add(
            Label::new(
                RichText::new("«Атлас Мастера» — настольный редактор атласа для D&D")
                    .font(FontId::new(12.5, FontRole::Sans.family()))
                    .color(p.text_2),
            )
            .wrap(),
        );
        ui.add_space(12.0);
        ui.add(
            Label::new(
                RichText::new(
                    "Локации в рамках, точки привязки, направленные пути с временем в пути, заметки, слои, группы, калькулятор маршрутов и матрица минимальных затрат.",
                )
                .font(FontId::new(12.5, FontRole::Sans.family()))
                .color(p.text_2),
            )
            .wrap(),
        );
        ui.add_space(12.0);
        ui.add(
            Label::new(
                RichText::new(format!(
                    "Версия {} · формат проекта .gridmap v1",
                    env!("CARGO_PKG_VERSION")
                ))
                .font(FontId::new(11.0, FontRole::Mono.family()))
                .color(p.muted),
            )
                .wrap(),
            );
            });
        },
    );
    if close || response.should_close() {
        *open = false;
    }
    *open
}

/// Заголовок модалки без кнопки закрытия (для обязательного выбора).
fn dialog_heading(ui: &mut Ui, title: &str) {
    let p = palette();
    ui.add(
        Label::new(
            RichText::new(title)
                .font(FontId::new(17.0, FontRole::SansBold.family()))
                .color(p.text),
        )
        .wrap(),
    );
}

/// Диалог восстановления несохранённых атласов после сбоя/закрытия.
///
/// Показывает список снимков (заголовок, исходный путь, время автосохранения)
/// и возвращает выбор: [`RecoveryChoice::Restore`] — восстановить все вкладки,
/// [`RecoveryChoice::Discard`] — удалить снимки. `Esc` и клик по затемнению
/// возвращают [`RecoveryChoice::None`] (диалог остаётся открытым до решения).
pub fn show_recovery_dialog(ctx: &egui::Context, entries: &[RecoveryEntry]) -> RecoveryChoice {
    if entries.is_empty() {
        return RecoveryChoice::None;
    }
    let p = palette();
    let mut choice = RecoveryChoice::None;
    let _response = resizable_modal_shell(
        ctx,
        RECOVERY_DIALOG_ID,
        RECOVERY_DIALOG_DEFAULT_SIZE,
        vec2(RECOVERY_DIALOG_MIN_SIZE[0], RECOVERY_DIALOG_MIN_SIZE[1]),
        |ui| {
            dialog_heading(ui, "Восстановить несохранённые атласы?");
            ui.add_space(10.0);
            ui.add(
                Label::new(
                    RichText::new(
                        "При прошлом закрытии остались несохранённые атласы. Восстановленные вкладки откроются грязными с прежним путём; файлы на диске не перезаписываются без команды «Сохранить».",
                    )
                    .font(FontId::new(12.5, FontRole::Sans.family()))
                    .color(p.text_2),
                )
                .wrap(),
            );
            ui.add_space(12.0);
            let footer_h = 16.0 + BUTTON_HEIGHT;
            let list_max_h = (ui.available_height() - footer_h).max(80.0);
            ScrollArea::vertical()
                .id_salt("gridmap_recovery_list")
                .auto_shrink([false, false])
                .max_height(list_max_h)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    for entry in entries {
                        Frame::new()
                            .fill(p.panel)
                            .stroke(Stroke::new(1.0, p.line))
                            .corner_radius(CornerRadius::same(PANEL_RADIUS as u8))
                            .inner_margin(Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let title = entry.title.trim();
                                ui.add(
                                    Label::new(
                                        RichText::new(if title.is_empty() {
                                            "Без названия"
                                        } else {
                                            title
                                        })
                                        .font(FontId::new(12.5, FontRole::SansMedium.family()))
                                        .color(p.text),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(4.0);
                                let path_label = match &entry.source_path {
                                    Some(path) => path.display().to_string(),
                                    None => "Новый атлас (файл ещё не сохранён)".to_owned(),
                                };
                                ui.add(
                                    Label::new(
                                        RichText::new(path_label)
                                            .font(FontId::new(10.5, FontRole::Mono.family()))
                                            .color(p.text_2),
                                    )
                                    .wrap(),
                                );
                                let saved_at = entry.saved_at.trim();
                                if !saved_at.is_empty() {
                                    ui.add_space(3.0);
                                    ui.add(
                                        Label::new(
                                            RichText::new(format!("Автосохранение: {saved_at}"))
                                                .font(FontId::new(10.5, FontRole::Sans.family()))
                                                .color(p.muted),
                                        )
                                        .wrap(),
                                    );
                                }
                            });
                    }
                });
            ui.add_space(16.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let restore = modal_button(ui, "Восстановить все", FlatButtonKind::Primary);
                if activated(ui, &restore) {
                    choice = RecoveryChoice::Restore;
                }
                let discard = modal_button(ui, "Удалить снимки", FlatButtonKind::Danger);
                if activated(ui, &discard) {
                    choice = RecoveryChoice::Discard;
                }
            });
        },
    );
    choice
}

/// Диалог экспорта PNG: выбор масштаба 1×/2×/3× и подтверждение.
///
/// Возвращает [`ExportDialogAction::Export`] по кнопке «Экспортировать»;
/// [`ExportDialogAction::Cancel`] по «Отмене», крестику, `Esc` или клику по
/// затемнению. В обоих случаях `*open` становится `false`; саму запись файла
/// выполняет `App`.
pub fn show_export_png_dialog(
    ctx: &egui::Context,
    open: &mut bool,
    scale: &mut ExportScale,
) -> ExportDialogAction {
    if !*open {
        return ExportDialogAction::None;
    }
    let p = palette();
    let mut close = false;
    let mut export_clicked = false;
    let mut cancel_clicked = false;
    let response = resizable_modal_shell(
        ctx,
        EXPORT_DIALOG_ID,
        EXPORT_DIALOG_DEFAULT_SIZE,
        vec2(EXPORT_DIALOG_MIN_SIZE[0], EXPORT_DIALOG_MIN_SIZE[1]),
        |ui| {
            modal_title_bar(ui, "Экспорт PNG", &mut close);
            ui.add_space(12.0);
            ui.add(
                Label::new(
                    RichText::new(
                        "Видимое содержимое атласа сохраняется в PNG; путь файла выбирается в системном диалоге.",
                    )
                    .font(FontId::new(12.5, FontRole::Sans.family()))
                    .color(p.text_2),
                )
                .wrap(),
            );
            ui.add_space(12.0);
            field_label(ui, "Масштаб");
            ui.add_space(6.0);
            let footer_h = 16.0 + BUTTON_HEIGHT;
            let scroll_h = (ui.available_height() - footer_h).max(70.0);
            ScrollArea::vertical()
                .id_salt("gridmap_export_body")
                .auto_shrink([false, false])
                .max_height(scroll_h)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    for option in ExportScale::ALL {
                        let selected = *scale == option;
                        if scale_option_row(ui, option, selected) && !selected {
                            *scale = option;
                        }
                    }
                    ui.add_space(6.0);
                    ui.add(
                        Label::new(
                            RichText::new(
                                "В экспорт попадут локации, пути с подписями, заметки и групповые обозначения. Скрытые объекты, сетка, якоря, выделение, ручки и подсветка маршрута не экспортируются.",
                            )
                            .font(FontId::new(11.0, FontRole::Sans.family()))
                            .color(p.field_note),
                        )
                        .wrap(),
                    );
                });
            ui.add_space(16.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let export = modal_button(ui, "Экспортировать", FlatButtonKind::Primary);
                if activated(ui, &export) {
                    export_clicked = true;
                }
                let cancel = modal_button(ui, "Отмена", FlatButtonKind::Secondary);
                if activated(ui, &cancel) {
                    cancel_clicked = true;
                }
            });
        },
    );
    let backdrop_close = response.should_close();
    if export_clicked {
        *open = false;
        ExportDialogAction::Export
    } else if cancel_clicked || close || backdrop_close {
        *open = false;
        ExportDialogAction::Cancel
    } else {
        ExportDialogAction::None
    }
}

/// Строка выбора масштаба экспорта с радио-индикатором и процентом.
fn scale_option_row(ui: &mut Ui, scale: ExportScale, selected: bool) -> bool {
    let p = palette();
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 40.0), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let hovered = response.hovered();
    let focused = response.has_focus();
    let clicked = response.clicked() || keyboard_activated(ui, &response);
    let radius = CornerRadius::same(CONTROL_RADIUS as u8);
    let (fill, stroke) = if selected {
        (p.accent_soft, p.accent)
    } else if hovered {
        (p.surface_hover, p.line_strong)
    } else {
        (Color32::TRANSPARENT, p.line)
    };
    let painter = ui.painter().with_clip_rect(rect.expand(3.0));
    if fill != Color32::TRANSPARENT {
        painter.rect_filled(rect, radius, fill);
    }
    painter.rect_stroke(rect, radius, Stroke::new(1.0, stroke), StrokeKind::Inside);
    if focused {
        paint_focus_ring(&painter, rect, CONTROL_RADIUS);
    }
    let center = pos2(rect.left() + 20.0, rect.center().y);
    painter.circle_stroke(
        center,
        7.0,
        Stroke::new(1.5, if selected { p.accent } else { p.line_strong }),
    );
    if selected {
        painter.circle_filled(center, 3.5, p.accent);
    }
    let percent = (scale.factor() * 100.0).round() as i32;
    let label = format!("{} — {}%", scale.label(), percent);
    let a11y_label = label.clone();
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, a11y_label.clone())
    });
    let color = if selected { p.text } else { p.text_2 };
    let galley = painter.layout_no_wrap(
        label,
        FontId::new(12.5, FontRole::SansMedium.family()),
        color,
    );
    painter.galley(
        pos2(center.x + 17.0, rect.center().y - galley.size().y * 0.5),
        galley,
        color,
    );
    clicked
}

fn modal_size(ctx: &egui::Context, id: &'static str) -> Option<[f32; 2]> {
    let key = Id::unique(id).with("size");
    ctx.data(|data| data.get_temp::<Vec2>(key))
        .map(|size| [size.x, size.y])
}

/// Снимает размеры всех растягиваемых модалок из памяти egui для сохранения в настройках.
///
/// Возвращает `None` для модалки, которую ещё ни разу не растягивали и не
/// восстанавливали из настроек (тогда используется её размер по умолчанию).
pub fn capture_modal_sizes(ctx: &egui::Context) -> SavedModalSizes {
    SavedModalSizes {
        save_dialog: modal_size(ctx, SAVE_DIALOG_ID),
        shortcuts: modal_size(ctx, SHORTCUTS_DIALOG_ID),
        about: modal_size(ctx, ABOUT_DIALOG_ID),
        settings: modal_size(ctx, SETTINGS_DIALOG_ID),
        export: modal_size(ctx, EXPORT_DIALOG_ID),
        restore: modal_size(ctx, RECOVERY_DIALOG_ID),
    }
}

/// Восстанавливает размеры модалок в памяти egui перед показом диалогов.
///
/// Некорректные (неконечные/неположительные) значения игнорируются; фактические
/// границы размеров применяет [`resizable_modal_shell`].
pub fn restore_modal_sizes(ctx: &egui::Context, sizes: &SavedModalSizes) {
    let entries = [
        (SAVE_DIALOG_ID, sizes.save_dialog),
        (SHORTCUTS_DIALOG_ID, sizes.shortcuts),
        (ABOUT_DIALOG_ID, sizes.about),
        (SETTINGS_DIALOG_ID, sizes.settings),
        (EXPORT_DIALOG_ID, sizes.export),
        (RECOVERY_DIALOG_ID, sizes.restore),
    ];
    for (id, size) in entries {
        let key = Id::unique(id).with("size");
        match size {
            Some([width, height])
                if width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0 =>
            {
                ctx.data_mut(|data| data.insert_temp(key, vec2(width, height)));
            }
            _ => {
                ctx.data_mut(|data| data.remove_temp::<Vec2>(key));
            }
        }
    }
}

const SHORTCUTS: [(&str, &str); 22] = [
    ("V", "Выбор и перетаскивание"),
    ("H", "Панорама"),
    ("Space", "Панорама"),
    ("P", "Точка привязки"),
    ("R", "Путь со стрелкой"),
    ("T", "Заметка"),
    ("F", "Вписать всё"),
    ("Delete", "Удалить выбранное"),
    ("Ctrl+Z", "Отменить"),
    ("Ctrl+Shift+Z", "Повторить"),
    ("Ctrl+Y", "Повторить"),
    ("Ctrl+S", "Сохранить…"),
    ("Ctrl+O", "Открыть…"),
    ("Ctrl+F", "Найти…"),
    ("Ctrl+C", "Копировать"),
    ("Ctrl+V", "Вставить"),
    ("Ctrl+D", "Дублировать"),
    ("Ctrl+G", "Сгруппировать"),
    ("Ctrl+Shift+G", "Разгруппировать"),
    ("]", "Слой выше"),
    ("[", "Слой ниже"),
    ("Esc", "Отмена / снять выделение"),
];

fn modal_button(ui: &mut Ui, label: &str, kind: FlatButtonKind) -> Response {
    let p = palette();
    let font = FontId::new(12.5, FontRole::SansMedium.family());
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, p.text);
    let width = (galley.size().x + 28.0).max(88.0);
    flat_button(ui, label, kind, width, true)
}

/// Линейная иконка предупреждения/ошибки 16 px (треугольник с восклицательным знаком).
fn paint_alert_icon(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let s = size.max(10.0) * 0.5;
    let stroke = Stroke::new(1.5, color);
    let pt = |x: f32, y: f32| pos2(center.x + x * s, center.y + y * s);
    let triangle = vec![pt(0.0, -0.9), pt(0.95, 0.8), pt(-0.95, 0.8)];
    painter.add(egui::Shape::closed_line(triangle, stroke));
    painter.line_segment([pt(0.0, -0.32), pt(0.0, 0.22)], stroke);
    painter.circle_filled(pt(0.0, 0.52), (s * 0.16).max(1.0), color);
}

/// Линейная иконка пустого атласа: сложенная карта-схема.
fn paint_map_icon(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let s = size.max(16.0) * 0.5;
    let stroke = Stroke::new(1.5, color);
    let pt = |x: f32, y: f32| pos2(center.x + x * s, center.y + y * s);
    let outline = vec![
        pt(-0.9, -0.55),
        pt(-0.3, -0.8),
        pt(0.3, -0.55),
        pt(0.9, -0.8),
        pt(0.9, 0.55),
        pt(0.3, 0.8),
        pt(-0.3, 0.55),
        pt(-0.9, 0.8),
    ];
    painter.add(egui::Shape::closed_line(outline, stroke));
    painter.line_segment([pt(-0.3, -0.8), pt(-0.3, 0.55)], stroke);
    painter.line_segment([pt(0.3, -0.55), pt(0.3, 0.8)], stroke);
}

fn toast_widget(ui: &mut Ui, toast: &Toast) {
    let p = palette();
    let font = FontId::new(12.0, FontRole::Sans.family());
    let galley = ui
        .painter()
        .layout(toast.message.clone(), font, p.text, 460.0);
    let text_size = galley.size();
    let stripe_w = 3.0;
    let pad_left = stripe_w + 10.0;
    let icon_w = 16.0;
    let gap = 8.0;
    let pad_right = 14.0;
    let width = (pad_left + icon_w + gap + text_size.x + pad_right).clamp(140.0, 560.0);
    let height = (text_size.y + 18.0).max(36.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let radius = CornerRadius::same(PANEL_RADIUS as u8);
    ui.painter().add(floating_shadow().as_shape(rect, radius));
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, radius, p.panel_2);
    painter.rect_stroke(rect, radius, Stroke::new(1.0, p.line), StrokeKind::Inside);
    let (stripe_color, icon_color) = match toast.kind {
        ToastKind::Info => (p.accent, p.accent),
        ToastKind::Success => (p.saved_dot, p.saved_text),
        ToastKind::Alert => (p.danger, p.danger_text),
    };
    let stripe_radius = CornerRadius {
        nw: PANEL_RADIUS as u8,
        sw: PANEL_RADIUS as u8,
        ne: 0,
        se: 0,
    };
    let stripe = Rect::from_min_max(rect.min, pos2(rect.left() + stripe_w, rect.max.y));
    painter.rect_filled(stripe, stripe_radius, stripe_color);
    let icon_center = pos2(rect.left() + pad_left + icon_w * 0.5, rect.center().y);
    paint_toast_icon(&painter, icon_center, toast.kind, icon_color);
    let text_pos = pos2(
        rect.left() + pad_left + icon_w + gap,
        rect.center().y - text_size.y * 0.5,
    );
    painter.galley(text_pos, galley, p.text);
}

fn paint_toast_icon(painter: &Painter, center: Pos2, kind: ToastKind, color: Color32) {
    let stroke = Stroke::new(1.5, color);
    let pt = |x: f32, y: f32| pos2(center.x + x, center.y + y);
    match kind {
        ToastKind::Info => {
            painter.circle_stroke(center, 6.5, stroke);
            painter.line_segment([pt(0.0, -3.2), pt(0.0, 0.6)], stroke);
            painter.circle_filled(pt(0.0, 3.2), 1.1, color);
        }
        ToastKind::Success => {
            let points = vec![pt(-4.6, 0.2), pt(-1.3, 3.4), pt(4.8, -3.2)];
            painter.add(egui::Shape::line(points, Stroke::new(1.7, color)));
        }
        ToastKind::Alert => {
            let triangle = vec![pt(0.0, -5.5), pt(5.4, 4.6), pt(-5.4, 4.6)];
            painter.add(egui::Shape::closed_line(triangle, Stroke::new(1.4, color)));
            painter.line_segment([pt(0.0, -2.0), pt(0.0, 1.2)], Stroke::new(1.4, color));
            painter.circle_filled(pt(0.0, 2.9), 0.9, color);
        }
    }
}

fn shortcut_row(ui: &mut Ui, keys: &str, label: &str) {
    let p = palette();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let font = FontId::new(10.5, FontRole::Mono.family());
        let galley = ui.painter().layout_no_wrap(keys.to_owned(), font, p.text);
        let width = (galley.size().x + 12.0).max(24.0);
        let (rect, _) = ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
        let radius = CornerRadius::same(CONTROL_RADIUS as u8);
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, radius, p.panel_3);
        painter.rect_stroke(rect, radius, Stroke::new(1.0, p.line), StrokeKind::Inside);
        painter.galley(rect.center() - galley.size() * 0.5, galley, p.text);
        ui.add(
            Label::new(
                RichText::new(label)
                    .font(FontId::new(11.5, FontRole::Sans.family()))
                    .color(p.text_2),
            )
            .wrap(),
        );
    });
}
