//! Inline-редактирование текста поверх полотна в экранных координатах.
//!
//! Поверх полотна открывается `egui::Area` с `TextEdit` в экранном прямоугольнике
//! текста; кегль равен `base * zoom` (стили [`TextRole`]), поэтому курсор, выделение
//! и ввод кириллицы нативные и чёткие при любом масштабе. Непрозрачная подложка
//! редактора в цвет поверхности (табличка, плашка подписи, карточка заметки)
//! скрывает исходный текст, нарисованный `render_canvas`, на время редактирования
//! (render.rs в Task 10 не изменяется).
//!
//! Правила клавиш: `Enter` (без Shift) — commit, `Esc` — cancel, потеря фокуса
//! (blur) — commit. В многострочном поле текста заметки (`InlineTarget::NoteText`)
//! `Shift+Enter` вставляет новую строку (нативно в `TextEdit`), `Enter` коммитит.
//! Одна транзакция истории на фокус → коммит обеспечивается действиями
//! `begin_inline_edit`/`update_inline_edit`/`commit_inline_edit`/`cancel_inline_edit`.
//!
//! Чистые функции (`inline_key_action`, `apply_inline_key`, `inline_target_at_world`)
//! пригодны для QA без окна; `inline_text_rect` и `show_inline_editor` требуют
//! установленных шрифтов темы (`theme::install_fonts`), как и `render_canvas`.

use egui::{
    Color32, Context, CornerRadius, Event, FontId, Frame, Id, Key, Margin, Order, Pos2, Rect,
    Shadow, Stroke, TextEdit, pos2, vec2,
};

use crate::app::actions::{cancel_inline_edit, commit_inline_edit, update_inline_edit};
use crate::app::state::InlineTarget;
use crate::app::tab::AtlasTab;
use crate::geometry::base::{
    NOTE_MIN_TEXT_HEIGHT, NOTE_WIDTH, Rect as WorldRect, location_image_rect, note_rect,
};
use crate::geometry::camera::Camera;
use crate::geometry::hit_test::{HitTarget, hit_test_with_labels};
use crate::geometry::labels::{
    LABEL_CHAR_WIDTH, LABEL_DURATION_MAX_WIDTH, LABEL_DURATION_MIN_WIDTH,
    LABEL_DURATION_PLACEHOLDER, LABEL_NAME_MAX_WIDTH, LABEL_NAME_MIN_WIDTH, LABEL_NAME_PLACEHOLDER,
    LABEL_PADDING, PathLabel,
};
use crate::model::{Location, MAX_TEXT_CHARS, MAX_TITLE_CHARS, Note, Path, Project};
use crate::theme::palette::{self, ATLAS_MASTER};

use super::render::layout_canvas_labels;
use super::text::{self, TextRole, TextStyle, TextWrap};

// ----------------------------------------------------------------------
// Метрики текстовых полей (совпадают с приватными константами render.rs;
// при интеграции могут быть вынесены в общий модуль раскладки полотна)
// ----------------------------------------------------------------------

const NOTE_PAD_X: f32 = 14.0;
const NOTE_PAD_TOP: f32 = 12.0;
const NOTE_HEAD_HEIGHT: f32 = 24.0;
const NOTE_HEAD_GAP: f32 = 5.0;
const NOTE_TITLE_PAD_Y: f32 = 1.0;
const NOTE_TITLE_MARGIN_BOTTOM: f32 = 2.0;
const NOTE_BODY_PAD_Y: f32 = 3.0;
const NOTE_TEXT_WIDTH: f32 = NOTE_WIDTH - NOTE_PAD_X * 2.0;

const PLAQUE_PAD_X: f32 = 4.0;
const PLAQUE_TOP_GAP: f32 = 2.0;
const PLAQUE_TEXT_LEFT: f32 = 37.0;
const PLAQUE_TEXT_TOP: f32 = 9.0;
const PLAQUE_TEXT_SIDE_INSET: f32 = 57.0;

const LABEL_NAME_LEFT: f32 = 28.0;
const LABEL_DURATION_LEFT: f32 = 44.0;

