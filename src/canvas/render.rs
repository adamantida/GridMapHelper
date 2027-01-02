//! Отрисовка полотна «Атлас Мастера»: фон, блоки по `zIndex`, пути всех форм,
//! подписи, заметки, точки привязки, waypoint-маркеры, группы, маршрут и оверлеи.
//!
//! Вся геометрия и текст рисуются в экранных координатах: мировые точки
//! переводятся камерой, а кегль текста равен `base * zoom` (см.
//! [`crate::canvas::text`]). Изображения локаций — растровые текстуры из
//! [`TextureCache`], декодируемые по видимой области с запасом
//! [`VISIBILITY_MARGIN_WORLD`] мировых пикселей.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use egui::epaint::Vertex;
use egui::{
    Color32, Context, Galley, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, TextureHandle,
    Vec2, pos2, vec2,
};

use crate::app::actions;
use crate::app::state::{BlockRef, Selection, TabId};
use crate::assets::AssetStore;
use crate::canvas::text::{self, TextRole, TextWrap};
use crate::canvas::texture_cache::{TextureCache, VISIBILITY_MARGIN_WORLD};
use crate::geometry::base::{
    DEFAULT_BEND, Rect as WorldRect, anchor_world_pos, anchor_world_pos_by_id, cubic_curve,
    location_card_rect, location_frame_rect, location_image_rect, note_width, resize_handle_center,
};
use crate::geometry::camera::Camera;
use crate::geometry::labels::{
    LABEL_DURATION_PLACEHOLDER, LABEL_EXTRA_WIDTH, LABEL_HEIGHT, LABEL_NAME_PLACEHOLDER,
    LABEL_PADDING, PathLabel, choose_label_pos,
};
use crate::geometry::path::{
    PathGeometry, path_geometry_with_note_heights, resolved_waypoint_positions,
};
use crate::geometry::{note_leader_line, note_link_target_point};
use crate::model::{
    AnchorId, GroupId, LayerKind, Location, LocationId, Note, NoteAttachment, NoteId, Path, PathId,
    PathKind, PathRouting, PathShape, Project, effective_group_hidden, effective_location_hidden,
    effective_location_locked, effective_note_hidden, effective_note_locked, effective_path_hidden,
    effective_path_locked, group_descendant_ids, layer_sort_key,
};
use crate::theme::FontRole;
use crate::theme::palette::{
    self, ANCHOR_DOT_RADIUS, ANCHOR_RADIUS, ATLAS_MASTER, CONTROL_RADIUS, DOT_GRID_SPACING,
    FRAME_MEDIA_RADIUS, FRAME_RADIUS, GROUP_FRAME_PAD, GROUP_FRAME_RADIUS, NOTE_RADIUS,
    PLAQUE_RADIUS, WAYPOINT_RADIUS,
};

use super::layout::{
    self, LOCATION_TITLE_PLACEHOLDER, NOTE_BODY_PLACEHOLDER, NOTE_FOOTER_BORDER,
    NOTE_FOOTER_PAD_TOP, NOTE_PAD_X, NOTE_TITLE_PLACEHOLDER, label_part_widths, note_total_height,
};

// ----------------------------------------------------------------------
// Публичный API рендерера
// ----------------------------------------------------------------------

/// Идентификатор объекта полотна в порядке отрисовки.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CanvasObjectId {
    Location(LocationId),
    Note(NoteId),
    Path(PathId),
}

/// Возвращает порядок отрисовки объектов: по возрастанию `z_index`, при равенстве —
/// стабильно: локации, заметки, пути (в порядке массивов проекта). Ключ порядка —
/// [`layer_sort_key`].
#[must_use]
pub fn z_order(project: &Project) -> Vec<CanvasObjectId> {
    let mut items: Vec<((i32, u8, usize), CanvasObjectId)> =
        Vec::with_capacity(project.locations.len() + project.notes.len() + project.paths.len());
    for (index, location) in project.locations.iter().enumerate() {
        items.push((
            layer_sort_key(location.z_index, LayerKind::Location, index),
            CanvasObjectId::Location(location.id.clone()),
        ));
    }
    for (index, note) in project.notes.iter().enumerate() {
        items.push((
            layer_sort_key(note.z_index, LayerKind::Note, index),
            CanvasObjectId::Note(note.id.clone()),
        ));
    }
    for (index, path) in project.paths.iter().enumerate() {
        items.push((
            layer_sort_key(path.z_index, LayerKind::Path, index),
            CanvasObjectId::Path(path.id.clone()),
        ));
    }
    items.sort_by_key(|(key, _)| *key);
    items.into_iter().map(|(_, id)| id).collect()
}

/// Черновик пути (инструмент «Путь со стрелкой»): от якоря `from` к наведённому
/// якорю `to_anchor` или к курсору `cursor_world` в мировых координатах.
#[derive(Debug, Clone, PartialEq)]
pub struct DraftPath {
    pub from: AnchorId,
    pub to_anchor: Option<AnchorId>,
    pub cursor_world: Option<[f32; 2]>,
}

impl DraftPath {
    /// Черновик, нацеленный на якорь.
    #[must_use]
    pub fn to_anchor(from: AnchorId, to: AnchorId) -> Self {
        Self {
            from,
            to_anchor: Some(to),
            cursor_world: None,
        }
    }

    /// Черновик, следующий за курсором в мировых координатах.
    #[must_use]
    pub fn to_cursor(from: AnchorId, cursor_world: [f32; 2]) -> Self {
        Self {
            from,
            to_anchor: None,
            cursor_world: Some(cursor_world),
        }
    }
}

/// Описание выделения, наведения и черновиков для отрисовки.
///
/// Рендерер не владеет состоянием приложения: оболочка заполняет эту структуру
/// из `AtlasTab`/`Selection` перед вызовом [`render_canvas`].
#[derive(Debug, Clone, Default)]
pub struct CanvasOverlay {
    /// Выбранные локации (одиночный выбор или участники множественного).
    pub selected_locations: HashSet<LocationId>,
    /// Выбранные заметки.
    pub selected_notes: HashSet<NoteId>,
    /// Выбранный путь.
    pub selected_path: Option<PathId>,
    /// Выбранная точка привязки.
    pub selected_anchor: Option<AnchorId>,
    /// Выбранная группа: рамка и подпись вокруг её участников.
    pub selected_group: Option<GroupId>,
    /// Идёт множественное выделение блоков (рамка вокруг выделенных).
    pub multi_select: bool,
    /// Локация под курсором.
    pub hover_location: Option<LocationId>,
    /// Заметка под курсором.
    pub hover_note: Option<NoteId>,
    /// Путь под курсором.
    pub hover_path: Option<PathId>,
    /// Точка привязки под курсором (или цель черновика пути).
    pub hover_anchor: Option<AnchorId>,
    /// Ручка ресайза под курсором.
    pub hover_resize_handle: Option<LocationId>,
    /// Ручка ресайза заметки под курсором.
    pub hover_note_resize_handle: Option<NoteId>,
    /// Ручка размера выбранного якоря под курсором.
    pub hover_anchor_resize_handle: Option<AnchorId>,
    /// Waypoint-маркер под курсором: `(путь, индекс точки)`.
    pub hover_waypoint: Option<(PathId, usize)>,
    /// Черновик пути.
    pub draft: Option<DraftPath>,
    /// Прямоугольник мультивыделения в мировых координатах.
    pub marquee: Option<WorldRect>,
    /// Показывать ручки ресайза у выбранных локаций (инструмент выбора).
    pub show_resize_handles: bool,
    /// Показывать ручку ресайза у выбранной заметки (одиночное выделение).
    pub show_note_resize_handles: bool,
    /// Показывать ручку размера у выбранного якоря (инструмент выбора `V`).
    /// Выставляется `App`: `tab.tool == Tool::Select && matches!(tab.selection, Selection::Anchor(_))`.
    pub show_anchor_resize_handle: bool,
}

impl CanvasOverlay {
    /// Пустое наложение без выделения и наведения.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Заполняет выделение из `app::state::Selection` (без hover/черновика).
    ///
    /// Для выбранной точки подсвечивается и её локация (как в макете);
    /// `Selection::Group` включает рамку группы, `Selection::Multi` — рамку
    /// множественного выделения и подсветку входящих блоков.
    pub fn apply_selection(&mut self, selection: &Selection, project: &Project) {
        self.selected_locations.clear();
        self.selected_notes.clear();
        self.selected_path = None;
        self.selected_anchor = None;
        self.selected_group = None;
        self.multi_select = false;
        self.show_note_resize_handles = false;
        self.show_anchor_resize_handle = false;
        match selection {
            Selection::None => {}
            Selection::Location(id) => {
                self.selected_locations.insert(id.clone());
            }
            Selection::Anchor(id) => {
                self.selected_anchor = Some(id.clone());
                if let Some(location) = project
                    .locations
                    .iter()
                    .find(|location| location.anchors.iter().any(|anchor| &anchor.id == id))
                {
                    self.selected_locations.insert(location.id.clone());
                }
            }
            Selection::Path(id) => {
                self.selected_path = Some(id.clone());
            }
            Selection::Note(id) => {
                self.selected_notes.insert(id.clone());
                self.show_note_resize_handles = true;
            }
            Selection::Group(id) => {
                self.selected_group = Some(id.clone());
            }
            Selection::Multi(blocks) => {
                self.multi_select = true;
                for block in blocks {
                    match block {
                        BlockRef::Location(id) => {
                            self.selected_locations.insert(id.clone());
                        }
                        BlockRef::Note(id) => {
                            self.selected_notes.insert(id.clone());
                        }
                    }
                }
            }
        }
    }
}

