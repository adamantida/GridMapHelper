//! Тулбар атласа под шапкой окна: логотип, название проекта, статус сохранности,
//! Undo/Redo, «Загрузить», «Сохранить» и переключатели инспектора и калькулятора.
//!
//! Кнопки тулбара возвращают те же [`ChromeAction`], что и пункты меню: обработка
//! команд живёт в `app` (`GridMapApp::apply_chrome_action`). Здесь же — чистые
//! функции статуса для QA и небольшие векторные иконки, общие с шапкой окна.

use egui::{
    Align, Color32, CornerRadius, FontId, Layout, Painter, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, Ui, UiBuilder, pos2, vec2,
};

use crate::app::{AppUiState, AtlasTab, SaveState, TabSet};
use crate::theme::{FontRole, StatusKind, palette, status_colors, with_alpha};

use super::window_chrome::ChromeAction;

/// Высота тулбара атласа под шапкой окна.
pub const TOP_BAR_HEIGHT: f32 = 64.0;

/// Ширина окна, ниже которой тулбар переходит в компактный режим.
const COMPACT_WIDTH: f32 = 1240.0;
/// Горизонтальный отступ содержимого тулбара.
const BAR_PADDING: f32 = 18.0;
/// Промежуток между кнопками действий.
const ACTION_GAP: f32 = 6.0;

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

/// Текст статуса в тулбаре для вкладки.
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
// Тулбар
// ----------------------------------------------------------------------