/// Отступ подложки inline-редактора вокруг текста в базовых точках (× zoom).
pub const INLINE_PADDING: f32 = 3.0;

// ----------------------------------------------------------------------
// Чистые правила клавиш и результат кадра
// ----------------------------------------------------------------------

/// Действие клавиши внутри inline-редактора.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InlineKeyAction {
    /// Клавиша не относится к правилам inline-редактора.
    None,
    /// `Enter` — завершить редактирование с сохранением.
    Commit,
    /// `Esc` — отменить редактирование и восстановить исходный текст.
    Cancel,
    /// `Shift+Enter` в `NoteText` — вставить перевод строки (обрабатывает `TextEdit`).
    InsertNewline,
}

/// Результат отрисовки/обработки inline-редактора за кадр.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InlineEditOutcome {
    /// Редактор был показан в этом кадре.
    pub shown: bool,
    /// Редактирование закоммичено (`Enter`/blur).
    pub committed: bool,
    /// Редактирование отменено (`Esc` или исчез объект).
    pub cancelled: bool,
    /// Текст изменён в этом кадре.
    pub changed: bool,
    /// Нужна перерисовка (фокус, ввод, завершение).
    pub repaint: bool,
}

/// Чистое правило клавиш inline-редактора.
///
/// - `Esc` (без Ctrl) → [`InlineKeyAction::Cancel`];
/// - `Enter` (без Ctrl): для `NoteText` с `Shift` → [`InlineKeyAction::InsertNewline`],
///   иначе → [`InlineKeyAction::Commit`];
/// - остальные клавиши (включая Ctrl-сочетания) → [`InlineKeyAction::None`]:
///   их обрабатывает сам `TextEdit` (курсор, выделение, Ctrl+Z/Ctrl+A и т.д.).
#[must_use]
pub fn inline_key_action(
    target: &InlineTarget,
    key: Key,
    shift: bool,
    ctrl: bool,
) -> InlineKeyAction {
    if ctrl {
        return InlineKeyAction::None;
    }
    match key {
        Key::Escape => InlineKeyAction::Cancel,
        Key::Enter => {
            if matches!(target, InlineTarget::NoteText(_)) && shift {
                InlineKeyAction::InsertNewline
            } else {
                InlineKeyAction::Commit
            }
        }
        _ => InlineKeyAction::None,
    }
}

/// Применяет клавишу к активному inline-редактированию `tab.inline_edit` без окна.
///
/// `Enter` → `commit_inline_edit`, `Esc` → `cancel_inline_edit`, `Shift+Enter` в
/// `NoteText` → добавляет `\n` в конец текста через `update_inline_edit`.
/// Если редактирование не активно — возвращает пустой результат.
pub fn apply_inline_key(
    tab: &mut AtlasTab,
    key: Key,
    shift: bool,
    ctrl: bool,
) -> InlineEditOutcome {
    let mut outcome = InlineEditOutcome::default();
    let Some(edit) = tab.inline_edit.as_ref() else {
        return outcome;
    };
    let action = inline_key_action(&edit.target, key, shift, ctrl);
    let current = edit.text.clone();
    match action {
        InlineKeyAction::Commit => {
            let _ = commit_inline_edit(tab);
            outcome.committed = true;
            outcome.repaint = true;
        }
        InlineKeyAction::Cancel => {
            let _ = cancel_inline_edit(tab);
            outcome.cancelled = true;
            outcome.repaint = true;
        }
        InlineKeyAction::InsertNewline => {
            outcome.shown = true;
            if update_inline_edit(tab, format!("{current}\n")) {
                outcome.changed = true;
                outcome.repaint = true;
            }
        }
        InlineKeyAction::None => {
            outcome.shown = true;
        }
    }
    outcome
}

/// Идентификатор `TextEdit` inline-редактора для цели (стабилен между кадрами).
#[must_use]
pub fn inline_editor_id(target: &InlineTarget) -> Id {
    Id::unique(("gridmap_inline_editor", target))
}