/// Входные данные кадра полотна.
pub struct CanvasRenderState<'a> {
    /// Проект (локации, заметки, пути, группы).
    pub project: &'a Project,
    /// Хранилище ассетов вкладки (data URL для декодирования и заглушек).
    pub assets: &'a AssetStore,
    /// Камера (мировые ↔ экранные координаты относительно области полотна).
    pub camera: Camera,
    /// Вкладка, к которой относятся текстуры.
    pub tab_id: TabId,
    /// Выделение, наведение, черновик и рамка выделения.
    pub overlay: &'a CanvasOverlay,
    /// Подсвеченные пути маршрута; остальные пути приглушаются.
    pub route_highlight: Option<&'a HashSet<PathId>>,
    /// Показывать скрытые объекты полупрозрачно (режим «Показать скрытые»).
    pub show_hidden: bool,
    /// Показывать подписи имён точек привязки (по умолчанию `true`).
    pub show_anchor_names: bool,
}

impl<'a> CanvasRenderState<'a> {
    /// Создаёт состояние кадра без подсветки маршрута.
    #[must_use]
    pub fn new(
        project: &'a Project,
        assets: &'a AssetStore,
        camera: Camera,
        tab_id: TabId,
        overlay: &'a CanvasOverlay,
    ) -> Self {
        Self {
            project,
            assets,
            camera,
            tab_id,
            overlay,
            route_highlight: None,
            show_hidden: false,
            show_anchor_names: true,
        }
    }

    /// Задаёт подсвеченные пути маршрута.
    #[must_use]
    pub fn with_route_highlight(mut self, route_highlight: &'a HashSet<PathId>) -> Self {
        self.route_highlight = Some(route_highlight);
        self
    }

    /// Включает/выключает показ скрытых объектов.
    #[must_use]
    pub fn with_show_hidden(mut self, show_hidden: bool) -> Self {
        self.show_hidden = show_hidden;
        self
    }

    /// Включает/выключает показ подписей имён точек привязки.
    #[must_use]
    pub fn with_show_anchor_names(mut self, show_anchor_names: bool) -> Self {
        self.show_anchor_names = show_anchor_names;
        self
    }
}

/// Краткая сводка отрисованного кадра (для диагностики и headless-тестов).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CanvasFrameInfo {
    /// Объекты в порядке фактической отрисовки.
    pub paint_order: Vec<CanvasObjectId>,
    pub locations_drawn: usize,
    pub notes_drawn: usize,
    pub paths_drawn: usize,
    pub labels_drawn: usize,
    pub anchors_drawn: usize,
    /// Сколько подписей имён якорей нарисовано в кадре.
    pub anchor_names_drawn: usize,
    pub waypoints_drawn: usize,
    pub textures_ready: usize,
    pub textures_pending: usize,
    pub group_frames_drawn: usize,
    pub multi_frames_drawn: usize,
}

/// Рисует один кадр полотна в `painter` (область `viewport` в экранных координатах).
///
/// Вызывается из `App::ui`/`CentralPanel` на главном потоке: внутри выполняются
/// опрос готовых фоновых декодирований и загрузка текстур в `egui`, запрос
/// декодирования для видимых локаций (с запасом [`VISIBILITY_MARGIN_WORLD`]),
/// отрисовка фона, объектов по `zIndex`, подписей и верхнего оверлея.
pub fn render_canvas(
    painter: &Painter,
    viewport: Rect,
    state: &CanvasRenderState<'_>,
    textures: &mut TextureCache,
) -> CanvasFrameInfo {
    let camera = Camera::from_viewport(&state.camera.to_viewport());
    let view = ViewTransform {
        origin: viewport.min,
        camera,
    };
    let clip = viewport.intersect(painter.clip_rect());
    let painter = painter.with_clip_rect(clip);
    let ctx = painter.ctx();
    let mut info = CanvasFrameInfo::default();

    textures.begin_frame();

    draw_background(&painter, viewport, view);

    // Измеренные высоты заметок, геометрия путей и подписи вычисляются один раз за кадр.
    let show_hidden = state.show_hidden;
    let note_heights = measured_note_heights(ctx, state.project);
    let geometries: HashMap<PathId, PathGeometry> = state
        .project
        .paths
        .iter()
        .filter(|path| show_hidden || !effective_path_hidden(state.project, path))
        .filter_map(|path| {
            path_geometry_with_note_heights(state.project, path, Some(&note_heights))
                .map(|geometry| (path.id.clone(), geometry))
        })
        .collect();
    let labels = layout_labels(ctx, state.project, &geometries, &note_heights, show_hidden);
    let order: Vec<CanvasObjectId> = z_order(state.project)
        .into_iter()
        .filter(|object| match object {
            CanvasObjectId::Location(id) => {
                show_hidden
                    || state
                        .project
                        .locations
                        .iter()
                        .find(|location| &location.id == id)
                        .is_none_or(|location| !effective_location_hidden(state.project, location))
            }
            CanvasObjectId::Note(id) => {
                show_hidden
                    || state
                        .project
                        .notes
                        .iter()
                        .find(|note| &note.id == id)
                        .is_none_or(|note| !effective_note_hidden(state.project, note))
            }
            CanvasObjectId::Path(id) => {
                show_hidden
                    || state
                        .project
                        .paths
                        .iter()
                        .find(|path| &path.id == id)
                        .is_none_or(|path| !effective_path_hidden(state.project, path))
            }
        })
        .collect();
    info.paint_order = order.clone();

    // Декодирование полноразмерных текстур — только для локаций, пересекающих
    // видимую область мира с запасом. Сначала отмечаем видимость всех таких
    // локаций, затем запрашиваем декодирование: так политика бюджета видит
    // полный видимый набор текущего кадра.
    let visible_world = visible_world_rect(&view, viewport).inflate(VISIBILITY_MARGIN_WORLD);
    for location in &state.project.locations {
        if (show_hidden || !effective_location_hidden(state.project, location))
            && world_rects_intersect(location_frame_rect(location), visible_world)
        {
            textures.mark_visible(state.tab_id, &location.image);
        }
    }
    for location in &state.project.locations {
        if (show_hidden || !effective_location_hidden(state.project, location))
            && world_rects_intersect(location_frame_rect(location), visible_world)
            && let Some(asset) = state.assets.get(&location.image)
        {
            textures.request(state.tab_id, &location.image, asset);
        }
    }
    // Готовые результаты декодирования загружаются в главном потоке после
    // отметки видимости: старые видимые текстуры защищены от вытеснения, а
    // `poll` сам запрашивает перерисовку, пока остаются ожидания декодирования.
    textures.poll(ctx);

    let route_active = state.route_highlight.is_some_and(|set| !set.is_empty());

    for object in &order {
        match object {
            CanvasObjectId::Location(id) => {
                let Some(location) = state.project.locations.iter().find(|l| &l.id == id) else {
                    continue;
                };
                let hidden = effective_location_hidden(state.project, location);
                if hidden && !show_hidden {
                    continue;
                }
                let visual = BlockVisual {
                    selected: state.overlay.selected_locations.contains(id),
                    hovered: state.overlay.hover_location.as_ref() == Some(id),
                };
                let caption = if !state.assets.contains_key(&location.image) {
                    "Изображение не найдено"
                } else if textures.failure(state.tab_id, &location.image).is_some() {
                    "Изображение недоступно"
                } else if textures.is_budget_deferred(state.tab_id, &location.image) {
                    "Недостаточно памяти для показа"
                } else {
                    "Загрузка изображения…"
                };
                let texture = textures.get(state.tab_id, &location.image);
                if texture.is_some() {
                    info.textures_ready += 1;
                } else {
                    info.textures_pending += 1;
                }
                let object_painter = object_painter(&painter, hidden);
                draw_location(&object_painter, view, location, texture, visual, caption);
                info.locations_drawn += 1;
            }
            CanvasObjectId::Note(id) => {
                let Some(note) = state.project.notes.iter().find(|n| &n.id == id) else {
                    continue;
                };
                let hidden = effective_note_hidden(state.project, note);
                if hidden && !show_hidden {
                    continue;
                }
                let visual = BlockVisual {
                    selected: state.overlay.selected_notes.contains(id),
                    hovered: state.overlay.hover_note.as_ref() == Some(id),
                };
                let attached_title = layout::note_target_footer(state.project, note);
                let object_painter = object_painter(&painter, hidden);
                draw_note(
                    &object_painter,
                    view,
                    note,
                    attached_title.as_deref(),
                    visual,
                );
                info.notes_drawn += 1;
            }
            CanvasObjectId::Path(id) => {
                let Some(path) = state.project.paths.iter().find(|p| &p.id == id) else {
                    continue;
                };
                let hidden = effective_path_hidden(state.project, path);
                if hidden && !show_hidden {
                    continue;
                }
                let Some(geometry) = geometries.get(id) else {
                    continue;
                };
                let highlighted = state.route_highlight.is_some_and(|set| set.contains(id));
                let visual = PathVisual {
                    selected: state.overlay.selected_path.as_ref() == Some(id),
                    hovered: state.overlay.hover_path.as_ref() == Some(id),
                    highlighted,
                    dimmed: route_active && !highlighted,
                };
                let label = labels.iter().find(|label| &label.path_id == id);
                let object_painter = object_painter(&painter, hidden);
                draw_path(&object_painter, view, path, geometry, label, visual);
                info.paths_drawn += 1;
                if label.is_some() {
                    info.labels_drawn += 1;
                }
            }
        }
    }

    // Линии-указатели заметок — поверх всех объектов z-порядка (локаций, путей,
    // заметок), но под оверлеями выделения, маркерами якорей и ручками.
    draw_note_leaders(&painter, view, state.project, &note_heights, show_hidden);

    // Верхний оверлей: сначала кольца выбранных блоков (поверх всех объектов
    // z-порядка), затем рамки групп и мультивыделения, marquee, черновик,
    // waypoint-маркеры, якоря и ручки.
    draw_selected_block_rings(
        &painter,
        ctx,
        view,
        state.project,
        state.overlay,
        show_hidden,
    );
    draw_group_frames(
        &painter,
        ctx,
        view,
        state.project,
        state.overlay,
        viewport,
        show_hidden,
        &mut info,
    );
    draw_marquee(&painter, view, state.overlay.marquee);
    if let Some(draft) = &state.overlay.draft {
        draw_draft(&painter, view, state.project, draft, show_hidden);
    }
    draw_waypoints(&painter, view, state.project, state.overlay, &mut info);
    draw_anchors(
        &painter,
        view,
        viewport,
        state.project,
        state.overlay,
        show_hidden,
        state.show_anchor_names,
        &mut info,
    );
    draw_resize_handles(&painter, ctx, view, state.project, state.overlay);

    info
}

