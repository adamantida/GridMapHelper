//! Панель документа под шапкой окна (48 px): иконка приложения, название
//! активного атласа, статус сохранности, Undo/Redo, «Загрузить», «Сохранить»
//! и переключатели инспектора и калькулятора.
//!
//! Кнопки панели возвращают те же [`ChromeAction`], что и пункты меню: обработка
//! команд живёт в `app` (`GridMapApp::apply_chrome_action`). Здесь же — чистые
//! функции статуса для QA и линейные векторные иконки, общие с шапкой окна.

use egui::{
    Align, Color32, CornerRadius, FontId, Layout, Painter, Pos2, Rect, Sense, Stroke, StrokeKind,
    TextureHandle, Ui, UiBuilder, Vec2, pos2, vec2,
};

use crate::app::{AppUiState, AtlasTab, SaveState, TabSet};
use crate::theme::palette::{CONTROL_RADIUS, STATUS_PILL_RADIUS};
use crate::theme::{FontRole, StatusKind, palette, status_colors, with_alpha};

use super::widgets::{
    keyboard_activated, paint_focus_ring, paint_rounded_closed_line, paint_rounded_line,
};
use super::window_chrome::ChromeAction;

/// Высота панели документа под шапкой окна.
pub const TOP_BAR_HEIGHT: f32 = 48.0;

/// Ширина окна, ниже которой переключатели панели переходят в компактный режим.
const COMPACT_WIDTH: f32 = 1240.0;
/// Горизонтальный отступ содержимого панели.
const BAR_PADDING: f32 = 16.0;
/// Горизонтальный отступ содержимого панели в компактном режиме.
const COMPACT_PADDING: f32 = 14.0;
/// Промежуток между кнопками действий.
const ACTION_GAP: f32 = 6.0;
/// Размер иконки приложения.
const APP_ICON_SIZE: f32 = 24.0;
/// Промежуток между иконкой приложения и названием атласа.
const APP_ICON_GAP: f32 = 10.0;
/// Размер кнопки-иконки Undo/Redo и компактного переключателя.
const ICON_BUTTON_SIZE: f32 = 32.0;
/// Высота кнопок панели документа.
const CONTROL_HEIGHT: f32 = 32.0;
/// Размер линейных иконок панели.
const ICON_SIZE: f32 = 16.0;
/// Горизонтальный внутренний отступ кнопок с подписью.
const BUTTON_PADDING_X: f32 = 12.0;
/// Промежуток между иконкой и подписью кнопки.
const ICON_LABEL_GAP: f32 = 6.0;
/// Ширина разделителя с вертикальной линией.
const SEPARATOR_WIDTH: f32 = 3.0;
/// Высота статус-пилюли.
const STATUS_PILL_HEIGHT: f32 = 24.0;
/// Горизонтальный отступ статус-пилюли.
const STATUS_PILL_PADDING: f32 = 10.0;
/// Диаметр точки статуса.
const STATUS_DOT_DIAMETER: f32 = 6.0;
/// Промежуток между точкой и текстом статуса.
const STATUS_DOT_GAP: f32 = 6.0;
/// Промежуток между названием атласа и статус-пилюлей.
const STATUS_TITLE_GAP: f32 = 10.0;
/// Промежуток между заголовком слева и блоком действий справа.
const ACTIONS_HEAD_GAP: f32 = 12.0;

// ----------------------------------------------------------------------
// Чистые функции статуса
// ----------------------------------------------------------------------

/// Подпись статуса сохранности для состояния вкладки.
#[must_use]
pub const fn save_state_label(state: SaveState) -> &'static str {
    match state {
        SaveState::Draft => "Черновик",
        SaveState::Dirty => "Есть несохранённые изменения",
        SaveState::Saved => "Сохранено",
    }
}

/// Текст статуса в панели документа для вкладки.
#[must_use]
pub fn status_text(tab: &AtlasTab) -> &'static str {
    save_state_label(tab.save_state())
}