fn focus_marker_id(target: &InlineTarget) -> Id {
    Id::unique(("gridmap_inline_editor_focus", target))
}

// ----------------------------------------------------------------------
// Геометрия текстовых полей (мировые и экранные координаты)
// ----------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct ScreenView {
    camera: Camera,
    viewport: Rect,
}

impl ScreenView {
    fn pos(self, world: [f32; 2]) -> Pos2 {
        let screen = self.camera.world_to_screen(world);
        pos2(
            self.viewport.min.x + screen[0],
            self.viewport.min.y + screen[1],
        )
    }

    fn rect(self, world: WorldRect) -> Rect {
        Rect::from_min_max(
            self.pos(world.min()),
            self.pos([world.right(), world.bottom()]),
        )
    }
}

fn note_title_style() -> TextStyle {
    TextRole::NoteTitle.style()
}

fn note_title_top_offset() -> f32 {
    NOTE_PAD_TOP + NOTE_HEAD_HEIGHT + NOTE_HEAD_GAP
}

fn note_title_box_height() -> f32 {
    let style = note_title_style();
    style.base_size * style.line_height + 2.0 * NOTE_TITLE_PAD_Y
}

fn note_body_top_offset() -> f32 {
    note_title_top_offset() + note_title_box_height() + NOTE_TITLE_MARGIN_BOTTOM
}

/// Мировой прямоугольник заголовка на табличке локации (одна строка).
fn location_title_world_rect(location: &Location) -> WorldRect {
    let image = location_image_rect(location);
    let style = TextRole::LocationTitle.style();
    WorldRect::new(
        image.x + PLAQUE_PAD_X + PLAQUE_TEXT_LEFT,
        image.bottom() + PLAQUE_TOP_GAP + PLAQUE_TEXT_TOP,
        (location.width - PLAQUE_TEXT_SIDE_INSET).max(24.0),
        style.base_size * style.line_height,
    )
}

/// Мировой прямоугольник поля заголовка заметки.
fn note_title_world_rect(note: &Note) -> WorldRect {
    WorldRect::new(
        note.x + NOTE_PAD_X,
        note.y + note_title_top_offset(),
        NOTE_TEXT_WIDTH,
        note_title_box_height(),
    )
}

/// Мировой прямоугольник поля текста заметки (высота — оценка `note_rect`).
fn note_body_world_rect(note: &Note) -> WorldRect {
    let top = note.y + note_body_top_offset();
    let bottom = note_rect(note).bottom().max(top + 1.0);
    WorldRect::new(note.x + NOTE_PAD_X, top, NOTE_TEXT_WIDTH, bottom - top)
}

fn note_body_box_height(ctx: &Context, note: &Note, zoom: f32) -> f32 {
    if note.text.is_empty() {
        return NOTE_MIN_TEXT_HEIGHT * zoom;
    }
    let galley = text::layout_text(
        ctx,
        &note.text,
        TextRole::NoteBody.style(),
        zoom,
        Color32::WHITE,
        TextWrap {
            max_width: NOTE_TEXT_WIDTH,
            max_lines: None,
            break_anywhere: true,
        },
    );
    (galley.size().y + 2.0 * NOTE_BODY_PAD_Y * zoom).max(NOTE_MIN_TEXT_HEIGHT * zoom)
}

fn clamp_label_width(measured_width: f32, min_width: f32, max_width: f32) -> f32 {
    (measured_width.ceil() + LABEL_PADDING).clamp(min_width, max_width)
}

/// Точные ширины полей названия и времени подписи (как в `render.rs`).
fn measured_label_part_widths(ctx: &Context, path: &Path) -> (f32, f32) {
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
        text::measure_text(ctx, name, TextRole::PathName.style(), 1.0, TextWrap::none()).x;
    let duration_width = text::measure_text(
        ctx,
        duration,
        TextRole::PathDuration.style(),
        1.0,
        TextWrap::none(),
    )
    .x;
    (
        clamp_label_width(name_width, LABEL_NAME_MIN_WIDTH, LABEL_NAME_MAX_WIDTH),
        clamp_label_width(
            duration_width,
            LABEL_DURATION_MIN_WIDTH,
            LABEL_DURATION_MAX_WIDTH,
        ),
    )
}