/// Размещает подписи всех путей с учётом измеренных шрифтом размеров и
/// фактических высот заметок. Позиции не зависят от текущего zoom.
#[must_use]
pub fn layout_canvas_labels(ctx: &Context, project: &Project) -> Vec<PathLabel> {
    let note_heights = measured_note_heights(ctx, project);
    layout_canvas_labels_with_note_heights(ctx, project, &note_heights, false)
}

/// То же, что [`layout_canvas_labels`], с готовыми измеренными высотами заметок
/// (`NoteId -> эффективная высота в мировых px`) и режимом показа скрытых.
///
/// При `show_hidden = false` эффективно скрытые пути не участвуют в раскладке,
/// а скрытые локации/заметки не считаются препятствиями — результат совпадает с
/// раскладкой по `visible_project` (экспорт PNG). При `show_hidden = true`
/// учитываются все объекты.
#[must_use]
pub fn layout_canvas_labels_with_note_heights(
    ctx: &Context,
    project: &Project,
    note_heights: &HashMap<NoteId, f32>,
    show_hidden: bool,
) -> Vec<PathLabel> {
    let geometries: HashMap<PathId, PathGeometry> = project
        .paths
        .iter()
        .filter(|path| show_hidden || !effective_path_hidden(project, path))
        .filter_map(|path| {
            path_geometry_with_note_heights(project, path, Some(note_heights))
                .map(|geometry| (path.id.clone(), geometry))
        })
        .collect();
    layout_labels(ctx, project, &geometries, note_heights, show_hidden)
}

// ----------------------------------------------------------------------
// Вспомогательные типы и преобразования
// ----------------------------------------------------------------------

/// Преобразование мировых координат в экранные с учётом смещения области полотна.
#[derive(Debug, Clone, Copy)]
struct ViewTransform {
    origin: Pos2,
    camera: Camera,
}

impl ViewTransform {
    fn zoom(self) -> f32 {
        self.camera.zoom
    }

    fn pos(self, world: [f32; 2]) -> Pos2 {
        let screen = self.camera.world_to_screen(world);
        self.origin + vec2(screen[0], screen[1])
    }

