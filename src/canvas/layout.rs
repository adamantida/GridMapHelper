//! Общая раскладка текстовых полей полотна: табличка локации, карточка заметки и
//! подпись пути.
//!
//! Единственный владелец метрик и позиций текста для [`super::render`] (отрисовка)
//! и [`super::inline_edit`] (экранный редактор поверх полотна): обе стороны берут
//! размеры и начало текста отсюда, поэтому курсор редактора совпадает с нарисованным
//! текстом при любом масштабе.

use egui::{Context, Pos2, Rect, pos2, vec2};

use crate::geometry::base::{
    NOTE_MIN_TEXT_HEIGHT, NOTE_WIDTH, Rect as WorldRect, location_image_rect, note_rect,
};
use crate::geometry::labels::{
    LABEL_CHAR_WIDTH, LABEL_DURATION_MAX_WIDTH, LABEL_DURATION_MIN_WIDTH,
    LABEL_DURATION_PLACEHOLDER, LABEL_NAME_MAX_WIDTH, LABEL_NAME_MIN_WIDTH, LABEL_NAME_PLACEHOLDER,
    LABEL_PADDING,
};
use crate::model::{Location, Note, Path, PathId};

use super::text::{self, TextRole, TextWrap};

/// Измеренные ширины полей названия и времени подписи пути (базовые точки, zoom = 1).
pub type LabelPartWidths = std::collections::HashMap<PathId, (f32, f32)>;

// ----------------------------------------------------------------------
// Подписи-плейсхолдеры (общие для отрисовки и редактора)
// ----------------------------------------------------------------------

/// Плейсхолдер пустого заголовка локации на табличке.
pub(crate) const LOCATION_TITLE_PLACEHOLDER: &str = "Название локации…";
/// Плейсхолдер пустого заголовка заметки.
pub(crate) const NOTE_TITLE_PLACEHOLDER: &str = "Заголовок заметки…";
/// Плейсхолдер пустого текста заметки.
pub(crate) const NOTE_BODY_PLACEHOLDER: &str = "Добавьте описание…";

// ----------------------------------------------------------------------
// Заметка: метрики (базовые точки при zoom = 1)
// ----------------------------------------------------------------------

pub(crate) const NOTE_PAD_X: f32 = 14.0;
pub(crate) const NOTE_PAD_TOP: f32 = 12.0;
pub(crate) const NOTE_PAD_BOTTOM: f32 = 10.0;
pub(crate) const NOTE_HEAD_HEIGHT: f32 = 24.0;
pub(crate) const NOTE_HEAD_GAP: f32 = 5.0;
pub(crate) const NOTE_TITLE_PAD_Y: f32 = 1.0;
pub(crate) const NOTE_TITLE_MARGIN_BOTTOM: f32 = 2.0;
pub(crate) const NOTE_BODY_PAD_Y: f32 = 3.0;
pub(crate) const NOTE_FOOTER_MARGIN_TOP: f32 = 8.0;
pub(crate) const NOTE_FOOTER_PAD_TOP: f32 = 7.0;
pub(crate) const NOTE_FOOTER_BORDER: f32 = 1.0;
pub(crate) const NOTE_TEXT_WIDTH: f32 = NOTE_WIDTH - NOTE_PAD_X * 2.0;

/// Смещение поля заголовка заметки от верха карточки (базовые точки).
pub(crate) fn note_title_top_offset() -> f32 {
    NOTE_PAD_TOP + NOTE_HEAD_HEIGHT + NOTE_HEAD_GAP
}

/// Высота поля заголовка заметки (базовые точки).
pub(crate) fn note_title_box_height() -> f32 {
    let title = TextRole::NoteTitle.style();
    title.base_size * title.line_height + 2.0 * NOTE_TITLE_PAD_Y
}

/// Смещение поля текста заметки от верха карточки (базовые точки).
pub(crate) fn note_body_top_offset() -> f32 {
    note_title_top_offset() + note_title_box_height() + NOTE_TITLE_MARGIN_BOTTOM
}

/// Высота текстовой части заметки при данном масштабе (минимум 44 базовых px).
pub(crate) fn note_body_box_height(ctx: &Context, note: &Note, zoom: f32) -> f32 {
    if note.text.is_empty() {
        return NOTE_MIN_TEXT_HEIGHT * zoom;
    }
    let galley = text::layout_text(
        ctx,
        &note.text,
        TextRole::NoteBody.style(),
        zoom,
        egui::Color32::WHITE,
        TextWrap {
            max_width: NOTE_TEXT_WIDTH,
            max_lines: None,
            break_anywhere: true,
        },
    );
    (galley.size().y + 2.0 * NOTE_BODY_PAD_Y * zoom).max(NOTE_MIN_TEXT_HEIGHT * zoom)
}