fn estimate_label_part(text: &str, placeholder: &str, min_width: f32, max_width: f32) -> f32 {
    let value = if text.is_empty() { placeholder } else { text };
    let estimated = value.chars().count() as f32 * LABEL_CHAR_WIDTH;
    (estimated.ceil() + LABEL_PADDING).clamp(min_width, max_width)
}

/// Оценка ширин полей подписи без шрифтов (совпадает с `geometry::labels`).
fn estimated_label_part_widths(path: &Path) -> (f32, f32) {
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

/// Экранный прямоугольник поля inline-редактора (с подложкой) для `target`.
///
/// Координаты абсолютные (как у `viewport`); мировые точки переводятся камерой
/// с учётом `viewport.min`. Для подписей путей используется измеренная раскладка
/// `layout_canvas_labels`; `None`, если объект не найден.
#[must_use]
pub fn inline_text_rect(
    ctx: &Context,
    project: &Project,
    camera: Camera,
    viewport: Rect,
    target: &InlineTarget,
) -> Option<Rect> {
    let view = ScreenView { camera, viewport };
    let zoom = camera.zoom;
    let pad = INLINE_PADDING * zoom;
    match target {
        InlineTarget::LocationTitle(location_id) => {
            let location = project
                .locations
                .iter()
                .find(|location| &location.id == location_id)?;
            // Высота строки берётся из фактической раскладки шрифта (как в
            // `render.rs`: `title.size().y`), поэтому редактор совпадает с
            // нарисованным заголовком с точностью до пикселя.
            let base = location_title_world_rect(location);
            let title_text = if location.title.is_empty() {
                "Название локации…"
            } else {
                location.title.as_str()
            };
            let wrap_width = (location.width - PLAQUE_TEXT_SIDE_INSET).max(24.0);
            let title_height = text::measure_text(
                ctx,
                title_text,
                TextRole::LocationTitle.style(),
                zoom,
                TextWrap::clamped(wrap_width, 1),
            )
            .y;
            let rect = Rect::from_min_size(
                view.pos([base.x, base.y]),
                vec2(base.width * zoom, title_height),
            );
            Some(rect.expand(pad))
        }
        InlineTarget::NoteTitle(note_id) => {
            let note = project.notes.iter().find(|note| &note.id == note_id)?;
            Some(view.rect(note_title_world_rect(note)).expand(pad))
        }
        InlineTarget::NoteText(note_id) => {
            let note = project.notes.iter().find(|note| &note.id == note_id)?;
            let top_left = view.pos([note.x, note.y]);
            let body_left = top_left.x + NOTE_PAD_X * zoom;
            let body_top = top_left.y + note_body_top_offset() * zoom;
            let height = note_body_box_height(ctx, note, zoom);
            Some(
                Rect::from_min_size(
                    pos2(body_left, body_top),
                    vec2(NOTE_TEXT_WIDTH * zoom, height),
                )
                .expand(pad),
            )
        }
        InlineTarget::PathName(path_id) | InlineTarget::PathDuration(path_id) => {
            let path = project.paths.iter().find(|path| &path.id == path_id)?;
            let labels = layout_canvas_labels(ctx, project);
            let label = labels.iter().find(|label| &label.path_id == path_id)?;
            let center = view.pos(label.center);
            let label_rect =
                Rect::from_center_size(center, vec2(label.size[0] * zoom, label.size[1] * zoom));
            let (name_width, duration_width) = measured_label_part_widths(ctx, path);
            let line_height = TextRole::PathName.style().line_height_px(zoom);
            let is_duration = matches!(target, InlineTarget::PathDuration(_));
            let (x, width) = if is_duration {
                (
                    label_rect.left() + (LABEL_DURATION_LEFT + name_width) * zoom,
                    ((duration_width - LABEL_PADDING) * zoom).max(16.0),
                )
            } else {
                (
                    label_rect.left() + LABEL_NAME_LEFT * zoom,
                    ((name_width - LABEL_PADDING) * zoom).max(16.0),
                )
            };
            let rect = Rect::from_min_size(
                pos2(x, center.y - line_height * 0.5),
                vec2(width, line_height),
            );
            Some(rect.expand(pad))
        }
    }
}

/// Текстовое поле под мировой точкой `world` для двойного клика.
///
/// Плашка локации → `LocationTitle`; заголовок/тело заметки → `NoteTitle`/`NoteText`;
/// поле названия/времени подписи пути → `PathName`/`PathDuration`. Для линии пути,
/// якорей, ручек и пустого полотна возвращает `None`. `labels` — подписи путей
/// (измеренные или оценённые `geometry::layout_path_labels`).
#[must_use]
pub fn inline_target_at_world(
    project: &Project,
    world: [f32; 2],
    labels: &[PathLabel],
) -> Option<InlineTarget> {
    let hit = hit_test_with_labels(project, world, None, None, labels);
    match hit {
        Some(HitTarget::Location { location_id }) => {
            let location = project
                .locations
                .iter()
                .find(|location| location.id == location_id)?;
            if location_title_world_rect(location)
                .inflate(3.0)
                .contains(world)
            {
                Some(InlineTarget::LocationTitle(location_id))
            } else {
                None
            }
        }
        Some(HitTarget::Note { note_id }) => {
            let note = project.notes.iter().find(|note| note.id == note_id)?;
            if note_title_world_rect(note).inflate(3.0).contains(world) {
                return Some(InlineTarget::NoteTitle(note_id));
            }
            if note_body_world_rect(note).inflate(3.0).contains(world) {
                return Some(InlineTarget::NoteText(note_id));
            }
            None
        }
        Some(HitTarget::PathLabel { path_id }) => {
            let path = project.paths.iter().find(|path| path.id == path_id)?;
            let label = labels.iter().find(|label| label.path_id == path_id)?;
            let (name_width, duration_width) = estimated_label_part_widths(path);
            let rect = label.rect;
            let middle_y = rect.center()[1];
            let name_rect = WorldRect::new(
                rect.x + LABEL_NAME_LEFT,
                middle_y - 12.0,
                (name_width - LABEL_PADDING).max(8.0),
                24.0,
            );
            let duration_rect = WorldRect::new(
                rect.x + LABEL_DURATION_LEFT + name_width,
                middle_y - 12.0,
                (duration_width - LABEL_PADDING).max(8.0),
                24.0,
            );
            if duration_rect.contains(world) {
                Some(InlineTarget::PathDuration(path_id))
            } else if name_rect.contains(world) || rect.contains(world) {
                Some(InlineTarget::PathName(path_id))
            } else {
                None
            }
        }
        _ => None,
    }
}

// ----------------------------------------------------------------------
// Стили и отрисовка
// ----------------------------------------------------------------------

struct InlineStyle {
    font_id: FontId,
    text_color: Color32,
    backdrop: Color32,
    border: Color32,
    radius: u8,
}

fn note_colors_for(tab: &AtlasTab, note_id: &crate::model::NoteId) -> palette::NoteColors {
    tab.project
        .notes
        .iter()
        .find(|note| &note.id == note_id)
        .map_or(ATLAS_MASTER.note_parchment, |note| {
            palette::note_colors(note.tone)
        })
}

fn inline_style(tab: &AtlasTab, target: &InlineTarget, zoom: f32) -> InlineStyle {
    let p = &ATLAS_MASTER;
    match target {
        InlineTarget::LocationTitle(_) => InlineStyle {
            font_id: TextRole::LocationTitle.font_id(zoom),
            text_color: p.plaque_title,
            backdrop: p.plaque_top,
            border: p.accent_border_strong,
            radius: 6,
        },
        InlineTarget::PathName(path_id) => {
            let text_color = tab
                .project
                .paths
                .iter()
                .find(|path| &path.id == path_id)
                .map_or(p.label_text, |path| palette::path_colors(path.kind).bright);
            InlineStyle {
                font_id: TextRole::PathName.font_id(zoom),
                text_color,
                backdrop: p.label_bg_selected,
                border: p.accent,
                radius: 6,
            }
        }
        InlineTarget::PathDuration(path_id) => {
            let text_color = tab
                .project
                .paths
                .iter()
                .find(|path| &path.id == path_id)
                .map_or(p.label_text, |path| palette::path_colors(path.kind).bright);
            InlineStyle {
                font_id: TextRole::PathDuration.font_id(zoom),
                text_color,
                backdrop: p.label_bg_selected,
                border: p.accent,
                radius: 6,
            }
        }
        InlineTarget::NoteTitle(note_id) => {
            let colors = note_colors_for(tab, note_id);
            InlineStyle {
                font_id: TextRole::NoteTitle.font_id(zoom),
                text_color: colors.ink,
                backdrop: colors.bg_top,
                border: colors.focus,
                radius: 6,
            }
        }
        InlineTarget::NoteText(note_id) => {
            let colors = note_colors_for(tab, note_id);
            InlineStyle {
                font_id: TextRole::NoteBody.font_id(zoom),
                text_color: colors.ink,
                backdrop: colors.bg_top,
                border: colors.focus,
                radius: 6,
            }
        }
    }
}

/// Забирает из событий кадра клавиши inline-редактора (`Enter`/`Esc`).
///
/// `Enter`/`Esc` изымаются до `TextEdit`, чтобы он не вставил перевод строки и не
/// снял фокус сам; `Shift+Enter` в `NoteText` остаётся `TextEdit` (вставка `\n`).
fn take_inline_key(ctx: &Context, target: &InlineTarget) -> InlineKeyAction {
    let mut result = InlineKeyAction::None;
    ctx.input_mut(|input| {
        let mut kept = Vec::with_capacity(input.events.len());
        for event in std::mem::take(&mut input.events) {
            if let Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = &event
            {
                let ctrl = modifiers.command || modifiers.ctrl;
                let action = inline_key_action(target, *key, modifiers.shift, ctrl);
                match action {
                    InlineKeyAction::None => {}
                    InlineKeyAction::InsertNewline => {
                        // Передаём Shift+Enter в TextEdit: он вставит перевод строки.
                        kept.push(event);
                        continue;
                    }
                    InlineKeyAction::Commit | InlineKeyAction::Cancel => {
                        if result == InlineKeyAction::None {
                            result = action;
                        }
                        continue;
                    }
                }
            }
            kept.push(event);
        }
        input.events = kept;
    });
    result
}

/// Показывает и обслуживает inline-редактор активного поля `tab.inline_edit`.
///
/// Вызывается после `render_canvas` и до `show_context_menu`/`show_tool_rail`.
/// Возвращает [`InlineEditOutcome`] с флагами `shown`/`changed`/`committed`/
/// `cancelled`/`repaint`; при `commit`/`cancel`/`blur` состояние `tab.inline_edit`
/// очищается соответствующим действием `app::actions`.
pub fn show_inline_editor(ctx: &Context, viewport: Rect, tab: &mut AtlasTab) -> InlineEditOutcome {
    let mut outcome = InlineEditOutcome::default();
    let Some(edit) = tab.inline_edit.clone() else {
        return outcome;
    };
    let target = edit.target.clone();
    let editor_id = inline_editor_id(&target);
    let marker_id = focus_marker_id(&target);
    match take_inline_key(ctx, &target) {
        InlineKeyAction::Cancel => {
            let _ = cancel_inline_edit(tab);
            ctx.data_mut(|data| {
                data.remove_temp::<bool>(marker_id);
            });
            outcome.cancelled = true;
            outcome.repaint = true;
            return outcome;
        }
        InlineKeyAction::Commit => {
            let _ = commit_inline_edit(tab);
            ctx.data_mut(|data| {
                data.remove_temp::<bool>(marker_id);
            });
            outcome.committed = true;
            outcome.repaint = true;
            return outcome;
        }
        InlineKeyAction::None | InlineKeyAction::InsertNewline => {}
    }
    let Some(edit) = tab.inline_edit.clone() else {
        return outcome;
    };
    let Some(rect) = inline_text_rect(ctx, &tab.project, tab.camera, viewport, &target) else {
        // Объект исчез (например, после Undo) — отменяем редактирование.
        let _ = cancel_inline_edit(tab);
        ctx.data_mut(|data| {
            data.remove_temp::<bool>(marker_id);
        });
        outcome.cancelled = true;
        outcome.repaint = true;
        return outcome;
    };
    let zoom = tab.camera.zoom;
    let style = inline_style(tab, &target, zoom);
    let pad = (INLINE_PADDING * zoom).round().clamp(1.0, 12.0) as i8;
    let content_width = (rect.width() - 2.0 * f32::from(pad)).max(24.0);
    let multiline = matches!(target, InlineTarget::NoteText(_));
    let char_limit = if multiline {
        MAX_TEXT_CHARS
    } else {
        MAX_TITLE_CHARS
    };
    let initialized = ctx.data(|data| data.get_temp::<bool>(marker_id).unwrap_or(false));
    let mut text = edit.text.clone();
    let mut edited_text: Option<String> = None;
    let mut lost_focus = false;
    let mut first_frame = false;
    let area = egui::Area::new(Id::unique(("gridmap_inline_editor_area", &target)))
        .order(Order::Foreground)
        .fixed_pos(rect.min)
        .movable(false)
        .interactable(true)
        .constrain(false);
    area.show(ctx, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        Frame::new()
            .fill(style.backdrop)
            .stroke(Stroke::new(1.0, style.border))
            .corner_radius(CornerRadius::same(style.radius))
            .inner_margin(Margin::same(pad))
            .shadow(Shadow {
                offset: [0, 6],
                blur: 16,
                spread: 0,
                color: Color32::from_black_alpha(90),
            })
            .show(ui, |ui| {
                ui.set_min_width(content_width);
                ui.set_max_width(content_width);
                let response = if multiline {
                    let editor = TextEdit::multiline(&mut text)
                        .id(editor_id)
                        .font(style.font_id.clone())
                        .text_color(style.text_color)
                        .frame(Frame::NONE)
                        .margin(Margin::same(0))
                        .desired_width(content_width)
                        .desired_rows(1)
                        .char_limit(char_limit)
                        .return_key(egui::KeyboardShortcut::new(
                            egui::Modifiers::SHIFT,
                            Key::Enter,
                        ));
                    ui.add(editor)
                } else {
                    let editor = TextEdit::singleline(&mut text)
                        .id(editor_id)
                        .font(style.font_id.clone())
                        .text_color(style.text_color)
                        .frame(Frame::NONE)
                        .margin(Margin::same(0))
                        .desired_width(content_width)
                        .char_limit(char_limit);
                    ui.add(editor)
                };
                if !initialized {
                    response.request_focus();
                    let mut state =
                        egui::text_edit::TextEditState::load(ctx, editor_id).unwrap_or_default();
                    state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::select_all_str(&text)));
                    state.store(ctx, editor_id);
                    first_frame = true;
                } else if response.lost_focus() {
                    lost_focus = true;
                }
                if response.changed() {
                    edited_text = Some(text.clone());
                }
            });
    });
    outcome.shown = true;
    if first_frame {
        ctx.data_mut(|data| {
            data.insert_temp(marker_id, true);
        });
        outcome.repaint = true;
    }
    if let Some(new_text) = edited_text
        && update_inline_edit(tab, new_text)
    {
        outcome.changed = true;
        outcome.repaint = true;
    }
    if lost_focus {
        let _ = commit_inline_edit(tab);
        ctx.data_mut(|data| {
            data.remove_temp::<bool>(marker_id);
        });
        outcome.committed = true;
        outcome.shown = false;
        outcome.repaint = true;
    }
    outcome
}