    fn rect(self, rect: WorldRect) -> Rect {
        Rect::from_min_max(
            self.pos(rect.min()),
            self.pos([rect.right(), rect.bottom()]),
        )
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct BlockVisual {
    selected: bool,
    hovered: bool,
}

#[derive(Debug, Clone, Copy, Default)]
struct PathVisual {
    selected: bool,
    hovered: bool,
    highlighted: bool,
    dimmed: bool,
}

#[derive(Debug, Clone, Copy, Default)]
struct AnchorVisual {
    selected: bool,
    hovered: bool,
    draft_source: bool,
}

fn visible_world_rect(view: &ViewTransform, viewport: Rect) -> WorldRect {
    let top_left = view.camera.screen_to_world([
        viewport.left() - view.origin.x,
        viewport.top() - view.origin.y,
    ]);
    let bottom_right = view.camera.screen_to_world([
        viewport.right() - view.origin.x,
        viewport.bottom() - view.origin.y,
    ]);
    WorldRect::from_min_max(
        [
            top_left[0].min(bottom_right[0]),
            top_left[1].min(bottom_right[1]),
        ],
        [
            top_left[0].max(bottom_right[0]),
            top_left[1].max(bottom_right[1]),
        ],
    )
}

fn world_rects_intersect(a: WorldRect, b: WorldRect) -> bool {
    a.x <= b.right() && a.right() >= b.x && a.y <= b.bottom() && a.bottom() >= b.y
}

fn union_opt(current: Option<Rect>, rect: Rect) -> Option<Rect> {
    Some(match current {
        Some(existing) => existing.union(rect),
        None => rect,
    })
}

// ----------------------------------------------------------------------
// Подписи путей
// ----------------------------------------------------------------------

fn measured_label_size(ctx: &Context, path: &Path) -> [f32; 2] {
    let (name_width, duration_width) = label_part_widths(ctx, path);
    [
        name_width + duration_width + LABEL_EXTRA_WIDTH,
        LABEL_HEIGHT,
    ]
}

/// Измеренные эффективные высоты всех заметок в мировых px (для геометрии,
/// подписей и hit-test в egui-режиме).
pub(crate) fn measured_note_heights(ctx: &Context, project: &Project) -> HashMap<NoteId, f32> {
    project
        .notes
        .iter()
        .map(|note| (note.id.clone(), note_total_height(ctx, note, 1.0)))
        .collect()
}

/// Препятствия для подписей: карточки локаций (с запасом геометрии) и заметки
/// с фактически измеренной высотой текста.
fn label_obstacles_measured(
    ctx: &Context,
    project: &Project,
    note_heights: &HashMap<NoteId, f32>,
    show_hidden: bool,
) -> Vec<WorldRect> {
    let mut obstacles = Vec::with_capacity(project.locations.len() + project.notes.len());
    for location in &project.locations {
        if !show_hidden && effective_location_hidden(project, location) {
            continue;
        }
        obstacles.push(location_card_rect(location));
    }
    for note in &project.notes {
        if !show_hidden && effective_note_hidden(project, note) {
            continue;
        }
        let height = note_heights
            .get(&note.id)
            .copied()
            .unwrap_or_else(|| note_total_height(ctx, note, 1.0));
        obstacles.push(WorldRect::new(note.x, note.y, note_width(note), height));
    }
    obstacles
}

fn layout_labels(
    ctx: &Context,
    project: &Project,
    geometries: &HashMap<PathId, PathGeometry>,
    note_heights: &HashMap<NoteId, f32>,
    show_hidden: bool,
) -> Vec<PathLabel> {
    let obstacles = label_obstacles_measured(ctx, project, note_heights, show_hidden);
    let mut placed: Vec<WorldRect> = Vec::with_capacity(project.paths.len());
    let mut labels = Vec::with_capacity(project.paths.len());
    for path in &project.paths {
        if !show_hidden && effective_path_hidden(project, path) {
            continue;
        }
        let Some(geometry) = geometries.get(&path.id) else {
            continue;
        };
        let size = measured_label_size(ctx, path);
        let placement = choose_label_pos(geometry, size, &obstacles, &placed);
        placed.push(placement.rect);
        labels.push(PathLabel {
            path_id: path.id.clone(),
            center: placement.center,
            rect: placement.rect,
            size,
            overlap_area: placement.overlap_area,
        });
    }
    labels
}

// ----------------------------------------------------------------------
// Геометрические примитивы
// ----------------------------------------------------------------------

/// Число сегментов на один скруглённый угол при построении mesh.
const ROUNDED_RECT_SEGMENTS: usize = 5;

/// Прозрачность скрытых объектов в режиме «Показать скрытые».
const HIDDEN_OBJECT_OPACITY: f32 = 0.4;

/// Painter для объекта: скрытые объекты рисуются полупрозрачно.
fn object_painter(painter: &Painter, hidden: bool) -> Painter {
    let mut result = painter.clone();
    if hidden {
        result.multiply_opacity(HIDDEN_OBJECT_OPACITY);
    }
    result
}

/// Точки периметра скруглённого прямоугольника по часовой стрелке.
fn rounded_rect_perimeter(rect: Rect, radius: f32, segments_per_corner: usize) -> Vec<Pos2> {
    let radius = radius
        .max(0.0)
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5);
    let quarter = std::f32::consts::FRAC_PI_2;
    let corners = [
        (
            pos2(rect.right() - radius, rect.top() + radius),
            -quarter,
            0.0,
        ),
        (
            pos2(rect.right() - radius, rect.bottom() - radius),
            0.0,
            quarter,
        ),
        (
            pos2(rect.left() + radius, rect.bottom() - radius),
            quarter,
            2.0 * quarter,
        ),
        (
            pos2(rect.left() + radius, rect.top() + radius),
            2.0 * quarter,
            3.0 * quarter,
        ),
    ];
    let mut perimeter = Vec::with_capacity((segments_per_corner + 1) * 4);
    for (center, start, end) in corners {
        for step in 0..=segments_per_corner {
            let t = step as f32 / segments_per_corner as f32;
            let angle = start + (end - start) * t;
            perimeter.push(center + vec2(angle.cos(), angle.sin()) * radius);
        }
    }
    perimeter
}

/// Рисует текстуру в скруглённом прямоугольнике: треугольная fan-сетка с UV,
/// повторяющая форму скругления изображения локации.
fn draw_rounded_image(painter: &Painter, texture: &TextureHandle, rect: Rect, radius: f32) {
    if !(rect.width().is_finite()
        && rect.height().is_finite()
        && rect.width() > 0.0
        && rect.height() > 0.0)
    {
        return;
    }
    let uv_at = |pos: Pos2| -> Pos2 {
        pos2(
            (pos.x - rect.left()) / rect.width(),
            (pos.y - rect.top()) / rect.height(),
        )
    };
    let mut mesh = Mesh::with_texture(texture.id());
    let center = rect.center();
    mesh.vertices.push(Vertex {
        pos: center,
        uv: uv_at(center),
        color: Color32::WHITE,
    });
    for point in rounded_rect_perimeter(rect, radius, ROUNDED_RECT_SEGMENTS) {
        mesh.vertices.push(Vertex {
            pos: point,
            uv: uv_at(point),
            color: Color32::WHITE,
        });
    }
    let count = mesh.vertices.len() as u32;
    for index in 1..count {
        let next = if index + 1 < count { index + 1 } else { 1 };
        mesh.add_triangle(0, index, next);
    }
    painter.add(Shape::mesh(mesh));
}

/// Внешнее кольцо выбранного блока для верхнего оверлея.
///
/// Рисуется снаружи прямоугольника объекта (обводка `Inside` у расширенного
/// контура), поэтому не перекрывает содержимое блока и остаётся видимым поверх
/// объектов с большим `z_index`.
fn draw_selection_ring(painter: &Painter, rect: Rect, radius: f32, zoom: f32, ring: Color32) {
    painter.rect_stroke(
        rect.expand(2.0 * zoom),
        radius + 2.0 * zoom,
        Stroke::new(2.0 * zoom, ring),
        StrokeKind::Inside,
    );
}

// ----------------------------------------------------------------------
// Фон полотна
// ----------------------------------------------------------------------

fn draw_background(painter: &Painter, viewport: Rect, view: ViewTransform) {
    let p = &ATLAS_MASTER;
    if viewport.width() <= 0.0 || viewport.height() <= 0.0 {
        return;
    }
    painter.rect_filled(viewport, 0.0, p.viewport);
    draw_dot_grid(painter, viewport, view);
}

fn draw_dot_grid(painter: &Painter, viewport: Rect, view: ViewTransform) {
    let p = &ATLAS_MASTER;
    let zoom = view.zoom();
    let spacing = DOT_GRID_SPACING * zoom;
    if !spacing.is_finite() || spacing < 2.0 {
        return;
    }
    let start_x = viewport.left() + view.camera.x.rem_euclid(spacing);
    let start_y = viewport.top() + view.camera.y.rem_euclid(spacing);
    let mut shapes: Vec<Shape> = Vec::new();
    let mut y = start_y;
    while y <= viewport.bottom() {
        let mut x = start_x;
        while x <= viewport.right() {
            shapes.push(Shape::circle_filled(pos2(x, y), 1.05, p.dot_grid));
            x += spacing;
        }
        y += spacing;
    }
    painter.extend(shapes);
}

// ----------------------------------------------------------------------
// Локации
// ----------------------------------------------------------------------

struct PlaqueLayout {
    rect: Rect,
    title: Arc<Galley>,
    desc: Option<Arc<Galley>>,
    title_pos: Pos2,
    desc_pos: Pos2,
}

fn location_plaque_layout(
    ctx: &Context,
    view: ViewTransform,
    location: &Location,
    image: Rect,
) -> PlaqueLayout {
    let p = &ATLAS_MASTER;
    let zoom = view.zoom();
    let plaque_left = image.left() + layout::PLAQUE_PAD_X * zoom;
    let plaque_width = (image.width() - 2.0 * layout::PLAQUE_PAD_X * zoom).max(1.0);
    let plaque_top = image.bottom() + layout::PLAQUE_TOP_GAP * zoom;
    let text_width_base = (location.width - layout::PLAQUE_TEXT_SIDE_INSET).max(24.0);

    let title_style = TextRole::LocationTitle.style();
    let title_empty = location.title.is_empty();
    let title_text = if title_empty {
        LOCATION_TITLE_PLACEHOLDER
    } else {
        location.title.as_str()
    };
    let title_color = if title_empty { p.muted } else { p.plaque_title };
    let title = text::layout_text(
        ctx,
        title_text,
        title_style,
        zoom,
        title_color,
        TextWrap::clamped(text_width_base, 1),
    );

    let description = location.description.trim();
    let desc = if description.is_empty() {
        None
    } else {
        Some(text::layout_text(
            ctx,
            description,
            TextRole::LocationDescription.style(),
            zoom,
            p.plaque_desc,
            TextWrap::clamped(text_width_base, 2),
        ))
    };

    let pad_top = layout::PLAQUE_TEXT_TOP * zoom;
    let title_height = title.size().y;
    let desc_height = desc
        .as_ref()
        .map_or(0.0, |galley| 2.0 * zoom + galley.size().y);
    let plaque_height = pad_top + title_height + desc_height + 9.0 * zoom;
    let rect = Rect::from_min_size(
        pos2(plaque_left, plaque_top),
        vec2(plaque_width, plaque_height),
    );
    let title_pos = layout::location_title_screen_pos(image, zoom);
    let desc_pos = pos2(title_pos.x, title_pos.y + title_height + 2.0 * zoom);
    PlaqueLayout {
        rect,
        title,
        desc,
        title_pos,
        desc_pos,
    }
}

fn location_card_screen_rect(ctx: &Context, view: ViewTransform, location: &Location) -> Rect {
    let frame = view.rect(location_frame_rect(location));
    let image = view.rect(location_image_rect(location));
    let plaque = location_plaque_layout(ctx, view, location, image);
    frame.union(plaque.rect)
}

fn draw_location(
    painter: &Painter,
    view: ViewTransform,
    location: &Location,
    texture: Option<&TextureHandle>,
    visual: BlockVisual,
    placeholder_caption: &str,
) {
    let p = &ATLAS_MASTER;
    let zoom = view.zoom();
    let ctx = painter.ctx();
    let frame = view.rect(location_frame_rect(location));
    let image = view.rect(location_image_rect(location));
    let frame_radius = FRAME_RADIUS * zoom;
    let media_radius = FRAME_MEDIA_RADIUS * zoom;
    if frame.width() <= 0.0 || frame.height() <= 0.0 {
        return;
    }

    painter.rect_filled(frame, frame_radius, p.frame_bg);
    let (border_color, border_width) = if visual.selected {
        (p.frame_border_selected, 1.5)
    } else if visual.hovered {
        (p.frame_border_hover, 1.0)
    } else {
        (p.frame_border, 1.0)
    };
    painter.rect_stroke(
        frame,
        frame_radius,
        Stroke::new(border_width * zoom, border_color),
        StrokeKind::Inside,
    );

    painter.rect_filled(image, media_radius, p.frame_media_bg);
    if let Some(texture) = texture {
        draw_rounded_image(painter, texture, image, media_radius);
    } else {
        draw_location_placeholder(painter, image, location, zoom, placeholder_caption);
    }
    painter.rect_stroke(
        image,
        media_radius,
        Stroke::new(1.0 * zoom, p.frame_media_ring),
        StrokeKind::Inside,
    );

    let plaque = location_plaque_layout(ctx, view, location, image);
    draw_plaque(painter, &plaque, zoom);
}

fn draw_location_placeholder(
    painter: &Painter,
    image: Rect,
    location: &Location,
    zoom: f32,
    caption: &str,
) {
    let p = &ATLAS_MASTER;
    let ctx = painter.ctx();
    let title_text = if location.title.is_empty() {
        "Без названия"
    } else {
        location.title.as_str()
    };
    let title = text::layout_text(
        ctx,
        title_text,
        TextRole::LocationTitle.style(),
        zoom,
        p.text_2,
        TextWrap::clamped((location.width - 48.0).max(40.0), 2),
    );
    let caption_galley = text::layout_text(
        ctx,
        caption,
        TextRole::NoteFooter.style(),
        zoom,
        p.muted,
        TextWrap::none(),
    );
    let gap = 8.0 * zoom;
    let title_size = title.size();
    let caption_size = caption_galley.size();
    let total_height = title_size.y + gap + caption_size.y;
    let mut y = image.center().y - total_height * 0.5;
    let title_x = image.center().x - title_size.x * 0.5;
    painter.galley(pos2(title_x, y), title, p.text_2);
    y += title_size.y + gap;
    let caption_x = image.center().x - caption_size.x * 0.5;
    painter.galley(pos2(caption_x, y), caption_galley, p.muted);
}

fn draw_plaque(painter: &Painter, layout: &PlaqueLayout, zoom: f32) {
    let p = &ATLAS_MASTER;
    let radius = PLAQUE_RADIUS * zoom;
    painter.rect_filled(layout.rect, radius, p.plaque_bg);
    painter.rect_stroke(
        layout.rect,
        radius,
        Stroke::new(1.0 * zoom, p.plaque_border),
        StrokeKind::Inside,
    );
    painter.galley(layout.title_pos, Arc::clone(&layout.title), p.plaque_title);
    if let Some(desc) = &layout.desc {
        painter.galley(layout.desc_pos, Arc::clone(desc), p.plaque_desc);
    }
}

// ----------------------------------------------------------------------
// Заметки
// ----------------------------------------------------------------------

fn note_card_screen_rect(ctx: &Context, view: ViewTransform, note: &Note) -> Rect {
    let zoom = view.zoom();
    Rect::from_min_size(
        view.pos([note.x, note.y]),
        vec2(note_width(note) * zoom, note_total_height(ctx, note, zoom)),
    )
}

/// Рисует карточку заметки; `attached_title` — готовая подпись цели из
/// [`layout::note_target_footer`] (`None` — «правится здесь»).
fn draw_note(
    painter: &Painter,
    view: ViewTransform,
    note: &Note,
    attached_title: Option<&str>,
    visual: BlockVisual,
) {
    let p = &ATLAS_MASTER;
    let colors = palette::note_colors(note.tone);
    let meta = palette::note_meta(note.tone);
    let zoom = view.zoom();
    let ctx = painter.ctx();
    let body_layout = layout::note_body_text(ctx, note);
    let height_world =
        layout::note_effective_height_world_with_body(note, body_layout.body_box_world);
    let rect = Rect::from_min_size(
        view.pos([note.x, note.y]),
        vec2(note_width(note) * zoom, height_world * zoom),
    );
    let radius = NOTE_RADIUS * zoom;
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let text_width = layout::note_text_width(note);

    painter.rect_filled(rect, radius, colors.bg);
    draw_note_stripe(painter, rect, radius, zoom, colors.stripe);
    let border = if visual.selected {
        colors.border_focus
    } else if visual.hovered {
        p.frame_border_hover
    } else {
        colors.border
    };
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0 * zoom, border),
        StrokeKind::Inside,
    );

    let content_left = rect.left() + NOTE_PAD_X * zoom;
    let content_right = rect.right() - NOTE_PAD_X * zoom;
    // Подвал прижат к нижнему краю карточки (при явной высоте лишнее
    // пространство остаётся между текстом и подвалом).
    let footer_top = rect.bottom() - layout::note_footer_bottom_inset_world() * zoom;

    // Заголовок (одна строка с многоточием).
    let title_style = TextRole::NoteTitle.style();
    let title_pos = layout::note_title_screen_pos(rect, zoom);
    let title_empty = note.title.is_empty();
    let title_text = if title_empty {
        NOTE_TITLE_PLACEHOLDER
    } else {
        note.title.as_str()
    };
    let title_color = if title_empty {
        colors.muted
    } else {
        colors.ink
    };
    let title = text::layout_text(
        ctx,
        title_text,
        title_style,
        zoom,
        title_color,
        TextWrap::clamped(text_width, 1),
    );
    painter.galley(title_pos, title, title_color);

    // Текст заметки: строки посчитаны в мировом масштабе, каждая строка
    // рисуется отдельной однострочной galley с шагом line_height_world * zoom,
    // чтобы округление высоты строк не накапливалось и текст не заходил на
    // подвал (область тела дополнительно обрезается по body_box/footer).
    let body_pos = layout::note_body_screen_pos(rect, zoom);
    if body_layout.line_count == 0 {
        let placeholder = text::layout_text(
            ctx,
            NOTE_BODY_PLACEHOLDER,
            TextRole::NoteBody.style(),
            zoom,
            colors.muted,
            TextWrap::clamped(text_width, 1),
        );
        painter.galley(body_pos, placeholder, colors.muted);
    } else {
        let line_height = layout::note_body_line_height_world() * zoom;
        let body_clip = Rect::from_min_max(
            pos2(
                rect.left() + NOTE_PAD_X * zoom,
                rect.top() + layout::note_body_top_offset() * zoom,
            ),
            pos2(rect.right() - NOTE_PAD_X * zoom, footer_top),
        );
        let body_painter = painter.with_clip_rect(painter.clip_rect().intersect(body_clip));
        for (index, line) in body_layout.lines.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            let line_pos = pos2(body_pos.x, body_pos.y + index as f32 * line_height);
            let galley = text::layout_text(
                ctx,
                line,
                TextRole::NoteBody.style(),
                zoom,
                colors.ink,
                TextWrap::none(),
            );
            body_painter.galley(line_pos, galley, colors.ink);
        }
    }

    painter.line_segment(
        [
            pos2(content_left, footer_top),
            pos2(content_right, footer_top),
        ],
        Stroke::new(1.0 * zoom, colors.foot_line),
    );
    let footer_style = TextRole::NoteFooter.style();
    let footer_height = layout::note_footer_line_height_world() * zoom;
    let footer_text_top = footer_top + (NOTE_FOOTER_BORDER + NOTE_FOOTER_PAD_TOP) * zoom;
    let footer_center_y = footer_text_top + footer_height * 0.5;

    let tone_label = text::layout_text(
        ctx,
        meta.label,
        footer_style,
        zoom,
        colors.muted,
        TextWrap::none(),
    );
    let tone_width = tone_label.size().x;
    let tone_pos = pos2(content_right - tone_width, footer_text_top);
    painter.galley(tone_pos, tone_label, colors.muted);
    let tone_dot_center = pos2(content_right - tone_width - 6.0 * zoom, footer_center_y);
    painter.circle_filled(tone_dot_center, 2.0 * zoom, colors.stripe);

    let left_limit = content_right - tone_width - 14.0 * zoom;
    if let Some(location_title) = attached_title {
        let dot_center = pos2(content_left + 2.0 * zoom, footer_center_y);
        painter.circle_filled(dot_center, 2.0 * zoom, colors.muted);
        let text_left = content_left + 8.0 * zoom;
        let available = (left_limit - text_left).max(0.0);
        if available > 4.0 * zoom {
            let title_galley = text::layout_text(
                ctx,
                location_title,
                footer_style,
                zoom,
                colors.muted,
                TextWrap::clamped(available / zoom, 1),
            );
            painter.galley(pos2(text_left, footer_text_top), title_galley, colors.muted);
        }
    } else {
        let hint = text::layout_text(
            ctx,
            "правится здесь",
            footer_style,
            zoom,
            colors.muted,
            TextWrap::none(),
        );
        painter.galley(pos2(content_left, footer_text_top), hint, colors.muted);
    }
}