/// Цветовая группа статуса для палитры (`status_colors`).
#[must_use]
pub fn status_kind(tab: &AtlasTab) -> StatusKind {
    match tab.save_state() {
        SaveState::Draft => StatusKind::Neutral,
        SaveState::Dirty => StatusKind::Dirty,
        SaveState::Saved => StatusKind::Saved,
    }
}

// ----------------------------------------------------------------------
// Панель документа
// ----------------------------------------------------------------------

/// Рисует содержимое панели документа в `ui` (высота [`TOP_BAR_HEIGHT`]).
///
/// `App` оборачивает вызов в `egui::Panel::top` с точной высотой. `app_icon` —
/// кэшированная текстура из `assets/icon.png`; в headless-вызовах допускается
/// `None` (место под иконку сохраняется, панель не паникует).
pub fn show_top_bar(
    ui: &mut Ui,
    tabs: &TabSet,
    state: &AppUiState,
    app_icon: Option<&TextureHandle>,
) -> ChromeAction {
    let p = palette();
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, TOP_BAR_HEIGHT), Sense::hover());
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, CornerRadius::ZERO, p.chrome);
    painter.line_segment(
        [
            pos2(rect.left(), rect.bottom() - 0.5),
            pos2(rect.right(), rect.bottom() - 0.5),
        ],
        Stroke::new(1.0, p.line),
    );

    let compact = rect.width() < COMPACT_WIDTH;
    let pad = if compact {
        COMPACT_PADDING
    } else {
        BAR_PADDING
    };
    let mut cursor = rect.left() + pad;

    // Иконка приложения 24 px из кэшированной текстуры.
    let icon_rect = Rect::from_center_size(
        pos2(cursor + APP_ICON_SIZE * 0.5, rect.center().y),
        vec2(APP_ICON_SIZE, APP_ICON_SIZE),
    );
    if let Some(icon) = app_icon {
        painter.image(
            icon.id(),
            icon_rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
    cursor += APP_ICON_SIZE + APP_ICON_GAP;

    let active = tabs.active();
    let undo_enabled = active.is_some_and(|tab| tab.history.can_undo());
    let redo_enabled = active.is_some_and(|tab| tab.history.can_redo());
    let status_label = active.map_or("Нет вкладок", status_text);
    let status_kind_value = active.map_or(StatusKind::Neutral, status_kind);
    let colors = status_colors(status_kind_value);
    let status_font = FontRole::SansMedium.font_id(11.5);
    let status_text_w = painter
        .layout_no_wrap(status_label.to_owned(), status_font.clone(), colors.text)
        .size()
        .x;
    let pill_w = STATUS_PILL_PADDING * 2.0 + STATUS_DOT_DIAMETER + STATUS_DOT_GAP + status_text_w;

    let undo_w = ICON_BUTTON_SIZE;
    let redo_w = ICON_BUTTON_SIZE;
    let sep_w = SEPARATOR_WIDTH;
    let load_w = action_button_width(&painter, "Загрузить", false);
    let save_w = action_button_width(&painter, "Сохранить", true);
    let insp_w = toggle_width(&painter, "Инспектор", compact);
    let calc_w = toggle_width(&painter, "Калькулятор", compact);
    let actions_w =
        calc_w + insp_w + sep_w + save_w + load_w + sep_w + redo_w + undo_w + ACTION_GAP * 7.0;
    let actions_left = (rect.right() - pad - actions_w).max(rect.left() + pad);
    let actions_rect = Rect::from_min_max(
        pos2(actions_left, rect.top()),
        pos2(rect.right() - pad, rect.bottom()),
    );

    // Левая часть: название активного атласа (обрезка многоточием) и статус-пилюля.
    let pill_x = actions_left - ACTIONS_HEAD_GAP - pill_w;
    let pill_visible = pill_x >= cursor;
    let title_right = if pill_visible {
        pill_x - STATUS_TITLE_GAP
    } else {
        actions_left - ACTIONS_HEAD_GAP
    };
    let title_max_w = title_right - cursor;
    if title_max_w >= 24.0 {
        if let Some(tab) = active {
            let title_font = FontRole::SansBold.font_id(15.0);
            let title_text = super::widgets::truncate_text(
                &painter,
                tab.display_title(),
                title_font.clone(),
                title_max_w,
            );
            let galley = painter.layout_no_wrap(title_text, title_font, p.text);
            painter.galley(
                pos2(cursor, rect.center().y - galley.size().y * 0.5),
                galley,
                p.text,
            );
        } else {
            let font = FontRole::Sans.font_id(12.5);
            let text = super::widgets::truncate_text(
                &painter,
                "Нет открытых атласов",
                font.clone(),
                title_max_w,
            );
            let galley = painter.layout_no_wrap(text, font, p.muted);
            painter.galley(
                pos2(cursor, rect.center().y - galley.size().y * 0.5),
                galley,
                p.muted,
            );
        }
    }
    if pill_visible {
        let pill_rect = Rect::from_min_size(
            pos2(pill_x, rect.center().y - STATUS_PILL_HEIGHT * 0.5),
            vec2(pill_w, STATUS_PILL_HEIGHT),
        );
        let radius = CornerRadius::same(STATUS_PILL_RADIUS as u8);
        painter.rect_filled(pill_rect, radius, colors.background);
        if colors.border != Color32::TRANSPARENT {
            painter.rect_stroke(
                pill_rect,
                radius,
                Stroke::new(1.0, colors.border),
                StrokeKind::Inside,
            );
        }
        let dot = pos2(
            pill_rect.left() + STATUS_PILL_PADDING + STATUS_DOT_DIAMETER * 0.5,
            pill_rect.center().y,
        );
        painter.circle_filled(dot, STATUS_DOT_DIAMETER * 0.5, colors.dot);
        let galley = painter.layout_no_wrap(status_label.to_owned(), status_font, colors.text);
        painter.galley(
            pos2(
                pill_rect.left() + STATUS_PILL_PADDING + STATUS_DOT_DIAMETER + STATUS_DOT_GAP,
                pill_rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            colors.text,
        );
    }

    // Правый блок рисуем в отдельном Ui с раскладкой справа налево.
    let mut action = ChromeAction::None;
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(actions_rect)
            .layout(Layout::right_to_left(Align::Center)),
        |ui| {
            ui.set_clip_rect(rect);
            ui.spacing_mut().item_spacing.x = ACTION_GAP;
            if toggle_button(
                ui,
                "Калькулятор",
                UiIcon::Calculator,
                state.route_calculator_open,
                compact,
                "Калькулятор маршрутов",
            ) {
                action = ChromeAction::ToggleRouteCalculator;
            }
            if toggle_button(
                ui,
                "Инспектор",
                UiIcon::Sliders,
                state.inspector_open,
                compact,
                "Показать или скрыть инспектор",
            ) {
                action = ChromeAction::ToggleInspector;
            }
            toolbar_separator(ui);
            if bar_button(
                ui,
                "Сохранить",
                UiIcon::Save,
                true,
                "Сохранить атлас… · Ctrl+S",
            ) {
                action = ChromeAction::Save;
            }
            if bar_button(
                ui,
                "Загрузить",
                UiIcon::FolderOpen,
                false,
                "Добавить изображения в текущий атлас",
            ) {
                action = ChromeAction::ImportImages;
            }
            toolbar_separator(ui);
            if icon_button(ui, UiIcon::Redo, redo_enabled, "Повторить · Ctrl+Shift+Z") {
                action = ChromeAction::Redo;
            }
            if icon_button(ui, UiIcon::Undo, undo_enabled, "Отменить · Ctrl+Z") {
                action = ChromeAction::Undo;
            }
        },
    );
    action
}

fn action_button_font(primary: bool) -> FontId {
    if primary {
        FontRole::SansBold.font_id(12.0)
    } else {
        FontRole::SansMedium.font_id(12.0)
    }
}

fn action_button_width(painter: &Painter, label: &str, primary: bool) -> f32 {
    let galley = painter.layout_no_wrap(
        label.to_owned(),
        action_button_font(primary),
        Color32::WHITE,
    );
    galley.size().x + BUTTON_PADDING_X * 2.0 + ICON_SIZE + ICON_LABEL_GAP
}

fn toggle_width(painter: &Painter, label: &str, compact: bool) -> f32 {
    if compact {
        ICON_BUTTON_SIZE
    } else {
        let galley = painter.layout_no_wrap(
            label.to_owned(),
            FontRole::SansMedium.font_id(12.0),
            Color32::WHITE,
        );
        galley.size().x + BUTTON_PADDING_X * 2.0 + ICON_SIZE + ICON_LABEL_GAP
    }
}

fn toolbar_separator(ui: &mut Ui) {
    let p = palette();
    let (rect, _) = ui.allocate_exact_size(vec2(SEPARATOR_WIDTH, CONTROL_HEIGHT), Sense::hover());
    ui.painter().line_segment(
        [
            pos2(rect.center().x, rect.center().y - 10.0),
            pos2(rect.center().x, rect.center().y + 10.0),
        ],
        Stroke::new(1.0, p.line),
    );
}

fn icon_button(ui: &mut Ui, icon: UiIcon, enabled: bool, tooltip: &str) -> bool {
    let p = palette();
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(ICON_BUTTON_SIZE), Sense::click());
    let hovered = enabled && response.hovered();
    let keyboard = enabled && keyboard_activated(ui, &response);
    let clicked = enabled && (response.clicked() || keyboard);
    let painter = ui.painter().clone();
    if hovered {
        painter.rect_filled(
            rect,
            CornerRadius::same(CONTROL_RADIUS as u8),
            p.surface_hover,
        );
    }
    if enabled && response.has_focus() {
        paint_focus_ring(&painter, rect, CONTROL_RADIUS);
    }
    let color = if !enabled {
        with_alpha(p.text_2, 82)
    } else if hovered {
        p.text
    } else {
        p.text_2
    };
    paint_ui_icon(&painter, rect.center(), ICON_SIZE, icon, color);
    let _ = response.on_hover_text(tooltip);
    clicked
}

