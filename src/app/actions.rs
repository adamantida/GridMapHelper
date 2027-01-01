//! Команды состояния атласа: локации, точки, пути, заметки, слои, привязка, группы,
//! транзакции перетаскивания и inline-редактирование.
//!
//! Каждая изменяющая команда записывает одну операцию в `History` (если проект изменился)
//! и не трогает `AssetStore` и камеру; подсветка маршрута лишь очищается от удалённых
//! путей. `Project` — единственное изменяемое доменное состояние.

use std::collections::HashSet;

use thiserror::Error;

use crate::geometry::{
    DEFAULT_BEND, anchor_world_pos_by_id, default_waypoints, find_anchor, note_height, note_width,
};
use crate::model::*;

use super::state::{
    BlockRef, DragKind, DragSession, InlineEdit, InlineTarget, Selection, Tool, block_exists,
    group_members,
};
use super::tab::AtlasTab;

/// Минимальная ширина локации при ресайзе (как в макете).
pub const MIN_LOCATION_WIDTH: f32 = 180.0;

/// Максимальная ширина локации при ресайзе (как в макете).
pub const MAX_LOCATION_WIDTH: f32 = 760.0;

/// Порядок цветов новых групп по кругу.
pub const GROUP_COLOR_CYCLE: [GroupColor; 6] = [
    GroupColor::Gold,
    GroupColor::Mint,
    GroupColor::Rose,
    GroupColor::Sky,
    GroupColor::Violet,
    GroupColor::Slate,
];

/// Ошибки добавления пути.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PathError {
    /// Точка привязки не найдена в проекте.
    #[error("точка привязки не найдена")]
    AnchorNotFound(AnchorId),
    /// Начальная и конечная точки совпадают.
    #[error("начальная и конечная точки совпадают")]
    SameAnchor,
    /// Путь между этой парой точек уже существует (в любом направлении).
    #[error("эти точки уже соединены путём")]
    Duplicate,
    /// Достигнут лимит числа путей в атласе (`MAX_PATHS`).
    #[error("достигнут лимит числа путей в атласе")]
    TooManyPaths,
}

/// Ошибки группировки блоков.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum GroupError {
    /// Для группы нужно не менее двух блоков.
    #[error("для группы нужно не менее двух блоков")]
    TooFewBlocks,
    /// Блок не найден в проекте.
    #[error("блок не найден")]
    BlockNotFound(BlockRef),
    /// Достигнут лимит числа групп в атласе (`MAX_GROUPS`).
    #[error("достигнут лимит числа групп в атласе")]
    TooManyGroups,
}

/// Ссылка на объект, участвующий в сортировке слоёв.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LayerRef {
    /// Локация.
    Location(LocationId),
    /// Заметка.
    Note(NoteId),
    /// Путь.
    Path(PathId),
}

/// Команда изменения слоя выбранных объектов.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ZOrderCommand {
    /// Наверх (поверх всех).
    BringToFront,
    /// На один шаг выше.
    BringForward,
    /// На один шаг ниже.
    SendBackward,
    /// Вниз (под всеми).
    SendToBack,
}

/// Эффективный порядок отрисовки: по возрастанию `z_index`; при равенстве — локации,
/// затем заметки, затем пути в порядке массива. Ключ порядка — [`layer_sort_key`].
pub fn layer_order(project: &Project) -> Vec<LayerRef> {
    let mut entries: Vec<((i32, u8, usize), LayerRef)> = Vec::new();
    for (index, location) in project.locations.iter().enumerate() {
        entries.push((
            layer_sort_key(location.z_index, LayerKind::Location, index),
            LayerRef::Location(location.id.clone()),
        ));
    }
    for (index, note) in project.notes.iter().enumerate() {
        entries.push((
            layer_sort_key(note.z_index, LayerKind::Note, index),
            LayerRef::Note(note.id.clone()),
        ));
    }
    for (index, path) in project.paths.iter().enumerate() {
        entries.push((
            layer_sort_key(path.z_index, LayerKind::Path, index),
            LayerRef::Path(path.id.clone()),
        ));
    }
    entries.sort_by_key(|(key, _)| *key);
    entries.into_iter().map(|(_, layer)| layer).collect()
}

/// Применяет команду слоя к текущему выделению (`AtlasTab::selection`).
///
/// Объект, группа или множество блоков перемещаются как единый блок с сохранением
/// относительного порядка; `z_index` всех объектов нормализуется в плотный диапазон
/// `0..N`. Одна команда — одна запись истории; если порядок не изменился, возвращает
/// `false` и историю не трогает.
pub fn apply_z_order(tab: &mut AtlasTab, command: ZOrderCommand) -> bool {
    let order = layer_order(&tab.project);
    let targets = selected_layer_refs(tab);
    if targets.is_empty() {
        return false;
    }
    let mut selected = Vec::new();
    let mut unselected = Vec::new();
    let mut before_first_selected = 0usize;
    let mut seen_selected = false;
    for layer in &order {
        if targets.contains(layer) {
            if !seen_selected {
                before_first_selected = unselected.len();
                seen_selected = true;
            }
            selected.push(layer.clone());
        } else {
            unselected.push(layer.clone());
        }
    }
    if selected.is_empty() {
        return false;
    }
    let new_position = match command {
        ZOrderCommand::BringToFront => unselected.len(),
        ZOrderCommand::SendToBack => 0,
        ZOrderCommand::BringForward => (before_first_selected + 1).min(unselected.len()),
        ZOrderCommand::SendBackward => before_first_selected.saturating_sub(1),
    };
    let mut new_order = Vec::with_capacity(order.len());
    for layer in &unselected[..new_position] {
        new_order.push(layer.clone());
    }
    for layer in &selected {
        new_order.push(layer.clone());
    }
    for layer in &unselected[new_position..] {
        new_order.push(layer.clone());
    }
    if new_order == order {
        return false;
    }
    let before = tab.project.clone();
    for (rank, layer) in new_order.iter().enumerate() {
        let z_index = i32::try_from(rank).unwrap_or(i32::MAX);
        match layer {
            LayerRef::Location(id) => {
                if let Some(location) = find_location_mut(&mut tab.project, id) {
                    location.z_index = z_index;
                }
            }
            LayerRef::Note(id) => {
                if let Some(note) = find_note_mut(&mut tab.project, id) {
                    note.z_index = z_index;
                }
            }
            LayerRef::Path(id) => {
                if let Some(path) = find_path_mut(&mut tab.project, id) {
                    path.z_index = z_index;
                }
            }
        }
    }
    tab.history.record(before, &tab.project)
}

/// Поднимает выбранный объект (группу или множество) наверх как единый блок.
pub fn bring_to_front(tab: &mut AtlasTab) -> bool {
    apply_z_order(tab, ZOrderCommand::BringToFront)
}

/// Поднимает выбранный объект на один шаг выше.
pub fn bring_forward(tab: &mut AtlasTab) -> bool {
    apply_z_order(tab, ZOrderCommand::BringForward)
}

/// Опускает выбранный объект на один шаг ниже.
pub fn send_backward(tab: &mut AtlasTab) -> bool {
    apply_z_order(tab, ZOrderCommand::SendBackward)
}

/// Опускает выбранный объект (группу или множество) вниз как единый блок.
pub fn send_to_back(tab: &mut AtlasTab) -> bool {
    apply_z_order(tab, ZOrderCommand::SendToBack)
}

/// Добавляет локацию; возвращает её идентификатор.
///
/// Заголовок — `title` (обрезается до `MAX_TITLE_CHARS` символов), описание пустое, слой
/// `DEFAULT_BLOCK_Z`. Ширина ограничивается `[MIN_LOCATION_WIDTH, MAX_LOCATION_WIDTH]`,
/// неконечные координаты заменяются нулём, неконечный или неположительный `aspect` —
/// единицей. Новая локация становится выделенной. Если в атласе уже `MAX_LOCATIONS`
/// локаций, возвращает `None` без изменения проекта и истории.
pub fn add_location(
    tab: &mut AtlasTab,
    title: impl Into<String>,
    image: AssetId,
    x: f32,
    y: f32,
    width: f32,
    aspect: f32,
) -> Option<LocationId> {
    if tab.project.locations.len() >= MAX_LOCATIONS {
        return None;
    }
    let title = clamp_text(title, MAX_TITLE_CHARS);
    let id = LocationId(new_id("loc"));
    let location = Location {
        id: id.clone(),
        title,
        description: String::new(),
        image,
        x: finite_or_zero(x),
        y: finite_or_zero(y),
        width: clamp_width(width),
        aspect: sanitize_aspect(aspect),
        anchors: Vec::new(),
        z_index: DEFAULT_BLOCK_Z,
        group_id: None,
    };
    let before = tab.project.clone();
    tab.project.locations.push(location);
    tab.history.record(before, &tab.project);
    tab.selection = Selection::Location(id.clone());
    Some(id)
}