/// Цветная полоса тона слева шириной 3 px, повторяющая скруглённый левый
/// край карточки.
fn draw_note_stripe(painter: &Painter, rect: Rect, radius: f32, zoom: f32, color: Color32) {
    let width = 3.0 * zoom;
    let r = radius
        .max(0.0)
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5);
    if r <= 0.0 || width >= r {
        let stripe = Rect::from_min_max(
            rect.min,
            pos2((rect.left() + width).min(rect.right()), rect.bottom()),
        );
        painter.rect_filled(stripe, 0.0, color);
        return;
    }
    let ratio = ((width - r) / r).clamp(-1.0, 1.0);
    let top_end = std::f32::consts::TAU - ratio.acos();
    let bottom_start = ratio.acos();
    let steps = 6;
    let mut points = Vec::with_capacity(steps * 2 + 2);
    let top_center = pos2(rect.left() + r, rect.top() + r);
    for step in 0..=steps {
        let t = step as f32 / steps as f32;
        let angle = std::f32::consts::PI + (top_end - std::f32::consts::PI) * t;
        points.push(top_center + vec2(angle.cos(), angle.sin()) * r);
    }
    let bottom_center = pos2(rect.left() + r, rect.bottom() - r);
    for step in 0..=steps {
        let t = step as f32 / steps as f32;
        let angle = bottom_start + (std::f32::consts::PI - bottom_start) * t;
        points.push(bottom_center + vec2(angle.cos(), angle.sin()) * r);
    }
    painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
}

// ----------------------------------------------------------------------
// Пути и подписи
// ----------------------------------------------------------------------