fn bar_button(ui: &mut Ui, label: &str, icon: UiIcon, primary: bool, tooltip: &str) -> bool {
    let p = palette();
    let font = action_button_font(primary);
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), Color32::WHITE)
        .size()
        .x;
    let width = text_w + BUTTON_PADDING_X * 2.0 + ICON_SIZE + ICON_LABEL_GAP;
    let (rect, response) = ui.allocate_exact_size(vec2(width, CONTROL_HEIGHT), Sense::click());
    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();
    let keyboard = keyboard_activated(ui, &response);
    let clicked = response.clicked() || keyboard;
    let painter = ui.painter().clone();
    let radius = CornerRadius::same(CONTROL_RADIUS as u8);
    let text_color = if primary {
        let fill = if pressed {
            p.accent_pressed
        } else if hovered {
            p.accent_bright
        } else {
            p.accent
        };
        painter.rect_filled(rect, radius, fill);
        p.accent_ink
    } else {
        let fill = if hovered || pressed {
            p.panel_3
        } else {
            p.panel_2
        };
        painter.rect_filled(rect, radius, fill);
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0, if hovered { p.line_strong } else { p.line }),
            StrokeKind::Inside,
        );
        p.text
    };
    if response.has_focus() {
        paint_focus_ring(&painter, rect, CONTROL_RADIUS);
    }
    let galley = painter.layout_no_wrap(label.to_owned(), font, text_color);
    let content_w = ICON_SIZE + ICON_LABEL_GAP + galley.size().x;
    let start_x = rect.center().x - content_w * 0.5;
    paint_ui_icon(
        &painter,
        pos2(start_x + ICON_SIZE * 0.5, rect.center().y),
        ICON_SIZE,
        icon,
        text_color,
    );
    painter.galley(
        pos2(
            start_x + ICON_SIZE + ICON_LABEL_GAP,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        text_color,
    );
    let _ = response.on_hover_text(tooltip);
    clicked
}