/// Меняет название проекта (кампании).
///
/// Название обрезается до `MAX_TITLE_CHARS` символов; при изменении пишется одна
/// запись истории. Пустое название допустимо — в интерфейсе оно показывается как
/// «Без названия». Возвращает `true`, если проект изменился.
pub fn set_project_title(tab: &mut AtlasTab, title: impl Into<String>) -> bool {
    let title = clamp_text(title, MAX_TITLE_CHARS);
    if tab.project.title == title {
        return false;
    }
    let before = tab.project.clone();
    tab.project.title = title;
    tab.history.record(before, &tab.project)
}

/// Удаляет локацию каскадно: её точки и все связанные с ними пути; прикреплённые
/// заметки открепляются и сохраняются на месте. Опустевшие группы удаляются.
/// Ассеты не удаляются — Undo возвращает карточку с картинкой.
pub fn delete_location(tab: &mut AtlasTab, location_id: &LocationId) -> bool {
    let Some(location) = find_location(&tab.project, location_id) else {
        return false;
    };
    let mut anchor_ids: HashSet<AnchorId> = HashSet::new();
    for anchor in &location.anchors {
        anchor_ids.insert(anchor.id.clone());
    }
    let before = tab.project.clone();
    let Project {
        locations,
        paths,
        notes,
        groups,
        ..
    } = &mut tab.project;
    locations.retain(|item| &item.id != location_id);
    paths.retain(|path| !path_uses_anchor(path, &anchor_ids));
    for note in &mut *notes {
        let attached_here = match &note.attachment {
            Some(attachment) => &attachment.location_id == location_id,
            None => false,
        };
        if attached_here {
            note.attachment = None;
        }
    }
    remove_empty_groups(groups, locations, notes);
    tab.history.record(before, &tab.project);
    tab.normalize_selection();
    tab.prune_route_highlight();
    true
}

/// Переименовывает локацию.
pub fn set_location_title(
    tab: &mut AtlasTab,
    location_id: &LocationId,
    title: impl Into<String>,
) -> bool {
    let title = clamp_text(title, MAX_TITLE_CHARS);
    let Some(location) = find_location(&tab.project, location_id) else {
        return false;
    };
    if location.title == title {
        return false;
    }
    let before = tab.project.clone();
    if let Some(location) = find_location_mut(&mut tab.project, location_id) {
        location.title = title;
    }
    tab.history.record(before, &tab.project)
}

/// Меняет описание локации.
pub fn set_location_description(
    tab: &mut AtlasTab,
    location_id: &LocationId,
    description: impl Into<String>,
) -> bool {
    let description = clamp_text(description, MAX_TEXT_CHARS);
    let Some(location) = find_location(&tab.project, location_id) else {
        return false;
    };
    if location.description == description {
        return false;
    }
    let before = tab.project.clone();
    if let Some(location) = find_location_mut(&mut tab.project, location_id) {
        location.description = description;
    }
    tab.history.record(before, &tab.project)
}

/// Задаёт абсолютную позицию локации; прикреплённые заметки следуют за ней.
pub fn set_location_position(tab: &mut AtlasTab, location_id: &LocationId, x: f32, y: f32) -> bool {
    if !x.is_finite() || !y.is_finite() {
        return false;
    }
    let Some(location) = find_location(&tab.project, location_id) else {
        return false;
    };
    if location.x == x && location.y == y {
        return false;
    }
    let before = tab.project.clone();
    if let Some(location) = find_location_mut(&mut tab.project, location_id) {
        location.x = x;
        location.y = y;
    }
    sync_attached_notes(&mut tab.project, location_id);
    tab.history.record(before, &tab.project)
}

/// Сдвигает локацию на `(dx, dy)`; прикреплённые заметки следуют за ней.
pub fn move_location(tab: &mut AtlasTab, location_id: &LocationId, dx: f32, dy: f32) -> bool {
    if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
        return false;
    }
    if find_location(&tab.project, location_id).is_none() {
        return false;
    }
    let before = tab.project.clone();
    let blocks = [BlockRef::Location(location_id.clone())];
    apply_move_blocks(&mut tab.project, &blocks, dx, dy);
    tab.history.record(before, &tab.project)
}

/// Задаёт ширину локации (с ограничением `[MIN_LOCATION_WIDTH, MAX_LOCATION_WIDTH]`);
/// прикреплённые заметки пересчитываются в новых пропорциях картинки.
pub fn resize_location(tab: &mut AtlasTab, location_id: &LocationId, width: f32) -> bool {
    if !width.is_finite() {
        return false;
    }
    let width = width.clamp(MIN_LOCATION_WIDTH, MAX_LOCATION_WIDTH);
    let Some(location) = find_location(&tab.project, location_id) else {
        return false;
    };
    if location.width == width {
        return false;
    }
    let before = tab.project.clone();
    apply_resize_location(&mut tab.project, location_id, width);
    tab.history.record(before, &tab.project)
}

/// Задаёт ширину и высоту заметки; `height = None` возвращает автоматическую высоту.
///
/// Ширина ограничивается `[MIN_NOTE_WIDTH, MAX_NOTE_WIDTH]`, явная высота —
/// `[MIN_NOTE_HEIGHT, MAX_NOTE_HEIGHT]`; неконечные значения отклоняются (`false`).
/// При изменении пишется одна запись истории.
pub fn resize_note(tab: &mut AtlasTab, note_id: &NoteId, width: f32, height: Option<f32>) -> bool {
    if !width.is_finite() {
        return false;
    }
    let width = width.clamp(MIN_NOTE_WIDTH, MAX_NOTE_WIDTH);
    let height = match height {
        Some(height) if height.is_finite() => Some(height.clamp(MIN_NOTE_HEIGHT, MAX_NOTE_HEIGHT)),
        Some(_) => return false,
        None => None,
    };
    let Some(note) = find_note(&tab.project, note_id) else {
        return false;
    };
    if note.width == width && note.height == height {
        return false;
    }
    let before = tab.project.clone();
    if let Some(note) = find_note_mut(&mut tab.project, note_id) {
        note.width = width;
        note.height = height;
    }
    tab.history.record(before, &tab.project)
}

/// Добавляет точку привязки к локации; `(u, v)` ограничиваются `[0, 1]`.
///
/// Новая точка становится выделенной; имя — «Точка N». Неконечные координаты
/// отклоняются (`None`). Если у локации уже `MAX_ANCHORS_PER_LOCATION` точек,
/// возвращает `None` без изменения проекта и истории.
pub fn add_anchor(
    tab: &mut AtlasTab,
    location_id: &LocationId,
    u: f32,
    v: f32,
) -> Option<AnchorId> {
    if !u.is_finite() || !v.is_finite() {
        return None;
    }
    let location = find_location(&tab.project, location_id)?;
    if location.anchors.len() >= MAX_ANCHORS_PER_LOCATION {
        return None;
    }
    let anchor = Anchor {
        id: AnchorId(new_id("pin")),
        name: format!("Точка {}", location.anchors.len() + 1),
        u: u.clamp(0.0, 1.0),
        v: v.clamp(0.0, 1.0),
    };
    let id = anchor.id.clone();
    let before = tab.project.clone();
    if let Some(location) = find_location_mut(&mut tab.project, location_id) {
        location.anchors.push(anchor);
    }
    tab.history.record(before, &tab.project);
    tab.selection = Selection::Anchor(id.clone());
    Some(id)
}

/// Удаляет точку привязки и все связанные с ней пути. Если точка была выделена,
/// выделяется её локация (как в макете).
pub fn delete_anchor(tab: &mut AtlasTab, anchor_id: &AnchorId) -> bool {
    let Some((location, _)) = find_anchor(&tab.project, anchor_id) else {
        return false;
    };
    let location_id = location.id.clone();
    let was_selected = matches!(&tab.selection, Selection::Anchor(id) if id == anchor_id);
    let before = tab.project.clone();
    for location in &mut tab.project.locations {
        location.anchors.retain(|anchor| &anchor.id != anchor_id);
    }
    tab.project
        .paths
        .retain(|path| &path.from != anchor_id && &path.to != anchor_id);
    tab.history.record(before, &tab.project);
    tab.normalize_selection();
    tab.prune_route_highlight();
    if was_selected {
        tab.selection = Selection::Location(location_id);
    }
    true
}