/// Рисует содержимое тулбара атласа в `ui` (высота [`TOP_BAR_HEIGHT`]).
///
/// `App` оборачивает вызов в `egui::Panel::top` с точной высотой. Возвращает
/// выбранную команду; `None`-эквивалент — [`ChromeAction::None`].
pub fn show_top_bar(ui: &mut Ui, tabs: &TabSet, state: &AppUiState) -> ChromeAction {
    let p = palette();
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, TOP_BAR_HEIGHT), Sense::hover());
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, CornerRadius::ZERO, p.chrome_top);
    painter.line_segment(
        [
            pos2(rect.left(), rect.bottom() - 0.5),
            pos2(rect.right(), rect.bottom() - 0.5),
        ],
        Stroke::new(1.0, p.line),
    );
    painter.line_segment(
        [
            pos2(rect.left(), rect.top() + 0.5),
            pos2(rect.right(), rect.top() + 0.5),
        ],
        Stroke::new(1.0, p.line_soft),
    );

    let compact = rect.width() < COMPACT_WIDTH;
    let pad = if compact { 14.0 } else { BAR_PADDING };
    let mut cursor = rect.left() + pad;

    // Логотип и словесный знак.
    let mark = Rect::from_center_size(pos2(cursor + 16.0, rect.center().y), vec2(32.0, 32.0));
    paint_logo_mark(&painter, mark);
    cursor += 32.0;
    if compact {
        cursor += 10.0;
    } else {
        cursor += 9.0;
        let main_font = FontId::new(20.0, FontRole::SerifBold.family());
        let sub_font = FontId::new(9.5, FontRole::SansBold.family());
        let main = painter.layout_no_wrap("GridMap".to_owned(), main_font, p.text);
        let sub = painter.layout_no_wrap("HELPER".to_owned(), sub_font, p.accent);
        let top = rect.center().y - (main.size().y - 2.0) * 0.5;
        painter.galley(pos2(cursor, top), main.clone(), p.text);
        let sub_pos = pos2(
            cursor + main.size().x + 6.0,
            top + main.size().y - sub.size().y - 2.0,
        );
        painter.galley(sub_pos, sub.clone(), p.accent);
        cursor = sub_pos.x + sub.size().x + 14.0;
        painter.line_segment(
            [
                pos2(cursor, rect.center().y - 16.0),
                pos2(cursor, rect.center().y + 16.0),
            ],
            Stroke::new(1.0, p.line),
        );
        cursor += 15.0;
    }

    // Правый блок: считаем ширины заранее, чтобы название проекта не наезжало.
    let active = tabs.active();
    let undo_enabled = active.is_some_and(|tab| tab.history.can_undo());
    let redo_enabled = active.is_some_and(|tab| tab.history.can_redo());
    let status_label = active.map_or("Нет вкладок", status_text);
    let status_font = FontId::new(11.5, FontRole::SansBold.family());
    let status_text_w = painter
        .layout_no_wrap(status_label.to_owned(), status_font, p.text_2)
        .size()
        .x;
    let pill_w = 10.0 + 7.0 + 7.0 + status_text_w + 10.0;
    let enc_w = state
        .encoding
        .map(|(done, total)| {
            painter
                .layout_no_wrap(
                    format!("AVIF {done} из {total}"),
                    FontId::new(10.5, FontRole::Mono.family()),
                    p.accent,
                )
                .size()
                .x
                + 10.0
        })
        .unwrap_or(0.0);
    let undo_w = 36.0;
    let redo_w = 36.0;
    let sep_w = 3.0;
    let load_w = button_width(&painter, "Загрузить");
    let save_w = button_width(&painter, "Сохранить");
    let insp_w = toggle_width(&painter, "Инспектор", compact);
    let calc_w = toggle_width(&painter, "Калькулятор", compact);
    let status_w = pill_w + enc_w;
    let actions_w =
        calc_w + insp_w + save_w + load_w + status_w + sep_w + redo_w + undo_w + ACTION_GAP * 7.0;
    let actions_left = (rect.right() - pad - actions_w).max(rect.left() + pad);
    let actions_rect = Rect::from_min_max(
        pos2(actions_left, rect.top()),
        pos2(rect.right() - pad, rect.bottom()),
    );

    // Название проекта и кикер кампании.
    let head_available = actions_rect.left() - 16.0 - cursor;
    if let Some(tab) = active {
        if head_available >= 80.0 {
            let max_w = head_available.min(if compact { 190.0 } else { 280.0 });
            let kicker_font = FontId::new(9.0, FontRole::SansBold.family());
            let title_font = FontId::new(16.0, FontRole::SerifBold.family());
            let title_text = super::widgets::truncate_text(
                &painter,
                tab.display_title(),
                title_font.clone(),
                max_w,
            );
            let title = painter.layout_no_wrap(title_text, title_font, p.text);
            let kicker_text = super::widgets::truncate_text(
                &painter,
                "КАМПАНИЯ D&D · АТЛАС МАСТЕРА",
                kicker_font.clone(),
                max_w.max(120.0),
            );
            let kicker = painter.layout_no_wrap(kicker_text, kicker_font, p.muted);
            let kicker_height = kicker.size().y;
            let block_h = kicker_height + 3.0 + title.size().y;
            let top = rect.center().y - block_h * 0.5;
            painter.galley(pos2(cursor + 2.0, top), kicker, p.muted);
            painter.galley(pos2(cursor, top + kicker_height + 3.0), title, p.text);
        }
    } else {
        let galley = painter.layout_no_wrap(
            "Нет открытых атласов".to_owned(),
            FontId::new(12.5, FontRole::Sans.family()),
            p.muted,
        );
        painter.galley(
            pos2(cursor, rect.center().y - galley.size().y * 0.5),
            galley,
            p.muted,
        );
    }

    // Правый блок рисуем в отдельном Ui с раскладкой справа налево.
    let mut action = ChromeAction::None;
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(actions_rect)
            .layout(Layout::right_to_left(Align::Center)),
        |ui| {
            ui.set_clip_rect(actions_rect);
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
            status_widget(ui, active, state.encoding);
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

fn button_width(painter: &Painter, label: &str) -> f32 {
    let galley = painter.layout_no_wrap(
        label.to_owned(),
        FontId::new(12.0, FontRole::SansBold.family()),
        Color32::WHITE,
    );
    galley.size().x + 16.0 + 6.0 + 24.0
}

fn toggle_width(painter: &Painter, label: &str, compact: bool) -> f32 {
    if compact {
        36.0
    } else {
        let galley = painter.layout_no_wrap(
            label.to_owned(),
            FontId::new(12.0, FontRole::SansBold.family()),
            Color32::WHITE,
        );
        galley.size().x + 16.0 + 6.0 + 20.0
    }
}

fn status_widget(ui: &mut Ui, tab: Option<&AtlasTab>, encoding: Option<(usize, usize)>) {
    let p = palette();
    let label = tab.map_or("Нет вкладок", status_text);
    let kind = tab.map_or(StatusKind::Neutral, status_kind);
    let colors = status_colors(kind);
    let font = FontId::new(11.5, FontRole::SansBold.family());
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, colors.text);
    let pill_w = 10.0 + 7.0 + 7.0 + galley.size().x + 10.0;
    let enc_text = encoding.map(|(done, total)| format!("AVIF {done} из {total}"));
    let enc_w = enc_text
        .as_ref()
        .map(|text| {
            ui.painter()
                .layout_no_wrap(
                    text.clone(),
                    FontId::new(10.5, FontRole::Mono.family()),
                    p.accent,
                )
                .size()
                .x
                + 10.0
        })
        .unwrap_or(0.0);
    let (rect, _) = ui.allocate_exact_size(vec2(pill_w + enc_w, 30.0), Sense::hover());
    let painter = ui.painter().with_clip_rect(rect);
    let pill = Rect::from_min_size(
        pos2(rect.left(), rect.center().y - 15.0),
        vec2(pill_w, 30.0),
    );
    painter.rect_filled(pill, CornerRadius::same(15), colors.background);
    painter.rect_stroke(
        pill,
        CornerRadius::same(15),
        Stroke::new(1.0, colors.border),
        StrokeKind::Inside,
    );
    let dot = pos2(pill.left() + 13.5, pill.center().y);
    painter.circle_filled(dot, 3.5, colors.dot);
    painter.galley(
        pos2(pill.left() + 24.0, pill.center().y - galley.size().y * 0.5),
        galley,
        colors.text,
    );
    if let Some(text) = enc_text {
        let galley =
            painter.layout_no_wrap(text, FontId::new(10.5, FontRole::Mono.family()), p.accent);
        painter.galley(
            pos2(pill.right() + 10.0, pill.center().y - galley.size().y * 0.5),
            galley,
            p.accent,
        );
    }
}