fn toggle_button(
    ui: &mut Ui,
    label: &str,
    icon: UiIcon,
    active: bool,
    compact: bool,
    tooltip: &str,
) -> bool {
    let p = palette();
    let font = FontRole::SansMedium.font_id(12.0);
    let text_w = if compact {
        0.0
    } else {
        ui.painter()
            .layout_no_wrap(label.to_owned(), font.clone(), Color32::WHITE)
            .size()
            .x
    };
    let width = if compact {
        ICON_BUTTON_SIZE
    } else {
        text_w + BUTTON_PADDING_X * 2.0 + ICON_SIZE + ICON_LABEL_GAP
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, CONTROL_HEIGHT), Sense::click());
    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();
    let keyboard = keyboard_activated(ui, &response);
    let clicked = response.clicked() || keyboard;
    let painter = ui.painter().clone();
    let radius = CornerRadius::same(CONTROL_RADIUS as u8);
    let (fill, stroke, color) = if active {
        (
            p.accent_soft,
            if hovered {
                p.accent_border_strong
            } else {
                p.accent_border
            },
            if hovered { p.accent_bright } else { p.accent },
        )
    } else if hovered || pressed {
        (p.panel_3, p.line_strong, p.text)
    } else {
        (p.panel_2, p.line, p.text_2)
    };
    painter.rect_filled(rect, radius, fill);
    painter.rect_stroke(rect, radius, Stroke::new(1.0, stroke), StrokeKind::Inside);
    if response.has_focus() {
        paint_focus_ring(&painter, rect, CONTROL_RADIUS);
    }
    if compact {
        paint_ui_icon(&painter, rect.center(), ICON_SIZE, icon, color);
    } else {
        let galley = painter.layout_no_wrap(label.to_owned(), font, color);
        let content_w = ICON_SIZE + ICON_LABEL_GAP + galley.size().x;
        let start_x = rect.center().x - content_w * 0.5;
        paint_ui_icon(
            &painter,
            pos2(start_x + ICON_SIZE * 0.5, rect.center().y),
            ICON_SIZE,
            icon,
            color,
        );
        painter.galley(
            pos2(
                start_x + ICON_SIZE + ICON_LABEL_GAP,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            color,
        );
    }
    let _ = response.on_hover_text(tooltip);
    clicked
}

