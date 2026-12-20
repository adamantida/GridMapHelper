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

use crate::app::state::{BlockRef, Selection, TabId};
use crate::assets::AssetStore;
use crate::canvas::text::{self, TextRole, TextWrap};
use crate::canvas::texture_cache::{TextureCache, VISIBILITY_MARGIN_WORLD};
use crate::geometry::base::{
    DEFAULT_BEND, NOTE_MIN_TEXT_HEIGHT, NOTE_WIDTH, Rect as WorldRect, anchor_world_pos,
    anchor_world_pos_by_id, cubic_curve, location_card_rect, location_frame_rect,
    location_image_rect, resize_handle_center,
};
use crate::geometry::camera::Camera;
use crate::geometry::labels::{
    LABEL_DURATION_MAX_WIDTH, LABEL_DURATION_MIN_WIDTH, LABEL_DURATION_PLACEHOLDER,
    LABEL_EXTRA_WIDTH, LABEL_HEIGHT, LABEL_NAME_MAX_WIDTH, LABEL_NAME_MIN_WIDTH,
    LABEL_NAME_PLACEHOLDER, LABEL_PADDING, PathLabel, choose_label_pos,
};
use crate::geometry::path::{PathGeometry, path_geometry, resolved_waypoint_positions};
use crate::model::{
    AnchorId, GroupId, Location, LocationId, Note, NoteId, Path, PathId, PathKind, PathRouting,
    PathShape, Project,
};
use crate::theme::palette::{
    self, ANCHOR_DOT_RADIUS, ANCHOR_RADIUS, ATLAS_MASTER, DOT_GRID_SPACING, FRAME_INNER_RADIUS,
    FRAME_MEDIA_RADIUS, FRAME_RADIUS, GROUP_FRAME_PAD, GROUP_FRAME_RADIUS, NOTE_RADIUS,
    PLAQUE_MARK_RADIUS, PLAQUE_RADIUS, RESIZE_HANDLE_RADIUS, WAYPOINT_RADIUS, with_alpha,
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
/// стабильно: локации, заметки, пути (в порядке массивов проекта).
#[must_use]
pub fn z_order(project: &Project) -> Vec<CanvasObjectId> {
    let mut items: Vec<(i32, u8, usize, CanvasObjectId)> =
        Vec::with_capacity(project.locations.len() + project.notes.len() + project.paths.len());
    for (index, location) in project.locations.iter().enumerate() {
        items.push((
            location.z_index,
            0,
            index,
            CanvasObjectId::Location(location.id.clone()),
        ));
    }
    for (index, note) in project.notes.iter().enumerate() {
        items.push((
            note.z_index,
            1,
            index,
            CanvasObjectId::Note(note.id.clone()),
        ));
    }
    for (index, path) in project.paths.iter().enumerate() {
        items.push((
            path.z_index,
            2,
            index,
            CanvasObjectId::Path(path.id.clone()),
        ));
    }
    items.sort_by_key(|(z, rank, index, _)| (*z, *rank, *index));
    items.into_iter().map(|(_, _, _, id)| id).collect()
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
    /// Waypoint-маркер под курсором: `(путь, индекс точки)`.
    pub hover_waypoint: Option<(PathId, usize)>,
    /// Черновик пути.
    pub draft: Option<DraftPath>,
    /// Прямоугольник мультивыделения в мировых координатах.
    pub marquee: Option<WorldRect>,
    /// Показывать ручки ресайза у выбранных локаций (инструмент выбора).
    pub show_resize_handles: bool,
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
        }
    }

    /// Задаёт подсвеченные пути маршрута.
    #[must_use]
    pub fn with_route_highlight(mut self, route_highlight: &'a HashSet<PathId>) -> Self {
        self.route_highlight = Some(route_highlight);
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

    // Геометрия путей и подписи вычисляются один раз за кадр.
    let geometries: HashMap<PathId, PathGeometry> = state
        .project
        .paths
        .iter()
        .filter_map(|path| {
            path_geometry(state.project, path).map(|geometry| (path.id.clone(), geometry))
        })
        .collect();
    let labels = layout_labels(ctx, state.project, &geometries);
    let order = z_order(state.project);
    info.paint_order = order.clone();

    // Декодирование полноразмерных текстур — только для локаций, пересекающих
    // видимую область мира с запасом. Сначала отмечаем видимость всех таких
    // локаций, затем запрашиваем декодирование: так политика бюджета видит
    // полный видимый набор текущего кадра.
    let visible_world = visible_world_rect(&view, viewport).inflate(VISIBILITY_MARGIN_WORLD);
    for location in &state.project.locations {
        if world_rects_intersect(location_frame_rect(location), visible_world) {
            textures.mark_visible(state.tab_id, &location.image);
        }
    }
    for location in &state.project.locations {
        if world_rects_intersect(location_frame_rect(location), visible_world)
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
                draw_location(&painter, view, location, texture, visual, caption);
                info.locations_drawn += 1;
            }
            CanvasObjectId::Note(id) => {
                let Some(note) = state.project.notes.iter().find(|n| &n.id == id) else {
                    continue;
                };
                let visual = BlockVisual {
                    selected: state.overlay.selected_notes.contains(id),
                    hovered: state.overlay.hover_note.as_ref() == Some(id),
                };
                let attached_title = note
                    .attachment
                    .as_ref()
                    .and_then(|attachment| {
                        state
                            .project
                            .locations
                            .iter()
                            .find(|location| location.id == attachment.location_id)
                    })
                    .map(|location| {
                        if location.title.is_empty() {
                            "Без названия"
                        } else {
                            location.title.as_str()
                        }
                    });
                draw_note(&painter, view, note, attached_title, visual);
                info.notes_drawn += 1;
            }
            CanvasObjectId::Path(id) => {
                let Some(path) = state.project.paths.iter().find(|p| &p.id == id) else {
                    continue;
                };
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
                draw_path(&painter, view, path, geometry, label, visual);
                info.paths_drawn += 1;
                if label.is_some() {
                    info.labels_drawn += 1;
                }
            }
        }
    }

    // Верхний оверлей: сначала кольца выбранных блоков и свечение выбранных /
    // подсвеченных путей (поверх всех объектов z-порядка), затем рамки групп и
    // мультивыделения, marquee, черновик, waypoint-маркеры, якоря и ручки.
    draw_selected_block_rings(&painter, ctx, view, state.project, state.overlay);
    draw_selected_path_glows(
        &painter,
        view,
        state.project,
        state.overlay,
        state.route_highlight,
        &geometries,
    );
    draw_group_frames(
        &painter,
        ctx,
        view,
        state.project,
        state.overlay,
        viewport,
        &mut info,
    );
    draw_marquee(&painter, view, state.overlay.marquee);
    if let Some(draft) = &state.overlay.draft {
        draw_draft(&painter, view, state.project, draft);
    }
    draw_waypoints(&painter, view, state.project, state.overlay, &mut info);
    draw_anchors(&painter, view, state.project, state.overlay, &mut info);
    draw_resize_handles(&painter, view, state.project, state.overlay);

    info
}