/// Высота «хрома» заметки (головка, заголовок, подвал) без текста (базовые точки).
pub(crate) fn note_chrome_height() -> f32 {
    let title = TextRole::NoteTitle.style();
    let footer = TextRole::NoteFooter.style();
    let title_box = title.base_size * title.line_height + 2.0 * NOTE_TITLE_PAD_Y;
    let footer_line = footer.base_size * footer.line_height;
    NOTE_PAD_TOP
        + NOTE_HEAD_HEIGHT
        + NOTE_HEAD_GAP
        + title_box
        + NOTE_TITLE_MARGIN_BOTTOM
        + NOTE_FOOTER_MARGIN_TOP
        + NOTE_FOOTER_BORDER
        + NOTE_FOOTER_PAD_TOP
        + footer_line
        + NOTE_PAD_BOTTOM
}

/// Полная высота карточки заметки в экранных точках при данном масштабе.
pub(crate) fn note_total_height(ctx: &Context, note: &Note, zoom: f32) -> f32 {
    note_chrome_height() * zoom + note_body_box_height(ctx, note, zoom)
}

/// Мировой прямоугольник поля заголовка заметки.
pub(crate) fn note_title_world_rect(note: &Note) -> WorldRect {
    WorldRect::new(
        note.x + NOTE_PAD_X,
        note.y + note_title_top_offset(),
        NOTE_TEXT_WIDTH,
        note_title_box_height(),
    )
}

/// Мировой прямоугольник поля текста заметки (низ — по оценке `note_rect`).
pub(crate) fn note_body_world_rect(note: &Note) -> WorldRect {
    let top = note.y + note_body_top_offset();
    let bottom = note_rect(note).bottom().max(top + 1.0);
    WorldRect::new(note.x + NOTE_PAD_X, top, NOTE_TEXT_WIDTH, bottom - top)
}

/// Экранная позиция начала заголовка заметки (совпадает с `title_pos` в `render.rs`).
pub(crate) fn note_title_screen_pos(card_screen: Rect, zoom: f32) -> Pos2 {
    pos2(
        card_screen.left() + NOTE_PAD_X * zoom,
        card_screen.top() + (note_title_top_offset() + NOTE_TITLE_PAD_Y) * zoom,
    )
}

/// Экранная позиция начала текста заметки (совпадает с `body_pos` в `render.rs`).
pub(crate) fn note_body_screen_pos(card_screen: Rect, zoom: f32) -> Pos2 {
    pos2(
        card_screen.left() + NOTE_PAD_X * zoom,
        card_screen.top() + (note_body_top_offset() + NOTE_BODY_PAD_Y) * zoom,
    )
}

// ----------------------------------------------------------------------
// Табличка локации
// ----------------------------------------------------------------------

pub(crate) const PLAQUE_PAD_X: f32 = 4.0;
pub(crate) const PLAQUE_TOP_GAP: f32 = 2.0;
pub(crate) const PLAQUE_TEXT_LEFT: f32 = 37.0;
pub(crate) const PLAQUE_TEXT_TOP: f32 = 9.0;
pub(crate) const PLAQUE_TEXT_SIDE_INSET: f32 = 57.0;

/// Мировой прямоугольник заголовка на табличке локации (одна строка).
pub(crate) fn location_title_world_rect(location: &Location) -> WorldRect {
    let image = location_image_rect(location);
    let style = TextRole::LocationTitle.style();
    WorldRect::new(
        image.x + PLAQUE_PAD_X + PLAQUE_TEXT_LEFT,
        image.bottom() + PLAQUE_TOP_GAP + PLAQUE_TEXT_TOP,
        (location.width - PLAQUE_TEXT_SIDE_INSET).max(24.0),
        style.base_size * style.line_height,
    )
}

/// Экранная позиция начала заголовка локации (совпадает с `title_pos` в `render.rs`).
pub(crate) fn location_title_screen_pos(image_screen: Rect, zoom: f32) -> Pos2 {
    pos2(
        image_screen.left() + (PLAQUE_PAD_X + PLAQUE_TEXT_LEFT) * zoom,
        image_screen.bottom() + (PLAQUE_TOP_GAP + PLAQUE_TEXT_TOP) * zoom,
    )
}