// ----------------------------------------------------------------------
// Линейные векторные иконки (общие с шапкой окна и диалогом сохранения)
// ----------------------------------------------------------------------

/// Иконки интерфейса, рисуемые примитивами egui (без внешних ассетов).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UiIcon {
    Undo,
    Redo,
    FolderOpen,
    Save,
    Sliders,
    Calculator,
    Minimize,
    Maximize,
    Restore,
    Close,
    Plus,
    Github,
}

/// Рисует одну из линейных иконок [`UiIcon`] в точке `center` размером `size`.
///
/// Сетка 16/18 px, единый штрих 1.5 px (в том числе для бейджа 20 px),
/// скруглённые окончания и стыки.
pub(crate) fn paint_ui_icon(
    painter: &Painter,
    center: Pos2,
    size: f32,
    icon: UiIcon,
    color: Color32,
) {
    let s = size.max(8.0);
    let stroke = Stroke::new(1.5, color);
    let pt = |x: f32, y: f32| pos2(center.x + x * s, center.y + y * s);
    let line = |points: &[(f32, f32)]| {
        let points: Vec<Pos2> = points.iter().map(|&(x, y)| pt(x, y)).collect();
        paint_rounded_line(painter, &points, stroke);
    };
    let closed = |points: &[(f32, f32)]| {
        let points: Vec<Pos2> = points.iter().map(|&(x, y)| pt(x, y)).collect();
        paint_rounded_closed_line(painter, &points, stroke);
    };
    match icon {
        UiIcon::Undo | UiIcon::Redo => {
            let m = if icon == UiIcon::Undo { 1.0 } else { -1.0 };
            line(&[
                (-0.44 * m, -0.10),
                (-0.28 * m, -0.30),
                (-0.04 * m, -0.38),
                (0.20 * m, -0.34),
                (0.40 * m, -0.18),
                (0.46 * m, 0.04),
                (0.38 * m, 0.24),
                (0.20 * m, 0.36),
                (0.00, 0.36),
            ]);
            line(&[(-0.20 * m, -0.32), (-0.44 * m, -0.10), (-0.18 * m, 0.10)]);
        }
        UiIcon::FolderOpen => {
            line(&[
                (-0.48, 0.36),
                (-0.48, -0.34),
                (-0.18, -0.34),
                (-0.06, -0.20),
                (0.44, -0.20),
                (0.44, 0.06),
            ]);
            closed(&[(-0.48, 0.36), (-0.36, -0.02), (0.52, -0.02), (0.40, 0.36)]);
        }
        UiIcon::Save => {
            painter.rect_stroke(
                Rect::from_center_size(center, vec2(s * 0.84, s * 0.84)),
                CornerRadius::same(2),
                stroke,
                StrokeKind::Inside,
            );
            painter.rect_stroke(
                Rect::from_min_max(pt(-0.24, -0.42), pt(0.16, -0.12)),
                CornerRadius::same(1),
                stroke,
                StrokeKind::Inside,
            );
            painter.rect_stroke(
                Rect::from_min_max(pt(-0.27, 0.10), pt(0.27, 0.42)),
                CornerRadius::same(1),
                stroke,
                StrokeKind::Inside,
            );
        }
        UiIcon::Sliders => {
            for (y, knob) in [(-0.30, -0.14), (0.0, 0.16), (0.30, -0.04)] {
                line(&[(-0.42, y), (0.42, y)]);
                line(&[(knob, y - 0.11), (knob, y + 0.11)]);
            }
        }
        UiIcon::Calculator => {
            painter.rect_stroke(
                Rect::from_min_max(pt(-0.31, -0.44), pt(0.31, 0.44)),
                CornerRadius::same(2),
                stroke,
                StrokeKind::Inside,
            );
            line(&[(-0.17, -0.24), (0.17, -0.24)]);
            for (x, y) in [(-0.13, 0.05), (0.13, 0.05), (-0.13, 0.26), (0.13, 0.26)] {
                painter.circle_filled(pt(x, y), stroke.width * 0.55, color);
            }
        }
        UiIcon::Minimize => {
            line(&[(-0.34, 0.04), (0.34, 0.04)]);
        }
        UiIcon::Maximize => {
            painter.rect_stroke(
                Rect::from_center_size(center, vec2(s * 0.60, s * 0.60)),
                CornerRadius::same(1),
                stroke,
                StrokeKind::Inside,
            );
        }
        UiIcon::Restore => {
            line(&[(-0.12, -0.34), (0.34, -0.34), (0.34, 0.12)]);
            painter.rect_stroke(
                Rect::from_min_max(pt(-0.34, -0.12), pt(0.12, 0.34)),
                CornerRadius::same(1),
                stroke,
                StrokeKind::Inside,
            );
        }
        UiIcon::Close => {
            line(&[(-0.30, -0.30), (0.30, 0.30)]);
            line(&[(-0.30, 0.30), (0.30, -0.30)]);
        }
        UiIcon::Plus => {
            line(&[(-0.34, 0.0), (0.34, 0.0)]);
            line(&[(0.0, -0.34), (0.0, 0.34)]);
        }
        UiIcon::Github => {
            painter.circle_stroke(center, s * 0.44, stroke);
            closed(&[
                (-0.20, -0.02),
                (-0.23, -0.26),
                (-0.08, -0.20),
                (0.08, -0.20),
                (0.23, -0.26),
                (0.20, -0.02),
                (0.20, 0.10),
                (0.12, 0.20),
                (0.07, 0.24),
                (0.07, 0.34),
                (-0.07, 0.34),
                (-0.07, 0.24),
                (-0.12, 0.20),
                (-0.20, 0.10),
            ]);
            painter.circle_filled(pt(-0.08, -0.04), stroke.width * 0.5, color);
            painter.circle_filled(pt(0.08, -0.04), stroke.width * 0.5, color);
        }
    }
}
