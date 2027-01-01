//! Inline-редактирование текста поверх полотна в экранных координатах.
//!
//! Поверх полотна открывается `egui::Area` с `TextEdit` в экранном прямоугольнике
//! текста; кегль равен `base * zoom` (стили [`TextRole`]), поэтому курсор, выделение
//! и ввод кириллицы нативные и чёткие при любом масштабе. Непрозрачная подложка
//! редактора (`input_bg`) с рамкой `accent` скрывает исходный текст, нарисованный
//! `render_canvas`, на время редактирования.
//!
//! Раскладка (начало текста, ширины полей, отступы) принадлежит
//! [`super::layout`] и используется также [`super::render`], поэтому курсор
//! редактора совпадает с нарисованным текстом: [`inline_text_origin`] возвращает
//! точку начала глифа, [`inline_editor_inset`] — отступ внешней рамки редактора
//! (stroke + padding) до этой точки, а [`inline_text_rect`] — внешний
//! прямоугольник рамки (`origin - inset`, размер текста + `2 * inset`).
//!
//! Правила клавиш: `Enter` (без Shift) — commit, `Esc` — cancel, потеря фокуса
//! (blur) — commit. В многострочном поле текста заметки (`InlineTarget::NoteText`)
//! `Shift+Enter` вставляет новую строку (нативно в `TextEdit`), `Enter` коммитит.
//! Повторы клавиш (`repeat`) не коммитят и не отменяют редактирование. Одна
//! транзакция истории на фокус → коммит обеспечивается действиями
//! `begin_inline_edit`/`update_inline_edit`/`commit_inline_edit`/`cancel_inline_edit`.
//!
//! Чистые функции (`inline_key_action`, `apply_inline_key`, `inline_target_at_world`)
//! пригодны для QA без окна; `inline_text_origin`, `inline_text_rect` и
//! `show_inline_editor` требуют установленных шрифтов темы
//! (`theme::install_fonts`), как и `render_canvas`.

use std::collections::HashMap;

use egui::{
    Color32, Context, CornerRadius, Event, FontId, Frame, Id, Key, Margin, Order, Pos2, Rect,
    Stroke, TextEdit, pos2, vec2,
};

use crate::app::actions::{cancel_inline_edit, commit_inline_edit, update_inline_edit};
use crate::app::state::InlineTarget;
use crate::app::tab::AtlasTab;
use crate::geometry::base::{Rect as WorldRect, location_image_rect, note_width};
use crate::geometry::camera::Camera;
use crate::geometry::hit_test::{HitTarget, hit_test_with_labels_note_heights_and_hidden};
use crate::geometry::labels::{
    LABEL_DURATION_PLACEHOLDER, LABEL_NAME_PLACEHOLDER, LABEL_PADDING, PathLabel,
};
use crate::model::{
    MAX_TEXT_CHARS, MAX_TITLE_CHARS, NoteId, PathId, Project, effective_location_hidden,
    effective_location_locked, effective_note_hidden, effective_note_locked, effective_path_hidden,
    effective_path_locked,
};
use crate::theme::palette::{self, ATLAS_MASTER, CONTROL_RADIUS};

use super::layout;
use super::render::layout_canvas_labels;
use super::text::{self, TextRole, TextWrap};

// ----------------------------------------------------------------------
// Оформление рамки редактора
// ----------------------------------------------------------------------

/// Внутренний отступ подложки inline-редактора вокруг текста в базовых точках (× zoom).
pub const INLINE_PADDING: f32 = 3.0;
/// Ширина рамки inline-редактора в базовых точках (× zoom, как обводки полотна).
pub const INLINE_BORDER: f32 = 1.0;