fn toolbar_separator(ui: &mut Ui) {
    let p = palette();
    let (rect, _) = ui.allocate_exact_size(vec2(3.0, 24.0), Sense::hover());
    ui.painter().line_segment(
        [
            pos2(rect.center().x, rect.center().y - 11.0),
            pos2(rect.center().x, rect.center().y + 11.0),
        ],
        Stroke::new(1.0, p.line),
    );
}

fn icon_button(ui: &mut Ui, icon: UiIcon, enabled: bool, tooltip: &str) -> bool {
    let p = palette();
    let (rect, response) = ui.allocate_exact_size(vec2(36.0, 34.0), Sense::click());
    let hovered = enabled && response.hovered();
    let clicked = enabled && response.clicked();
    let painter = ui.painter().with_clip_rect(rect);
    if hovered {
        painter.rect_filled(rect, CornerRadius::same(9), p.surface_hover);
        painter.rect_stroke(
            rect,
            CornerRadius::same(9),
            Stroke::new(1.0, p.line),
            StrokeKind::Inside,
        );
    }
    let color = if !enabled {
        with_alpha(p.text_2, 82)
    } else if hovered {
        p.text
    } else {
        p.text_2
    };
    paint_ui_icon(&painter, rect.center(), 17.0, icon, color);
    let _ = response.on_hover_text(tooltip);
    clicked
}

fn bar_button(ui: &mut Ui, label: &str, icon: UiIcon, primary: bool, tooltip: &str) -> bool {
    let p = palette();
    let font = FontId::new(12.0, FontRole::SansBold.family());
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, p.text);
    let width = galley.size().x + 16.0 + 6.0 + 24.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    let hovered = response.hovered();
    let (fill, stroke, text_color) = if primary {
        (
            if hovered {
                p.button_primary_hover_top
            } else {
                p.button_primary_top
            },
            p.accent_border_strong,
            p.accent_ink,
        )
    } else {
        (
            if hovered { p.panel_3 } else { p.panel_2 },
            if hovered { p.line_strong } else { p.line },
            p.text,
        )
    };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, CornerRadius::same(9), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(9),
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );
    let content_w = 16.0 + 6.0 + galley.size().x;
    let start_x = rect.center().x - content_w * 0.5;
    paint_ui_icon(
        &painter,
        pos2(start_x + 8.0, rect.center().y),
        16.0,
        icon,
        text_color,
    );
    painter.galley(
        pos2(start_x + 22.0, rect.center().y - galley.size().y * 0.5),
        galley,
        text_color,
    );
    let clicked = response.clicked();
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
    let font = FontId::new(12.0, FontRole::SansBold.family());
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, p.text);
    let width = if compact {
        36.0
    } else {
        galley.size().x + 16.0 + 6.0 + 20.0
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    let hovered = response.hovered();
    let (fill, stroke, color) = if active {
        (p.accent_soft, p.accent_border_strong, p.accent_bright)
    } else if hovered {
        (p.panel_3, p.line_strong, p.text)
    } else {
        (p.panel_2, p.line, p.text_2)
    };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, CornerRadius::same(9), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(9),
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );
    if compact {
        paint_ui_icon(&painter, rect.center(), 17.0, icon, color);
    } else {
        let content_w = 16.0 + 6.0 + galley.size().x;
        let start_x = rect.center().x - content_w * 0.5;
        paint_ui_icon(
            &painter,
            pos2(start_x + 8.0, rect.center().y),
            16.0,
            icon,
            color,
        );
        painter.galley(
            pos2(start_x + 22.0, rect.center().y - galley.size().y * 0.5),
            galley,
            color,
        );
    }
    let clicked = response.clicked();
    let _ = response.on_hover_text(tooltip);
    clicked
}