/// Переименовывает точку привязки.
pub fn set_anchor_name(tab: &mut AtlasTab, anchor_id: &AnchorId, name: impl Into<String>) -> bool {
    let name = clamp_text(name, MAX_TITLE_CHARS);
    let Some((_, anchor)) = find_anchor(&tab.project, anchor_id) else {
        return false;
    };
    if anchor.name == name {
        return false;
    }
    let before = tab.project.clone();
    if let Some(anchor) = find_anchor_mut(&mut tab.project, anchor_id) {
        anchor.name = name;
    }
    tab.history.record(before, &tab.project)
}

/// Создаёт путь между двумя существующими точками привязки.
///
/// Дубликат между той же парой точек в любом направлении запрещён (`PathError::Duplicate`),
/// как и путь из точки в неё же. Новый путь получает параметры по умолчанию макета
/// (`DEFAULT_BEND`, `DEFAULT_TRAVEL_HOURS`, `DEFAULT_PATH_Z`), становится выделенным,
/// инструмент переключается на `Tool::Select`. При достижении `MAX_PATHS` возвращается
/// `PathError::TooManyPaths`. При ошибке проект и история не меняются.
pub fn add_path(tab: &mut AtlasTab, from: &AnchorId, to: &AnchorId) -> Result<PathId, PathError> {
    if find_anchor(&tab.project, from).is_none() {
        return Err(PathError::AnchorNotFound(from.clone()));
    }
    if find_anchor(&tab.project, to).is_none() {
        return Err(PathError::AnchorNotFound(to.clone()));
    }
    if from == to {
        return Err(PathError::SameAnchor);
    }
    let duplicate = tab.project.paths.iter().any(|path| {
        (&path.from == from && &path.to == to) || (&path.from == to && &path.to == from)
    });
    if duplicate {
        return Err(PathError::Duplicate);
    }
    if tab.project.paths.len() >= MAX_PATHS {
        return Err(PathError::TooManyPaths);
    }
    let id = PathId(new_id("way"));
    let path = Path {
        id: id.clone(),
        from: from.clone(),
        to: to.clone(),
        name: "Новый путь".to_owned(),
        duration: String::new(),
        travel_hours: DEFAULT_TRAVEL_HOURS,
        kind: PathKind::Road,
        shape: PathShape::Curved,
        routing: PathRouting::Over,
        bidirectional: false,
        bend: DEFAULT_BEND,
        waypoints: Vec::new(),
        description: String::new(),
        z_index: DEFAULT_PATH_Z,
    };
    let before = tab.project.clone();
    tab.project.paths.push(path);
    tab.history.record(before, &tab.project);
    tab.selection = Selection::Path(id.clone());
    tab.tool = Tool::Select;
    Ok(id)
}

/// Удаляет путь; если он был выделен, выделение снимается.
pub fn delete_path(tab: &mut AtlasTab, path_id: &PathId) -> bool {
    if find_path(&tab.project, path_id).is_none() {
        return false;
    }
    let before = tab.project.clone();
    tab.project.paths.retain(|path| &path.id != path_id);
    tab.history.record(before, &tab.project);
    tab.normalize_selection();
    tab.prune_route_highlight();
    true
}

/// Разворачивает направление пути: меняет `from`/`to` местами, меняет знак `bend`
/// и зеркалит `waypoints` так, чтобы нарисованная кривая осталась на прежнем месте.
pub fn swap_path_direction(tab: &mut AtlasTab, path_id: &PathId) -> bool {
    if find_path(&tab.project, path_id).is_none() {
        return false;
    }
    let before = tab.project.clone();
    if let Some(path) = find_path_mut(&mut tab.project, path_id) {
        std::mem::swap(&mut path.from, &mut path.to);
        path.bend = -path.bend;
        let mut waypoints = Vec::with_capacity(path.waypoints.len());
        for waypoint in path.waypoints.iter().rev() {
            waypoints.push(PathWaypoint {
                along: 1.0 - waypoint.along,
                across: -waypoint.across,
            });
        }
        path.waypoints = waypoints;
    }
    tab.history.record(before, &tab.project)
}

/// Переименовывает путь.
pub fn set_path_name(tab: &mut AtlasTab, path_id: &PathId, name: impl Into<String>) -> bool {
    let name = clamp_text(name, MAX_TITLE_CHARS);
    let Some(path) = find_path(&tab.project, path_id) else {
        return false;
    };
    if path.name == name {
        return false;
    }
    let before = tab.project.clone();
    if let Some(path) = find_path_mut(&mut tab.project, path_id) {
        path.name = name;
    }
    tab.history.record(before, &tab.project)
}

/// Меняет подпись времени в пути (`duration`) и синхронизирует часы для расчёта.
///
/// Допускаются только разбираемые подписи (`3 дня`, `1 час`, `30 мин`,
/// `45 сек`, `1 ночь`); при изменении `travel_hours` пересчитывается из той же
/// подписи, чтобы текст на стрелке и калькулятор маршрутов не расходились.
pub fn set_path_duration(
    tab: &mut AtlasTab,
    path_id: &PathId,
    duration: impl Into<String>,
) -> bool {
    let duration = clamp_text(duration, MAX_TITLE_CHARS);
    let Some(hours) = parse_duration_hours(&duration) else {
        return false;
    };
    let Some(path) = find_path(&tab.project, path_id) else {
        return false;
    };
    if path.duration == duration && path.travel_hours == hours {
        return false;
    }
    let before = tab.project.clone();
    if let Some(path) = find_path_mut(&mut tab.project, path_id) {
        path.duration = duration;
        path.travel_hours = hours;
    }
    tab.history.record(before, &tab.project)
}

/// Меняет описание пути.
pub fn set_path_description(
    tab: &mut AtlasTab,
    path_id: &PathId,
    description: impl Into<String>,
) -> bool {
    let description = clamp_text(description, MAX_TEXT_CHARS);
    let Some(path) = find_path(&tab.project, path_id) else {
        return false;
    };
    if path.description == description {
        return false;
    }
    let before = tab.project.clone();
    if let Some(path) = find_path_mut(&mut tab.project, path_id) {
        path.description = description;
    }
    tab.history.record(before, &tab.project)
}

/// Меняет вид пути (`Road`/`Trail`/`Secret`).
pub fn set_path_kind(tab: &mut AtlasTab, path_id: &PathId, kind: PathKind) -> bool {
    let Some(path) = find_path(&tab.project, path_id) else {
        return false;
    };
    if path.kind == kind {
        return false;
    }
    let before = tab.project.clone();
    if let Some(path) = find_path_mut(&mut tab.project, path_id) {
        path.kind = kind;
    }
    tab.history.record(before, &tab.project)
}

/// Задаёт изгиб дуги (`bend`); принимается только конечное значение.
pub fn set_path_bend(tab: &mut AtlasTab, path_id: &PathId, bend: f32) -> bool {
    if !bend.is_finite() {
        return false;
    }
    let Some(path) = find_path(&tab.project, path_id) else {
        return false;
    };
    if path.bend == bend {
        return false;
    }
    let before = tab.project.clone();
    if let Some(path) = find_path_mut(&mut tab.project, path_id) {
        path.bend = bend;
    }
    tab.history.record(before, &tab.project)
}

/// Задаёт время в пути в часах и синхронизирует подпись на стрелке.
///
/// Допустимо только конечное положительное число часов; подпись форматируется
/// в часах (`1 час`, `2 часа`, `0,5 часа`) и всегда соответствует расчётному
/// времени. Для ввода в других единицах используйте [`set_path_time`].
pub fn set_path_travel_hours(tab: &mut AtlasTab, path_id: &PathId, hours: f32) -> bool {
    if !hours.is_finite() || hours <= 0.0 {
        return false;
    }
    let duration = TimeUnit::Hour.format_duration(hours);
    let Some(path) = find_path(&tab.project, path_id) else {
        return false;
    };
    if path.travel_hours == hours && path.duration == duration {
        return false;
    }
    let before = tab.project.clone();
    if let Some(path) = find_path_mut(&mut tab.project, path_id) {
        path.travel_hours = hours;
        path.duration = duration;
    }
    tab.history.record(before, &tab.project)
}