/// Отступ от внешнего края рамки редактора до начала текста (глифа).
///
/// Равен `INLINE_BORDER * zoom + round(INLINE_PADDING * zoom)` — ровно столько
/// `egui::Frame` отступает от `Area::fixed_pos` до содержимого, поэтому
/// `inline_text_rect(...).min + vec2(inset, inset) == inline_text_origin(...)`.
#[must_use]
pub fn inline_editor_inset(zoom: f32) -> f32 {
    INLINE_BORDER * zoom + (INLINE_PADDING * zoom).round().clamp(1.0, 12.0)
}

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
    let editable = inline_target_editable(&tab.project, &edit.target);
    let current = edit.text.clone();
    match action {
        InlineKeyAction::Commit => {
            if editable {
                let _ = commit_inline_edit(tab);
                outcome.committed = true;
            } else {
                let _ = cancel_inline_edit(tab);
                outcome.cancelled = true;
            }
            outcome.repaint = true;
        }
        InlineKeyAction::Cancel => {
            let _ = cancel_inline_edit(tab);
            outcome.cancelled = true;
            outcome.repaint = true;
        }
        InlineKeyAction::InsertNewline => {
            if editable {
                outcome.shown = true;
                if update_inline_edit(tab, format!("{current}\n")) {
                    outcome.changed = true;
                    outcome.repaint = true;
                }
            } else {
                let _ = cancel_inline_edit(tab);
                outcome.cancelled = true;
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
// Экранная геометрия текста (по общей раскладке `canvas::layout`)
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

fn note_card_screen_rect(ctx: &Context, view: ScreenView, note: &crate::model::Note) -> Rect {
    let zoom = view.camera.zoom;
    Rect::from_min_size(
        view.pos([note.x, note.y]),
        vec2(
            note_width(note) * zoom,
            layout::note_total_height(ctx, note, zoom),
        ),
    )
}

fn path_name_text(path: &crate::model::Path) -> &str {
    if path.name.is_empty() {
        LABEL_NAME_PLACEHOLDER
    } else {
        path.name.as_str()
    }
}

fn path_duration_text(path: &crate::model::Path) -> &str {
    if path.duration.is_empty() {
        LABEL_DURATION_PLACEHOLDER
    } else {
        path.duration.as_str()
    }
}

/// Экранная точка начала текста (галеры) для `target` — ровно там, где его рисует
/// `render_canvas` (совпадает с `title_pos`/`body_pos`/`name_pos`/`duration_pos`).
///
/// `None`, если объект не найден (или для подписи пути нет валидной раскладки).
#[must_use]
pub fn inline_text_origin(
    ctx: &Context,
    project: &Project,
    camera: Camera,
    viewport: Rect,
    target: &InlineTarget,
) -> Option<Pos2> {
    let view = ScreenView { camera, viewport };
    let zoom = camera.zoom;
    match target {
        InlineTarget::LocationTitle(location_id) => {
            let location = project
                .locations
                .iter()
                .find(|location| &location.id == location_id)?;
            let image = view.rect(location_image_rect(location));
            Some(layout::location_title_screen_pos(image, zoom))
        }
        InlineTarget::NoteTitle(note_id) => {
            let note = project.notes.iter().find(|note| &note.id == note_id)?;
            let card = note_card_screen_rect(ctx, view, note);
            Some(layout::note_title_screen_pos(card, zoom))
        }
        InlineTarget::NoteText(note_id) => {
            let note = project.notes.iter().find(|note| &note.id == note_id)?;
            let card = note_card_screen_rect(ctx, view, note);
            Some(layout::note_body_screen_pos(card, zoom))
        }
        InlineTarget::PathName(path_id) | InlineTarget::PathDuration(path_id) => {
            let path = project.paths.iter().find(|path| &path.id == path_id)?;
            let labels = layout_canvas_labels(ctx, project);
            let label = labels.iter().find(|label| &label.path_id == path_id)?;
            let center = view.pos(label.center);
            let (name_width, duration_width) = layout::label_part_widths(ctx, path);
            let is_duration = matches!(target, InlineTarget::PathDuration(_));
            let (text_value, style, width) = if is_duration {
                (
                    path_duration_text(path),
                    TextRole::PathDuration.style(),
                    duration_width,
                )
            } else {
                (path_name_text(path), TextRole::PathName.style(), name_width)
            };
            let galley = text::layout_text(
                ctx,
                text_value,
                style,
                zoom,
                Color32::WHITE,
                TextWrap {
                    max_width: (width - LABEL_PADDING).max(8.0),
                    max_lines: Some(1),
                    break_anywhere: true,
                },
            );
            let height = galley.size().y;
            if is_duration {
                Some(layout::path_label_duration_pos(
                    center, zoom, label.size, name_width, height,
                ))
            } else {
                Some(layout::path_label_name_pos(
                    center, zoom, label.size, height,
                ))
            }
        }
    }
}

/// Экранный прямоугольник поля inline-редактора (внешняя рамка со stroke и padding).
///
/// `min + vec2(inline_editor_inset(zoom), inline_editor_inset(zoom))` совпадает с
/// [`inline_text_origin`]; размер равен размеру текстового поля плюс двойной отступ.
/// Для `NoteText` высота покрывает поле текста заметки (минимум 44 базовых px за
/// вычетом вертикальных отступов). `None`, если объект не найден.
#[must_use]
pub fn inline_text_rect(
    ctx: &Context,
    project: &Project,
    camera: Camera,
    viewport: Rect,
    target: &InlineTarget,
) -> Option<Rect> {
    let zoom = camera.zoom;
    let origin = inline_text_origin(ctx, project, camera, viewport, target)?;
    let inset = inline_editor_inset(zoom);
    let (width, height) = match target {
        InlineTarget::LocationTitle(location_id) => {
            let location = project
                .locations
                .iter()
                .find(|location| &location.id == location_id)?;
            let wrap_width = (location.width - layout::PLAQUE_TEXT_SIDE_INSET).max(24.0);
            (
                wrap_width * zoom,
                TextRole::LocationTitle.style().line_height_px(zoom),
            )
        }
        InlineTarget::NoteTitle(note_id) => {
            let note = project.notes.iter().find(|note| &note.id == note_id)?;
            (
                layout::note_text_width(note) * zoom,
                layout::note_title_box_height() * zoom,
            )
        }
        InlineTarget::NoteText(note_id) => {
            let note = project.notes.iter().find(|note| &note.id == note_id)?;
            let body_box = layout::note_body_box_height(ctx, note, zoom);
            let height = (body_box - 2.0 * layout::NOTE_BODY_PAD_Y * zoom).max(1.0);
            (layout::note_text_width(note) * zoom, height)
        }
        InlineTarget::PathName(path_id) | InlineTarget::PathDuration(path_id) => {
            let path = project.paths.iter().find(|path| &path.id == path_id)?;
            let (name_width, duration_width) = layout::label_part_widths(ctx, path);
            let is_duration = matches!(target, InlineTarget::PathDuration(_));
            let (part_width, style) = if is_duration {
                (duration_width, TextRole::PathDuration.style())
            } else {
                (name_width, TextRole::PathName.style())
            };
            let field_width = (part_width - LABEL_PADDING).max(8.0);
            (field_width * zoom, style.line_height_px(zoom))
        }
    };
    Some(Rect::from_min_size(
        pos2(origin.x - inset, origin.y - inset),
        vec2(width + 2.0 * inset, height + 2.0 * inset),
    ))
}

/// Компактная ширина содержимого inline-редактора заголовка.
///
/// Для `LocationTitle`/`NoteTitle` поле подстраивается под текущий текст с
/// небольшим запасом и не растягивается на всю табличку/карточку; при длинном
/// тексте ширина ограничивается `max_content`. Для остальных целей `None`.
pub(crate) fn compact_title_content_width(
    ctx: &Context,
    target: &InlineTarget,
    text: &str,
    max_content: f32,
    zoom: f32,
) -> Option<f32> {
    let (placeholder, style, min_base) = match target {
        InlineTarget::LocationTitle(_) => (
            layout::LOCATION_TITLE_PLACEHOLDER,
            TextRole::LocationTitle.style(),
            96.0_f32,
        ),
        InlineTarget::NoteTitle(_) => (
            layout::NOTE_TITLE_PLACEHOLDER,
            TextRole::NoteTitle.style(),
            110.0_f32,
        ),
        _ => return None,
    };
    let displayed = if text.trim().is_empty() {
        placeholder
    } else {
        text
    };
    let measured = text::measure_text(ctx, displayed, style, zoom, TextWrap::none()).x;
    Some(
        (measured + 10.0 * zoom)
            .max(min_base * zoom)
            .min(max_content.max(24.0)),
    )
}

// ----------------------------------------------------------------------
// Определение поля под мировой точкой (двойной клик)
// ----------------------------------------------------------------------

fn path_inline_target(
    path_id: &PathId,
    world: [f32; 2],
    label: &PathLabel,
    part_widths: (f32, f32),
) -> Option<InlineTarget> {
    let (name_width, _duration_width) = part_widths;
    let rect = label.rect;
    // Левая граница поля времени — та же измеренная ширина названия, что в
    // render.rs и inline_text_rect; всё правее неё в пределах плашки (включая
    // правый отступ) относится к времени, левее — к названию.
    let duration_left = rect.x + layout::PATH_LABEL_DURATION_LEFT + name_width;
    if rect.contains(world) && world[0] >= duration_left {
        Some(InlineTarget::PathDuration(path_id.clone()))
    } else if rect.contains(world) {
        Some(InlineTarget::PathName(path_id.clone()))
    } else {
        None
    }
}

fn inline_target_internal(
    project: &Project,
    world: [f32; 2],
    labels: &[PathLabel],
    part_widths: Option<&layout::LabelPartWidths>,
    note_heights: Option<&HashMap<NoteId, f32>>,
    show_hidden: bool,
) -> Option<InlineTarget> {
    let hit = hit_test_with_labels_note_heights_and_hidden(
        project,
        world,
        None,
        None,
        labels,
        note_heights,
        show_hidden,
    );
    match hit {
        Some(HitTarget::Location { location_id }) => {
            let location = project
                .locations
                .iter()
                .find(|location| location.id == location_id)?;
            if effective_location_locked(project, location)
                || effective_location_hidden(project, location)
            {
                return None;
            }
            if layout::location_title_world_rect(location)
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
            if effective_note_locked(project, note) || effective_note_hidden(project, note) {
                return None;
            }
            if layout::note_title_world_rect(note)
                .inflate(3.0)
                .contains(world)
            {
                return Some(InlineTarget::NoteTitle(note_id));
            }
            let measured_height = note_heights.and_then(|heights| heights.get(&note_id).copied());
            if layout::note_body_world_rect_with_height(note, measured_height)
                .inflate(3.0)
                .contains(world)
            {
                return Some(InlineTarget::NoteText(note_id));
            }
            None
        }
        Some(HitTarget::PathLabel { path_id }) => {
            let path = project.paths.iter().find(|path| path.id == path_id)?;
            if effective_path_locked(project, path) || effective_path_hidden(project, path) {
                return None;
            }
            let label = labels.iter().find(|label| label.path_id == path_id)?;
            let widths = part_widths
                .and_then(|widths| widths.get(&path_id).copied())
                .unwrap_or_else(|| layout::estimated_label_part_widths(path));
            path_inline_target(&path_id, world, label, widths)
        }
        _ => None,
    }
}

/// Можно ли редактировать поле цели: объект существует и не скрыт/не заблокирован
/// (замок и скрытость наследуются от группы).
fn inline_target_editable(project: &Project, target: &InlineTarget) -> bool {
    match target {
        InlineTarget::LocationTitle(id) => project
            .locations
            .iter()
            .find(|location| &location.id == id)
            .is_some_and(|location| {
                !effective_location_locked(project, location)
                    && !effective_location_hidden(project, location)
            }),
        InlineTarget::NoteTitle(id) | InlineTarget::NoteText(id) => project
            .notes
            .iter()
            .find(|note| &note.id == id)
            .is_some_and(|note| {
                !effective_note_locked(project, note) && !effective_note_hidden(project, note)
            }),
        InlineTarget::PathName(id) | InlineTarget::PathDuration(id) => project
            .paths
            .iter()
            .find(|path| &path.id == id)
            .is_some_and(|path| {
                !effective_path_locked(project, path) && !effective_path_hidden(project, path)
            }),
    }
}

/// Текстовое поле под мировой точкой `world` для двойного клика (чистая оценка).
///
/// Плашка локации → `LocationTitle`; заголовок/тело заметки → `NoteTitle`/`NoteText`;
/// поле названия/времени подписи пути → `PathName`/`PathDuration`. Для линии пути,
/// якорей, ручек и пустого полотна возвращает `None`. `labels` — подписи путей из
/// `geometry::layout_path_labels` (оценочные ширины); для измеренных подписей
/// используйте [`inline_target_at_world_measured`] или
/// [`inline_target_at_world_with_widths`].
#[must_use]
pub fn inline_target_at_world(
    project: &Project,
    world: [f32; 2],
    labels: &[PathLabel],
) -> Option<InlineTarget> {
    inline_target_internal(project, world, labels, None, None, false)
}

/// То же, что [`inline_target_at_world`], но с измеренными ширинами полей подписи
/// (`PathId -> (name_width, duration_width)` из [`layout::label_part_widths`]).
///
/// Используется egui-путём ввода: `layout_canvas_labels(ctx, project)` даёт
/// измеренные прямоугольники подписей, а этот вариант — измеренное разделение на
/// название и время, совпадающее с `render.rs` и [`inline_text_rect`].
#[must_use]
pub fn inline_target_at_world_with_widths(
    project: &Project,
    world: [f32; 2],
    labels: &[PathLabel],
    part_widths: &layout::LabelPartWidths,
) -> Option<InlineTarget> {
    inline_target_internal(project, world, labels, Some(part_widths), None, false)
}

/// То же, что [`inline_target_at_world_with_widths`], но с измеренными высотами
/// заметок (`NoteId -> эффективная высота в мировых px`), чтобы двойной клик по
/// нижней части нарисованной карточки попадал в `NoteText`.
#[must_use]
pub fn inline_target_at_world_with_widths_and_note_heights(
    project: &Project,
    world: [f32; 2],
    labels: &[PathLabel],
    part_widths: &layout::LabelPartWidths,
    note_heights: Option<&HashMap<NoteId, f32>>,
) -> Option<InlineTarget> {
    inline_target_internal(
        project,
        world,
        labels,
        Some(part_widths),
        note_heights,
        false,
    )
}

/// То же, что [`inline_target_at_world_with_widths_and_note_heights`], с учётом
/// режима показа скрытых объектов `show_hidden`.
#[must_use]
pub fn inline_target_at_world_with_widths_and_note_heights_and_hidden(
    project: &Project,
    world: [f32; 2],
    labels: &[PathLabel],
    part_widths: &layout::LabelPartWidths,
    note_heights: Option<&HashMap<NoteId, f32>>,
    show_hidden: bool,
) -> Option<InlineTarget> {
    inline_target_internal(
        project,
        world,
        labels,
        Some(part_widths),
        note_heights,
        show_hidden,
    )
}

/// То же, что [`inline_target_at_world`], с измеренными высотами заметок и
/// оценочными ширинами полей подписи пути.
#[must_use]
pub fn inline_target_at_world_with_note_heights(
    project: &Project,
    world: [f32; 2],
    labels: &[PathLabel],
    note_heights: Option<&HashMap<NoteId, f32>>,
) -> Option<InlineTarget> {
    inline_target_internal(project, world, labels, None, note_heights, false)
}

/// То же, что [`inline_target_at_world_with_note_heights`], с учётом режима
/// показа скрытых объектов `show_hidden`.
#[must_use]
pub fn inline_target_at_world_with_note_heights_and_hidden(
    project: &Project,
    world: [f32; 2],
    labels: &[PathLabel],
    note_heights: Option<&HashMap<NoteId, f32>>,
    show_hidden: bool,
) -> Option<InlineTarget> {
    inline_target_internal(project, world, labels, None, note_heights, show_hidden)
}

/// То же, что [`inline_target_at_world`], с измерением ширин полей подписи через
/// `Context` (шрифты темы) — для тестов и интеграций с headless-`Context`.
#[must_use]
pub fn inline_target_at_world_measured(
    ctx: &Context,
    project: &Project,
    world: [f32; 2],
    labels: &[PathLabel],
) -> Option<InlineTarget> {
    let widths: layout::LabelPartWidths = project
        .paths
        .iter()
        .map(|path| (path.id.clone(), layout::label_part_widths(ctx, path)))
        .collect();
    let note_heights: HashMap<NoteId, f32> = project
        .notes
        .iter()
        .map(|note| {
            (
                note.id.clone(),
                layout::note_effective_height_world(ctx, note),
            )
        })
        .collect();
    inline_target_internal(
        project,
        world,
        labels,
        Some(&widths),
        Some(&note_heights),
        false,
    )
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
            backdrop: p.input_bg,
            border: p.accent,
            radius: CONTROL_RADIUS as u8,
        },
        InlineTarget::PathName(_) => InlineStyle {
            font_id: TextRole::PathName.font_id(zoom),
            text_color: p.label_text,
            backdrop: p.input_bg,
            border: p.accent,
            radius: CONTROL_RADIUS as u8,
        },
        InlineTarget::PathDuration(_) => InlineStyle {
            font_id: TextRole::PathDuration.font_id(zoom),
            text_color: p.label_text,
            backdrop: p.input_bg,
            border: p.accent,
            radius: CONTROL_RADIUS as u8,
        },
        InlineTarget::NoteTitle(note_id) => {
            let colors = note_colors_for(tab, note_id);
            InlineStyle {
                font_id: TextRole::NoteTitle.font_id(zoom),
                text_color: colors.ink,
                backdrop: p.input_bg,
                border: p.accent,
                radius: CONTROL_RADIUS as u8,
            }
        }
        InlineTarget::NoteText(note_id) => {
            let colors = note_colors_for(tab, note_id);
            InlineStyle {
                font_id: TextRole::NoteBody.font_id(zoom),
                text_color: colors.ink,
                backdrop: p.input_bg,
                border: p.accent,
                radius: CONTROL_RADIUS as u8,
            }
        }
    }
}

/// Забирает из событий кадра клавиши inline-редактора (`Enter`/`Esc`).
///
/// `Enter`/`Esc` изымаются до `TextEdit`, чтобы он не вставил перевод строки и не
/// снял фокус сам; `Shift+Enter` в `NoteText` остаётся `TextEdit` (вставка `\n`).
/// Повторы клавиш (`repeat = true`) игнорируются: удержание Enter не коммитит
/// редактор, открытый этим же Enter в меню.
fn take_inline_key(ctx: &Context, target: &InlineTarget) -> InlineKeyAction {
    let mut result = InlineKeyAction::None;
    ctx.input_mut(|input| {
        let mut kept = Vec::with_capacity(input.events.len());
        for event in std::mem::take(&mut input.events) {
            if let Event::Key {
                key,
                pressed: true,
                repeat: false,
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
    let fresh_key = Id::unique(("gridmap_inline_edit_fresh", &target));
    let opened_fresh = ctx.data(|data| data.get_temp::<bool>(fresh_key).unwrap_or(false));
    if opened_fresh {
        ctx.data_mut(|data| {
            data.remove_temp::<bool>(fresh_key);
        });
    }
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
        InlineKeyAction::Commit if !opened_fresh => {
            if inline_target_editable(&tab.project, &target) {
                let _ = commit_inline_edit(tab);
                outcome.committed = true;
            } else {
                let _ = cancel_inline_edit(tab);
                outcome.cancelled = true;
            }
            ctx.data_mut(|data| {
                data.remove_temp::<bool>(marker_id);
            });
            outcome.repaint = true;
            return outcome;
        }
        InlineKeyAction::Commit | InlineKeyAction::None | InlineKeyAction::InsertNewline => {}
    }
    let Some(edit) = tab.inline_edit.clone() else {
        return outcome;
    };
    if !inline_target_editable(&tab.project, &target) {
        let _ = cancel_inline_edit(tab);
        ctx.data_mut(|data| {
            data.remove_temp::<bool>(marker_id);
        });
        outcome.cancelled = true;
        outcome.repaint = true;
        return outcome;
    }
    let Some(mut rect) = inline_text_rect(ctx, &tab.project, tab.camera, viewport, &target) else {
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
    let inset = inline_editor_inset(zoom);
    let max_content = (rect.width() - 2.0 * inset).max(24.0);
    if let Some(content) = compact_title_content_width(ctx, &target, &edit.text, max_content, zoom)
    {
        rect.set_width(content + 2.0 * inset);
    }
    let style = inline_style(tab, &target, zoom);
    let pad = (INLINE_PADDING * zoom).round().clamp(1.0, 12.0) as i8;
    let inset = inline_editor_inset(zoom);
    let content_width = (rect.width() - 2.0 * inset).max(24.0);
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
            .stroke(Stroke::new(INLINE_BORDER * zoom, style.border))
            .corner_radius(CornerRadius::same(style.radius))
            .inner_margin(Margin::same(pad))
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
        && inline_target_editable(&tab.project, &target)
        && update_inline_edit(tab, new_text)
    {
        outcome.changed = true;
        outcome.repaint = true;
    }
    if lost_focus {
        let editable = inline_target_editable(&tab.project, &target);
        if editable {
            let _ = commit_inline_edit(tab);
            outcome.committed = true;
        } else {
            let _ = cancel_inline_edit(tab);
            outcome.cancelled = true;
        }
        ctx.data_mut(|data| {
            data.remove_temp::<bool>(marker_id);
        });
        outcome.shown = false;
        outcome.repaint = true;
    }
    outcome
}