// ----------------------------------------------------------------------
// Подпись пути
// ----------------------------------------------------------------------

/// Отступ поля названия от левого края плашки подписи (базовые точки).
pub(crate) const PATH_LABEL_NAME_LEFT: f32 = 28.0;
/// Отступ поля времени от левого края плашки подписи до начала названия (базовые точки).
pub(crate) const PATH_LABEL_DURATION_LEFT: f32 = 44.0;

/// Ширины полей названия и времени подписи в базовых точках (zoom = 1),
/// измеренные шрифтом темы. Совпадает с раскладкой `render.rs`.
pub(crate) fn label_part_widths(ctx: &Context, path: &Path) -> (f32, f32) {
    let name = if path.name.is_empty() {
        LABEL_NAME_PLACEHOLDER
    } else {
        path.name.as_str()
    };
    let duration = if path.duration.is_empty() {
        LABEL_DURATION_PLACEHOLDER
    } else {
        path.duration.as_str()
    };
    let name_width =
        (text::measure_text(ctx, name, TextRole::PathName.style(), 1.0, TextWrap::none())
            .x
            .ceil()
            + LABEL_PADDING)
            .clamp(LABEL_NAME_MIN_WIDTH, LABEL_NAME_MAX_WIDTH);
    let duration_width = (text::measure_text(
        ctx,
        duration,
        TextRole::PathDuration.style(),
        1.0,
        TextWrap::none(),
    )
    .x
    .ceil()
        + LABEL_PADDING)
        .clamp(LABEL_DURATION_MIN_WIDTH, LABEL_DURATION_MAX_WIDTH);
    (name_width, duration_width)
}

fn estimate_label_part(text: &str, placeholder: &str, min_width: f32, max_width: f32) -> f32 {
    let value = if text.is_empty() { placeholder } else { text };
    let estimated = value.chars().count() as f32 * LABEL_CHAR_WIDTH;
    (estimated.ceil() + LABEL_PADDING).clamp(min_width, max_width)
}

/// Оценка ширин полей подписи без шрифтов (совпадает с `geometry::labels`);
/// используется в чистом вводе без `Context`.
pub(crate) fn estimated_label_part_widths(path: &Path) -> (f32, f32) {
    (
        estimate_label_part(
            &path.name,
            LABEL_NAME_PLACEHOLDER,
            LABEL_NAME_MIN_WIDTH,
            LABEL_NAME_MAX_WIDTH,
        ),
        estimate_label_part(
            &path.duration,
            LABEL_DURATION_PLACEHOLDER,
            LABEL_DURATION_MIN_WIDTH,
            LABEL_DURATION_MAX_WIDTH,
        ),
    )
}

/// Экранный прямоугольник плашки подписи по её центру и размеру в мировых px.
pub(crate) fn path_label_rect(center: Pos2, zoom: f32, label_size: [f32; 2]) -> Rect {
    Rect::from_center_size(center, vec2(label_size[0] * zoom, label_size[1] * zoom))
}

/// Экранная X-координата начала поля названия пути.
pub(crate) fn path_label_name_left(center: Pos2, zoom: f32, label_size: [f32; 2]) -> f32 {
    path_label_rect(center, zoom, label_size).left() + PATH_LABEL_NAME_LEFT * zoom
}

/// Экранная X-координата начала поля времени пути.
pub(crate) fn path_label_duration_left(
    center: Pos2,
    zoom: f32,
    label_size: [f32; 2],
    name_width: f32,
) -> f32 {
    path_label_rect(center, zoom, label_size).left()
        + (PATH_LABEL_DURATION_LEFT + name_width) * zoom
}

/// Экранная позиция галеры названия пути (совпадает с `name_pos` в `render.rs`).
pub(crate) fn path_label_name_pos(
    center: Pos2,
    zoom: f32,
    label_size: [f32; 2],
    text_height: f32,
) -> Pos2 {
    pos2(
        path_label_name_left(center, zoom, label_size),
        center.y - text_height * 0.5,
    )
}

/// Экранная позиция галеры времени пути (совпадает с `duration_pos` в `render.rs`).
pub(crate) fn path_label_duration_pos(
    center: Pos2,
    zoom: f32,
    label_size: [f32; 2],
    name_width: f32,
    text_height: f32,
) -> Pos2 {
    pos2(
        path_label_duration_left(center, zoom, label_size, name_width),
        center.y - text_height * 0.5,
    )
}