/// Задаёт время в пути числом в выбранной единице (`сек`/`мин`/`час`/`день`).
///
/// Одной записью истории обновляются и подпись на стрелке, и часы для
/// калькулятора маршрутов/матрицы. Возвращает `true`, если проект изменился.
pub fn set_path_time(tab: &mut AtlasTab, path_id: &PathId, value: f32, unit: TimeUnit) -> bool {
    if !value.is_finite() || value <= 0.0 {
        return false;
    }
    let hours = value * unit.hours_per_unit();
    if !hours.is_finite() || hours <= 0.0 {
        return false;
    }
    let duration = unit.format_duration(value);
    let Some(path) = find_path(&tab.project, path_id) else {
        return false;
    };
    if path.travel_hours == hours && path.duration == duration {
        return false;
    }
    let before = tab.project.clone();
    if let Some(path) = find_path_mut(&mut tab.project, path_id) {
        path.travel_hours = hours;
        path.duration = duration;
    }
    tab.history.record(before, &tab.project)
}

/// Переключает двунаправленность стрелки пути.
///
/// Двунаправленный путь рисует наконечники с обоих концов и учитывается
/// калькулятором маршрутов и матрицей в обе стороны.
pub fn set_path_bidirectional(tab: &mut AtlasTab, path_id: &PathId, bidirectional: bool) -> bool {
    let Some(path) = find_path(&tab.project, path_id) else {
        return false;
    };
    if path.bidirectional == bidirectional {
        return false;
    }
    let before = tab.project.clone();
    if let Some(path) = find_path_mut(&mut tab.project, path_id) {
        path.bidirectional = bidirectional;
    }
    tab.history.record(before, &tab.project)
}

/// Меняет форму линии пути.
///
/// При переходе с другой формы на `Flex` создаются две точки по умолчанию,
/// на `Angular` — ортогональное колено (правила и значения — `geometry::default_waypoints`).
/// При переходе на `Curved` сохранённые `waypoints` не теряются. `bend` не изменяется.
pub fn set_path_shape(tab: &mut AtlasTab, path_id: &PathId, shape: PathShape) -> bool {
    let Some(path) = find_path(&tab.project, path_id) else {
        return false;
    };
    if path.shape == shape {
        return false;
    }
    let waypoints = if shape == PathShape::Curved {
        path.waypoints.clone()
    } else {
        default_waypoints_for_shape(&tab.project, path, shape)
    };
    let before = tab.project.clone();
    if let Some(path) = find_path_mut(&mut tab.project, path_id) {
        path.shape = shape;
        path.waypoints = waypoints;
    }
    tab.history.record(before, &tab.project)
}

/// Меняет режим прохождения (`Over`/`Around`); `bend` и `waypoints` сохраняются.
pub fn set_path_routing(tab: &mut AtlasTab, path_id: &PathId, routing: PathRouting) -> bool {
    let Some(path) = find_path(&tab.project, path_id) else {
        return false;
    };
    if path.routing == routing {
        return false;
    }
    let before = tab.project.clone();
    if let Some(path) = find_path_mut(&mut tab.project, path_id) {
        path.routing = routing;
    }
    tab.history.record(before, &tab.project)
}

/// Добавляет точку-изгиб (не более `MAX_WAYPOINTS`).
///
/// Если `waypoints` пуст, сначала материализуются точки формы по умолчанию
/// (`geometry::default_waypoints`), как их рисует геометрия; новая точка ставится
/// посередине между последней точкой и концом пути.
pub fn add_waypoint(tab: &mut AtlasTab, path_id: &PathId) -> bool {
    let Some(path) = find_path(&tab.project, path_id) else {
        return false;
    };
    if path.waypoints.len() >= MAX_WAYPOINTS {
        return false;
    }
    let mut waypoints = if path.waypoints.is_empty() {
        default_waypoints_for(&tab.project, path)
    } else {
        path.waypoints.clone()
    };
    if waypoints.len() >= MAX_WAYPOINTS {
        return false;
    }
    let (last_along, last_across) = match waypoints.last() {
        Some(last) => (last.along, last.across),
        None => (0.0, 0.0),
    };
    let along = ((last_along + 1.0) / 2.0).clamp(MIN_WAYPOINT_ALONG, MAX_WAYPOINT_ALONG);
    let across = (last_across / 2.0).clamp(MIN_WAYPOINT_ACROSS, MAX_WAYPOINT_ACROSS);
    waypoints.push(PathWaypoint { along, across });
    let before = tab.project.clone();
    if let Some(path) = find_path_mut(&mut tab.project, path_id) {
        path.waypoints = waypoints;
    }
    tab.history.record(before, &tab.project)
}

/// Убирает последнюю точку-изгиб; `false`, если точек нет.
pub fn remove_last_waypoint(tab: &mut AtlasTab, path_id: &PathId) -> bool {
    let Some(path) = find_path(&tab.project, path_id) else {
        return false;
    };
    if path.waypoints.is_empty() {
        return false;
    }
    let mut waypoints = path.waypoints.clone();
    waypoints.pop();
    let before = tab.project.clone();
    if let Some(path) = find_path_mut(&mut tab.project, path_id) {
        path.waypoints = waypoints;
    }
    tab.history.record(before, &tab.project)
}

/// Сбрасывает точки-изгибы к значениям формы по умолчанию (`geometry::default_waypoints`):
/// для `Flex` — две точки, для `Angular` — ортогональное колено (пусто для строго
/// горизонтальной/вертикальной хорды), для `Curved` — пустой список.
pub fn reset_waypoints(tab: &mut AtlasTab, path_id: &PathId) -> bool {
    let Some(path) = find_path(&tab.project, path_id) else {
        return false;
    };
    let waypoints = default_waypoints_for(&tab.project, path);
    if path.waypoints == waypoints {
        return false;
    }
    let before = tab.project.clone();
    if let Some(path) = find_path_mut(&mut tab.project, path_id) {
        path.waypoints = waypoints;
    }
    tab.history.record(before, &tab.project)
}

/// Задаёт точку-изгиб по индексу в относительных координатах (с ограничением лимитов
/// модели `MIN/MAX_WAYPOINT_*`).
pub fn set_waypoint(
    tab: &mut AtlasTab,
    path_id: &PathId,
    index: usize,
    along: f32,
    across: f32,
) -> bool {
    if !along.is_finite() || !across.is_finite() {
        return false;
    }
    let along = along.clamp(MIN_WAYPOINT_ALONG, MAX_WAYPOINT_ALONG);
    let across = across.clamp(MIN_WAYPOINT_ACROSS, MAX_WAYPOINT_ACROSS);
    let Some(path) = find_path(&tab.project, path_id) else {
        return false;
    };
    let Some(current) = path.waypoints.get(index) else {
        return false;
    };
    if current.along == along && current.across == across {
        return false;
    }
    let before = tab.project.clone();
    if let Some(path) = find_path_mut(&mut tab.project, path_id)
        && let Some(waypoint) = path.waypoints.get_mut(index)
    {
        waypoint.along = along;
        waypoint.across = across;
    }
    tab.history.record(before, &tab.project)
}

/// Добавляет заметку «Заметка Мастера» в мировых координатах `(x, y)`.
///
/// Заметка становится выделенной, инструмент переключается на `Tool::Select`.
/// Неконечные координаты заменяются нулём. Если в атласе уже `MAX_NOTES` заметок,
/// возвращает `None` без изменения проекта и истории.
pub fn add_note(tab: &mut AtlasTab, x: f32, y: f32) -> Option<NoteId> {
    if tab.project.notes.len() >= MAX_NOTES {
        return None;
    }
    let id = NoteId(new_id("note"));
    let note = Note {
        id: id.clone(),
        x: finite_or_zero(x),
        y: finite_or_zero(y),
        width: NOTE_DEFAULT_WIDTH,
        height: None,
        tone: NoteTone::Parchment,
        title: "Заметка Мастера".to_owned(),
        text: String::new(),
        z_index: DEFAULT_BLOCK_Z,
        group_id: None,
        attachment: None,
    };
    let before = tab.project.clone();
    tab.project.notes.push(note);
    tab.history.record(before, &tab.project);
    tab.selection = Selection::Note(id.clone());
    tab.tool = Tool::Select;
    Some(id)
}

/// Удаляет заметку; опустевшая группа удаляется.
pub fn delete_note(tab: &mut AtlasTab, note_id: &NoteId) -> bool {
    if find_note(&tab.project, note_id).is_none() {
        return false;
    }
    let before = tab.project.clone();
    tab.project.notes.retain(|note| &note.id != note_id);
    let Project {
        locations,
        notes,
        groups,
        ..
    } = &mut tab.project;
    remove_empty_groups(groups, locations, notes);
    tab.history.record(before, &tab.project);
    tab.normalize_selection();
    true
}

