//! Общая раскладка текстовых полей полотна: табличка локации, карточка заметки и
//! подпись пути.
//!
//! Единственный владелец метрик и позиций текста для [`super::render`] (отрисовка)
//! и [`super::inline_edit`] (экранный редактор поверх полотна): обе стороны берут
//! размеры и начало текста отсюда, поэтому курсор редактора совпадает с нарисованным
//! текстом при любом масштабе.

use egui::{Context, Pos2, Rect, pos2, vec2};

use crate::geometry::base::{
    NOTE_MIN_TEXT_HEIGHT, Rect as WorldRect, location_image_rect, note_rect, note_width,
};
use crate::geometry::labels::{
    LABEL_CHAR_WIDTH, LABEL_DURATION_MAX_WIDTH, LABEL_DURATION_MIN_WIDTH,
    LABEL_DURATION_PLACEHOLDER, LABEL_NAME_MAX_WIDTH, LABEL_NAME_MIN_WIDTH, LABEL_NAME_PLACEHOLDER,
    LABEL_PADDING,
};
pub(crate) use crate::model::NOTE_PAD_X;
use crate::model::{
    Anchor, Location, MAX_NOTE_HEIGHT, MIN_NOTE_HEIGHT, Note, Path, PathId, Project,
};
use crate::theme::palette::ANCHOR_RADIUS;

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

pub(crate) const NOTE_PAD_TOP: f32 = 12.0;
pub(crate) const NOTE_PAD_BOTTOM: f32 = 10.0;
pub(crate) const NOTE_TITLE_PAD_Y: f32 = 1.0;
pub(crate) const NOTE_TITLE_MARGIN_BOTTOM: f32 = 2.0;
pub(crate) const NOTE_BODY_PAD_Y: f32 = 3.0;
pub(crate) const NOTE_FOOTER_MARGIN_TOP: f32 = 8.0;
pub(crate) const NOTE_FOOTER_PAD_TOP: f32 = 7.0;
pub(crate) const NOTE_FOOTER_BORDER: f32 = 1.0;

/// Подпись цели заметки в подвале карточки (общая для полотна и PNG-экспорта).
///
/// Делегирует каноническому `model::note_attachment_label`: `None` — заметка
/// не привязана (подвал показывает «правится здесь»), иначе готовая строка
/// «Локация» / «Локация · Точка» / «Путь · Имя» / «Группа · Имя».
#[must_use]
pub fn note_target_footer(project: &Project, note: &Note) -> Option<String> {
    note.attachment
        .as_ref()
        .map(|attachment| crate::model::note_attachment_label(project, attachment))
}

/// Радиус маркера якоря в мировых px: индивидуальный `Anchor.size` либо
/// стандартный радиус темы `ANCHOR_RADIUS`. Единое правило для отрисовки,
/// ручки размера и hit-test/ghost.
#[must_use]
pub fn anchor_marker_radius(anchor: &Anchor) -> f32 {
    anchor.size.unwrap_or(ANCHOR_RADIUS)
}

/// Отступ ручки размера якоря от края маркера в экранных px.
pub const ANCHOR_RESIZE_HANDLE_GAP_PX: f32 = 5.0;
/// Радиус попадания в ручку размера якоря в экранных px.
pub const ANCHOR_RESIZE_HANDLE_HIT_RADIUS_PX: f32 = 10.0;

/// Мировая позиция ручки размера выбранного якоря: справа-снизу от центра
/// маркера под 45°, на расстоянии `radius_world * zoom + 5 px` в экране.
#[must_use]
pub fn anchor_resize_handle_world_pos(
    center_world: [f32; 2],
    radius_world: f32,
    zoom: f32,
) -> [f32; 2] {
    let zoom = if zoom.is_finite() && zoom > 0.0 {
        zoom
    } else {
        1.0
    };
    let offset =
        (radius_world + ANCHOR_RESIZE_HANDLE_GAP_PX / zoom) * std::f32::consts::FRAC_1_SQRT_2;
    [center_world[0] + offset, center_world[1] + offset]
}

/// Попадание мировой точки `world` в ручку размера якоря (допуск — в экранных px).
#[must_use]
pub fn anchor_resize_handle_hit(
    center_world: [f32; 2],
    radius_world: f32,
    zoom: f32,
    world: [f32; 2],
) -> bool {
    let zoom = if zoom.is_finite() && zoom > 0.0 {
        zoom
    } else {
        1.0
    };
    let handle = anchor_resize_handle_world_pos(center_world, radius_world, zoom);
    let tolerance = ANCHOR_RESIZE_HANDLE_HIT_RADIUS_PX / zoom;
    (world[0] - handle[0]).hypot(world[1] - handle[1]) <= tolerance
}