fn draw_path(
    painter: &Painter,
    view: ViewTransform,
    path: &Path,
    geometry: &PathGeometry,
    label: Option<&PathLabel>,
    visual: PathVisual,
) {
    let p = &ATLAS_MASTER;
    let zoom = view.zoom();
    let colors = palette::path_colors(path.kind);
    let dim = |color: Color32| -> Color32 {
        if visual.dimmed {
            color.gamma_multiply(0.32)
        } else {
            color
        }
    };
    let active = visual.selected || visual.highlighted;
    let core_color = dim(if active || visual.hovered {
        colors.bright
    } else {
        colors.base
    });
    let casing_color = dim(p.path_casing);
    let core_width = 2.25;
    let casing_width = core_width + 2.0;

    let world_points = geometry.flatten(0.35);
    let screen_points: Vec<Pos2> = world_points.iter().map(|&point| view.pos(point)).collect();
    if screen_points.len() >= 2 {
        if visual.selected && !visual.dimmed {
            painter.line(
                screen_points.clone(),
                Stroke::new((casing_width + 2.0) * zoom, p.accent_border),
            );
        }
        painter.line(
            screen_points.clone(),
            Stroke::new(casing_width * zoom, casing_color),
        );
        if path.kind == PathKind::Secret {
            let dashes = Shape::dashed_line(
                &screen_points,
                Stroke::new(core_width * zoom, core_color),
                2.0 * zoom,
                10.0 * zoom,
            );
            painter.extend(dashes);
        } else {
            painter.line(screen_points, Stroke::new(core_width * zoom, core_color));
        }
    }

    let casing_polygon: Vec<Pos2> = geometry
        .arrow_casing()
        .iter()
        .map(|&point| view.pos(point))
        .collect();
    let core_polygon: Vec<Pos2> = geometry
        .arrow_core()
        .iter()
        .map(|&point| view.pos(point))
        .collect();
    if casing_polygon.len() == 4 {
        painter.add(Shape::convex_polygon(
            casing_polygon,
            casing_color,
            Stroke::NONE,
        ));
    }
    if core_polygon.len() == 4 {
        painter.add(Shape::convex_polygon(
            core_polygon,
            core_color,
            Stroke::NONE,
        ));
    }
    if path.bidirectional
        && let (Some(reverse_casing), Some(reverse_core)) = (
            geometry.reverse_arrow_casing(),
            geometry.reverse_arrow_core(),
        )
    {
        let reverse_casing: Vec<Pos2> = reverse_casing
            .iter()
            .map(|&point| view.pos(point))
            .collect();
        let reverse_core: Vec<Pos2> = reverse_core.iter().map(|&point| view.pos(point)).collect();
        painter.add(Shape::convex_polygon(
            reverse_casing,
            casing_color,
            Stroke::NONE,
        ));
        painter.add(Shape::convex_polygon(
            reverse_core,
            core_color,
            Stroke::NONE,
        ));
    }

    if let Some(label) = label {
        draw_path_label(painter, view, path, label, visual);
    }
}

fn draw_path_label(
    painter: &Painter,
    view: ViewTransform,
    path: &Path,
    label: &PathLabel,
    visual: PathVisual,
) {
    let p = &ATLAS_MASTER;
    let zoom = view.zoom();
    let ctx = painter.ctx();
    let colors = palette::path_colors(path.kind);
    let dim = |color: Color32| -> Color32 {
        if visual.dimmed {
            color.gamma_multiply(0.32)
        } else {
            color
        }
    };
    let active = visual.selected || visual.highlighted;
    let (name_width, duration_width) = label_part_widths(ctx, path);
    let width = label.size[0] * zoom;
    let height = label.size[1] * zoom;
    let center = view.pos(label.center);
    let rect = layout::path_label_rect(center, zoom, label.size);
    let radius = 4.0 * zoom;
    if width <= 0.0 || height <= 0.0 {
        return;
    }

    painter.rect_filled(rect, radius, dim(p.label_bg));
    let border = if visual.selected {
        p.label_border_selected
    } else if visual.hovered || visual.highlighted {
        colors.bright
    } else {
        p.label_border
    };
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0 * zoom, dim(border)),
        StrokeKind::Inside,
    );

    let left = rect.left();
    let middle_y = center.y;

    // Точка-маркер вида пути.
    let dot_center = pos2(left + 12.0 * zoom, middle_y);
    let dot_color = dim(if active { colors.bright } else { colors.base });
    painter.circle_filled(dot_center, 2.25 * zoom, dot_color);

    // Название.
    let name_empty = path.name.is_empty();
    let name_text = if name_empty {
        LABEL_NAME_PLACEHOLDER
    } else {
        path.name.as_str()
    };
    let name_color = if name_empty {
        dim(p.label_placeholder)
    } else {
        dim(p.label_text)
    };
    let name_galley = text::layout_text(
        ctx,
        name_text,
        TextRole::PathName.style(),
        zoom,
        name_color,
        TextWrap {
            max_width: (name_width - LABEL_PADDING).max(8.0),
            max_lines: Some(1),
            break_anywhere: true,
        },
    );
    let name_pos = layout::path_label_name_pos(center, zoom, label.size, name_galley.size().y);
    painter.galley(name_pos, name_galley, name_color);

    // Разделитель «·».
    let separator_color = dim(p.muted);
    let separator = text::layout_text(
        ctx,
        "·",
        TextRole::PathSeparator.style(),
        zoom,
        separator_color,
        TextWrap::none(),
    );
    let separator_center_x = left + (29.0 + name_width) * zoom;
    let separator_pos = pos2(
        separator_center_x - separator.size().x * 0.5,
        middle_y - separator.size().y * 0.5,
    );
    painter.galley(separator_pos, separator, separator_color);

    // Время в пути.
    let duration_empty = path.duration.is_empty();
    let duration_text = if duration_empty {
        LABEL_DURATION_PLACEHOLDER
    } else {
        path.duration.as_str()
    };
    let duration_color = if duration_empty {
        dim(p.label_placeholder)
    } else {
        dim(p.label_text)
    };
    let duration_galley = text::layout_text(
        ctx,
        duration_text,
        TextRole::PathDuration.style(),
        zoom,
        duration_color,
        TextWrap {
            max_width: (duration_width - LABEL_PADDING).max(8.0),
            max_lines: Some(1),
            break_anywhere: true,
        },
    );
    let duration_pos = layout::path_label_duration_pos(
        center,
        zoom,
        label.size,
        name_width,
        duration_galley.size().y,
    );
    painter.galley(duration_pos, duration_galley, duration_color);
}

// ----------------------------------------------------------------------
// Черновик пути, waypoint-маркеры, якоря, ручки ресайза
// ----------------------------------------------------------------------

fn draw_draft(
    painter: &Painter,
    view: ViewTransform,
    project: &Project,
    draft: &DraftPath,
    show_hidden: bool,
) {
    let p = &ATLAS_MASTER;
    let zoom = view.zoom();
    if !show_hidden {
        if let Some((location, _)) = crate::geometry::find_anchor(project, &draft.from)
            && effective_location_hidden(project, location)
        {
            return;
        }
        if let Some(anchor_id) = &draft.to_anchor
            && let Some((location, _)) = crate::geometry::find_anchor(project, anchor_id)
            && effective_location_hidden(project, location)
        {
            return;
        }
    }
    let Some(from) = anchor_world_pos_by_id(project, &draft.from) else {
        return;
    };
    let target = match &draft.to_anchor {
        Some(anchor_id) => anchor_world_pos_by_id(project, anchor_id),
        None => draft.cursor_world,
    };
    let Some(target) = target else {
        return;
    };
    let dx = target[0] - from[0];
    let dy = target[1] - from[1];
    if (dx * dx + dy * dy).sqrt() <= 8.0 {
        return;
    }
    let curve = cubic_curve(from, target, DEFAULT_BEND);
    let mut screen_points = Vec::with_capacity(33);
    for step in 0..=32 {
        let t = step as f32 / 32.0;
        screen_points.push(view.pos(curve.point_at(t)));
    }
    painter.line(
        screen_points.clone(),
        Stroke::new(4.25 * zoom, p.path_draft_casing),
    );
    let dashes = Shape::dashed_line(
        &screen_points,
        Stroke::new(2.25 * zoom, p.path_draft_core),
        3.0 * zoom,
        8.0 * zoom,
    );
    painter.extend(dashes);
    let tip = view.pos(target);
    painter.circle_filled(tip, 5.0 * zoom, p.path_draft_tip);
    painter.circle_stroke(
        tip,
        5.0 * zoom,
        Stroke::new(1.5 * zoom, p.path_draft_tip_stroke),
    );
}

fn draw_waypoints(
    painter: &Painter,
    view: ViewTransform,
    project: &Project,
    overlay: &CanvasOverlay,
    info: &mut CanvasFrameInfo,
) {
    let Some(selected_id) = &overlay.selected_path else {
        return;
    };
    let Some(path) = project.paths.iter().find(|path| &path.id == selected_id) else {
        return;
    };
    if effective_path_locked(project, path) || effective_path_hidden(project, path) {
        return;
    }
    if path.routing != PathRouting::Over || path.shape == PathShape::Curved {
        return;
    }
    let (Some(from), Some(to)) = (
        anchor_world_pos_by_id(project, &path.from),
        anchor_world_pos_by_id(project, &path.to),
    ) else {
        return;
    };
    let positions = resolved_waypoint_positions(from, to, path.shape, &path.waypoints);
    let zoom = view.zoom();
    for (index, world) in positions.iter().enumerate() {
        let hovered = overlay
            .hover_waypoint
            .as_ref()
            .is_some_and(|(path_id, waypoint_index)| {
                path_id == &path.id && *waypoint_index == index
            });
        draw_waypoint(painter, view.pos(*world), zoom, hovered);
        info.waypoints_drawn += 1;
    }
}