/// Меняет заголовок заметки.
pub fn set_note_title(tab: &mut AtlasTab, note_id: &NoteId, title: impl Into<String>) -> bool {
    let title = clamp_text(title, MAX_TITLE_CHARS);
    let Some(note) = find_note(&tab.project, note_id) else {
        return false;
    };
    if note.title == title {
        return false;
    }
    let before = tab.project.clone();
    if let Some(note) = find_note_mut(&mut tab.project, note_id) {
        note.title = title;
    }
    tab.history.record(before, &tab.project)
}

/// Меняет текст заметки.
pub fn set_note_text(tab: &mut AtlasTab, note_id: &NoteId, text: impl Into<String>) -> bool {
    let text = clamp_text(text, MAX_TEXT_CHARS);
    let Some(note) = find_note(&tab.project, note_id) else {
        return false;
    };
    if note.text == text {
        return false;
    }
    let before = tab.project.clone();
    if let Some(note) = find_note_mut(&mut tab.project, note_id) {
        note.text = text;
    }
    tab.history.record(before, &tab.project)
}

/// Меняет тон заметки (`Parchment`/`Ink`/`Wine`).
pub fn set_note_tone(tab: &mut AtlasTab, note_id: &NoteId, tone: NoteTone) -> bool {
    let Some(note) = find_note(&tab.project, note_id) else {
        return false;
    };
    if note.tone == tone {
        return false;
    }
    let before = tab.project.clone();
    if let Some(note) = find_note_mut(&mut tab.project, note_id) {
        note.tone = tone;
    }
    tab.history.record(before, &tab.project)
}

/// Сдвигает заметку на `(dx, dy)`. Прикреплённая заметка остаётся прикреплённой:
/// её локальные координаты `u, v` пересчитываются, а `x, y` синхронизируются с ними.
pub fn move_note(tab: &mut AtlasTab, note_id: &NoteId, dx: f32, dy: f32) -> bool {
    if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
        return false;
    }
    if find_note(&tab.project, note_id).is_none() {
        return false;
    }
    let before = tab.project.clone();
    let blocks = [BlockRef::Note(note_id.clone())];
    if !apply_move_blocks(&mut tab.project, &blocks, dx, dy) {
        return false;
    }
    tab.history.record(before, &tab.project)
}

/// Прикрепляет заметку к локации.
///
/// `u, v` вычисляются из текущей мировой позиции заметки (с ограничением
/// `[MIN_ATTACH, MAX_ATTACH]`), `x, y` синхронизируются с ними. Повторная привязка
/// к той же локации — без изменений; привязка к другой локации пересчитывает `u, v`.
pub fn attach_note(tab: &mut AtlasTab, note_id: &NoteId, location_id: &LocationId) -> bool {
    let Some(note) = find_note(&tab.project, note_id) else {
        return false;
    };
    let Some(location) = find_location(&tab.project, location_id) else {
        return false;
    };
    if !is_valid_location_geometry(location) {
        return false;
    }
    let already_attached = match &note.attachment {
        Some(attachment) => &attachment.location_id == location_id,
        None => false,
    };
    if already_attached {
        return false;
    }
    let (raw_u, raw_v) = raw_attachment(location, note.x, note.y);
    let u = clamp_attach(raw_u);
    let v = clamp_attach(raw_v);
    let (x, y) = if u == raw_u && v == raw_v {
        (note.x, note.y)
    } else {
        attached_note_pos(location, u, v)
    };
    let attachment = NoteAttachment {
        location_id: location_id.clone(),
        u,
        v,
    };
    let before = tab.project.clone();
    if let Some(note) = find_note_mut(&mut tab.project, note_id) {
        note.attachment = Some(attachment);
        note.x = x;
        note.y = y;
    }
    tab.history.record(before, &tab.project)
}

/// Открепляет заметку, сохраняя её текущие мировые координаты `x, y`.
pub fn detach_note(tab: &mut AtlasTab, note_id: &NoteId) -> bool {
    let Some(note) = find_note(&tab.project, note_id) else {
        return false;
    };
    if note.attachment.is_none() {
        return false;
    }
    let before = tab.project.clone();
    if let Some(note) = find_note_mut(&mut tab.project, note_id) {
        note.attachment = None;
    }
    tab.history.record(before, &tab.project)
}

/// Создаёт группу из двух и более блоков (локаций и/или заметок).
///
/// Имя — «Группа N» (наименьший свободный номер), цвет — следующий по кругу
/// `GROUP_COLOR_CYCLE`. Блоки, уже состоявшие в других группах, переносятся в новую;
/// опустевшие старые группы удаляются. Выделение переключается на новую группу.
/// Если в атласе уже `MAX_GROUPS` групп, возвращается `GroupError::TooManyGroups`
/// без изменения проекта и истории.
pub fn group_blocks(tab: &mut AtlasTab, blocks: &[BlockRef]) -> Result<GroupId, GroupError> {
    let mut unique: Vec<BlockRef> = Vec::new();
    for block in blocks {
        if !unique.contains(block) {
            unique.push(block.clone());
        }
    }
    if unique.len() < 2 {
        return Err(GroupError::TooFewBlocks);
    }
    for block in &unique {
        if !block_exists(&tab.project, block) {
            return Err(GroupError::BlockNotFound(block.clone()));
        }
    }
    if tab.project.groups.len() >= MAX_GROUPS {
        return Err(GroupError::TooManyGroups);
    }
    let group_id = GroupId(new_id("grp"));
    let name = next_group_name(&tab.project.groups);
    let color = next_group_color(&tab.project.groups);
    let before = tab.project.clone();
    let Project {
        locations,
        notes,
        groups,
        ..
    } = &mut tab.project;
    for location in &mut *locations {
        if unique.contains(&BlockRef::Location(location.id.clone())) {
            location.group_id = Some(group_id.clone());
        }
    }
    for note in &mut *notes {
        if unique.contains(&BlockRef::Note(note.id.clone())) {
            note.group_id = Some(group_id.clone());
        }
    }
    groups.push(Group {
        id: group_id.clone(),
        name,
        color,
    });
    remove_empty_groups(groups, locations, notes);
    tab.history.record(before, &tab.project);
    tab.selection = Selection::Group(group_id.clone());
    Ok(group_id)
}

/// Разгруппировывает группу: снимает `group_id` с участников и удаляет группу.
/// Выделение группы сбрасывается.
pub fn ungroup(tab: &mut AtlasTab, group_id: &GroupId) -> bool {
    if find_group(&tab.project, group_id).is_none() {
        return false;
    }
    let before = tab.project.clone();
    tab.project.groups.retain(|group| &group.id != group_id);
    for location in &mut tab.project.locations {
        if location.group_id.as_ref() == Some(group_id) {
            location.group_id = None;
        }
    }
    for note in &mut tab.project.notes {
        if note.group_id.as_ref() == Some(group_id) {
            note.group_id = None;
        }
    }
    tab.history.record(before, &tab.project);
    tab.normalize_selection();
    true
}

/// Переименовывает группу: имя обрезается по краям и ограничивается
/// `MAX_GROUP_NAME_CHARS` символами; пустое имя отклоняется.
pub fn rename_group(tab: &mut AtlasTab, group_id: &GroupId, name: impl Into<String>) -> bool {
    let raw = name.into();
    let name = clamp_text(raw.trim(), MAX_GROUP_NAME_CHARS);
    if name.is_empty() {
        return false;
    }
    let Some(group) = find_group(&tab.project, group_id) else {
        return false;
    };
    if group.name == name {
        return false;
    }
    let before = tab.project.clone();
    if let Some(group) = find_group_mut(&mut tab.project, group_id) {
        group.name = name;
    }
    tab.history.record(before, &tab.project)
}

/// Меняет цвет группы.
pub fn set_group_color(tab: &mut AtlasTab, group_id: &GroupId, color: GroupColor) -> bool {
    let Some(group) = find_group(&tab.project, group_id) else {
        return false;
    };
    if group.color == color {
        return false;
    }
    let before = tab.project.clone();
    if let Some(group) = find_group_mut(&mut tab.project, group_id) {
        group.color = color;
    }
    tab.history.record(before, &tab.project)
}

/// Исключает блок из группы; опустевшая группа удаляется.
pub fn remove_from_group(tab: &mut AtlasTab, group_id: &GroupId, block: &BlockRef) -> bool {
    if find_group(&tab.project, group_id).is_none() {
        return false;
    }
    let before = tab.project.clone();
    let mut removed = false;
    match block {
        BlockRef::Location(id) => {
            if let Some(location) = find_location_mut(&mut tab.project, id)
                && location.group_id.as_ref() == Some(group_id)
            {
                location.group_id = None;
                removed = true;
            }
        }
        BlockRef::Note(id) => {
            if let Some(note) = find_note_mut(&mut tab.project, id)
                && note.group_id.as_ref() == Some(group_id)
            {
                note.group_id = None;
                removed = true;
            }
        }
    }
    if !removed {
        return false;
    }
    let Project {
        locations,
        notes,
        groups,
        ..
    } = &mut tab.project;
    remove_empty_groups(groups, locations, notes);
    tab.history.record(before, &tab.project);
    tab.normalize_selection();
    true
}