/// Ширина текстовой области заметки в мировых px с учётом `note_width(note)`.
pub(crate) fn note_text_width(note: &Note) -> f32 {
    (note_width(note) - 2.0 * NOTE_PAD_X).max(1.0)
}

/// Смещение поля заголовка заметки от верха карточки (базовые точки).
pub(crate) fn note_title_top_offset() -> f32 {
    NOTE_PAD_TOP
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

/// Разбитый на строки текст тела заметки в мировом масштабе (zoom = 1.0).
///
/// Переносы вычисляются один раз по ширине карточки в мировых единицах, поэтому
/// число строк и высота карточки не зависят от текущего zoom.
pub(crate) struct NoteBodyText {
    /// Строки тела без символов перевода строки (для построчной отрисовки).
    pub lines: Vec<String>,
    /// Число строк тела (0 для пустого текста).
    pub line_count: usize,
    /// Высота поля текста в мировых px (с учётом `NOTE_MIN_TEXT_HEIGHT`).
    pub body_box_world: f32,
}

/// Высота одной строки тела заметки в мировых px (12.0 × 1.52 = 18.24).
pub(crate) fn note_body_line_height_world() -> f32 {
    let style = TextRole::NoteBody.style();
    style.base_size * style.line_height
}

/// Высота поля текста в мировых px по числу строк (с минимумом).
fn note_body_box_world_for_lines(line_count: usize) -> f32 {
    (line_count as f32 * note_body_line_height_world() + 2.0 * NOTE_BODY_PAD_Y)
        .max(NOTE_MIN_TEXT_HEIGHT)
}

/// Текстовая ширина для полной ширины карточки `width`.
fn note_body_text_width_for_width(width: f32) -> f32 {
    (width - 2.0 * NOTE_PAD_X).max(1.0)
}

/// Число строк тела по galley в мировом масштабе, без сборки строк.
fn note_body_line_count_for_text(ctx: &Context, text: &str, text_width: f32) -> usize {
    if text.is_empty() {
        return 0;
    }
    let galley = text::layout_text(
        ctx,
        text,
        TextRole::NoteBody.style(),
        1.0,
        egui::Color32::WHITE,
        TextWrap {
            max_width: text_width,
            max_lines: None,
            break_anywhere: true,
        },
    );
    galley.rows.len().max(1)
}

/// Требуемая высота ТЕЛА заметки в мировых px для текста `text` и полной
/// ширины карточки `width` (без сборки строк: только число строк galley).
pub(crate) fn note_body_required_height_world_for_text(
    ctx: &Context,
    text: &str,
    width: f32,
) -> f32 {
    let line_count =
        note_body_line_count_for_text(ctx, text, note_body_text_width_for_width(width));
    note_body_box_world_for_lines(line_count)
}

/// Полная требуемая высота карточки (хром + тело) в мировых px для текста и
/// ширины `width`; оптимизированный height-only путь без сборки строк.
pub(crate) fn note_required_height_world_for_text(ctx: &Context, text: &str, width: f32) -> f32 {
    note_chrome_height() + note_body_required_height_world_for_text(ctx, text, width)
}

/// Строки тела заметки в мировом масштабе (zoom = 1.0) по её текущей ширине.
pub(crate) fn note_body_lines(ctx: &Context, note: &Note) -> Vec<String> {
    if note.text.is_empty() {
        return Vec::new();
    }
    let galley = text::layout_text(
        ctx,
        &note.text,
        TextRole::NoteBody.style(),
        1.0,
        egui::Color32::WHITE,
        TextWrap {
            max_width: note_text_width(note),
            max_lines: None,
            break_anywhere: true,
        },
    );
    let chars: Vec<char> = note.text.chars().collect();
    let mut lines: Vec<String> = Vec::with_capacity(galley.rows.len().max(1));
    let mut cursor = 0usize;
    for row in &galley.rows {
        let count = row.char_count_including_newline().0;
        let end = (cursor + count).min(chars.len());
        let mut line: String = chars[cursor..end].iter().collect();
        if line.ends_with('\n') {
            line.pop();
        }
        lines.push(line);
        cursor = end;
    }
    if cursor < chars.len() {
        let rest: String = chars[cursor..].iter().collect();
        for (index, part) in rest.split('\n').enumerate() {
            if index == 0
                && let Some(last) = lines.last_mut()
            {
                last.push_str(part);
            } else {
                lines.push(part.to_owned());
            }
        }
    }
    if lines.is_empty() {
        lines.push(note.text.clone());
    }
    lines
}

/// Раскладывает тело заметки в мировом масштабе (zoom = 1.0) и возвращает
/// строки, их число и высоту поля текста в мировых px.
pub(crate) fn note_body_text(ctx: &Context, note: &Note) -> NoteBodyText {
    let lines = note_body_lines(ctx, note);
    let line_count = lines.len();
    let body_box_world = note_body_box_world_for_lines(line_count);
    NoteBodyText {
        lines,
        line_count,
        body_box_world,
    }
}

/// Высота поля текста заметки в мировых px (линейно не зависит от zoom).
pub(crate) fn note_body_box_world(ctx: &Context, note: &Note) -> f32 {
    note_body_required_height_world_for_text(ctx, &note.text, note_width(note))
}

/// Высота текстовой части заметки в экранных px при данном масштабе.
pub(crate) fn note_body_box_height(ctx: &Context, note: &Note, zoom: f32) -> f32 {
    note_body_box_world(ctx, note) * zoom
}

/// Высота «хрома» заметки (заголовок, подвал и отступы) без текста (базовые точки).
pub(crate) fn note_chrome_height() -> f32 {
    let title = TextRole::NoteTitle.style();
    let footer = TextRole::NoteFooter.style();
    let title_box = title.base_size * title.line_height + 2.0 * NOTE_TITLE_PAD_Y;
    let footer_line = footer.base_size * footer.line_height;
    NOTE_PAD_TOP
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
    note_effective_height_world(ctx, note) * zoom
}

/// Явная высота заметки (`note.height`) в мировых px или 0 для авто-высоты.
fn note_explicit_height(note: &Note) -> f32 {
    note.height
        .filter(|height| height.is_finite())
        .map(|height| height.clamp(MIN_NOTE_HEIGHT, MAX_NOTE_HEIGHT))
        .unwrap_or(0.0)
}

/// Эффективная высота карточки в мировых px по высоте поля текста:
/// `max(required, explicit_height, MIN_NOTE_HEIGHT)`.
pub(crate) fn note_effective_height_world_with_body(note: &Note, body_box_world: f32) -> f32 {
    (note_chrome_height() + body_box_world)
        .max(note_explicit_height(note))
        .max(MIN_NOTE_HEIGHT)
}

/// Эффективная высота карточки заметки в мировых px: требуется текстом либо
/// задана явно (`note.height`), но не меньше `MIN_NOTE_HEIGHT`.
pub(crate) fn note_effective_height_world(ctx: &Context, note: &Note) -> f32 {
    note_effective_height_world_with_body(note, note_body_box_world(ctx, note))
}

/// Высота строки служебной строки заметки в мировых px.
pub(crate) fn note_footer_line_height_world() -> f32 {
    let footer = TextRole::NoteFooter.style();
    footer.base_size * footer.line_height
}

/// Расстояние от линии-разделителя подвала до нижнего края карточки (мир. px).
pub(crate) fn note_footer_bottom_inset_world() -> f32 {
    NOTE_FOOTER_BORDER + NOTE_FOOTER_PAD_TOP + note_footer_line_height_world() + NOTE_PAD_BOTTOM
}

/// Мировой прямоугольник поля заголовка заметки.
pub(crate) fn note_title_world_rect(note: &Note) -> WorldRect {
    WorldRect::new(
        note.x + NOTE_PAD_X,
        note.y + note_title_top_offset(),
        note_text_width(note),
        note_title_box_height(),
    )
}

/// Мировой прямоугольник поля текста заметки: низ — по измеренной высоте
/// `height_world` (если передана) либо по оценке `note_rect`.
pub(crate) fn note_body_world_rect_with_height(
    note: &Note,
    height_world: Option<f32>,
) -> WorldRect {
    let top = note.y + note_body_top_offset();
    let bottom = height_world
        .filter(|height| height.is_finite())
        .map(|height| note.y + height)
        .unwrap_or_else(|| note_rect(note).bottom())
        .max(top + 1.0);
    WorldRect::new(
        note.x + NOTE_PAD_X,
        top,
        note_text_width(note),
        bottom - top,
    )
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
pub(crate) const PLAQUE_TEXT_LEFT: f32 = 10.0;
pub(crate) const PLAQUE_TEXT_TOP: f32 = 9.0;
pub(crate) const PLAQUE_TEXT_SIDE_INSET: f32 = 24.0;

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