/// Размещает подписи всех путей с учётом измеренных шрифтом размеров и
/// фактических высот заметок. Позиции не зависят от текущего zoom.
#[must_use]
pub fn layout_canvas_labels(ctx: &Context, project: &Project) -> Vec<PathLabel> {
    let geometries: HashMap<PathId, PathGeometry> = project
        .paths
        .iter()
        .filter_map(|path| path_geometry(project, path).map(|geometry| (path.id.clone(), geometry)))
        .collect();
    layout_labels(ctx, project, &geometries)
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

/// Ширины полей названия и времени подписи в базовых точках (zoom = 1).
fn label_part_widths(ctx: &Context, path: &Path) -> (f32, f32) {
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

fn measured_label_size(ctx: &Context, path: &Path) -> [f32; 2] {
    let (name_width, duration_width) = label_part_widths(ctx, path);
    [
        name_width + duration_width + LABEL_EXTRA_WIDTH,
        LABEL_HEIGHT,
    ]
}

/// Препятствия для подписей: карточки локаций (с запасом геометрии) и заметки
/// с фактически измеренной высотой текста.
fn label_obstacles_measured(ctx: &Context, project: &Project) -> Vec<WorldRect> {
    let mut obstacles = Vec::with_capacity(project.locations.len() + project.notes.len());
    for location in &project.locations {
        obstacles.push(location_card_rect(location));
    }
    for note in &project.notes {
        obstacles.push(WorldRect::new(
            note.x,
            note.y,
            NOTE_WIDTH,
            note_total_height(ctx, note, 1.0),
        ));
    }
    obstacles
}

fn layout_labels(
    ctx: &Context,
    project: &Project,
    geometries: &HashMap<PathId, PathGeometry>,
) -> Vec<PathLabel> {
    let obstacles = label_obstacles_measured(ctx, project);
    let mut placed: Vec<WorldRect> = Vec::with_capacity(project.paths.len());
    let mut labels = Vec::with_capacity(project.paths.len());
    for path in &project.paths {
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
// Цветовые и геометрические примитивы
// ----------------------------------------------------------------------

fn lerp_channel(a: u8, b: u8, t: f32) -> u8 {
    (f32::from(a) + (f32::from(b) - f32::from(a)) * t)
        .round()
        .clamp(0.0, 255.0) as u8
}

/// Линейная интерполяция premultiplied-цветов.
fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_premultiplied(
        lerp_channel(a.r(), b.r(), t),
        lerp_channel(a.g(), b.g(), t),
        lerp_channel(a.b(), b.b(), t),
        lerp_channel(a.a(), b.a(), t),
    )
}

/// Смешивает непрозрачный базовый цвет с непрозрачным цветом блика.
fn blend_opaque(base: Color32, overlay: Color32, alpha: f32) -> Color32 {
    let t = alpha.clamp(0.0, 1.0);
    Color32::from_rgb(
        lerp_channel(base.r(), overlay.r(), t),
        lerp_channel(base.g(), overlay.g(), t),
        lerp_channel(base.b(), overlay.b(), t),
    )
}

fn gradient_color(stops: &[(f32, Color32)], t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let Some(&(first_t, first_color)) = stops.first() else {
        return Color32::TRANSPARENT;
    };
    if t <= first_t {
        return first_color;
    }
    for window in stops.windows(2) {
        let (t0, c0) = window[0];
        let (t1, c1) = window[1];
        if t <= t1 {
            let local = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
            return lerp_color(c0, c1, local);
        }
    }
    stops.last().map_or(first_color, |&(_, color)| color)
}

/// Доля градиента CSS (`angle_deg`: 0° — вверх, 90° — вправо, 180° — вниз)
/// для точки `pos` внутри `rect`.
fn css_gradient_t(rect: Rect, pos: Pos2, angle_deg: f32) -> f32 {
    let (sin, cos) = angle_deg.to_radians().sin_cos();
    let dir = vec2(sin, -cos);
    let line_length = rect.width() * sin.abs() + rect.height() * cos.abs();
    if line_length <= f32::EPSILON {
        return 0.5;
    }
    let distance = (pos - rect.center()).dot(dir);
    (0.5 + distance / line_length).clamp(0.0, 1.0)
}

/// Заливает скруглённый прямоугольник градиентом из цветовых остановок.
fn rounded_rect_gradient(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    angle_deg: f32,
    stops: &[(f32, Color32)],
) {
    rounded_rect_colored(painter, rect, radius, |pos| {
        gradient_color(stops, css_gradient_t(rect, pos, angle_deg))
    });
}

/// Число сегментов на один скруглённый угол при построении mesh.
const ROUNDED_RECT_SEGMENTS: usize = 5;

/// Точки периметра скруглённого прямоугольника по часовой стрелке.
///
/// При `radius == 0` точки угловых дуг вырождаются в сам угол, поэтому длина
/// вектора всегда равна `4 * (segments_per_corner + 1)` — это позволяет
/// соединять периметры двух скруглённых прямоугольников (например, для
/// внутренней тени) треугольной полосой.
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

/// Заливает скруглённый прямоугольник цветом, вычисляемым для каждой вершины.
fn rounded_rect_colored(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    color_at: impl Fn(Pos2) -> Color32,
) {
    if !(rect.width().is_finite()
        && rect.height().is_finite()
        && rect.width() > 0.0
        && rect.height() > 0.0
        && rect.min.x.is_finite()
        && rect.min.y.is_finite())
    {
        return;
    }
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.center(), color_at(rect.center()));
    for point in rounded_rect_perimeter(rect, radius, ROUNDED_RECT_SEGMENTS) {
        mesh.colored_vertex(point, color_at(point));
    }
    let count = mesh.vertices.len() as u32;
    for index in 1..count {
        let next = if index + 1 < count { index + 1 } else { 1 };
        mesh.add_triangle(0, index, next);
    }
    painter.add(Shape::mesh(mesh));
}

/// Рисует текстуру в скруглённом прямоугольнике: треугольная fan-сетка с UV,
/// повторяющая форму `border-radius` изображения локации из макета.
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

/// Внутренняя тень изображения локации (`.frame-glow`: `inset 0 0 26px`):
/// кольцо между внешним периметром и периметром, сжатым на глубину тени,
/// с цветом `frame_glow_shadow` снаружи и прозрачностью к центру.
fn draw_inner_glow_shadow(painter: &Painter, rect: Rect, radius: f32, zoom: f32) {
    let p = &ATLAS_MASTER;
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let depth = (26.0 * zoom)
        .min(rect.width() * 0.45)
        .min(rect.height() * 0.45);
    if depth <= 0.0 {
        return;
    }
    let outer = rounded_rect_perimeter(rect, radius, ROUNDED_RECT_SEGMENTS);
    let inner = rounded_rect_perimeter(
        rect.shrink(depth),
        (radius - depth).max(0.0),
        ROUNDED_RECT_SEGMENTS,
    );
    if outer.len() != inner.len() {
        return;
    }
    let mut mesh = Mesh::default();
    for point in &outer {
        mesh.colored_vertex(*point, p.frame_glow_shadow);
    }
    for point in &inner {
        mesh.colored_vertex(*point, Color32::TRANSPARENT);
    }
    let count = outer.len() as u32;
    for index in 0..count {
        let next = (index + 1) % count;
        mesh.add_triangle(index, next, count + next);
        mesh.add_triangle(index, count + next, count + index);
    }
    painter.add(Shape::mesh(mesh));
}

fn circle_vertical_gradient(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    top: Color32,
    bottom: Color32,
) {
    let rect = Rect::from_center_size(center, Vec2::splat(radius * 2.0));
    rounded_rect_gradient(painter, rect, radius, 180.0, &[(0.0, top), (1.0, bottom)]);
}

/// Мягкая тень из нескольких вложенных скруглённых прямоугольников.
fn soft_shadow(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    spread: f32,
    offset: Vec2,
    alpha: f32,
    layers: usize,
) {
    if layers == 0 || !alpha.is_finite() || alpha <= 0.0 {
        return;
    }
    for layer in (1..=layers).rev() {
        let t = layer as f32 / layers as f32;
        let grow = spread * t;
        let layer_alpha = (alpha * (1.0 - t + 1.0 / layers as f32)).clamp(0.0, 1.0);
        let color = Color32::from_rgba_premultiplied(0, 0, 0, (layer_alpha * 255.0).round() as u8);
        painter.rect_filled(rect.translate(offset).expand(grow), radius + grow, color);
    }
}

fn gradient_quad(painter: &Painter, corners: [Pos2; 4], colors: [Color32; 4]) {
    let mut mesh = Mesh::default();
    for (corner, color) in corners.into_iter().zip(colors) {
        mesh.colored_vertex(corner, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
}

fn radial_glow(
    painter: &Painter,
    center: Pos2,
    radius_x: f32,
    radius_y: f32,
    color: Color32,
    segments: usize,
) {
    if segments < 3 || radius_x <= 0.0 || radius_y <= 0.0 || color.a() == 0 {
        return;
    }
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, color);
    for step in 0..=segments {
        let angle = std::f32::consts::TAU * step as f32 / segments as f32;
        let point = center + vec2(angle.cos() * radius_x, angle.sin() * radius_y);
        mesh.colored_vertex(point, Color32::TRANSPARENT);
    }
    for index in 1..=segments as u32 {
        mesh.add_triangle(0, index, index + 1);
    }
    painter.add(Shape::mesh(mesh));
}

/// Кольцо выбранного блока для верхнего оверлея.
///
/// Рисуется только снаружи прямоугольника объекта (обводки Inside у
/// расширенных контуров), поэтому не перекрывает содержимое блока и остаётся
/// видимым поверх объектов с большим `z_index`.
fn draw_selection_ring(painter: &Painter, rect: Rect, radius: f32, zoom: f32) {
    let p = &ATLAS_MASTER;
    // Мягкое свечение снаружи: 4..10 px от края блока.
    painter.rect_stroke(
        rect.expand(10.0 * zoom),
        radius + 10.0 * zoom,
        Stroke::new(6.0 * zoom, p.selection_glow),
        StrokeKind::Inside,
    );
    // Латунное кольцо: 2..4 px снаружи.
    painter.rect_stroke(
        rect.expand(4.0 * zoom),
        radius + 4.0 * zoom,
        Stroke::new(2.0 * zoom, p.accent),
        StrokeKind::Inside,
    );
    // Тёмное кольцо: 0..2 px снаружи.
    painter.rect_stroke(
        rect.expand(2.0 * zoom),
        radius + 2.0 * zoom,
        Stroke::new(2.0 * zoom, p.selection_ring_dark),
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
    gradient_quad(
        painter,
        [
            viewport.left_top(),
            viewport.right_top(),
            viewport.right_bottom(),
            viewport.left_bottom(),
        ],
        [
            p.viewport_top,
            p.viewport_top,
            p.viewport_bottom,
            p.viewport_bottom,
        ],
    );
    // Тёплое свечение слева сверху и холодное справа снизу (как radial-gradient макета).
    radial_glow(
        painter,
        pos2(
            viewport.left() + viewport.width() * 0.24,
            viewport.top() + viewport.height() * 0.06,
        ),
        1100.0 * 0.62,
        660.0 * 0.62,
        p.viewport_glow_gold,
        40,
    );
    radial_glow(
        painter,
        pos2(
            viewport.left() + viewport.width() * 0.88,
            viewport.top() + viewport.height() * 0.96,
        ),
        880.0 * 0.66,
        600.0 * 0.66,
        p.viewport_glow_mint,
        40,
    );
    draw_dot_grid(painter, viewport, view);
    draw_compass_watermark(painter, viewport);
    draw_vignette(painter, viewport, 120.0, p.vignette);
    painter.line_segment(
        [
            pos2(viewport.left(), viewport.top() + 0.5),
            pos2(viewport.right(), viewport.top() + 0.5),
        ],
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 6)),
    );
}

fn draw_dot_grid(painter: &Painter, viewport: Rect, view: ViewTransform) {
    let p = &ATLAS_MASTER;
    let zoom = view.zoom();
    let spacing = DOT_GRID_SPACING * zoom;
    if !spacing.is_finite() || spacing < 2.0 {
        return;
    }
    let [dot_r, dot_g, dot_b, dot_a] = p.dot_grid.to_srgba_unmultiplied();
    let start_x = viewport.left() + view.camera.x.rem_euclid(spacing);
    let start_y = viewport.top() + view.camera.y.rem_euclid(spacing);
    let center_x = viewport.left() + viewport.width() * 0.5;
    let center_y = viewport.top() + viewport.height() * 0.48;
    let radius_x = (viewport.width() * 0.85).max(1.0);
    let radius_y = (viewport.height() * 0.85).max(1.0);
    let mut shapes: Vec<Shape> = Vec::new();
    let mut y = start_y;
    while y <= viewport.bottom() {
        let mut x = start_x;
        while x <= viewport.right() {
            let nx = (x - center_x) / radius_x;
            let ny = (y - center_y) / radius_y;
            let distance = (nx * nx + ny * ny).sqrt();
            let mask = if distance <= 0.35 {
                1.0
            } else {
                (1.0 - 0.65 * ((distance - 0.35) / 0.65).min(1.0)).max(0.35)
            };
            let alpha = (f32::from(dot_a) * 0.72 * mask).round().clamp(0.0, 255.0) as u8;
            if alpha > 0 {
                shapes.push(Shape::circle_filled(
                    pos2(x, y),
                    1.05,
                    Color32::from_rgba_unmultiplied(dot_r, dot_g, dot_b, alpha),
                ));
            }
            x += spacing;
        }
        y += spacing;
    }
    painter.extend(shapes);
}

/// Декоративный компас-водяной знак в правом верхнем углу полотна
/// (`.compass-watermark`: 320×320 px, отступы 36/24 px, прозрачность ~.055).
fn draw_compass_watermark(painter: &Painter, viewport: Rect) {
    let p = &ATLAS_MASTER;
    let color = p.compass_watermark;
    const SIZE: f32 = 320.0;
    const VIEWBOX: f32 = 200.0;
    const RIGHT_INSET: f32 = 36.0;
    const TOP_INSET: f32 = 24.0;
    let origin = pos2(
        viewport.right() - RIGHT_INSET - SIZE,
        viewport.top() + TOP_INSET,
    );
    let scale = SIZE / VIEWBOX;
    let center = origin + vec2(100.0 * scale, 100.0 * scale);
    let point = |x: f32, y: f32| origin + vec2(x * scale, y * scale);

    // Окружности: внешняя, пунктирная средняя и внутренняя.
    painter.circle_stroke(center, 86.0 * scale, Stroke::new(1.2 * scale, color));
    let mut dashed_circle = Vec::with_capacity(65);
    for step in 0..=64 {
        let angle = std::f32::consts::TAU * step as f32 / 64.0;
        dashed_circle.push(center + vec2(angle.cos(), angle.sin()) * (68.0 * scale));
    }
    painter.extend(Shape::dashed_line(
        &dashed_circle,
        Stroke::new(0.8 * scale, color),
        3.0 * scale,
        7.0 * scale,
    ));
    painter.circle_stroke(center, 48.0 * scale, Stroke::new(0.8 * scale, color));

    // Большая четырёхлучевая звезда: заливка с fill-opacity .25 и обводка.
    let fill_color = color.gamma_multiply(0.25);
    let main_star: [[[f32; 2]; 4]; 4] = [
        [[100.0, 8.0], [114.0, 86.0], [100.0, 100.0], [86.0, 86.0]],
        [
            [100.0, 192.0],
            [114.0, 114.0],
            [100.0, 100.0],
            [86.0, 114.0],
        ],
        [[8.0, 100.0], [86.0, 86.0], [100.0, 100.0], [86.0, 114.0]],
        [
            [192.0, 100.0],
            [114.0, 86.0],
            [100.0, 100.0],
            [114.0, 114.0],
        ],
    ];
    for star in main_star {
        let points: Vec<Pos2> = star.iter().map(|&[x, y]| point(x, y)).collect();
        painter.add(Shape::convex_polygon(
            points,
            fill_color,
            Stroke::new(1.5 * scale, color),
        ));
    }

    // Малая четырёхлучевая звезда (сплошная заливка).
    let inner_star: [[[f32; 2]; 4]; 4] = [
        [[100.0, 34.0], [108.0, 92.0], [100.0, 100.0], [92.0, 92.0]],
        [
            [100.0, 166.0],
            [108.0, 108.0],
            [100.0, 100.0],
            [92.0, 108.0],
        ],
        [[34.0, 100.0], [92.0, 92.0], [100.0, 100.0], [92.0, 108.0]],
        [
            [166.0, 100.0],
            [108.0, 92.0],
            [100.0, 100.0],
            [108.0, 108.0],
        ],
    ];
    for star in inner_star {
        let points: Vec<Pos2> = star.iter().map(|&[x, y]| point(x, y)).collect();
        painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
    }

    // Восьмиконечная роза ветров (контур) и центральная точка.
    let rose = [
        [100.0, 20.0],
        [127.0, 73.0],
        [180.0, 100.0],
        [127.0, 127.0],
        [100.0, 180.0],
        [73.0, 127.0],
        [20.0, 100.0],
        [73.0, 73.0],
    ];
    let rose_points: Vec<Pos2> = rose.iter().map(|&[x, y]| point(x, y)).collect();
    painter.add(Shape::closed_line(
        rose_points,
        Stroke::new(1.0 * scale, color),
    ));
    painter.circle_filled(center, 5.0 * scale, color);
}

fn draw_vignette(painter: &Painter, viewport: Rect, depth: f32, color: Color32) {
    let clear = Color32::from_rgba_premultiplied(0, 0, 0, 0);
    let (left, top, right, bottom) = (
        viewport.left(),
        viewport.top(),
        viewport.right(),
        viewport.bottom(),
    );
    let depth = depth
        .min(viewport.width() * 0.5)
        .min(viewport.height() * 0.5)
        .max(0.0);
    if depth <= 0.0 {
        return;
    }
    gradient_quad(
        painter,
        [
            pos2(left, top),
            pos2(left + depth, top),
            pos2(left + depth, bottom),
            pos2(left, bottom),
        ],
        [color, clear, clear, color],
    );
    gradient_quad(
        painter,
        [
            pos2(right - depth, top),
            pos2(right, top),
            pos2(right, bottom),
            pos2(right - depth, bottom),
        ],
        [clear, color, color, clear],
    );
    gradient_quad(
        painter,
        [
            pos2(left, top),
            pos2(right, top),
            pos2(right, top + depth),
            pos2(left, top + depth),
        ],
        [color, color, clear, clear],
    );
    gradient_quad(
        painter,
        [
            pos2(left, bottom - depth),
            pos2(right, bottom - depth),
            pos2(right, bottom),
            pos2(left, bottom),
        ],
        [clear, clear, color, color],
    );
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
    mark: Rect,
}

fn location_plaque_layout(
    ctx: &Context,
    view: ViewTransform,
    location: &Location,
    image: Rect,
) -> PlaqueLayout {
    let p = &ATLAS_MASTER;
    let zoom = view.zoom();
    let plaque_left = image.left() + 4.0 * zoom;
    let plaque_width = (image.width() - 8.0 * zoom).max(1.0);
    let plaque_top = image.bottom() + 2.0 * zoom;
    let text_width_base = (location.width - 57.0).max(24.0);

    let title_style = TextRole::LocationTitle.style();
    let title_empty = location.title.is_empty();
    let title_text = if title_empty {
        "Название локации…"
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

    let pad_top = 9.0 * zoom;
    let title_height = title.size().y;
    let desc_height = desc
        .as_ref()
        .map_or(0.0, |galley| 2.0 * zoom + galley.size().y);
    let plaque_height = pad_top + title_height + desc_height + 9.0 * zoom;
    let rect = Rect::from_min_size(
        pos2(plaque_left, plaque_top),
        vec2(plaque_width, plaque_height),
    );
    let title_pos = pos2(rect.left() + 37.0 * zoom, rect.top() + pad_top);
    let desc_pos = pos2(title_pos.x, title_pos.y + title_height + 2.0 * zoom);
    let mark = Rect::from_min_size(
        pos2(rect.left() + 11.0 * zoom, rect.top() + 12.0 * zoom),
        Vec2::splat(20.0 * zoom),
    );
    PlaqueLayout {
        rect,
        title,
        desc,
        title_pos,
        desc_pos,
        mark,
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

    soft_shadow(
        painter,
        frame,
        frame_radius,
        26.0 * zoom,
        vec2(0.0, 12.0 * zoom),
        0.48,
        4,
    );
    soft_shadow(
        painter,
        frame,
        frame_radius,
        9.0 * zoom,
        vec2(0.0, 4.0 * zoom),
        0.36,
        2,
    );

    // Латунная рамка: диагональный градиент 140° и внутренние канты.
    let s = &p.frame_stops;
    let stops = [
        (0.0, s[0]),
        (0.22, s[1]),
        (0.48, s[2]),
        (0.76, s[3]),
        (1.0, s[4]),
    ];
    rounded_rect_gradient(painter, frame, frame_radius, 140.0, &stops);
    painter.rect_stroke(
        frame,
        frame_radius,
        Stroke::new(3.0 * zoom, p.frame_shadow_inner),
        StrokeKind::Inside,
    );
    let highlight = if visual.hovered || visual.selected {
        p.frame_highlight_hover
    } else {
        p.frame_highlight
    };
    painter.rect_stroke(
        frame,
        frame_radius,
        Stroke::new(1.0 * zoom, highlight),
        StrokeKind::Inside,
    );
    painter.rect_stroke(
        frame.shrink(3.0 * zoom),
        FRAME_INNER_RADIUS * zoom,
        Stroke::new(1.0 * zoom, p.frame_inset_border),
        StrokeKind::Inside,
    );

    // Изображение или заглушка с названием.
    painter.rect_filled(image, media_radius, p.frame_media_bg);
    if let Some(texture) = texture {
        draw_rounded_image(painter, texture, image, media_radius);
    } else {
        draw_location_placeholder(painter, image, location, zoom, placeholder_caption);
    }
    // `.frame-glow`: внутренняя тень по краям изображения и тонкий светлый кант.
    draw_inner_glow_shadow(painter, image, media_radius, zoom);
    painter.rect_stroke(
        image,
        media_radius,
        Stroke::new(1.0 * zoom, p.frame_glow_inner),
        StrokeKind::Inside,
    );
    painter.rect_stroke(
        image,
        media_radius,
        Stroke::new(1.0 * zoom, p.frame_media_ring),
        StrokeKind::Inside,
    );

    draw_frame_corners(painter, frame, zoom);

    let plaque = location_plaque_layout(ctx, view, location, image);
    draw_plaque(painter, &plaque, visual.selected, zoom);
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

fn draw_plaque(painter: &Painter, layout: &PlaqueLayout, selected: bool, zoom: f32) {
    let p = &ATLAS_MASTER;
    let radius = PLAQUE_RADIUS * zoom;
    soft_shadow(
        painter,
        layout.rect,
        radius,
        12.0 * zoom,
        vec2(0.0, 6.0 * zoom),
        0.38,
        3,
    );
    rounded_rect_gradient(
        painter,
        layout.rect,
        radius,
        180.0,
        &[(0.0, p.plaque_top), (1.0, p.plaque_bottom)],
    );
    let border = if selected {
        p.plaque_border_selected
    } else {
        p.plaque_border
    };
    painter.rect_stroke(
        layout.rect,
        radius,
        Stroke::new(1.0 * zoom, border),
        StrokeKind::Inside,
    );
    painter.rect_stroke(
        layout.rect.shrink(0.5 * zoom),
        (PLAQUE_RADIUS - 0.5).max(0.0) * zoom,
        Stroke::new(1.0 * zoom, p.plaque_highlight),
        StrokeKind::Inside,
    );
    painter.rect_filled(layout.mark, PLAQUE_MARK_RADIUS * zoom, p.plaque_mark_bg);
    painter.rect_stroke(
        layout.mark,
        PLAQUE_MARK_RADIUS * zoom,
        Stroke::new(1.0 * zoom, p.plaque_mark_border),
        StrokeKind::Inside,
    );
    draw_diamond(
        painter,
        layout.mark.center(),
        4.0 * zoom,
        p.accent,
        1.3 * zoom,
    );
    painter.galley(layout.title_pos, Arc::clone(&layout.title), p.plaque_title);
    if let Some(desc) = &layout.desc {
        painter.galley(layout.desc_pos, Arc::clone(desc), p.plaque_desc);
    }
}

fn draw_diamond(painter: &Painter, center: Pos2, half: f32, color: Color32, width: f32) {
    let points = vec![
        center + vec2(0.0, -half),
        center + vec2(half, 0.0),
        center + vec2(0.0, half),
        center + vec2(-half, 0.0),
    ];
    painter.add(Shape::closed_line(points, Stroke::new(width, color)));
}

fn draw_frame_corners(painter: &Painter, frame: Rect, zoom: f32) {
    let p = &ATLAS_MASTER;
    let inset = 2.0 * zoom;
    let length = 15.0 * zoom;
    let width = 1.5 * zoom;
    let corners = [
        (
            pos2(frame.left() + inset, frame.top() + inset),
            vec2(length, 0.0),
            vec2(0.0, length),
        ),
        (
            pos2(frame.right() - inset, frame.top() + inset),
            vec2(-length, 0.0),
            vec2(0.0, length),
        ),
        (
            pos2(frame.left() + inset, frame.bottom() - inset),
            vec2(length, 0.0),
            vec2(0.0, -length),
        ),
        (
            pos2(frame.right() - inset, frame.bottom() - inset),
            vec2(-length, 0.0),
            vec2(0.0, -length),
        ),
    ];
    for (corner, horizontal, vertical) in corners {
        let shadow = vec2(0.0, 1.0 * zoom);
        for (offset, color) in [
            (shadow, p.frame_corner_shadow),
            (Vec2::ZERO, p.frame_corner),
        ] {
            let origin = corner + offset;
            painter.line_segment([origin, origin + horizontal], Stroke::new(width, color));
            painter.line_segment([origin, origin + vertical], Stroke::new(width, color));
        }
    }
}

// ----------------------------------------------------------------------
// Заметки
// ----------------------------------------------------------------------

const NOTE_PAD_X: f32 = 14.0;
const NOTE_PAD_TOP: f32 = 12.0;
const NOTE_PAD_BOTTOM: f32 = 10.0;
const NOTE_HEAD_HEIGHT: f32 = 24.0;
const NOTE_HEAD_GAP: f32 = 5.0;
const NOTE_TITLE_PAD_Y: f32 = 1.0;
const NOTE_TITLE_MARGIN_BOTTOM: f32 = 2.0;
const NOTE_BODY_PAD_Y: f32 = 3.0;
const NOTE_FOOTER_MARGIN_TOP: f32 = 8.0;
const NOTE_FOOTER_PAD_TOP: f32 = 7.0;
const NOTE_FOOTER_BORDER: f32 = 1.0;
const NOTE_TEXT_WIDTH: f32 = NOTE_WIDTH - NOTE_PAD_X * 2.0;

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

fn note_chrome_height() -> f32 {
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

fn note_total_height(ctx: &Context, note: &Note, zoom: f32) -> f32 {
    note_chrome_height() * zoom + note_body_box_height(ctx, note, zoom)
}

fn note_card_screen_rect(ctx: &Context, view: ViewTransform, note: &Note) -> Rect {
    let height = note_total_height(ctx, note, view.zoom());
    Rect::from_min_size(
        view.pos([note.x, note.y]),
        vec2(NOTE_WIDTH * view.zoom(), height),
    )
}

fn draw_note(
    painter: &Painter,
    view: ViewTransform,
    note: &Note,
    attached_title: Option<&str>,
    visual: BlockVisual,
) {
    let colors = palette::note_colors(note.tone);
    let meta = palette::note_meta(note.tone);
    let zoom = view.zoom();
    let ctx = painter.ctx();
    let rect = note_card_screen_rect(ctx, view, note);
    let radius = NOTE_RADIUS * zoom;
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }

    soft_shadow(
        painter,
        rect,
        radius,
        22.0 * zoom,
        vec2(0.0, 10.0 * zoom),
        if visual.hovered { 0.5 } else { 0.44 },
        4,
    );

    // Градиент 155° + тёплый блик в правом верхнем углу.
    let [glow_r, glow_g, glow_b, glow_a] = colors.glow.to_srgba_unmultiplied();
    let glow_rgb = Color32::from_rgb(glow_r, glow_g, glow_b);
    let glow_alpha = f32::from(glow_a) / 255.0;
    let radius_x = (rect.width() * 1.2).max(1.0);
    let radius_y = (rect.height() * 0.9).max(1.0);
    rounded_rect_colored(painter, rect, radius, |pos| {
        let base = gradient_color(
            &[(0.0, colors.bg_top), (1.0, colors.bg_bottom)],
            css_gradient_t(rect, pos, 155.0),
        );
        let dx = (pos.x - rect.right()) / radius_x;
        let dy = (pos.y - rect.top()) / radius_y;
        let distance = (dx * dx + dy * dy).sqrt();
        let factor = (1.0 - distance / 0.55).clamp(0.0, 1.0);
        if factor <= 0.0 {
            base
        } else {
            blend_opaque(base, glow_rgb, glow_alpha * factor)
        }
    });
    painter.line_segment(
        [
            pos2(rect.left() + radius, rect.top() + 0.5 * zoom),
            pos2(rect.right() - radius, rect.top() + 0.5 * zoom),
        ],
        Stroke::new(1.0 * zoom, colors.top_highlight),
    );
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0 * zoom, colors.border),
        StrokeKind::Inside,
    );
    if colors.inner_border.a() > 0 {
        painter.rect_stroke(
            rect.shrink(5.0 * zoom),
            (NOTE_RADIUS - 5.0).max(0.0) * zoom,
            Stroke::new(1.0 * zoom, colors.inner_border),
            StrokeKind::Inside,
        );
    }

    let content_left = rect.left() + NOTE_PAD_X * zoom;
    let content_right = rect.right() - NOTE_PAD_X * zoom;
    let head_top = rect.top() + NOTE_PAD_TOP * zoom;
    let head_center_y = head_top + NOTE_HEAD_HEIGHT * 0.5 * zoom;

    // Головка: ручка-точилка и надзаголовок тональности.
    let grip_center = pos2(
        rect.left() + (NOTE_PAD_X - 6.0 + 12.5) * zoom,
        head_center_y,
    );
    draw_grip(painter, grip_center, zoom, colors.ink.gamma_multiply(0.5));
    let kicker = text::layout_text(
        ctx,
        meta.kicker,
        TextRole::NoteKicker.style(),
        zoom,
        colors.muted,
        TextWrap::none(),
    );
    let kicker_pos = pos2(
        rect.left() + 40.0 * zoom,
        head_center_y - kicker.size().y * 0.5,
    );
    painter.galley(kicker_pos, kicker, colors.muted);

    // Заголовок (одна строка с многоточием).
    let title_style = TextRole::NoteTitle.style();
    let title_box_top = head_top + (NOTE_HEAD_HEIGHT + NOTE_HEAD_GAP) * zoom;
    let title_box_height =
        (title_style.base_size * title_style.line_height + 2.0 * NOTE_TITLE_PAD_Y) * zoom;
    let title_pos = pos2(content_left, title_box_top + NOTE_TITLE_PAD_Y * zoom);
    let title_empty = note.title.is_empty();
    let title_text = if title_empty {
        "Заголовок заметки…"
    } else {
        note.title.as_str()
    };
    let title_color = if title_empty {
        colors.muted.gamma_multiply(0.8)
    } else {
        colors.ink
    };
    let title = text::layout_text(
        ctx,
        title_text,
        title_style,
        zoom,
        title_color,
        TextWrap {
            max_width: NOTE_TEXT_WIDTH,
            max_lines: Some(1),
            break_anywhere: true,
        },
    );
    painter.galley(title_pos, title, title_color);

    // Текст заметки (автовысота, минимум 44 px в базовых точках).
    let body_top = title_box_top + title_box_height + NOTE_TITLE_MARGIN_BOTTOM * zoom;
    let body_box_height = note_body_box_height(ctx, note, zoom);
    let body_pos = pos2(content_left, body_top + NOTE_BODY_PAD_Y * zoom);
    if note.text.is_empty() {
        let placeholder_color = colors.muted.gamma_multiply(0.8);
        let placeholder = text::layout_text(
            ctx,
            "Добавьте описание…",
            TextRole::NoteBody.style(),
            zoom,
            placeholder_color,
            TextWrap {
                max_width: NOTE_TEXT_WIDTH,
                max_lines: Some(1),
                break_anywhere: true,
            },
        );
        painter.galley(body_pos, placeholder, placeholder_color);
    } else {
        let body = text::layout_text(
            ctx,
            &note.text,
            TextRole::NoteBody.style(),
            zoom,
            colors.ink,
            TextWrap {
                max_width: NOTE_TEXT_WIDTH,
                max_lines: None,
                break_anywhere: true,
            },
        );
        painter.galley(body_pos, body, colors.ink);
    }

    // Подвал: разделитель, индикатор привязки/подсказка и название тона.
    let footer_top = body_top + body_box_height + NOTE_FOOTER_MARGIN_TOP * zoom;
    painter.line_segment(
        [
            pos2(content_left, footer_top),
            pos2(content_right, footer_top),
        ],
        Stroke::new(1.0 * zoom, colors.foot_line),
    );
    let footer_style = TextRole::NoteFooter.style();
    let footer_height = footer_style.base_size * footer_style.line_height * zoom;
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

    let left_limit = content_right - tone_width - 8.0 * zoom;
    if let Some(location_title) = attached_title {
        let icon_size = 11.0 * zoom;
        let icon_center = pos2(content_left + icon_size * 0.5, footer_center_y);
        draw_pin_icon(painter, icon_center, icon_size, colors.muted);
        let text_left = content_left + icon_size + 4.0 * zoom;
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
        let icon_size = 10.0 * zoom;
        let icon_center = pos2(content_left + icon_size * 0.5, footer_center_y);
        draw_edit_icon(painter, icon_center, icon_size, colors.muted);
        let text_left = content_left + icon_size + 4.0 * zoom;
        let hint = text::layout_text(
            ctx,
            "правится здесь",
            footer_style,
            zoom,
            colors.muted,
            TextWrap::none(),
        );
        painter.galley(pos2(text_left, footer_text_top), hint, colors.muted);
    }
}

fn draw_grip(painter: &Painter, center: Pos2, zoom: f32, color: Color32) {
    for column in [-2.0_f32, 2.0] {
        for row in [-4.0_f32, 0.0, 4.0] {
            painter.circle_filled(center + vec2(column * zoom, row * zoom), 1.15 * zoom, color);
        }
    }
}

fn draw_edit_icon(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let width = (size * 0.14).max(1.0);
    let stroke = Stroke::new(width, color);
    painter.line_segment(
        [
            center + vec2(-size * 0.32, size * 0.28),
            center + vec2(size * 0.32, -size * 0.36),
        ],
        stroke,
    );
    painter.line_segment(
        [
            center + vec2(-size * 0.30, size * 0.42),
            center + vec2(size * 0.18, size * 0.42),
        ],
        Stroke::new(width * 0.8, color),
    );
}

fn draw_pin_icon(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let width = (size * 0.14).max(1.0);
    let stroke = Stroke::new(width, color);
    let head = pos2(center.x, center.y - size * 0.16);
    let radius = size * 0.28;
    painter.circle_stroke(head, radius, stroke);
    painter.circle_filled(head, size * 0.09, color);
    let tip = pos2(center.x, center.y + size * 0.5);
    painter.line_segment(
        [pos2(head.x - radius * 0.85, head.y + radius * 0.55), tip],
        stroke,
    );
    painter.line_segment(
        [pos2(head.x + radius * 0.85, head.y + radius * 0.55), tip],
        stroke,
    );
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

    let world_points = geometry.flatten(0.35);
    let screen_points: Vec<Pos2> = world_points.iter().map(|&point| view.pos(point)).collect();
    if screen_points.len() >= 2 {
        let (casing_width, core_width): (f32, f32) = match path.kind {
            PathKind::Road => (7.6, 3.1),
            PathKind::Trail => (6.4, 2.3),
            PathKind::Secret => (7.6, 3.7),
        };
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
    let rect = Rect::from_center_size(center, vec2(width, height));
    let radius = height * 0.5;
    if width <= 0.0 || height <= 0.0 {
        return;
    }

    let shadow_alpha = if visual.dimmed { 0.16 } else { 0.4 };
    soft_shadow(
        painter,
        rect,
        radius,
        10.0 * zoom,
        vec2(0.0, 3.0 * zoom),
        shadow_alpha,
        3,
    );
    if active {
        let ring = if path.kind == PathKind::Secret {
            p.label_ring_secret
        } else {
            p.label_ring
        };
        painter.rect_filled(rect.expand(3.0 * zoom), radius + 3.0 * zoom, dim(ring));
    }
    let background = if active {
        p.label_bg_selected
    } else {
        p.label_bg
    };
    painter.rect_filled(rect, radius, dim(background));
    let border = if active || visual.hovered {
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

    // Точка-маркер вида пути (у тайной тропы — ромб).
    let dot_center = pos2(left + 12.0 * zoom, middle_y);
    let dot_color = dim(colors.base);
    if path.kind == PathKind::Secret {
        let half = 3.2 * zoom;
        let points = vec![
            dot_center + vec2(0.0, -half),
            dot_center + vec2(half, 0.0),
            dot_center + vec2(0.0, half),
            dot_center + vec2(-half, 0.0),
        ];
        painter.add(Shape::convex_polygon(points, dot_color, Stroke::NONE));
    } else {
        painter.circle_stroke(
            dot_center,
            4.2 * zoom,
            Stroke::new(1.8 * zoom, dim(with_alpha(colors.base, 56))),
        );
        painter.circle_filled(dot_center, 3.0 * zoom, dot_color);
    }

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
    let name_pos = pos2(left + 28.0 * zoom, middle_y - name_galley.size().y * 0.5);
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
        dim(p.muted)
    } else {
        dim(colors.bright)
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
    let duration_pos = pos2(
        left + (44.0 + name_width) * zoom,
        middle_y - duration_galley.size().y * 0.5,
    );
    painter.galley(duration_pos, duration_galley, duration_color);
}

// ----------------------------------------------------------------------
// Черновик пути, waypoint-маркеры, якоря, ручки ресайза
// ----------------------------------------------------------------------

fn draw_draft(painter: &Painter, view: ViewTransform, project: &Project, draft: &DraftPath) {
    let p = &ATLAS_MASTER;
    let zoom = view.zoom();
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
        Stroke::new(6.4 * zoom, p.path_draft_casing),
    );
    let dashes = Shape::dashed_line(
        &screen_points,
        Stroke::new(2.3 * zoom, p.path_draft_core),
        3.0 * zoom,
        8.0 * zoom,
    );
    painter.extend(dashes);
    let tip = view.pos(target);
    painter.circle_filled(tip, 5.0 * zoom, p.path_draft_tip);
    painter.circle_stroke(
        tip,
        5.0 * zoom,
        Stroke::new(2.4 * zoom, p.path_draft_tip_stroke),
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
    painter.circle_filled(
        center + vec2(0.0, 2.0 * zoom),
        radius + 2.0 * zoom,
        Color32::from_rgba_premultiplied(0, 0, 0, 100),
    );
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
        2.2 * zoom,
        if hovered {
            p.waypoint_hover_dot
        } else {
            p.waypoint_dot
        },
    );
}

fn draw_anchors(
    painter: &Painter,
    view: ViewTransform,
    project: &Project,
    overlay: &CanvasOverlay,
    info: &mut CanvasFrameInfo,
) {
    let zoom = view.zoom();
    for location in &project.locations {
        for anchor in &location.anchors {
            let selected = overlay.selected_anchor.as_ref() == Some(&anchor.id);
            let draft_source = overlay
                .draft
                .as_ref()
                .is_some_and(|draft| draft.from == anchor.id);
            let hovered = overlay.hover_anchor.as_ref() == Some(&anchor.id) && !draft_source;
            let center = view.pos(anchor_world_pos(location, anchor));
            draw_anchor(
                painter,
                center,
                zoom,
                AnchorVisual {
                    selected,
                    hovered,
                    draft_source,
                },
            );
            info.anchors_drawn += 1;
        }
    }
}

fn draw_anchor(painter: &Painter, center: Pos2, zoom: f32, visual: AnchorVisual) {
    let p = &ATLAS_MASTER;
    let base_radius = ANCHOR_RADIUS * zoom;
    let hovered = visual.hovered && !visual.selected && !visual.draft_source;
    let radius = if hovered {
        base_radius * 1.16
    } else {
        base_radius
    };
    if visual.selected || visual.draft_source {
        painter.circle_filled(center, radius + 10.0 * zoom, with_alpha(p.accent, 34));
        painter.circle_filled(center, radius + 5.0 * zoom, p.anchor_selected_ring_inner);
        painter.circle_filled(center, radius + 3.0 * zoom, p.anchor_selected_ring_outer);
        circle_vertical_gradient(
            painter,
            center,
            radius,
            p.anchor_selected_top,
            p.anchor_selected_bottom,
        );
        painter.circle_stroke(
            center,
            radius,
            Stroke::new(1.0 * zoom, p.anchor_selected_border),
        );
        painter.circle_filled(center, ANCHOR_DOT_RADIUS * zoom, p.anchor_selected_dot);
    } else {
        painter.circle_filled(
            center + vec2(0.0, 3.0 * zoom),
            radius + 1.0 * zoom,
            Color32::from_rgba_premultiplied(0, 0, 0, 110),
        );
        let (background, border, dot, ring, glow) = if hovered {
            (
                p.anchor_hover_bg,
                p.anchor_hover_border,
                p.anchor_hover_dot,
                p.anchor_hover_ring,
                p.anchor_hover_glow,
            )
        } else {
            (
                p.anchor_bg,
                p.anchor_border,
                p.anchor_dot,
                p.anchor_dot_halo,
                Color32::TRANSPARENT,
            )
        };
        if hovered {
            painter.circle_stroke(center, radius + 2.0 * zoom, Stroke::new(4.0 * zoom, ring));
        }
        painter.circle_filled(center, radius, background);
        painter.circle_stroke(center, radius, Stroke::new(1.0 * zoom, border));
        painter.circle_stroke(
            center,
            (radius - 2.5 * zoom).max(1.0),
            Stroke::new(2.0 * zoom, p.anchor_inner_ring),
        );
        painter.circle_stroke(
            center,
            ANCHOR_DOT_RADIUS * zoom + 1.5 * zoom,
            Stroke::new(1.5 * zoom, ring),
        );
        painter.circle_filled(center, ANCHOR_DOT_RADIUS * zoom, dot);
        if hovered {
            painter.circle_stroke(
                center,
                ANCHOR_DOT_RADIUS * zoom + 2.5 * zoom,
                Stroke::new(1.0 * zoom, glow),
            );
        }
    }
}

fn draw_resize_handles(
    painter: &Painter,
    view: ViewTransform,
    project: &Project,
    overlay: &CanvasOverlay,
) {
    if !overlay.show_resize_handles {
        return;
    }
    let zoom = view.zoom();
    for location in &project.locations {
        if overlay.selected_locations.contains(&location.id) {
            let hovered = overlay.hover_resize_handle.as_ref() == Some(&location.id);
            let center = view.pos(resize_handle_center(location));
            draw_resize_handle(painter, center, zoom, hovered);
        }
    }
}

fn draw_resize_handle(painter: &Painter, center: Pos2, zoom: f32, hovered: bool) {
    let p = &ATLAS_MASTER;
    let radius = RESIZE_HANDLE_RADIUS * zoom;
    painter.circle_filled(
        center + vec2(0.0, 4.0 * zoom),
        radius + 4.0 * zoom,
        Color32::from_rgba_premultiplied(0, 0, 0, 90),
    );
    painter.circle_filled(center, radius + 3.0 * zoom, p.resize_ring);
    let (top, bottom, border, icon) = if hovered {
        (
            p.resize_hover_top,
            p.resize_hover_bottom,
            p.accent_bright,
            p.resize_hover_icon,
        )
    } else {
        (
            p.resize_top,
            p.resize_bottom,
            p.resize_border,
            p.resize_icon,
        )
    };
    circle_vertical_gradient(painter, center, radius, top, bottom);
    painter.circle_stroke(center, radius, Stroke::new(1.0 * zoom, border));
    let stroke = Stroke::new((1.4 * zoom).max(1.0), icon);
    let reach = 3.4 * zoom;
    let tip = 2.4 * zoom;
    painter.line_segment(
        [center + vec2(-reach, reach), center + vec2(reach, -reach)],
        stroke,
    );
    let top_right = center + vec2(reach, -reach);
    painter.line_segment([top_right, top_right + vec2(-tip, 0.0)], stroke);
    painter.line_segment([top_right, top_right + vec2(0.0, tip)], stroke);
    let bottom_left = center + vec2(-reach, reach);
    painter.line_segment([bottom_left, bottom_left + vec2(tip, 0.0)], stroke);
    painter.line_segment([bottom_left, bottom_left + vec2(0.0, -tip)], stroke);
}

/// Кольца выбранных локаций и заметок для верхнего оверлея: рисуются после
/// цикла по `zIndex`, поэтому не перекрываются объектами с большим слоем.
fn draw_selected_block_rings(
    painter: &Painter,
    ctx: &Context,
    view: ViewTransform,
    project: &Project,
    overlay: &CanvasOverlay,
) {
    let zoom = view.zoom();
    for location in &project.locations {
        if overlay.selected_locations.contains(&location.id) {
            let frame = view.rect(location_frame_rect(location));
            draw_selection_ring(painter, frame, FRAME_RADIUS * zoom, zoom);
        }
    }
    for note in &project.notes {
        if overlay.selected_notes.contains(&note.id) {
            let rect = note_card_screen_rect(ctx, view, note);
            draw_selection_ring(painter, rect, NOTE_RADIUS * zoom, zoom);
        }
    }
}

/// Свечение выбранного пути и путей подсвеченного маршрута для верхнего
/// оверлея. Цвет свечения вычисляется по виду пути (`path_colors(kind)`):
/// яркий тон для маршрута и основной тон для одиночного выбора; приглушённые
/// пути маршрута свечения не получают.
fn draw_selected_path_glows(
    painter: &Painter,
    view: ViewTransform,
    project: &Project,
    overlay: &CanvasOverlay,
    route_highlight: Option<&HashSet<PathId>>,
    geometries: &HashMap<PathId, PathGeometry>,
) {
    let zoom = view.zoom();
    let route_active = route_highlight.is_some_and(|set| !set.is_empty());
    for path in &project.paths {
        let highlighted = route_highlight.is_some_and(|set| set.contains(&path.id));
        let selected = overlay.selected_path.as_ref() == Some(&path.id);
        let active = selected || highlighted;
        let dimmed = route_active && !highlighted;
        if !active || dimmed {
            continue;
        }
        let Some(geometry) = geometries.get(&path.id) else {
            continue;
        };
        let world_points = geometry.flatten(0.35);
        let screen_points: Vec<Pos2> = world_points.iter().map(|&point| view.pos(point)).collect();
        if screen_points.len() < 2 {
            continue;
        }
        let colors = palette::path_colors(path.kind);
        let glow_color = if highlighted {
            with_alpha(colors.bright, 92)
        } else {
            with_alpha(colors.base, 51)
        };
        painter.line(screen_points, Stroke::new(15.0 * zoom, glow_color));
    }
}

// ----------------------------------------------------------------------
// Группы, мультивыделение, marquee
// ----------------------------------------------------------------------

fn draw_group_frames(
    painter: &Painter,
    ctx: &Context,
    view: ViewTransform,
    project: &Project,
    overlay: &CanvasOverlay,
    viewport: Rect,
    info: &mut CanvasFrameInfo,
) {
    let p = &ATLAS_MASTER;
    let zoom = view.zoom();

    if let Some(group_id) = &overlay.selected_group
        && let Some(group) = project.groups.iter().find(|group| &group.id == group_id)
    {
        let mut bounds: Option<Rect> = None;
        for location in &project.locations {
            if location.group_id.as_ref() == Some(group_id) {
                bounds = union_opt(bounds, location_card_screen_rect(ctx, view, location));
            }
        }
        for note in &project.notes {
            if note.group_id.as_ref() == Some(group_id) {
                bounds = union_opt(bounds, note_card_screen_rect(ctx, view, note));
            }
        }
        if let Some(bounds) = bounds {
            let frame = bounds.expand(GROUP_FRAME_PAD * zoom);
            let radius = GROUP_FRAME_RADIUS * zoom;
            painter.rect_filled(frame, radius, palette::group_soft(group.color));
            painter.rect_stroke(
                frame,
                radius,
                Stroke::new(1.5 * zoom, palette::group_border(group.color)),
                StrokeKind::Inside,
            );
            let accent = palette::group_bright(group.color);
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
                accent,
                TextWrap::none(),
            );
            let pad_x = 7.0 * zoom;
            let pad_y = 4.0 * zoom;
            let badge_size = vec2(label.size().x + pad_x * 2.0, label.size().y + pad_y * 2.0);
            let mut badge_pos = pos2(frame.left(), frame.top() - badge_size.y - 4.0 * zoom);
            if badge_pos.y < viewport.top() + 2.0 {
                badge_pos.y = frame.top() + 4.0 * zoom;
            }
            if badge_pos.x < viewport.left() + 2.0 {
                badge_pos.x = viewport.left() + 2.0;
            }
            let badge = Rect::from_min_size(badge_pos, badge_size);
            painter.rect_filled(badge, 7.0 * zoom, p.label_bg);
            painter.rect_stroke(
                badge,
                7.0 * zoom,
                Stroke::new(1.0 * zoom, palette::group_border(group.color)),
                StrokeKind::Inside,
            );
            painter.galley(badge_pos + vec2(pad_x, pad_y), label, accent);
            info.group_frames_drawn += 1;
        }
    }

    if overlay.multi_select {
        let mut bounds: Option<Rect> = None;
        for location in &project.locations {
            if overlay.selected_locations.contains(&location.id) {
                bounds = union_opt(bounds, location_card_screen_rect(ctx, view, location));
            }
        }
        for note in &project.notes {
            if overlay.selected_notes.contains(&note.id) {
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
                Stroke::new(1.5 * zoom, p.multi_select_border),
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