/// Перемещает текущее выделение как единое целое (локация, заметка, группа или
/// множество блоков) и записывает одну операцию истории.
///
/// Прикреплённые заметки следуют за сдвинутыми локациями ровно один раз; прикреплённая
/// заметка без своей локации в выделении сдвигается сама и обновляет `u, v`.
/// Для `Path`/`Anchor`/`None` возвращает `false`.
pub fn move_selection(tab: &mut AtlasTab, dx: f32, dy: f32) -> bool {
    if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
        return false;
    }
    let blocks = tab.selection.blocks(&tab.project);
    if blocks.is_empty() {
        return false;
    }
    let before = tab.project.clone();
    if !apply_move_blocks(&mut tab.project, &blocks, dx, dy) {
        return false;
    }
    tab.history.record(before, &tab.project)
}

/// Перемещает все блоки группы на `(dx, dy)` как единое целое (одна операция истории).
pub fn move_group(tab: &mut AtlasTab, group_id: &GroupId, dx: f32, dy: f32) -> bool {
    if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
        return false;
    }
    if find_group(&tab.project, group_id).is_none() {
        return false;
    }
    let blocks = group_members(&tab.project, group_id);
    if blocks.is_empty() {
        return false;
    }
    let before = tab.project.clone();
    if !apply_move_blocks(&mut tab.project, &blocks, dx, dy) {
        return false;
    }
    tab.history.record(before, &tab.project)
}

/// Начинает перетаскивание: открывает транзакцию истории и запоминает вид drag.
///
/// Для `DragKind::Move` требуется непустое выделение блоков, для `Resize` — существующая
/// локация, для `ResizeNote` — существующая заметка (стартовая высота — оценка
/// `note_height`; для измеренной высоты используйте [`begin_note_resize`]), для
/// `Waypoint` — существующий путь в режиме `Over` с формой `Flex`/`Angular`
/// и допустимый индекс (для пустых `waypoints` допускаются индексы точек формы по
/// умолчанию). Перетаскивание недоступно, если уже идёт сессия drag, активно
/// inline-редактирование или открыта чужая транзакция истории; в этих случаях
/// возвращается `false` без изменения состояния.
pub fn begin_drag(tab: &mut AtlasTab, kind: DragKind) -> bool {
    if tab.drag.is_some() || tab.inline_edit.is_some() || tab.history.in_transaction() {
        return false;
    }
    let valid = match &kind {
        DragKind::Move => !tab.selection.blocks(&tab.project).is_empty(),
        DragKind::Resize(location_id) => find_location(&tab.project, location_id).is_some(),
        DragKind::ResizeNote(note_id) => find_note(&tab.project, note_id).is_some(),
        DragKind::Waypoint { path_id, index } => {
            let Some(path) = find_path(&tab.project, path_id) else {
                return false;
            };
            if path.routing != PathRouting::Over || path.shape == PathShape::Curved {
                return false;
            }
            if path.waypoints.is_empty() {
                let defaults = default_waypoints_for(&tab.project, path);
                *index < defaults.len()
            } else {
                *index < path.waypoints.len()
            }
        }
    };
    if !valid {
        return false;
    }
    let start_height = match &kind {
        DragKind::ResizeNote(note_id) => find_note(&tab.project, note_id)
            .map(note_height)
            .unwrap_or(0.0),
        _ => 0.0,
    };
    tab.history.begin_transaction(&tab.project);
    tab.drag = Some(DragSession {
        kind,
        dx: 0.0,
        dy: 0.0,
        moved: false,
        start_height,
    });
    true
}

/// Начинает перетаскивание ручки ресайза заметки с измеренной эффективной высотой
/// карточки `start_height_world` (мировые px), чтобы старт не прыгал у заметки с
/// автоматической высотой (`height = None`).
///
/// Открывает транзакцию истории, как [`begin_drag`]. Возвращает `false`, если
/// `start_height_world` неконечна, заметка не найдена или перетаскивание недоступно
/// (активный drag, inline-редактирование, открытая чужая транзакция истории).
pub fn begin_note_resize(tab: &mut AtlasTab, note_id: &NoteId, start_height_world: f32) -> bool {
    if !start_height_world.is_finite() || find_note(&tab.project, note_id).is_none() {
        return false;
    }
    if !begin_drag(tab, DragKind::ResizeNote(note_id.clone())) {
        return false;
    }
    if let Some(session) = &mut tab.drag {
        session.start_height = start_height_world;
    }
    true
}

/// Обновляет активное перетаскивание суммарным смещением указателя `(dx, dy)` в мировых
/// координатах от точки pointer down.
///
/// Делегирует в [`update_drag_with_note_metrics`] без измеренной метрики: требуемая
/// высота заметки оценивается `geometry::note_height`.
/// Возвращает `true`, если проект отличается от снимка начала перетаскивания.
pub fn update_drag(tab: &mut AtlasTab, dx: f32, dy: f32) -> bool {
    update_drag_with_note_metrics(tab, dx, dy, None)
}

/// Обновляет активное перетаскивание с дополнительной метрикой для `ResizeNote`.
///
/// Проект восстанавливается из снимка транзакции и получает суммарный сдвиг заново,
/// поэтому серия вызовов не накапливает дрейф, а `Resize` считается от исходной ширины.
/// Для `ResizeNote` ширина считается от исходной, а высота — как максимум из
/// `start_height + dy` и требуемой высоты при новой ширине. `note_required_height`
/// задаёт измеренную требуемую высоту карточки (хром + тело, как у `note_height`)
/// по `(текст, ширина)` в мировых px; `None` использует оценку `geometry::note_height`.
/// Если ширина и высота не изменились (в пределах `1e-4`), проект остаётся снимком
/// и возвращается `false` (автоматическая высота `None` не превращается в `Some`).
/// Возвращает `true`, если проект отличается от снимка начала перетаскивания.
#[allow(clippy::type_complexity)]
pub fn update_drag_with_note_metrics(
    tab: &mut AtlasTab,
    dx: f32,
    dy: f32,
    note_required_height: Option<&dyn Fn(&str, f32) -> f32>,
) -> bool {
    if !dx.is_finite() || !dy.is_finite() {
        return false;
    }
    let Some(kind) = tab.drag.as_ref().map(|session| session.kind.clone()) else {
        return false;
    };
    let Some(mut project) = tab.history.transaction_snapshot().cloned() else {
        return false;
    };
    let changed = match &kind {
        DragKind::Move => {
            let blocks = tab.selection.blocks(&project);
            apply_move_blocks(&mut project, &blocks, dx, dy)
        }
        DragKind::Resize(location_id) => {
            let Some(location) = find_location(&project, location_id) else {
                return false;
            };
            let width = (location.width + dx).clamp(MIN_LOCATION_WIDTH, MAX_LOCATION_WIDTH);
            apply_resize_location(&mut project, location_id, width)
        }
        DragKind::ResizeNote(note_id) => {
            let Some(initial) = find_note(&project, note_id) else {
                return false;
            };
            let initial_width = note_width(initial);
            let width = (initial_width + dx).clamp(MIN_NOTE_WIDTH, MAX_NOTE_WIDTH);
            let required = match note_required_height {
                Some(measure_required_height) => measure_required_height(&initial.text, width),
                None => {
                    let mut auto_note = initial.clone();
                    auto_note.width = width;
                    auto_note.height = None;
                    note_height(&auto_note)
                }
            };
            let start_height = tab
                .drag
                .as_ref()
                .map_or_else(|| note_height(initial), |session| session.start_height);
            let height = (start_height + dy)
                .max(required)
                .clamp(MIN_NOTE_HEIGHT, MAX_NOTE_HEIGHT);
            if (width - initial_width).abs() <= 1e-4 && (height - start_height).abs() <= 1e-4 {
                false
            } else {
                apply_resize_note(&mut project, note_id, width, Some(height))
            }
        }
        DragKind::Waypoint { path_id, index } => {
            apply_waypoint_drag(&mut project, path_id, *index, dx, dy)
        }
    };
    tab.project = project;
    if let Some(session) = &mut tab.drag {
        session.dx = dx;
        session.dy = dy;
        if changed {
            session.moved = true;
        }
    }
    changed
}