// ----------------------------------------------------------------------
// Векторные иконки (общие с шапкой окна)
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

/// Логотип-гексагон «GridMapHelper»: латунный контур, грани и центральная точка.
pub(crate) fn paint_logo_mark(painter: &Painter, rect: Rect) {
    let p = palette();
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.5;
    let pt = |angle_deg: f32| -> Pos2 {
        let a = angle_deg.to_radians();
        pos2(c.x + r * a.cos(), c.y + r * a.sin())
    };
    let radius = (r * 0.36).round().clamp(1.0, 20.0) as u8;
    painter.rect_filled(rect, CornerRadius::same(radius), with_alpha(p.accent, 20));
    let outer = vec![
        pt(-90.0),
        pt(-30.0),
        pt(30.0),
        pt(90.0),
        pt(150.0),
        pt(210.0),
    ];
    let outer_stroke = Stroke::new(1.5, p.accent);
    painter.add(Shape::convex_polygon(
        outer.clone(),
        with_alpha(p.accent, 22),
        Stroke::NONE,
    ));
    painter.add(Shape::closed_line(outer, outer_stroke));
    let v_top = pt(-90.0);
    let v_ur = pt(-30.0);
    let v_bot = pt(90.0);
    let v_ul = pt(210.0);
    let inner_left = pos2(c.x - 0.30 * r, c.y - 0.22 * r);
    let inner_right = pos2(c.x + 0.30 * r, c.y - 0.22 * r);
    let inner_stroke = Stroke::new(1.0, with_alpha(p.accent, 210));
    for (a, b) in [
        (v_top, inner_left),
        (inner_left, v_ul),
        (v_top, inner_right),
        (inner_right, v_ur),
        (inner_left, v_bot),
        (v_bot, inner_right),
        (inner_left, inner_right),
    ] {
        painter.line_segment([a, b], inner_stroke);
    }
    painter.circle_filled(pos2(c.x, c.y + 0.02 * r), r * 0.17, p.accent_bright);
}