fn draw_waypoint(painter: &Painter, center: Pos2, zoom: f32, hovered: bool) {
    let p = &ATLAS_MASTER;
    let radius = WAYPOINT_RADIUS * zoom;
    painter.circle_filled(center, radius + 1.5 * zoom, p.selection_ring_dark);
    painter.circle_filled(
        center,
        radius,
        if hovered {
            p.waypoint_hover_bg
        } else {
            p.waypoint_bg
        },
    );
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(
            1.5 * zoom,
            if hovered {
                p.waypoint_hover_border
            } else {
                p.waypoint_border
            },
        ),
    );
    painter.circle_filled(
        center,
        2.0 * zoom,
        if hovered {
            p.waypoint_hover_dot
        } else {
            p.waypoint_dot
        },
    );
}

/// Тонкие линии-указатели от карточек заметок к целям `Anchor`/`Path`/`Group`.
///
/// Рисуются поверх всех объектов z-порядка (локаций, путей, заметок), но под
/// кольцами/рамками выделения, черновиком, waypoint-маркерами, якорями и
/// ручками; hit-test от линии не зависит. Скрытая цель (или скрытая заметка)
/// участвует только в ghost-режиме `show_hidden`.
fn draw_note_leaders(
    painter: &Painter,
    view: ViewTransform,
    project: &Project,
    note_heights: &HashMap<NoteId, f32>,
    show_hidden: bool,
) {
    let p = &ATLAS_MASTER;
    let zoom = view.zoom();
    for note in &project.notes {
        let Some(attachment) = note.attachment.as_ref() else {
            continue;
        };
        let target_hidden = match attachment {
            // Для локации ограничиваемся подписью в подвале.
            NoteAttachment::Location { .. } => continue,
            NoteAttachment::Anchor { anchor_id, .. } => {
                let Some((location, _)) = crate::geometry::find_anchor(project, anchor_id) else {
                    continue;
                };
                effective_location_hidden(project, location)
            }
            NoteAttachment::Path { path_id } => {
                let Some(path) = project.paths.iter().find(|path| &path.id == path_id) else {
                    continue;
                };
                effective_path_hidden(project, path)
            }
            NoteAttachment::Group { group_id } => {
                let Some(group) = project.groups.iter().find(|group| &group.id == group_id) else {
                    continue;
                };
                effective_group_hidden(project, &group.id)
            }
        };
        let note_hidden = effective_note_hidden(project, note);
        if (target_hidden || note_hidden) && !show_hidden {
            continue;
        }
        let Some(target) = note_link_target_point(project, note) else {
            continue;
        };
        let height = note_heights
            .get(&note.id)
            .copied()
            .unwrap_or_else(|| layout::note_effective_height_world(painter.ctx(), note));
        let note_rect = WorldRect::new(note.x, note.y, note_width(note), height);
        let Some((from, to)) = note_leader_line(note_rect, target) else {
            continue;
        };
        let pen = object_painter(painter, note_hidden || target_hidden);
        pen.line_segment(
            [view.pos(from), view.pos(to)],
            Stroke::new(1.0 * zoom, p.accent.gamma_multiply(0.65)),
        );
    }
}

/// Параметры плашки имени якоря (экранные px, не зависят от zoom).
const ANCHOR_NAME_FONT_SIZE: f32 = 11.0;
const ANCHOR_NAME_MAX_WIDTH: f32 = 180.0;
const ANCHOR_NAME_GAP_PX: f32 = 6.0;
const ANCHOR_NAME_PAD_X: f32 = 5.0;
const ANCHOR_NAME_PAD_Y: f32 = 2.5;
const ANCHOR_NAME_EDGE_MARGIN_PX: f32 = 2.0;

/// Рисует плашку с именем якоря справа от маркера; у правого края — слева.
/// Возвращает `true`, если подпись нарисована (якорь в пределах viewport и
/// подпись помещается хотя бы с одной стороны).
fn draw_anchor_name(
    painter: &Painter,
    view: ViewTransform,
    viewport: Rect,
    center: Pos2,
    radius_world: f32,
    name: &str,
) -> bool {
    let p = &ATLAS_MASTER;
    let name = name.trim();
    if name.is_empty() || !viewport.contains(center) {
        return false;
    }
    let style = text::TextStyle::new(FontRole::SansMedium, ANCHOR_NAME_FONT_SIZE, 1.2, 0.0, false);
    let galley = text::layout_text(
        painter.ctx(),
        name,
        style,
        1.0,
        p.text,
        TextWrap::clamped(ANCHOR_NAME_MAX_WIDTH, 1),
    );
    let size = vec2(
        galley.size().x + 2.0 * ANCHOR_NAME_PAD_X,
        galley.size().y + 2.0 * ANCHOR_NAME_PAD_Y,
    );
    if size.x <= 0.0 || size.y <= 0.0 {
        return false;
    }
    let radius_px = radius_world * view.zoom();
    let right_x = center.x + radius_px + ANCHOR_NAME_GAP_PX;
    let left_x = center.x - radius_px - ANCHOR_NAME_GAP_PX - size.x;
    let x = if right_x + size.x <= viewport.right() - ANCHOR_NAME_EDGE_MARGIN_PX {
        right_x
    } else if left_x >= viewport.left() + ANCHOR_NAME_EDGE_MARGIN_PX {
        left_x
    } else {
        return false;
    };
    let min_y = viewport.top() + ANCHOR_NAME_EDGE_MARGIN_PX;
    let max_y = viewport.bottom() - ANCHOR_NAME_EDGE_MARGIN_PX - size.y;
    if max_y < min_y {
        return false;
    }
    let y = (center.y - size.y * 0.5).clamp(min_y, max_y);
    let rect = Rect::from_min_size(pos2(x, y), size);
    painter.rect_filled(rect, CONTROL_RADIUS, p.panel_2);
    painter.rect_stroke(
        rect,
        CONTROL_RADIUS,
        Stroke::new(1.0, p.line),
        StrokeKind::Inside,
    );
    painter.galley(
        pos2(
            rect.left() + ANCHOR_NAME_PAD_X,
            rect.top() + ANCHOR_NAME_PAD_Y,
        ),
        galley,
        p.text,
    );
    true
}

#[allow(clippy::too_many_arguments)]
fn draw_anchors(
    painter: &Painter,
    view: ViewTransform,
    viewport: Rect,
    project: &Project,
    overlay: &CanvasOverlay,
    show_hidden: bool,
    show_anchor_names: bool,
    info: &mut CanvasFrameInfo,
) {
    let zoom = view.zoom();
    for location in &project.locations {
        let hidden = effective_location_hidden(project, location);
        if hidden && !show_hidden {
            continue;
        }
        let anchor_painter = object_painter(painter, hidden);
        let location_locked = effective_location_locked(project, location);
        for anchor in &location.anchors {
            let selected = overlay.selected_anchor.as_ref() == Some(&anchor.id);
            let draft_source = overlay
                .draft
                .as_ref()
                .is_some_and(|draft| draft.from == anchor.id);
            let hovered = overlay.hover_anchor.as_ref() == Some(&anchor.id) && !draft_source;
            let world = anchor_world_pos(location, anchor);
            let center = view.pos(world);
            let radius_world = layout::anchor_marker_radius(anchor);
            draw_anchor(
                &anchor_painter,
                center,
                zoom,
                radius_world,
                AnchorVisual {
                    selected,
                    hovered,
                    draft_source,
                },
            );
            if overlay.show_anchor_resize_handle
                && selected
                && !location_locked
                && !hidden
                && !actions::anchor_has_locked_attached_note(project, &anchor.id)
            {
                let handle_world =
                    layout::anchor_resize_handle_world_pos(world, radius_world, zoom);
                let handle_hovered =
                    overlay.hover_anchor_resize_handle.as_ref() == Some(&anchor.id);
                draw_resize_handle(
                    &anchor_painter,
                    view.pos(handle_world),
                    zoom,
                    handle_hovered,
                );
            }
            info.anchors_drawn += 1;
        }
    }
    if !show_anchor_names {
        return;
    }
    for location in &project.locations {
        let hidden = effective_location_hidden(project, location);
        if hidden && !show_hidden {
            continue;
        }
        let anchor_painter = object_painter(painter, hidden);
        for (index, anchor) in location.anchors.iter().enumerate() {
            let world = anchor_world_pos(location, anchor);
            let center = view.pos(world);
            let radius_world = layout::anchor_marker_radius(anchor);
            let fallback;
            let display_name = if anchor.name.trim().is_empty() {
                fallback = format!("Точка {}", index + 1);
                fallback.as_str()
            } else {
                anchor.name.as_str()
            };
            if draw_anchor_name(
                &anchor_painter,
                view,
                viewport,
                center,
                radius_world,
                display_name,
            ) {
                info.anchor_names_drawn += 1;
            }
        }
    }
}