/// Завершает перетаскивание (pointer up), фиксируя одну запись истории, если проект
/// изменился. Возвращает `true`, если запись истории создана.
pub fn end_drag(tab: &mut AtlasTab) -> bool {
    if tab.drag.take().is_none() {
        return false;
    }
    tab.history.commit_transaction(&tab.project)
}

/// Отменяет перетаскивание (Esc/потеря захвата), восстанавливая проект на момент
/// pointer down. Возвращает `true`, если проект был изменён и восстановлен.
pub fn cancel_drag(tab: &mut AtlasTab) -> bool {
    if tab.drag.take().is_none() {
        return false;
    }
    tab.history.cancel_transaction(&mut tab.project)
}

/// Начинает inline-редактирование поля: открывает транзакцию истории и запоминает
/// исходный текст.
///
/// Если идёт перетаскивание или открыта чужая транзакция истории (например, поле
/// инспектора), возвращает `false` без изменения состояния. Предыдущее незавершённое
/// inline-редактирование сначала коммитится, затем начинается новое.
pub fn begin_inline_edit(tab: &mut AtlasTab, target: InlineTarget) -> bool {
    if tab.drag.is_some() {
        return false;
    }
    if tab.inline_edit.is_some() {
        commit_inline_edit(tab);
    } else if tab.history.in_transaction() {
        return false;
    }
    let Some(original) = inline_text(&tab.project, &target).map(str::to_owned) else {
        return false;
    };
    tab.history.begin_transaction(&tab.project);
    tab.inline_edit = Some(InlineEdit {
        target,
        original: original.clone(),
        text: original,
    });
    true
}

/// Обновляет текст активного inline-редактирования и сразу записывает его в проект
/// без отдельной записи истории (одна операция на фокус → коммит).
///
/// Значение обрезается до лимита поля: `MAX_TITLE_CHARS` для заголовков, имён и
/// длительности, `MAX_TEXT_CHARS` для текста заметки.
pub fn update_inline_edit(tab: &mut AtlasTab, text: impl Into<String>) -> bool {
    let Some(edit) = &mut tab.inline_edit else {
        return false;
    };
    let target = edit.target.clone();
    let text = clamp_text(text, inline_limit(&target));
    if edit.text == text {
        return false;
    }
    edit.text.clone_from(&text);
    let parsed_hours = if matches!(target, InlineTarget::PathDuration(_)) {
        parse_duration_hours(&text)
    } else {
        None
    };
    let Some(slot) = inline_text_mut(&mut tab.project, &target) else {
        return false;
    };
    if *slot == text {
        return false;
    }
    *slot = text;
    if let (InlineTarget::PathDuration(path_id), Some(hours)) = (&target, parsed_hours)
        && let Some(path) = find_path_mut(&mut tab.project, path_id)
    {
        path.travel_hours = hours;
    }
    true
}

/// Завершает inline-редактирование (Enter/blur) и фиксирует одну запись истории.
/// Возвращает `true`, если проект изменился и запись создана.
pub fn commit_inline_edit(tab: &mut AtlasTab) -> bool {
    let Some(edit) = tab.inline_edit.take() else {
        return false;
    };
    if matches!(edit.target, InlineTarget::PathDuration(_))
        && parse_duration_hours(&edit.text).is_none()
    {
        let _ = tab.history.cancel_transaction(&mut tab.project);
        return false;
    }
    tab.history.commit_transaction(&tab.project)
}

/// Отменяет inline-редактирование (Esc), восстанавливая исходный текст и проект.
/// Возвращает `true`, если проект был изменён и восстановлен.
pub fn cancel_inline_edit(tab: &mut AtlasTab) -> bool {
    if tab.inline_edit.take().is_none() {
        return false;
    }
    tab.history.cancel_transaction(&mut tab.project)
}

fn selected_layer_refs(tab: &AtlasTab) -> HashSet<LayerRef> {
    let mut refs = HashSet::new();
    match &tab.selection {
        Selection::Location(id) => {
            refs.insert(LayerRef::Location(id.clone()));
        }
        Selection::Note(id) => {
            refs.insert(LayerRef::Note(id.clone()));
        }
        Selection::Path(id) => {
            refs.insert(LayerRef::Path(id.clone()));
        }
        Selection::Group(_) | Selection::Multi(_) => {
            for block in tab.selection.blocks(&tab.project) {
                match block {
                    BlockRef::Location(id) => {
                        refs.insert(LayerRef::Location(id));
                    }
                    BlockRef::Note(id) => {
                        refs.insert(LayerRef::Note(id));
                    }
                }
            }
        }
        Selection::None | Selection::Anchor(_) => {}
    }
    refs.retain(|layer| match layer {
        LayerRef::Location(id) => find_location(&tab.project, id).is_some(),
        LayerRef::Note(id) => find_note(&tab.project, id).is_some(),
        LayerRef::Path(id) => find_path(&tab.project, id).is_some(),
    });
    refs
}

fn path_uses_anchor(path: &Path, anchor_ids: &HashSet<AnchorId>) -> bool {
    anchor_ids.contains(&path.from) || anchor_ids.contains(&path.to)
}

fn new_id(prefix: &str) -> String {
    format!("{prefix}-{}", uuid::Uuid::new_v4())
}

fn finite_or_zero(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

fn sanitize_aspect(aspect: f32) -> f32 {
    if aspect.is_finite() && aspect > 0.0 {
        aspect.clamp(LOCATION_ASPECT_MIN, LOCATION_ASPECT_MAX)
    } else {
        1.0
    }
}

fn clamp_width(width: f32) -> f32 {
    if width.is_finite() {
        width.clamp(MIN_LOCATION_WIDTH, MAX_LOCATION_WIDTH)
    } else {
        MIN_LOCATION_WIDTH
    }
}

fn clamp_text(text: impl Into<String>, max_chars: usize) -> String {
    let text = text.into();
    if text.chars().count() <= max_chars {
        text
    } else {
        text.chars().take(max_chars).collect()
    }
}

fn inline_limit(target: &InlineTarget) -> usize {
    if matches!(target, InlineTarget::NoteText(_)) {
        MAX_TEXT_CHARS
    } else {
        MAX_TITLE_CHARS
    }
}

fn find_in_slice<'a>(locations: &'a [Location], id: &LocationId) -> Option<&'a Location> {
    locations.iter().find(|l| &l.id == id)
}

fn find_location<'a>(project: &'a Project, id: &LocationId) -> Option<&'a Location> {
    find_in_slice(&project.locations, id)
}

fn find_location_mut<'a>(project: &'a mut Project, id: &LocationId) -> Option<&'a mut Location> {
    project.locations.iter_mut().find(|l| &l.id == id)
}

fn find_note<'a>(project: &'a Project, id: &NoteId) -> Option<&'a Note> {
    project.notes.iter().find(|n| &n.id == id)
}

fn find_note_mut<'a>(project: &'a mut Project, id: &NoteId) -> Option<&'a mut Note> {
    project.notes.iter_mut().find(|n| &n.id == id)
}

fn find_path<'a>(project: &'a Project, id: &PathId) -> Option<&'a Path> {
    project.paths.iter().find(|p| &p.id == id)
}

fn find_path_mut<'a>(project: &'a mut Project, id: &PathId) -> Option<&'a mut Path> {
    project.paths.iter_mut().find(|p| &p.id == id)
}

fn find_group<'a>(project: &'a Project, id: &GroupId) -> Option<&'a Group> {
    project.groups.iter().find(|g| &g.id == id)
}

fn find_group_mut<'a>(project: &'a mut Project, id: &GroupId) -> Option<&'a mut Group> {
    project.groups.iter_mut().find(|g| &g.id == id)
}

fn find_anchor_mut<'a>(project: &'a mut Project, anchor_id: &AnchorId) -> Option<&'a mut Anchor> {
    for location in &mut project.locations {
        for anchor in &mut location.anchors {
            if &anchor.id == anchor_id {
                return Some(anchor);
            }
        }
    }
    None
}

fn is_valid_location_geometry(location: &Location) -> bool {
    location.width.is_finite()
        && location.width > 0.0
        && location.aspect.is_finite()
        && location.aspect > 0.0
        && (location.width / location.aspect).is_finite()
}

fn attached_note_pos(location: &Location, u: f32, v: f32) -> (f32, f32) {
    let height = location.width / location.aspect;
    (location.x + u * location.width, location.y + v * height)
}

fn clamp_attach(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(MIN_ATTACH, MAX_ATTACH)
    } else {
        0.0
    }
}