/// Рисует одну из векторных иконок [`UiIcon`] в точке `center` размером `size`.
pub(crate) fn paint_ui_icon(
    painter: &Painter,
    center: Pos2,
    size: f32,
    icon: UiIcon,
    color: Color32,
) {
    let s = size.max(8.0);
    let stroke = Stroke::new((s * 0.095).clamp(1.15, 1.8), color);
    let pt = |x: f32, y: f32| pos2(center.x + x * s, center.y + y * s);
    let line = |points: Vec<Pos2>| Shape::line(points, stroke);
    match icon {
        UiIcon::Undo | UiIcon::Redo => {
            let m = if icon == UiIcon::Undo { 1.0 } else { -1.0 };
            painter.add(line(vec![
                pt(-0.44 * m, -0.10),
                pt(-0.28 * m, -0.30),
                pt(-0.04 * m, -0.38),
                pt(0.20 * m, -0.34),
                pt(0.40 * m, -0.18),
                pt(0.46 * m, 0.04),
                pt(0.38 * m, 0.24),
                pt(0.20 * m, 0.36),
                pt(0.00, 0.36),
            ]));
            painter.add(line(vec![
                pt(-0.20 * m, -0.32),
                pt(-0.44 * m, -0.10),
                pt(-0.18 * m, 0.10),
            ]));
        }
        UiIcon::FolderOpen => {
            painter.add(line(vec![
                pt(-0.56, 0.42),
                pt(-0.56, -0.38),
                pt(-0.20, -0.38),
                pt(-0.06, -0.22),
                pt(0.52, -0.22),
                pt(0.52, 0.08),
            ]));
            painter.add(line(vec![
                pt(-0.56, 0.42),
                pt(-0.42, -0.02),
                pt(0.64, -0.02),
                pt(0.50, 0.42),
                pt(-0.56, 0.42),
            ]));
        }
        UiIcon::Save => {
            painter.rect_stroke(
                Rect::from_center_size(center, vec2(s * 0.86, s * 0.86)),
                CornerRadius::same(2),
                stroke,
                StrokeKind::Inside,
            );
            let thin = Stroke::new(stroke.width * 0.8, color);
            painter.rect_stroke(
                Rect::from_min_max(pt(-0.26, -0.43), pt(0.18, -0.10)),
                CornerRadius::same(1),
                thin,
                StrokeKind::Inside,
            );
            painter.rect_stroke(
                Rect::from_min_max(pt(-0.28, 0.08), pt(0.28, 0.43)),
                CornerRadius::same(1),
                thin,
                StrokeKind::Inside,
            );
        }
        UiIcon::Sliders => {
            for (y, knob) in [(-0.32, -0.14), (0.0, 0.18), (0.32, -0.06)] {
                painter.line_segment([pt(-0.48, y), pt(0.48, y)], stroke);
                painter.circle_filled(pt(knob, y), s * 0.10, color);
            }
        }
        UiIcon::Calculator => {
            painter.rect_stroke(
                Rect::from_min_max(pt(-0.38, -0.48), pt(0.38, 0.48)),
                CornerRadius::same(2),
                stroke,
                StrokeKind::Inside,
            );
            painter.line_segment([pt(-0.20, -0.24), pt(0.20, -0.24)], stroke);
            for (x, y) in [(-0.16, 0.05), (0.16, 0.05), (-0.16, 0.29), (0.16, 0.29)] {
                painter.circle_filled(pt(x, y), s * 0.055, color);
            }
        }
        UiIcon::Minimize => {
            painter.line_segment([pt(-0.36, 0.06), pt(0.36, 0.06)], stroke);
        }
        UiIcon::Maximize => {
            painter.rect_stroke(
                Rect::from_center_size(center, vec2(s * 0.62, s * 0.62)),
                CornerRadius::same(1),
                stroke,
                StrokeKind::Inside,
            );
        }
        UiIcon::Restore => {
            painter.add(line(vec![
                pt(-0.14, -0.36),
                pt(0.36, -0.36),
                pt(0.36, 0.14),
            ]));
            painter.rect_stroke(
                Rect::from_min_max(pt(-0.36, -0.14), pt(0.14, 0.36)),
                CornerRadius::same(1),
                stroke,
                StrokeKind::Inside,
            );
        }
        UiIcon::Close => {
            painter.line_segment([pt(-0.32, -0.32), pt(0.32, 0.32)], stroke);
            painter.line_segment([pt(-0.32, 0.32), pt(0.32, -0.32)], stroke);
        }
        UiIcon::Plus => {
            painter.line_segment([pt(-0.36, 0.0), pt(0.36, 0.0)], stroke);
            painter.line_segment([pt(0.0, -0.36), pt(0.0, 0.36)], stroke);
        }
        UiIcon::Github => {
            painter.circle_stroke(center, s * 0.44, Stroke::new(stroke.width * 0.9, color));
            painter.add(Shape::convex_polygon(
                vec![pt(-0.25, -0.05), pt(-0.22, -0.34), pt(-0.04, -0.19)],
                color,
                Stroke::NONE,
            ));
            painter.add(Shape::convex_polygon(
                vec![pt(0.25, -0.05), pt(0.22, -0.34), pt(0.04, -0.19)],
                color,
                Stroke::NONE,
            ));
            painter.circle_filled(pt(0.0, -0.02), s * 0.20, color);
            let radius = (s * 0.13).round().clamp(1.0, 6.0) as u8;
            painter.rect_filled(
                Rect::from_center_size(pt(0.0, 0.22), vec2(s * 0.34, s * 0.30)),
                CornerRadius::same(radius),
                color,
            );
        }
    }
}