fn draw_anchor(
    painter: &Painter,
    center: Pos2,
    zoom: f32,
    radius_world: f32,
    visual: AnchorVisual,
) {
    let p = &ATLAS_MASTER;
    let radius = radius_world * zoom;
    let scale = radius_world / ANCHOR_RADIUS;
    let ring_gap = 1.5 * scale * zoom;
    let dot_radius = ANCHOR_DOT_RADIUS * scale * zoom;
    let selected = visual.selected || visual.draft_source;
    let hovered = visual.hovered && !selected;
    if selected {
        painter.circle_filled(center, radius + ring_gap, p.selection_ring_dark);
        painter.circle_filled(center, radius, p.anchor_selected_bg);
        painter.circle_stroke(
            center,
            radius,
            Stroke::new(1.5 * zoom, p.anchor_selected_border),
        );
        painter.circle_filled(center, dot_radius, p.anchor_selected_dot);
    } else {
        let (background, border, dot) = if hovered {
            (p.anchor_hover_bg, p.anchor_hover_border, p.anchor_hover_dot)
        } else {
            (p.anchor_bg, p.anchor_border, p.anchor_dot)
        };
        painter.circle_filled(center, radius, background);
        painter.circle_stroke(center, radius, Stroke::new(1.5 * zoom, border));
        painter.circle_filled(center, dot_radius, dot);
    }
}

fn draw_resize_handles(
    painter: &Painter,
    ctx: &Context,
    view: ViewTransform,
    project: &Project,
    overlay: &CanvasOverlay,
) {
    let zoom = view.zoom();
    if overlay.show_resize_handles {
        for location in &project.locations {
            if overlay.selected_locations.contains(&location.id)
                && !effective_location_locked(project, location)
                && !effective_location_hidden(project, location)
            {
                let hovered = overlay.hover_resize_handle.as_ref() == Some(&location.id);
                let center = view.pos(resize_handle_center(location));
                draw_resize_handle(painter, center, zoom, hovered);
            }
        }
    }
    if overlay.show_note_resize_handles {
        for note in &project.notes {
            if overlay.selected_notes.contains(&note.id)
                && !effective_note_locked(project, note)
                && !effective_note_hidden(project, note)
            {
                let rect = note_card_screen_rect(ctx, view, note);
                let hovered = overlay.hover_note_resize_handle.as_ref() == Some(&note.id);
                draw_resize_handle(painter, rect.right_bottom(), zoom, hovered);
            }
        }
    }
}

fn draw_resize_handle(painter: &Painter, center: Pos2, zoom: f32, hovered: bool) {
    let p = &ATLAS_MASTER;
    let rect = Rect::from_center_size(center, Vec2::splat(10.0 * zoom));
    let fill = if hovered {
        p.resize_bg_hover
    } else {
        p.resize_bg
    };
    painter.rect_filled(rect, 2.0 * zoom, fill);
    painter.rect_stroke(
        rect,
        2.0 * zoom,
        Stroke::new(1.0 * zoom, p.resize_border),
        StrokeKind::Inside,
    );
}

/// Кольца выбранных локаций и заметок для верхнего оверлея: рисуются после
/// цикла по `zIndex`, поэтому не перекрываются объектами с большим слоем.
fn draw_selected_block_rings(
    painter: &Painter,
    ctx: &Context,
    view: ViewTransform,
    project: &Project,
    overlay: &CanvasOverlay,
    show_hidden: bool,
) {
    let p = &ATLAS_MASTER;
    let zoom = view.zoom();
    for location in &project.locations {
        if overlay.selected_locations.contains(&location.id)
            && (show_hidden || !effective_location_hidden(project, location))
        {
            let frame = view.rect(location_frame_rect(location));
            draw_selection_ring(
                painter,
                frame,
                FRAME_RADIUS * zoom,
                zoom,
                p.frame_selected_ring,
            );
        }
    }
    for note in &project.notes {
        if overlay.selected_notes.contains(&note.id)
            && (show_hidden || !effective_note_hidden(project, note))
        {
            let rect = note_card_screen_rect(ctx, view, note);
            draw_selection_ring(
                painter,
                rect,
                NOTE_RADIUS * zoom,
                zoom,
                p.selection_ring_dark,
            );
        }
    }
}

// ----------------------------------------------------------------------
// Группы, мультивыделение, marquee
// ----------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn draw_group_frames(
    painter: &Painter,
    ctx: &Context,
    view: ViewTransform,
    project: &Project,
    overlay: &CanvasOverlay,
    viewport: Rect,
    show_hidden: bool,
    info: &mut CanvasFrameInfo,
) {
    let p = &ATLAS_MASTER;
    let zoom = view.zoom();

    if let Some(group_id) = &overlay.selected_group
        && let Some(group) = project.groups.iter().find(|group| &group.id == group_id)
        && (show_hidden || !effective_group_hidden(project, group_id))
    {
        let tree: HashSet<GroupId> = group_descendant_ids(project, group_id)
            .into_iter()
            .collect();
        let mut bounds: Option<Rect> = None;
        for location in &project.locations {
            if location.group_id.as_ref().is_some_and(|g| tree.contains(g))
                && (show_hidden || !effective_location_hidden(project, location))
            {
                bounds = union_opt(bounds, location_card_screen_rect(ctx, view, location));
            }
        }
        for note in &project.notes {
            if note.group_id.as_ref().is_some_and(|g| tree.contains(g))
                && (show_hidden || !effective_note_hidden(project, note))
            {
                bounds = union_opt(bounds, note_card_screen_rect(ctx, view, note));
            }
        }
        if let Some(bounds) = bounds {
            let frame = bounds.expand(GROUP_FRAME_PAD * zoom);
            let radius = GROUP_FRAME_RADIUS * zoom;
            let group_hidden = effective_group_hidden(project, group_id);
            let painter = &object_painter(painter, group_hidden);
            painter.rect_stroke(
                frame,
                radius,
                Stroke::new(1.0 * zoom, palette::group_border(group.color)),
                StrokeKind::Inside,
            );
            let label_text = if group.name.is_empty() {
                "Группа"
            } else {
                group.name.as_str()
            };
            let label = text::layout_text(
                ctx,
                label_text,
                TextRole::GroupLabel.style(),
                zoom,
                p.text,
                TextWrap::none(),
            );
            let dot_radius = 2.5 * zoom;
            let dot_gap = 6.0 * zoom;
            let pad_x = 7.0 * zoom;
            let pad_y = 4.0 * zoom;
            let badge_size = vec2(
                pad_x * 2.0 + dot_radius * 2.0 + dot_gap + label.size().x,
                label.size().y + pad_y * 2.0,
            );
            let mut badge_pos = pos2(frame.left(), frame.top() - badge_size.y - 4.0 * zoom);
            if badge_pos.y < viewport.top() + 2.0 {
                badge_pos.y = frame.top() + 4.0 * zoom;
            }
            if badge_pos.x < viewport.left() + 2.0 {
                badge_pos.x = viewport.left() + 2.0;
            }
            let badge = Rect::from_min_size(badge_pos, badge_size);
            let badge_radius = 4.0 * zoom;
            painter.rect_filled(badge, badge_radius, p.panel_2);
            painter.rect_stroke(
                badge,
                badge_radius,
                Stroke::new(1.0 * zoom, p.line),
                StrokeKind::Inside,
            );
            let dot_center = pos2(badge.left() + pad_x + dot_radius, badge.center().y);
            painter.circle_filled(dot_center, dot_radius, palette::group_bright(group.color));
            let label_pos = pos2(
                badge.left() + pad_x + dot_radius * 2.0 + dot_gap,
                badge.center().y - label.size().y * 0.5,
            );
            painter.galley(label_pos, label, p.text);
            info.group_frames_drawn += 1;
        }
    }

    if overlay.multi_select {
        let mut bounds: Option<Rect> = None;
        for location in &project.locations {
            if overlay.selected_locations.contains(&location.id)
                && (show_hidden || !effective_location_hidden(project, location))
            {
                bounds = union_opt(bounds, location_card_screen_rect(ctx, view, location));
            }
        }
        for note in &project.notes {
            if overlay.selected_notes.contains(&note.id)
                && (show_hidden || !effective_note_hidden(project, note))
            {
                bounds = union_opt(bounds, note_card_screen_rect(ctx, view, note));
            }
        }
        if let Some(bounds) = bounds {
            let frame = bounds.expand((GROUP_FRAME_PAD - 2.0) * zoom);
            let radius = (GROUP_FRAME_RADIUS - 2.0) * zoom;
            painter.rect_filled(frame, radius, p.multi_select_fill);
            painter.rect_stroke(
                frame,
                radius,
                Stroke::new(1.0 * zoom, p.multi_select_border),
                StrokeKind::Inside,
            );
            info.multi_frames_drawn += 1;
        }
    }
}

fn draw_marquee(painter: &Painter, view: ViewTransform, marquee: Option<WorldRect>) {
    let Some(world_rect) = marquee else {
        return;
    };
    let p = &ATLAS_MASTER;
    let rect = view.rect(world_rect);
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let zoom = view.zoom();
    painter.rect_filled(rect, 2.0 * zoom, p.marquee_fill);
    painter.rect_stroke(
        rect,
        2.0 * zoom,
        Stroke::new(1.0 * zoom, p.marquee_border),
        StrokeKind::Inside,
    );
}