fn raw_attachment(location: &Location, x: f32, y: f32) -> (f32, f32) {
    let height = location.width / location.aspect;
    let u = if location.width > 0.0 {
        (x - location.x) / location.width
    } else {
        0.0
    };
    let v = if height > 0.0 {
        (y - location.y) / height
    } else {
        0.0
    };
    (u, v)
}

fn sync_attached_notes(project: &mut Project, location_id: &LocationId) {
    let Some(location) = find_location(project, location_id) else {
        return;
    };
    let location_x = location.x;
    let location_y = location.y;
    let width = location.width;
    let height = location.width / location.aspect;
    for note in &mut project.notes {
        let attached_uv = match &note.attachment {
            Some(attachment) if &attachment.location_id == location_id => {
                Some((attachment.u, attachment.v))
            }
            _ => None,
        };
        if let Some((u, v)) = attached_uv {
            note.x = location_x + u * width;
            note.y = location_y + v * height;
        }
    }
}

fn apply_resize_location(project: &mut Project, location_id: &LocationId, width: f32) -> bool {
    let Some(location) = find_location_mut(project, location_id) else {
        return false;
    };
    if location.width == width {
        return false;
    }
    location.width = width;
    sync_attached_notes(project, location_id);
    true
}

fn apply_resize_note(
    project: &mut Project,
    note_id: &NoteId,
    width: f32,
    height: Option<f32>,
) -> bool {
    let Some(note) = find_note_mut(project, note_id) else {
        return false;
    };
    if note.width == width && note.height == height {
        return false;
    }
    note.width = width;
    note.height = height;
    true
}

fn apply_move_blocks(project: &mut Project, blocks: &[BlockRef], dx: f32, dy: f32) -> bool {
    if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
        return false;
    }
    let mut location_ids: HashSet<LocationId> = HashSet::new();
    let mut note_ids: HashSet<NoteId> = HashSet::new();
    for block in blocks {
        match block {
            BlockRef::Location(id) => {
                location_ids.insert(id.clone());
            }
            BlockRef::Note(id) => {
                note_ids.insert(id.clone());
            }
        }
    }
    let Project {
        locations, notes, ..
    } = project;
    let mut moved_locations: HashSet<LocationId> = HashSet::new();
    let mut changed = false;
    for location in &mut *locations {
        if location_ids.contains(&location.id) {
            location.x += dx;
            location.y += dy;
            moved_locations.insert(location.id.clone());
            changed = true;
        }
    }
    for note in &mut *notes {
        let selected = note_ids.contains(&note.id);
        let follows_location = match &note.attachment {
            Some(attachment) => moved_locations.contains(&attachment.location_id),
            None => false,
        };
        if follows_location {
            let Some(attachment) = &note.attachment else {
                continue;
            };
            let Some(location) = find_in_slice(locations, &attachment.location_id) else {
                continue;
            };
            let (x, y) = attached_note_pos(location, attachment.u, attachment.v);
            if note.x != x || note.y != y {
                note.x = x;
                note.y = y;
                changed = true;
            }
        } else if selected {
            let old_x = note.x;
            let old_y = note.y;
            let old_attachment = note.attachment.clone();
            let mut new_x = note.x + dx;
            let mut new_y = note.y + dy;
            let mut new_attachment = note.attachment.clone();
            if let Some(attachment) = &mut new_attachment
                && let Some(location) = find_in_slice(locations, &attachment.location_id)
            {
                let (raw_u, raw_v) = raw_attachment(location, new_x, new_y);
                let u = clamp_attach(raw_u);
                let v = clamp_attach(raw_v);
                attachment.u = u;
                attachment.v = v;
                if u != raw_u || v != raw_v {
                    let (x, y) = attached_note_pos(location, u, v);
                    new_x = x;
                    new_y = y;
                }
            }
            let moved = new_x != old_x || new_y != old_y || new_attachment != old_attachment;
            if moved {
                note.x = new_x;
                note.y = new_y;
                note.attachment = new_attachment;
                changed = true;
            }
        }
    }
    changed
}

fn apply_waypoint_drag(
    project: &mut Project,
    path_id: &PathId,
    index: usize,
    dx: f32,
    dy: f32,
) -> bool {
    if dx == 0.0 && dy == 0.0 {
        return false;
    }
    let Some(path) = find_path(project, path_id) else {
        return false;
    };
    if path.routing != PathRouting::Over || path.shape == PathShape::Curved {
        return false;
    }
    let from = path.from.clone();
    let to = path.to.clone();
    let materialized = path.waypoints.is_empty();
    let mut waypoints = if materialized {
        default_waypoints_for(project, path)
    } else {
        path.waypoints.clone()
    };
    let Some(current) = waypoints.get(index).copied() else {
        return false;
    };
    let Some(a) = anchor_world_pos_by_id(project, &from) else {
        return false;
    };
    let Some(b) = anchor_world_pos_by_id(project, &to) else {
        return false;
    };
    let origin = current.to_world(a, b);
    let target = [origin[0] + dx, origin[1] + dy];
    let mut next = PathWaypoint::from_world(a, b, target);
    next.along = next.along.clamp(MIN_WAYPOINT_ALONG, MAX_WAYPOINT_ALONG);
    next.across = next.across.clamp(MIN_WAYPOINT_ACROSS, MAX_WAYPOINT_ACROSS);
    let changed = materialized || next != current;
    waypoints[index] = next;
    let Some(path) = find_path_mut(project, path_id) else {
        return false;
    };
    path.waypoints = waypoints;
    changed
}

fn remove_empty_groups(groups: &mut Vec<Group>, locations: &[Location], notes: &[Note]) {
    groups.retain(|group| {
        let mut has_member = false;
        for location in locations {
            if location.group_id.as_ref() == Some(&group.id) {
                has_member = true;
                break;
            }
        }
        if !has_member {
            for note in notes {
                if note.group_id.as_ref() == Some(&group.id) {
                    has_member = true;
                    break;
                }
            }
        }
        has_member
    });
}

fn next_group_name(groups: &[Group]) -> String {
    let mut number = 1usize;
    loop {
        let candidate = format!("Группа {number}");
        if !groups.iter().any(|g| g.name == candidate) {
            return candidate;
        }
        number += 1;
    }
}

fn next_group_color(groups: &[Group]) -> GroupColor {
    let start = groups.len() % GROUP_COLOR_CYCLE.len();
    for offset in 0..GROUP_COLOR_CYCLE.len() {
        let color = GROUP_COLOR_CYCLE[(start + offset) % GROUP_COLOR_CYCLE.len()];
        if !groups.iter().any(|g| g.color == color) {
            return color;
        }
    }
    GROUP_COLOR_CYCLE[start]
}

fn default_waypoints_for_shape(
    project: &Project,
    path: &Path,
    shape: PathShape,
) -> Vec<PathWaypoint> {
    let from = anchor_world_pos_by_id(project, &path.from);
    let to = anchor_world_pos_by_id(project, &path.to);
    match (from, to) {
        (Some(a), Some(b)) => default_waypoints(a, b, shape),
        _ => default_waypoints([0.0, 0.0], [0.0, 0.0], shape),
    }
}

fn default_waypoints_for(project: &Project, path: &Path) -> Vec<PathWaypoint> {
    default_waypoints_for_shape(project, path, path.shape)
}

fn inline_text<'a>(project: &'a Project, target: &InlineTarget) -> Option<&'a str> {
    match target {
        InlineTarget::LocationTitle(id) => {
            let location = find_location(project, id)?;
            Some(location.title.as_str())
        }
        InlineTarget::PathName(id) => {
            let path = find_path(project, id)?;
            Some(path.name.as_str())
        }
        InlineTarget::PathDuration(id) => {
            let path = find_path(project, id)?;
            Some(path.duration.as_str())
        }
        InlineTarget::NoteTitle(id) => {
            let note = find_note(project, id)?;
            Some(note.title.as_str())
        }
        InlineTarget::NoteText(id) => {
            let note = find_note(project, id)?;
            Some(note.text.as_str())
        }
    }
}

fn inline_text_mut<'a>(project: &'a mut Project, target: &InlineTarget) -> Option<&'a mut String> {
    match target {
        InlineTarget::LocationTitle(id) => Some(&mut find_location_mut(project, id)?.title),
        InlineTarget::PathName(id) => Some(&mut find_path_mut(project, id)?.name),
        InlineTarget::PathDuration(id) => Some(&mut find_path_mut(project, id)?.duration),
        InlineTarget::NoteTitle(id) => Some(&mut find_note_mut(project, id)?.title),
        InlineTarget::NoteText(id) => Some(&mut find_note_mut(project, id)?.text),
    }
}
