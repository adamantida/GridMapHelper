//! Общие мелкие помощники отрисовки для инспектора и калькулятора маршрутов.

use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align, Color32, CornerRadius, FontId, Key, Label, Painter, Pos2, Rect, Response, RichText,
    Shape, Stroke, StrokeKind, TextStyle, Ui, vec2,
};

use crate::model::{Anchor, Location};
use crate::theme::{BODY_SIZE_MIN, CONTROL_RADIUS, FontRole, palette};

/// Заголовок сущности для отображения: пустая строка превращается в «Без названия».
pub(crate) fn display_title(title: &str) -> String {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        "Без названия".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Название локации для подписи узла/цели: пустое → «Без названия».
pub(crate) fn location_display_name(location: &Location) -> String {
    display_title(&location.title)
}

/// Название точки: пустое имя → «Точка N» (N — позиция в списке якорей локации, с 1).
pub(crate) fn anchor_display_name(anchor: &Anchor, index: usize) -> String {
    let trimmed = anchor.name.trim();
    if trimmed.is_empty() {
        format!("Точка {}", index + 1)
    } else {
        trimmed.to_owned()
    }
}

/// Полная подпись точки для выбора, матрицы и шагов маршрута: «Локация · Точка».
pub(crate) fn anchor_full_label(
    location: &Location,
    anchor_index: usize,
    anchor: &Anchor,
) -> String {
    format!(
        "{} · {}",
        location_display_name(location),
        anchor_display_name(anchor, anchor_index)
    )
}

/// Подпись поля ввода инспектора/калькулятора.
pub(crate) fn field_label(ui: &mut Ui, text: &str) {
    let p = palette();
    ui.add(
        Label::new(
            RichText::new(text)
                .font(FontId::new(BODY_SIZE_MIN, FontRole::SansMedium.family()))
                .color(p.field_label),
        )
        .wrap(),
    );
}

/// Плоский scope для `ComboBox`: единый стиль полей инспектора и калькулятора.
///
/// Внутри `ui.scope`: у `inactive/hovered/active/open` общий фон `input_bg`,
/// тонкие рамки `line`/`line_strong`, фокусная рамка 2 px `focus_ring` без
/// акцентной заливки, открытый список — рамка `accent`. Высота интерактивной
/// области задаётся `height`, шрифт кнопки — Inter 12.
pub(crate) fn flat_combo_scope<R>(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        let p = palette();
        let corner = CornerRadius::same(CONTROL_RADIUS as u8);
        let widgets = &mut ui.style_mut().visuals.widgets;
        for state in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
            &mut widgets.open,
        ] {
            state.bg_fill = p.input_bg;
            state.weak_bg_fill = p.input_bg;
            state.fg_stroke = Stroke::new(1.0, p.text);
            state.corner_radius = corner;
            state.expansion = 0.0;
            state.bg_stroke = Stroke::new(1.0, p.line);
        }
        widgets.hovered.bg_stroke = Stroke::new(1.0, p.line_strong);
        widgets.active.bg_stroke = Stroke::new(2.0, p.focus_ring);
        widgets.open.bg_stroke = Stroke::new(1.0, p.accent);
        ui.spacing_mut().interact_size.y = height;
        ui.spacing_mut().button_padding = vec2(9.0, 7.0);
        ui.style_mut().text_styles.insert(
            TextStyle::Button,
            FontId::new(12.0, FontRole::Sans.family()),
        );
        add(ui)
    })
    .inner
}

/// Обрезает однострочный текст до `max_width` с многоточием за один проход раскладки.
///
/// Работает за O(n) по длине текста (egui сам подставляет `…` при `max_rows = 1`),
/// поэтому безопасна для длинных описаний до `MAX_TEXT_CHARS` символов.
pub(crate) fn truncate_text(painter: &Painter, text: &str, font: FontId, max_width: f32) -> String {
    if text.is_empty() {
        return String::new();
    }
    let wrap_width = max_width.max(1.0);
    let mut job = LayoutJob::simple(text.to_owned(), font, Color32::WHITE, wrap_width);
    job.halign = Align::LEFT;
    job.wrap = TextWrapping {
        max_width: wrap_width,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let galley = painter.layout_job(job);
    if !galley.elided {
        return text.to_owned();
    }
    galley
        .rows
        .first()
        .map(|row| row.row.text())
        .unwrap_or_else(|| "…".to_owned())
}

/// Рисует незамкнутую ломаную со скруглёнными стыками и концами.
///
/// У `epaint` нет настройки скругления штриха, поэтому в каждой вершине
/// добавляется круглая «нашлёпка» радиусом в половину толщины линии.
pub(crate) fn paint_rounded_line(painter: &Painter, points: &[Pos2], stroke: Stroke) {
    if points.len() < 2 || stroke.width <= 0.0 {
        return;
    }
    painter.add(Shape::line(points.to_vec(), stroke));
    let radius = stroke.width * 0.5;
    for point in points {
        painter.circle_filled(*point, radius, stroke.color);
    }
}

/// Рисует замкнутый контур со скруглёнными стыками.
pub(crate) fn paint_rounded_closed_line(painter: &Painter, points: &[Pos2], stroke: Stroke) {
    if points.len() < 2 || stroke.width <= 0.0 {
        return;
    }
    painter.add(Shape::closed_line(points.to_vec(), stroke));
    let radius = stroke.width * 0.5;
    for point in points {
        painter.circle_filled(*point, radius, stroke.color);
    }
}

/// Внешнее фокус-кольцо 2 px `focus_ring` для плоских кнопок панелей.
pub(crate) fn paint_focus_ring(painter: &Painter, rect: Rect, radius: f32) {
    let p = palette();
    painter.rect_stroke(
        rect.expand(1.0),
        CornerRadius::same(radius as u8 + 1),
        Stroke::new(2.0, p.focus_ring),
        StrokeKind::Middle,
    );
}

/// Нажата ли клавиша активации (Enter/Space) при фокусе на элементе.
pub(crate) fn keyboard_activated(ui: &Ui, response: &Response) -> bool {
    response.has_focus()
        && ui.input(|input| input.key_pressed(Key::Enter) || input.key_pressed(Key::Space))
}
