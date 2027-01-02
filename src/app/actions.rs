//! Команды состояния атласа: локации, точки, пути, заметки, слои, привязка, группы,
//! транзакции перетаскивания и inline-редактирование.
//!
//! Каждая изменяющая команда записывает одну операцию в `History` (если проект изменился)
//! и не трогает `AssetStore` и камеру; подсветка маршрута лишь очищается от удалённых
//! путей. `Project` — единственное изменяемое доменное состояние.

use std::collections::{HashMap, HashSet};

use thiserror::Error;

use crate::assets::{AssetStatus, AssetStore, ImageAsset, asset_id_from_hash, find_asset_by_hash};
use crate::geometry::{
    DEFAULT_BEND, anchor_world_pos, anchor_world_pos_by_id, default_waypoints, find_anchor,
    note_height, note_width,
};
use crate::model::*;
use crate::theme::ANCHOR_RADIUS;

use super::state::{
    BlockRef, DragKind, DragSession, InlineEdit, InlineTarget, PathTemplate, Selection, Tool,
    block_exists, group_members,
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
    /// Достигнут лимит числа путей в атласе (`MAX_PATHS`).
    #[error("достигнут лимит числа путей в атласе")]
    TooManyPaths,
}

/// Ошибки буфера обмена и дублирования объектов.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ClipboardError {
    /// В буфере обмена нет объектов (или выделение нельзя скопировать).
    #[error("нечего копировать или вставлять")]
    Empty,
    /// В целевой вкладке нет якорей, на которые ссылается вставляемый путь.
    #[error("в целевой вкладке отсутствуют нужные точки привязки")]
    MissingAnchors,
    /// Достигнут лимит числа локаций в атласе (`MAX_LOCATIONS`).
    #[error("достигнут лимит числа локаций в атласе")]
    TooManyLocations,
    /// Достигнут лимит числа заметок в атласе (`MAX_NOTES`).
    #[error("достигнут лимит числа заметок в атласе")]
    TooManyNotes,
    /// Достигнут лимит числа путей в атласе (`MAX_PATHS`).
    #[error("достигнут лимит числа путей в атласе")]
    TooManyPaths,
    /// Достигнут лимит числа групп в атласе (`MAX_GROUPS`).
    #[error("достигнут лимит числа групп в атласе")]
    TooManyGroups,
}

/// Цель привязки заметки для [`attach_note_to`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum NoteTarget {
    /// Локация: заметка хранит нормализованные `u, v` и следует за локацией.
    Location(LocationId),
    /// Точка привязки: заметка хранит мировой offset от якоря.
    Anchor(AnchorId),
    /// Путь: заметка остаётся на месте, связь отображается как ссылка.
    Path(PathId),
    /// Группа: заметка остаётся на месте, связь отображается как ссылка.
    Group(GroupId),
}

/// Природа скопированного выделения: определяет итоговое выделение после вставки.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClipboardOrigin {
    Location,
    Note,
    Path,
    Group,
    Blocks,
}

/// Снимок ассета изображения, переносимый в буфере обмена.
#[derive(Debug, Clone)]
struct CopiedAsset {
    source_id: AssetId,
    asset: ImageAsset,
}

/// Внутренний буфер обмена приложения для копирования/вставки/дублирования объектов.
///
/// Хранит снимки выбранных объектов и их изображений; при вставке все объекты
/// получают новые идентификаторы, а ссылки (группы, привязки заметок, ассеты)
/// переназначаются на копии.
#[derive(Debug, Clone)]
pub struct ObjectClipboard {
    locations: Vec<Location>,
    notes: Vec<Note>,
    paths: Vec<Path>,
    groups: Vec<Group>,
    assets: Vec<CopiedAsset>,
    root_group: Option<GroupId>,
    origin: ClipboardOrigin,
}

impl Default for ObjectClipboard {
    fn default() -> Self {
        Self {
            locations: Vec::new(),
            notes: Vec::new(),
            paths: Vec::new(),
            groups: Vec::new(),
            assets: Vec::new(),
            root_group: None,
            origin: ClipboardOrigin::Blocks,
        }
    }
}

impl ObjectClipboard {
    /// Буфер пуст.
    pub fn is_empty(&self) -> bool {
        self.locations.is_empty()
            && self.notes.is_empty()
            && self.paths.is_empty()
            && self.groups.is_empty()
    }
}

/// Суффикс названия/заголовка копии.
const COPY_SUFFIX: &str = " (копия)";

/// Смещение дубликата относительно оригинала (мировые px).
const DUPLICATE_OFFSET: (f32, f32) = (24.0, 24.0);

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
    /// Один из блоков или групп заблокирован для изменений.
    #[error("объект заблокирован")]
    Locked,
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
    let locked = targets.iter().any(|layer| match layer {
        LayerRef::Location(id) => find_location(&tab.project, id)
            .is_some_and(|location| effective_location_locked(&tab.project, location)),
        LayerRef::Note(id) => find_note(&tab.project, id)
            .is_some_and(|note| effective_note_locked(&tab.project, note)),
        LayerRef::Path(id) => find_path(&tab.project, id)
            .is_some_and(|path| effective_path_locked(&tab.project, path)),
    });
    if locked {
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
        hidden: false,
        locked: false,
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

/// Скрывает или показывает локацию (с историей).
///
/// Скрытие снимает эффективно скрытые объекты с выделения и чистит подсветку
/// маршрута; показ возвращает объект к отрисовке. Доступно и для заблокированной
/// локации. Возвращает `true`, если проект изменился.
pub fn set_location_hidden(tab: &mut AtlasTab, location_id: &LocationId, hidden: bool) -> bool {
    let Some(location) = find_location(&tab.project, location_id) else {
        return false;
    };
    if location.hidden == hidden {
        return false;
    }
    let before = tab.project.clone();
    if let Some(location) = find_location_mut(&mut tab.project, location_id) {
        location.hidden = hidden;
    }
    let changed = tab.history.record(before, &tab.project);
    if changed && hidden {
        drop_hidden_from_selection(tab);
        tab.prune_route_highlight();
    }
    changed
}

/// Блокирует или разблокирует локацию (с историей). Разблокировка доступна
/// всегда; блокировка запрещает мутирующие действия через guards.
pub fn set_location_locked(tab: &mut AtlasTab, location_id: &LocationId, locked: bool) -> bool {
    let Some(location) = find_location(&tab.project, location_id) else {
        return false;
    };
    if location.locked == locked {
        return false;
    }
    let before = tab.project.clone();
    if let Some(location) = find_location_mut(&mut tab.project, location_id) {
        location.locked = locked;
    }
    tab.history.record(before, &tab.project)
}

/// Скрывает или показывает заметку (с историей); скрытие снимает скрытые
/// объекты с выделения и чистит подсветку маршрута.
pub fn set_note_hidden(tab: &mut AtlasTab, note_id: &NoteId, hidden: bool) -> bool {
    let Some(note) = find_note(&tab.project, note_id) else {
        return false;
    };
    if note.hidden == hidden {
        return false;
    }
    let before = tab.project.clone();
    if let Some(note) = find_note_mut(&mut tab.project, note_id) {
        note.hidden = hidden;
    }
    let changed = tab.history.record(before, &tab.project);
    if changed && hidden {
        drop_hidden_from_selection(tab);
        tab.prune_route_highlight();
    }
    changed
}

/// Блокирует или разблокирует заметку (с историей).
pub fn set_note_locked(tab: &mut AtlasTab, note_id: &NoteId, locked: bool) -> bool {
    let Some(note) = find_note(&tab.project, note_id) else {
        return false;
    };
    if note.locked == locked {
        return false;
    }
    let before = tab.project.clone();
    if let Some(note) = find_note_mut(&mut tab.project, note_id) {
        note.locked = locked;
    }
    tab.history.record(before, &tab.project)
}

/// Скрывает или показывает путь (с историей); скрытие снимает скрытые
/// объекты с выделения и чистит подсветку маршрута.
pub fn set_path_hidden(tab: &mut AtlasTab, path_id: &PathId, hidden: bool) -> bool {
    let Some(path) = find_path(&tab.project, path_id) else {
        return false;
    };
    if path.hidden == hidden {
        return false;
    }
    let before = tab.project.clone();
    if let Some(path) = find_path_mut(&mut tab.project, path_id) {
        path.hidden = hidden;
    }
    let changed = tab.history.record(before, &tab.project);
    if changed && hidden {
        drop_hidden_from_selection(tab);
        tab.prune_route_highlight();
    }
    changed
}

/// Блокирует или разблокирует путь (с историей).
pub fn set_path_locked(tab: &mut AtlasTab, path_id: &PathId, locked: bool) -> bool {
    let Some(path) = find_path(&tab.project, path_id) else {
        return false;
    };
    if path.locked == locked {
        return false;
    }
    let before = tab.project.clone();
    if let Some(path) = find_path_mut(&mut tab.project, path_id) {
        path.locked = locked;
    }
    tab.history.record(before, &tab.project)
}

/// Скрывает или показывает группу (с историей); скрытие наследуется участниками
/// и поддеревами, снимает эффективно скрытые объекты с выделения и чистит
/// подсветку маршрута. Доступно и для заблокированной группы.
pub fn set_group_hidden(tab: &mut AtlasTab, group_id: &GroupId, hidden: bool) -> bool {
    let Some(group) = find_group(&tab.project, group_id) else {
        return false;
    };
    if group.hidden == hidden {
        return false;
    }
    let before = tab.project.clone();
    if let Some(group) = find_group_mut(&mut tab.project, group_id) {
        group.hidden = hidden;
    }
    let changed = tab.history.record(before, &tab.project);
    if changed && hidden {
        drop_hidden_from_selection(tab);
        tab.prune_route_highlight();
    }
    changed
}

/// Блокирует или разблокирует группу (с историей); блокировка наследуется
/// участниками и поддеревами.
pub fn set_group_locked(tab: &mut AtlasTab, group_id: &GroupId, locked: bool) -> bool {
    let Some(group) = find_group(&tab.project, group_id) else {
        return false;
    };
    if group.locked == locked {
        return false;
    }
    let before = tab.project.clone();
    if let Some(group) = find_group_mut(&mut tab.project, group_id) {
        group.locked = locked;
    }
    tab.history.record(before, &tab.project)
}

/// Эффективно скрывает или показывает локацию.
///
/// При `hidden = true` выставляется собственный флаг локации (если он уже `true` —
/// no-op, `false`). При `hidden = false` снимаются собственный флаг и флаги всех
/// групп-предков, эффективно скрывающих локацию; одна запись истории. Скрытие
/// снимает скрытые объекты с выделения и чистит подсветку маршрута.
pub fn set_location_hidden_effective(
    tab: &mut AtlasTab,
    location_id: &LocationId,
    hidden: bool,
) -> bool {
    let Some(location) = find_location(&tab.project, location_id) else {
        return false;
    };
    let group_id = location.group_id.clone();
    if hidden {
        if location.hidden {
            return false;
        }
    } else if !location.hidden && !group_chain_has_flag(&tab.project, group_id.as_ref(), true) {
        return false;
    }
    let before = tab.project.clone();
    if let Some(location) = find_location_mut(&mut tab.project, location_id) {
        location.hidden = hidden;
    }
    if !hidden {
        clear_group_chain_flag(&mut tab.project, group_id.as_ref(), true);
    }
    let changed = tab.history.record(before, &tab.project);
    if changed && hidden {
        drop_hidden_from_selection(tab);
        tab.prune_route_highlight();
    }
    changed
}

/// Эффективно блокирует или разблокирует локацию.
///
/// При `locked = true` выставляется собственный флаг (если уже `true` — no-op).
/// При `locked = false` снимаются собственный флаг и флаги всех групп-предков,
/// эффективно блокирующих локацию; одна запись истории.
pub fn set_location_locked_effective(
    tab: &mut AtlasTab,
    location_id: &LocationId,
    locked: bool,
) -> bool {
    let Some(location) = find_location(&tab.project, location_id) else {
        return false;
    };
    let group_id = location.group_id.clone();
    if locked {
        if location.locked {
            return false;
        }
    } else if !location.locked && !group_chain_has_flag(&tab.project, group_id.as_ref(), false) {
        return false;
    }
    let before = tab.project.clone();
    if let Some(location) = find_location_mut(&mut tab.project, location_id) {
        location.locked = locked;
    }
    if !locked {
        clear_group_chain_flag(&mut tab.project, group_id.as_ref(), false);
    }
    tab.history.record(before, &tab.project)
}

/// Эффективно скрывает или показывает заметку.
///
/// При `hidden = true` выставляется собственный флаг заметки (если уже `true` —
/// no-op). При `hidden = false` снимаются собственный флаг и флаги всех
/// групп-предков, эффективно скрывающих заметку; одна запись истории. Скрытие
/// снимает скрытые объекты с выделения и чистит подсветку маршрута.
pub fn set_note_hidden_effective(tab: &mut AtlasTab, note_id: &NoteId, hidden: bool) -> bool {
    let Some(note) = find_note(&tab.project, note_id) else {
        return false;
    };
    let group_id = note.group_id.clone();
    if hidden {
        if note.hidden {
            return false;
        }
    } else if !note.hidden && !group_chain_has_flag(&tab.project, group_id.as_ref(), true) {
        return false;
    }
    let before = tab.project.clone();
    if let Some(note) = find_note_mut(&mut tab.project, note_id) {
        note.hidden = hidden;
    }
    if !hidden {
        clear_group_chain_flag(&mut tab.project, group_id.as_ref(), true);
    }
    let changed = tab.history.record(before, &tab.project);
    if changed && hidden {
        drop_hidden_from_selection(tab);
        tab.prune_route_highlight();
    }
    changed
}

/// Эффективно блокирует или разблокирует заметку.
///
/// При `locked = true` выставляется собственный флаг (если уже `true` — no-op).
/// При `locked = false` снимаются собственный флаг и флаги всех групп-предков,
/// эффективно блокирующих заметку; одна запись истории.
pub fn set_note_locked_effective(tab: &mut AtlasTab, note_id: &NoteId, locked: bool) -> bool {
    let Some(note) = find_note(&tab.project, note_id) else {
        return false;
    };
    let group_id = note.group_id.clone();
    if locked {
        if note.locked {
            return false;
        }
    } else if !note.locked && !group_chain_has_flag(&tab.project, group_id.as_ref(), false) {
        return false;
    }
    let before = tab.project.clone();
    if let Some(note) = find_note_mut(&mut tab.project, note_id) {
        note.locked = locked;
    }
    if !locked {
        clear_group_chain_flag(&mut tab.project, group_id.as_ref(), false);
    }
    tab.history.record(before, &tab.project)
}

/// Эффективно скрывает или показывает путь.
///
/// При `hidden = true` выставляется собственный флаг пути (если уже `true` —
/// no-op, `false`). При `hidden = false` снимается только `path.hidden` (локации-концы
/// не изменяются); если собственный флаг уже `false` — no-op, даже если путь скрыт
/// концом. Одна запись истории; скрытие чистит выделение и подсветку маршрута.
pub fn set_path_hidden_effective(tab: &mut AtlasTab, path_id: &PathId, hidden: bool) -> bool {
    let Some(path) = find_path(&tab.project, path_id) else {
        return false;
    };
    if path.hidden == hidden {
        return false;
    }
    let before = tab.project.clone();
    if let Some(path) = find_path_mut(&mut tab.project, path_id) {
        path.hidden = hidden;
    }
    let changed = tab.history.record(before, &tab.project);
    if changed && hidden {
        drop_hidden_from_selection(tab);
        tab.prune_route_highlight();
    }
    changed
}

/// Эффективно блокирует или разблокирует путь: выставляет/снимает только
/// `path.locked`; если флаг уже равен `locked` — no-op (`false`). Одна запись истории.
pub fn set_path_locked_effective(tab: &mut AtlasTab, path_id: &PathId, locked: bool) -> bool {
    let Some(path) = find_path(&tab.project, path_id) else {
        return false;
    };
    if path.locked == locked {
        return false;
    }
    let before = tab.project.clone();
    if let Some(path) = find_path_mut(&mut tab.project, path_id) {
        path.locked = locked;
    }
    tab.history.record(before, &tab.project)
}

/// Эффективно скрывает или показывает группу.
///
/// При `hidden = true` выставляется собственный флаг группы (если уже `true` —
/// no-op). При `hidden = false` снимаются собственный флаг группы и флаги всех
/// её предков, эффективно скрывающих группу; одна запись истории. Скрытие
/// снимает скрытые объекты с выделения и чистит подсветку маршрута.
pub fn set_group_hidden_effective(tab: &mut AtlasTab, group_id: &GroupId, hidden: bool) -> bool {
    let Some(group) = find_group(&tab.project, group_id) else {
        return false;
    };
    if hidden {
        if group.hidden {
            return false;
        }
    } else if !group_chain_has_flag(&tab.project, Some(group_id), true) {
        return false;
    }
    let before = tab.project.clone();
    if hidden {
        if let Some(group) = find_group_mut(&mut tab.project, group_id) {
            group.hidden = true;
        }
    } else {
        clear_group_chain_flag(&mut tab.project, Some(group_id), true);
    }
    let changed = tab.history.record(before, &tab.project);
    if changed && hidden {
        drop_hidden_from_selection(tab);
        tab.prune_route_highlight();
    }
    changed
}

/// Эффективно блокирует или разблокирует группу.
///
/// При `locked = true` выставляется собственный флаг группы (если уже `true` —
/// no-op). При `locked = false` снимаются собственный флаг группы и флаги всех
/// её предков, эффективно блокирующих группу; одна запись истории.
pub fn set_group_locked_effective(tab: &mut AtlasTab, group_id: &GroupId, locked: bool) -> bool {
    let Some(group) = find_group(&tab.project, group_id) else {
        return false;
    };
    if locked {
        if group.locked {
            return false;
        }
    } else if !group_chain_has_flag(&tab.project, Some(group_id), false) {
        return false;
    }
    let before = tab.project.clone();
    if locked {
        if let Some(group) = find_group_mut(&mut tab.project, group_id) {
            group.locked = true;
        }
    } else {
        clear_group_chain_flag(&mut tab.project, Some(group_id), false);
    }
    tab.history.record(before, &tab.project)
}

/// Первая локация-конец пути (`from`, затем `to`), которая эффективно скрыта
/// (собственный флаг или скрытая группа). Если якорь отсутствует или концы
/// видимы, возвращает `None`.
pub fn path_hidden_endpoint(project: &Project, path: &Path) -> Option<LocationId> {
    for anchor_id in [&path.from, &path.to] {
        let Some(location) = project.locations.iter().find(|location| {
            location
                .anchors
                .iter()
                .any(|anchor| &anchor.id == anchor_id)
        }) else {
            continue;
        };
        if effective_location_hidden(project, location) {
            return Some(location.id.clone());
        }
    }
    None
}

/// Есть ли в поддереве группы цели, которые запретят каскадное удаление группы:
/// эффективно заблокированные локации/заметки поддерева, эффективно заблокированная
/// прикреплённая заметка у локации поддерева или эффективно заблокированный путь,
/// использующий якоря локации поддерева (те же условия, что guards удаления).
pub fn group_has_locked_deletion_targets(project: &Project, group_id: &GroupId) -> bool {
    let Some(probe) = group_deletion_probe(project, group_id) else {
        return false;
    };
    if group_subtree_is_locked(project, group_id) {
        return true;
    }
    let blocks = group_members(project, group_id);
    let mut anchor_ids: HashSet<AnchorId> = HashSet::new();
    for block in &blocks {
        if let BlockRef::Location(id) = block
            && let Some(location) = find_location(project, id)
        {
            for anchor in &location.anchors {
                anchor_ids.insert(anchor.id.clone());
            }
        }
    }
    if project
        .paths
        .iter()
        .any(|path| path_uses_anchor(path, &anchor_ids) && effective_path_locked(project, path))
    {
        return true;
    }
    locked_note_targets_removed(project, &probe)
}

/// Проект после каскадного удаления группы (без изменения привязок заметок) —
/// используется для проверки, какие цели привязок исчезнут.
fn group_deletion_probe(project: &Project, group_id: &GroupId) -> Option<Project> {
    find_group(project, group_id)?;
    let removed: HashSet<GroupId> = group_descendant_ids(project, group_id)
        .into_iter()
        .collect();
    let blocks = group_members(project, group_id);
    let mut location_ids: HashSet<LocationId> = HashSet::new();
    let mut anchor_ids: HashSet<AnchorId> = HashSet::new();
    let mut note_ids: HashSet<NoteId> = HashSet::new();
    for block in &blocks {
        match block {
            BlockRef::Location(id) => {
                location_ids.insert(id.clone());
                if let Some(location) = find_location(project, id) {
                    for anchor in &location.anchors {
                        anchor_ids.insert(anchor.id.clone());
                    }
                }
            }
            BlockRef::Note(id) => {
                note_ids.insert(id.clone());
            }
        }
    }
    let mut probe = project.clone();
    probe
        .locations
        .retain(|location| !location_ids.contains(&location.id));
    probe
        .paths
        .retain(|path| !path_uses_anchor(path, &anchor_ids));
    probe.notes.retain(|note| !note_ids.contains(&note.id));
    probe.groups.retain(|group| !removed.contains(&group.id));
    {
        let Project {
            locations,
            notes,
            groups,
            ..
        } = &mut probe;
        remove_empty_groups(groups, locations, notes);
    }
    Some(probe)
}

/// Удаляет локацию каскадно: её точки и все связанные с ними пути; прикреплённые
/// заметки открепляются и сохраняются на месте. Опустевшие группы удаляются.
/// Ассеты не удаляются — Undo возвращает карточку с картинкой.
pub fn delete_location(tab: &mut AtlasTab, location_id: &LocationId) -> bool {
    let Some(location) = find_location(&tab.project, location_id) else {
        return false;
    };
    if effective_location_locked(&tab.project, location) {
        return false;
    }
    let mut anchor_ids: HashSet<AnchorId> = HashSet::new();
    for anchor in &location.anchors {
        anchor_ids.insert(anchor.id.clone());
    }
    if tab.project.paths.iter().any(|path| {
        path_uses_anchor(path, &anchor_ids) && effective_path_locked(&tab.project, path)
    }) {
        return false;
    }
    let mut probe = tab.project.clone();
    probe.locations.retain(|item| &item.id != location_id);
    probe
        .paths
        .retain(|path| !path_uses_anchor(path, &anchor_ids));
    {
        let Project {
            locations,
            notes,
            groups,
            ..
        } = &mut probe;
        remove_empty_groups(groups, locations, notes);
    }
    if locked_note_targets_removed(&tab.project, &probe) {
        return false;
    }
    let before = tab.project.clone();
    {
        let Project {
            locations,
            paths,
            notes,
            groups,
            ..
        } = &mut tab.project;
        locations.retain(|item| &item.id != location_id);
        paths.retain(|path| !path_uses_anchor(path, &anchor_ids));
        remove_empty_groups(groups, locations, notes);
    }
    clear_dangling_note_attachments(&mut tab.project);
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
    if effective_location_locked(&tab.project, location) {
        return false;
    }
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
    if effective_location_locked(&tab.project, location) {
        return false;
    }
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
    if effective_location_locked(&tab.project, location) {
        return false;
    }
    if locked_attached_notes(&tab.project, &HashSet::from([location_id.clone()])) {
        return false;
    }
    if location.x == x && location.y == y {
        return false;
    }
    let before = tab.project.clone();
    if let Some(location) = find_location_mut(&mut tab.project, location_id) {
        location.x = x;
        location.y = y;
    }
    sync_note_attachments_for_location(&mut tab.project, location_id);
    tab.history.record(before, &tab.project)
}

/// Сдвигает локацию на `(dx, dy)`; прикреплённые заметки следуют за ней.
pub fn move_location(tab: &mut AtlasTab, location_id: &LocationId, dx: f32, dy: f32) -> bool {
    if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
        return false;
    }
    let Some(location) = find_location(&tab.project, location_id) else {
        return false;
    };
    if effective_location_locked(&tab.project, location) {
        return false;
    }
    if locked_attached_notes(&tab.project, &HashSet::from([location_id.clone()])) {
        return false;
    }
    let before = tab.project.clone();
    let blocks = [BlockRef::Location(location_id.clone())];
    apply_move_blocks(&mut tab.project, &blocks, dx, dy);
    sync_note_attachments_for_location(&mut tab.project, location_id);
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
    if effective_location_locked(&tab.project, location) {
        return false;
    }
    if locked_attached_notes(&tab.project, &HashSet::from([location_id.clone()])) {
        return false;
    }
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
    if effective_note_locked(&tab.project, note) {
        return false;
    }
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
    if effective_location_locked(&tab.project, location) {
        return None;
    }
    if location.anchors.len() >= MAX_ANCHORS_PER_LOCATION {
        return None;
    }
    let anchor = Anchor {
        id: AnchorId(new_id("pin")),
        name: format!("Точка {}", location.anchors.len() + 1),
        u: u.clamp(0.0, 1.0),
        v: v.clamp(0.0, 1.0),
        size: None,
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

/// Задаёт индивидуальный радиус маркера точки привязки в мировых px.
///
/// `Some(size)` ограничивается `[MIN_ANCHOR_SIZE, MAX_ANCHOR_SIZE]`; `None` возвращает
/// стандартный размер. Неконечный размер отклоняется (`false`). Заблокированная или
/// скрытая локация точки и якорь с эффективно заблокированной Anchor-заметкой не
/// изменяются; no-op возвращает `false`; при изменении пишется одна запись истории.
pub fn set_anchor_size(tab: &mut AtlasTab, anchor_id: &AnchorId, size: Option<f32>) -> bool {
    let Some((location, anchor)) = find_anchor(&tab.project, anchor_id) else {
        return false;
    };
    if effective_location_locked(&tab.project, location)
        || effective_location_hidden(&tab.project, location)
    {
        return false;
    }
    if locked_anchor_attached_notes(&tab.project, anchor_id) {
        return false;
    }
    let size = match size {
        Some(value) => {
            if !value.is_finite() {
                return false;
            }
            Some(value.clamp(MIN_ANCHOR_SIZE, MAX_ANCHOR_SIZE))
        }
        None => None,
    };
    if anchor.size == size {
        return false;
    }
    let before = tab.project.clone();
    if let Some(anchor) = find_anchor_mut(&mut tab.project, anchor_id) {
        anchor.size = size;
    }
    tab.history.record(before, &tab.project)
}

/// Есть ли на якоре эффективно заблокированная заметка с Anchor-целью.
///
/// UI и полотно используют helper, чтобы отключать ползунок/ручку размера якоря и
/// показывать подсказку: при `true` [`set_anchor_size`] и `DragKind::ResizeAnchor`
/// отклоняют изменение без изменения проекта.
pub fn anchor_has_locked_attached_note(project: &Project, anchor_id: &AnchorId) -> bool {
    locked_anchor_attached_notes(project, anchor_id)
}

/// Удаляет точку привязки и все связанные с ней пути. Если точка была выделена,
/// выделяется её локация (как в макете).
pub fn delete_anchor(tab: &mut AtlasTab, anchor_id: &AnchorId) -> bool {
    let Some((location, _)) = find_anchor(&tab.project, anchor_id) else {
        return false;
    };
    if effective_location_locked(&tab.project, location) {
        return false;
    }
    if tab.project.paths.iter().any(|path| {
        (&path.from == anchor_id || &path.to == anchor_id)
            && effective_path_locked(&tab.project, path)
    }) {
        return false;
    }
    let mut probe = tab.project.clone();
    for location in &mut probe.locations {
        location.anchors.retain(|anchor| &anchor.id != anchor_id);
    }
    probe
        .paths
        .retain(|path| &path.from != anchor_id && &path.to != anchor_id);
    if locked_note_targets_removed(&tab.project, &probe) {
        return false;
    }
    let location_id = location.id.clone();
    let was_selected = matches!(&tab.selection, Selection::Anchor(id) if id == anchor_id);
    let before = tab.project.clone();
    for location in &mut tab.project.locations {
        location.anchors.retain(|anchor| &anchor.id != anchor_id);
    }
    tab.project
        .paths
        .retain(|path| &path.from != anchor_id && &path.to != anchor_id);
    clear_dangling_note_attachments(&mut tab.project);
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
    let Some((location, anchor)) = find_anchor(&tab.project, anchor_id) else {
        return false;
    };
    if effective_location_locked(&tab.project, location) {
        return false;
    }
    if anchor.name == name {
        return false;
    }
    let before = tab.project.clone();
    if let Some(anchor) = find_anchor_mut(&mut tab.project, anchor_id) {
        anchor.name = name;
    }
    tab.history.record(before, &tab.project)
}

/// Создаёт путь между двумя существующими точками привязки с параметрами шаблона
/// по умолчанию (`Road`/`Curved`/`Over`/`false`).
///
/// Параллельные пути между одной парой точек разрешены, как и путь из точки в неё же
/// запрещён (`PathError::SameAnchor`). Новый путь получает `DEFAULT_BEND`,
/// `DEFAULT_TRAVEL_HOURS`, `DEFAULT_PATH_Z`, становится выделенным; инструмент
/// (`tab.tool`) не меняется, inline-редактирование не открывается. При достижении
/// `MAX_PATHS` возвращается `PathError::TooManyPaths`. При ошибке проект и история
/// не меняются.
pub fn add_path(tab: &mut AtlasTab, from: &AnchorId, to: &AnchorId) -> Result<PathId, PathError> {
    add_path_with_template(tab, from, to, &PathTemplate::default())
}

/// Создаёт путь между двумя существующими точками привязки, применяя параметры
/// шаблона (`kind`, `shape`, `routing`, `bidirectional`).
///
/// `tab.tool` не меняется, inline-редактирование не открывается; при ошибке проект
/// и история не меняются.
pub fn add_path_with_template(
    tab: &mut AtlasTab,
    from: &AnchorId,
    to: &AnchorId,
    template: &PathTemplate,
) -> Result<PathId, PathError> {
    if find_anchor(&tab.project, from).is_none() {
        return Err(PathError::AnchorNotFound(from.clone()));
    }
    if find_anchor(&tab.project, to).is_none() {
        return Err(PathError::AnchorNotFound(to.clone()));
    }
    if from == to {
        return Err(PathError::SameAnchor);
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
        kind: template.kind,
        shape: template.shape,
        routing: template.routing,
        bidirectional: template.bidirectional,
        bend: DEFAULT_BEND,
        waypoints: Vec::new(),
        description: String::new(),
        z_index: DEFAULT_PATH_Z,
        hidden: false,
        locked: false,
    };
    let before = tab.project.clone();
    tab.project.paths.push(path);
    tab.history.record(before, &tab.project);
    tab.selection = Selection::Path(id.clone());
    Ok(id)
}

/// Копирует выделение во внутренний буфер обмена.
///
/// `Selection::Location` копирует локацию с якорями и снимком изображения,
/// `Selection::Note` — заметку, `Selection::Path` — путь с теми же `from`/`to`,
/// `Selection::Group` — группу, всё её поддерево и участников, `Selection::Multi` —
/// выбранные блоки с якорями без групп. `Selection::Anchor` и `Selection::None`
/// не копируются (`None`).
pub fn copy_selection(
    project: &Project,
    assets: &AssetStore,
    selection: &Selection,
) -> Option<ObjectClipboard> {
    match selection {
        Selection::None | Selection::Anchor(_) => None,
        Selection::Location(id) => build_clipboard(
            project,
            assets,
            &[BlockRef::Location(id.clone())],
            Vec::new(),
            None,
            ClipboardOrigin::Location,
        ),
        Selection::Note(id) => build_clipboard(
            project,
            assets,
            &[BlockRef::Note(id.clone())],
            Vec::new(),
            None,
            ClipboardOrigin::Note,
        ),
        Selection::Path(id) => {
            let path = find_path(project, id)?.clone();
            Some(ObjectClipboard {
                paths: vec![path],
                origin: ClipboardOrigin::Path,
                ..ObjectClipboard::default()
            })
        }
        Selection::Group(group_id) => {
            find_group(project, group_id)?;
            let descendants = group_descendant_ids(project, group_id);
            let groups: Vec<Group> = descendants
                .iter()
                .filter_map(|id| find_group(project, id).cloned())
                .collect();
            let blocks = group_members(project, group_id);
            build_clipboard(
                project,
                assets,
                &blocks,
                groups,
                Some(group_id.clone()),
                ClipboardOrigin::Group,
            )
        }
        Selection::Multi(set) => {
            let mut blocks: Vec<BlockRef> = set.iter().cloned().collect();
            blocks.sort();
            build_clipboard(
                project,
                assets,
                &blocks,
                Vec::new(),
                None,
                ClipboardOrigin::Blocks,
            )
        }
    }
}

fn build_clipboard(
    project: &Project,
    assets: &AssetStore,
    blocks: &[BlockRef],
    groups: Vec<Group>,
    root_group: Option<GroupId>,
    origin: ClipboardOrigin,
) -> Option<ObjectClipboard> {
    let mut locations = Vec::new();
    let mut notes = Vec::new();
    let mut copied_assets: Vec<CopiedAsset> = Vec::new();
    for block in blocks {
        match block {
            BlockRef::Location(id) => {
                let Some(location) = find_location(project, id) else {
                    continue;
                };
                if let Some(asset) = assets.get(&location.image)
                    && !copied_assets
                        .iter()
                        .any(|item| item.source_id == location.image)
                {
                    copied_assets.push(CopiedAsset {
                        source_id: location.image.clone(),
                        asset: asset.clone(),
                    });
                }
                locations.push(location.clone());
            }
            BlockRef::Note(id) => {
                if let Some(note) = find_note(project, id) {
                    notes.push(note.clone());
                }
            }
        }
    }
    if locations.is_empty() && notes.is_empty() && groups.is_empty() {
        return None;
    }
    Some(ObjectClipboard {
        locations,
        notes,
        groups,
        assets: copied_assets,
        root_group,
        origin,
        ..ObjectClipboard::default()
    })
}

/// Вставляет объекты из буфера обмена в вкладку со смещением `(dx, dy)` мировых px.
///
/// Все объекты получают новые идентификаторы; к названию/заголовку добавляется
/// « (копия)» в пределах лимитов длины. Изображения локаций переносятся в
/// `tab.assets` копиями `ImageAsset` по content hash. Привязка заметки
/// переназначается на скопированную цель (Location/Anchor/Path/Group) или снимается,
/// если цели в буфере нет; `Anchor.size` сохраняется. Для пути проверяются якоря
/// целевой вкладки (`MissingAnchors`).
/// Лимиты проверяются до любых изменений (атомарно); при успехе пишется одна
/// запись истории, а выделение переключается на вставленные объекты.
pub fn paste_clipboard(
    tab: &mut AtlasTab,
    clipboard: &ObjectClipboard,
    offset: (f32, f32),
) -> Result<Selection, ClipboardError> {
    if clipboard.is_empty() {
        return Err(ClipboardError::Empty);
    }
    if tab.project.locations.len() + clipboard.locations.len() > MAX_LOCATIONS {
        return Err(ClipboardError::TooManyLocations);
    }
    if tab.project.notes.len() + clipboard.notes.len() > MAX_NOTES {
        return Err(ClipboardError::TooManyNotes);
    }
    if tab.project.paths.len() + clipboard.paths.len() > MAX_PATHS {
        return Err(ClipboardError::TooManyPaths);
    }
    if tab.project.groups.len() + clipboard.groups.len() > MAX_GROUPS {
        return Err(ClipboardError::TooManyGroups);
    }
    for path in &clipboard.paths {
        if find_anchor(&tab.project, &path.from).is_none()
            || find_anchor(&tab.project, &path.to).is_none()
        {
            return Err(ClipboardError::MissingAnchors);
        }
    }
    let dx = if offset.0.is_finite() { offset.0 } else { 0.0 };
    let dy = if offset.1.is_finite() { offset.1 } else { 0.0 };

    let mut location_map: HashMap<LocationId, LocationId> = HashMap::new();
    for location in &clipboard.locations {
        location_map.insert(location.id.clone(), LocationId(new_id("loc")));
    }
    let mut group_map: HashMap<GroupId, GroupId> = HashMap::new();
    for group in &clipboard.groups {
        group_map.insert(group.id.clone(), GroupId(new_id("grp")));
    }
    let mut anchor_map: HashMap<AnchorId, AnchorId> = HashMap::new();
    for location in &clipboard.locations {
        for anchor in &location.anchors {
            anchor_map.insert(anchor.id.clone(), AnchorId(new_id("pin")));
        }
    }
    let mut path_map: HashMap<PathId, PathId> = HashMap::new();
    for path in &clipboard.paths {
        path_map.insert(path.id.clone(), PathId(new_id("way")));
    }

    let mut asset_map: HashMap<AssetId, AssetId> = HashMap::new();
    let mut new_assets: Vec<(AssetId, ImageAsset)> = Vec::new();
    let mut pending_hashes: HashMap<String, AssetId> = HashMap::new();
    for copied in &clipboard.assets {
        if let Some(existing) = find_asset_by_hash(&tab.assets, &copied.asset.content_hash) {
            asset_map.insert(copied.source_id.clone(), existing);
            continue;
        }
        if let Some(existing) = pending_hashes.get(&copied.asset.content_hash) {
            asset_map.insert(copied.source_id.clone(), existing.clone());
            continue;
        }
        let mut asset = copied.asset.clone();
        match asset.status {
            AssetStatus::Encoding => {
                asset.status = AssetStatus::Pending;
                asset.avif_data_url = None;
            }
            AssetStatus::Ready if asset.avif_data_url.is_none() => {
                asset.status = AssetStatus::Pending;
            }
            _ => {}
        }
        let mut id = asset.id.clone();
        let occupied = |candidate: &AssetId| {
            tab.assets
                .get(candidate)
                .is_some_and(|existing| existing.content_hash != asset.content_hash)
                || new_assets.iter().any(|(existing_id, other)| {
                    existing_id == candidate && other.content_hash != asset.content_hash
                })
        };
        if occupied(&id) {
            id = asset_id_from_hash(&asset.content_hash);
        }
        if occupied(&id) {
            id = AssetId(new_id("asset"));
        }
        asset.id = id.clone();
        pending_hashes.insert(asset.content_hash.clone(), id.clone());
        new_assets.push((id.clone(), asset));
        asset_map.insert(copied.source_id.clone(), id);
    }

    let new_locations: Vec<Location> = clipboard
        .locations
        .iter()
        .map(|location| {
            let id = location_map
                .get(&location.id)
                .cloned()
                .unwrap_or_else(|| LocationId(new_id("loc")));
            let anchors = location
                .anchors
                .iter()
                .map(|anchor| Anchor {
                    id: anchor_map
                        .get(&anchor.id)
                        .cloned()
                        .unwrap_or_else(|| AnchorId(new_id("pin"))),
                    name: anchor.name.clone(),
                    u: anchor.u,
                    v: anchor.v,
                    size: anchor.size,
                })
                .collect();
            let image = asset_map
                .get(&location.image)
                .cloned()
                .unwrap_or_else(|| location.image.clone());
            let group_id = location
                .group_id
                .as_ref()
                .and_then(|group_id| group_map.get(group_id).cloned());
            Location {
                id,
                title: copied_title(&location.title, MAX_TITLE_CHARS),
                description: location.description.clone(),
                image,
                x: finite_or_zero(location.x + dx),
                y: finite_or_zero(location.y + dy),
                width: location.width,
                aspect: location.aspect,
                anchors,
                z_index: location.z_index,
                group_id,
                hidden: location.hidden,
                locked: location.locked,
            }
        })
        .collect();

    let new_notes: Vec<Note> = clipboard
        .notes
        .iter()
        .map(|note| {
            let attachment = note.attachment.as_ref().and_then(|attachment| {
                remap_note_attachment(
                    attachment,
                    &location_map,
                    &anchor_map,
                    &path_map,
                    &group_map,
                )
            });
            let group_id = note
                .group_id
                .as_ref()
                .and_then(|group_id| group_map.get(group_id).cloned());
            Note {
                id: NoteId(new_id("note")),
                x: finite_or_zero(note.x + dx),
                y: finite_or_zero(note.y + dy),
                width: note.width,
                height: note.height,
                tone: note.tone,
                title: copied_title(&note.title, MAX_TITLE_CHARS),
                text: note.text.clone(),
                z_index: note.z_index,
                group_id,
                attachment,
                hidden: note.hidden,
                locked: note.locked,
            }
        })
        .collect();

    let new_paths: Vec<Path> = clipboard
        .paths
        .iter()
        .map(|path| {
            let mut copy = path.clone();
            copy.id = path_map
                .get(&path.id)
                .cloned()
                .unwrap_or_else(|| PathId(new_id("way")));
            copy.name = copied_title(&path.name, MAX_TITLE_CHARS);
            copy
        })
        .collect();

    let new_groups: Vec<Group> = clipboard
        .groups
        .iter()
        .map(|group| {
            let mut copy = group.clone();
            copy.id = group_map
                .get(&group.id)
                .cloned()
                .unwrap_or_else(|| GroupId(new_id("grp")));
            copy.name = copied_title(&group.name, MAX_GROUP_NAME_CHARS);
            copy.parent_id = group
                .parent_id
                .as_ref()
                .and_then(|parent_id| group_map.get(parent_id).cloned());
            copy
        })
        .collect();

    let selection = match clipboard.origin {
        ClipboardOrigin::Path => new_paths
            .first()
            .map(|path| Selection::Path(path.id.clone()))
            .unwrap_or(Selection::None),
        ClipboardOrigin::Group => clipboard
            .root_group
            .as_ref()
            .and_then(|root| group_map.get(root))
            .map(|group_id| Selection::Group(group_id.clone()))
            .unwrap_or(Selection::None),
        ClipboardOrigin::Location | ClipboardOrigin::Note | ClipboardOrigin::Blocks => {
            let blocks = new_locations
                .iter()
                .map(|location| BlockRef::Location(location.id.clone()))
                .chain(new_notes.iter().map(|note| BlockRef::Note(note.id.clone())));
            Selection::from_blocks(blocks)
        }
    };

    let before = tab.project.clone();
    for (id, asset) in new_assets {
        tab.assets.insert(id, asset);
    }
    tab.project.locations.extend(new_locations);
    tab.project.notes.extend(new_notes);
    tab.project.paths.extend(new_paths);
    tab.project.groups.extend(new_groups);
    sync_note_attachments(&mut tab.project);
    tab.history.record(before, &tab.project);
    tab.selection = selection.clone();
    Ok(selection)
}

/// Дублирует выделение: копирует его и вставляет в ту же вкладку со смещением
/// `+24, +24` мировых px (одна запись истории).
pub fn duplicate_selection(
    tab: &mut AtlasTab,
    selection: &Selection,
) -> Result<Selection, ClipboardError> {
    let clipboard =
        copy_selection(&tab.project, &tab.assets, selection).ok_or(ClipboardError::Empty)?;
    paste_clipboard(tab, &clipboard, DUPLICATE_OFFSET)
}

fn copied_title(text: &str, max_chars: usize) -> String {
    let keep = max_chars.saturating_sub(COPY_SUFFIX.chars().count());
    let mut result: String = text.chars().take(keep).collect();
    result.push_str(COPY_SUFFIX);
    result
}

fn remap_note_attachment(
    attachment: &NoteAttachment,
    location_map: &HashMap<LocationId, LocationId>,
    anchor_map: &HashMap<AnchorId, AnchorId>,
    path_map: &HashMap<PathId, PathId>,
    group_map: &HashMap<GroupId, GroupId>,
) -> Option<NoteAttachment> {
    match attachment {
        NoteAttachment::Location { location_id, u, v } => {
            location_map
                .get(location_id)
                .map(|new_id| NoteAttachment::Location {
                    location_id: new_id.clone(),
                    u: *u,
                    v: *v,
                })
        }
        NoteAttachment::Anchor {
            anchor_id,
            offset_x,
            offset_y,
        } => anchor_map
            .get(anchor_id)
            .map(|new_id| NoteAttachment::Anchor {
                anchor_id: new_id.clone(),
                offset_x: *offset_x,
                offset_y: *offset_y,
            }),
        NoteAttachment::Path { path_id } => {
            path_map.get(path_id).map(|new_id| NoteAttachment::Path {
                path_id: new_id.clone(),
            })
        }
        NoteAttachment::Group { group_id } => {
            group_map.get(group_id).map(|new_id| NoteAttachment::Group {
                group_id: new_id.clone(),
            })
        }
    }
}

/// Удаляет путь; если он был выделен, выделение снимается.
pub fn delete_path(tab: &mut AtlasTab, path_id: &PathId) -> bool {
    let Some(path) = find_path(&tab.project, path_id) else {
        return false;
    };
    if effective_path_locked(&tab.project, path) {
        return false;
    }
    if tab.project.notes.iter().any(|note| {
        effective_note_locked(&tab.project, note)
            && matches!(
                note.attachment.as_ref(),
                Some(NoteAttachment::Path { path_id: target }) if target == path_id
            )
    }) {
        return false;
    }
    let before = tab.project.clone();
    tab.project.paths.retain(|path| &path.id != path_id);
    clear_dangling_note_attachments(&mut tab.project);
    tab.history.record(before, &tab.project);
    tab.normalize_selection();
    tab.prune_route_highlight();
    true
}

/// Разворачивает направление пути: меняет `from`/`to` местами, меняет знак `bend`
/// и зеркалит `waypoints` так, чтобы нарисованная кривая осталась на прежнем месте.
pub fn swap_path_direction(tab: &mut AtlasTab, path_id: &PathId) -> bool {
    let Some(path) = find_path(&tab.project, path_id) else {
        return false;
    };
    if effective_path_locked(&tab.project, path) {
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
    if effective_path_locked(&tab.project, path) {
        return false;
    }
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
    if effective_path_locked(&tab.project, path) {
        return false;
    }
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
    if effective_path_locked(&tab.project, path) {
        return false;
    }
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
    if effective_path_locked(&tab.project, path) {
        return false;
    }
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
    if effective_path_locked(&tab.project, path) {
        return false;
    }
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
    if effective_path_locked(&tab.project, path) {
        return false;
    }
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
    if effective_path_locked(&tab.project, path) {
        return false;
    }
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
    if effective_path_locked(&tab.project, path) {
        return false;
    }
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
    if effective_path_locked(&tab.project, path) {
        return false;
    }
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
    if effective_path_locked(&tab.project, path) {
        return false;
    }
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
    if effective_path_locked(&tab.project, path) {
        return false;
    }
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
    if effective_path_locked(&tab.project, path) {
        return false;
    }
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
    if effective_path_locked(&tab.project, path) {
        return false;
    }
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
    if effective_path_locked(&tab.project, path) {
        return false;
    }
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
        hidden: false,
        locked: false,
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
    let Some(note) = find_note(&tab.project, note_id) else {
        return false;
    };
    if effective_note_locked(&tab.project, note) {
        return false;
    }
    let mut probe = tab.project.clone();
    probe.notes.retain(|note| &note.id != note_id);
    {
        let Project {
            locations,
            notes,
            groups,
            ..
        } = &mut probe;
        remove_empty_groups(groups, locations, notes);
    }
    if locked_note_targets_removed(&tab.project, &probe) {
        return false;
    }
    let before = tab.project.clone();
    {
        tab.project.notes.retain(|note| &note.id != note_id);
        let Project {
            locations,
            notes,
            groups,
            ..
        } = &mut tab.project;
        remove_empty_groups(groups, locations, notes);
    }
    clear_dangling_note_attachments(&mut tab.project);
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
    if effective_note_locked(&tab.project, note) {
        return false;
    }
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
    if effective_note_locked(&tab.project, note) {
        return false;
    }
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
    if effective_note_locked(&tab.project, note) {
        return false;
    }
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
    let Some(note) = find_note(&tab.project, note_id) else {
        return false;
    };
    if effective_note_locked(&tab.project, note) {
        return false;
    }
    let before = tab.project.clone();
    let blocks = [BlockRef::Note(note_id.clone())];
    if !apply_move_blocks(&mut tab.project, &blocks, dx, dy) {
        return false;
    }
    tab.history.record(before, &tab.project)
}

/// Прикрепляет заметку к цели (`NoteTarget`), заменяя прежнюю привязку.
///
/// Для локации `u, v` вычисляются из текущей мировой позиции заметки (с ограничением
/// `[MIN_ATTACH, MAX_ATTACH]`), `x, y` синхронизируются с ними. Для точки сохраняется
/// мировой offset от якоря (`offset_x = note.x - anchor_world.x`, `offset_y = note.y -
/// anchor_world.y`), позиция заметки не меняется. Для пути и группы сохраняется только
/// ссылка, позиция не меняется. Заблокированная заметка и отсутствующая цель
/// отклоняются (`false`); совпадающая привязка — no-op (`false`); одна запись истории.
pub fn attach_note_to(tab: &mut AtlasTab, note_id: &NoteId, target: &NoteTarget) -> bool {
    let Some(note) = find_note(&tab.project, note_id) else {
        return false;
    };
    if effective_note_locked(&tab.project, note) {
        return false;
    }
    let (attachment, new_x, new_y) = match target {
        NoteTarget::Location(location_id) => {
            let Some(location) = find_location(&tab.project, location_id) else {
                return false;
            };
            if !is_valid_location_geometry(location) {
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
            (
                NoteAttachment::Location {
                    location_id: location_id.clone(),
                    u,
                    v,
                },
                x,
                y,
            )
        }
        NoteTarget::Anchor(anchor_id) => {
            let Some((location, anchor)) = find_anchor(&tab.project, anchor_id) else {
                return false;
            };
            if !is_valid_location_geometry(location) {
                return false;
            }
            let world = anchor_world_pos(location, anchor);
            let offset_x = note.x - world[0];
            let offset_y = note.y - world[1];
            if !offset_x.is_finite() || !offset_y.is_finite() {
                return false;
            }
            (
                NoteAttachment::Anchor {
                    anchor_id: anchor_id.clone(),
                    offset_x,
                    offset_y,
                },
                note.x,
                note.y,
            )
        }
        NoteTarget::Path(path_id) => {
            if find_path(&tab.project, path_id).is_none() {
                return false;
            }
            (
                NoteAttachment::Path {
                    path_id: path_id.clone(),
                },
                note.x,
                note.y,
            )
        }
        NoteTarget::Group(group_id) => {
            if find_group(&tab.project, group_id).is_none() {
                return false;
            }
            (
                NoteAttachment::Group {
                    group_id: group_id.clone(),
                },
                note.x,
                note.y,
            )
        }
    };
    if note.attachment.as_ref() == Some(&attachment) && note.x == new_x && note.y == new_y {
        return false;
    }
    let before = tab.project.clone();
    if let Some(note) = find_note_mut(&mut tab.project, note_id) {
        note.attachment = Some(attachment);
        note.x = new_x;
        note.y = new_y;
    }
    tab.history.record(before, &tab.project)
}

/// Прикрепляет заметку к локации (обёртка [`attach_note_to`] для `NoteTarget::Location`).
pub fn attach_note(tab: &mut AtlasTab, note_id: &NoteId, location_id: &LocationId) -> bool {
    attach_note_to(tab, note_id, &NoteTarget::Location(location_id.clone()))
}

/// Открепляет заметку, сохраняя её текущие мировые координаты `x, y`.
pub fn detach_note(tab: &mut AtlasTab, note_id: &NoteId) -> bool {
    let Some(note) = find_note(&tab.project, note_id) else {
        return false;
    };
    if effective_note_locked(&tab.project, note) {
        return false;
    }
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
        if block_is_locked(&tab.project, block) {
            return Err(GroupError::Locked);
        }
    }
    if tab.project.groups.len() >= MAX_GROUPS {
        return Err(GroupError::TooManyGroups);
    }
    let group_id = GroupId(new_id("grp"));
    let name = next_group_name(&tab.project.groups);
    let color = next_group_color(&tab.project.groups);
    let before = tab.project.clone();
    let mut next = tab.project.clone();
    {
        let Project {
            locations,
            notes,
            groups,
            ..
        } = &mut next;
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
            parent_id: None,
            hidden: false,
            locked: false,
        });
        remove_empty_groups(groups, locations, notes);
    }
    if locked_note_targets_removed(&tab.project, &next) {
        return Err(GroupError::Locked);
    }
    clear_dangling_note_attachments(&mut next);
    tab.project = next;
    tab.history.record(before, &tab.project);
    tab.selection = Selection::Group(group_id.clone());
    Ok(group_id)
}

/// Разгруппировывает группу: дочерние группы и участники поднимаются к родителю
/// удаляемой группы (или становятся корневыми), сама группа удаляется.
/// Выделение нормализуется, скрытые объекты снимаются с выбора. Заблокированная
/// группа (или её заблокированное поддерево/участники) не изменяется (`false`).
pub fn ungroup(tab: &mut AtlasTab, group_id: &GroupId) -> bool {
    let Some(group) = find_group(&tab.project, group_id) else {
        return false;
    };
    if group_subtree_is_locked(&tab.project, group_id) {
        return false;
    }
    if tab.project.notes.iter().any(|note| {
        effective_note_locked(&tab.project, note)
            && matches!(
                note.attachment.as_ref(),
                Some(NoteAttachment::Group { group_id: target }) if target == group_id
            )
    }) {
        return false;
    }
    let parent = group.parent_id.clone();
    let before = tab.project.clone();
    tab.project.groups.retain(|group| &group.id != group_id);
    for child in &mut tab.project.groups {
        if child.parent_id.as_ref() == Some(group_id) {
            child.parent_id = parent.clone();
        }
    }
    for location in &mut tab.project.locations {
        if location.group_id.as_ref() == Some(group_id) {
            location.group_id = parent.clone();
        }
    }
    for note in &mut tab.project.notes {
        if note.group_id.as_ref() == Some(group_id) {
            note.group_id = parent.clone();
        }
    }
    clear_dangling_note_attachments(&mut tab.project);
    tab.history.record(before, &tab.project);
    tab.normalize_selection();
    drop_hidden_from_selection(tab);
    tab.prune_route_highlight();
    true
}

/// Удаляет группу каскадно по поддереву: саму группу, все дочерние группы и всех
/// участников (локации с якорями/путями и заметки). Одна запись истории; прикреплённые
/// извне заметки открепляются. Заблокированное поддерево, участники, их пути или
/// прикреплённые заметки защищены (`false` без изменений).
pub fn delete_group(tab: &mut AtlasTab, group_id: &GroupId) -> bool {
    if find_group(&tab.project, group_id).is_none() {
        return false;
    }
    if group_has_locked_deletion_targets(&tab.project, group_id) {
        return false;
    }
    let removed: HashSet<GroupId> = group_descendant_ids(&tab.project, group_id)
        .into_iter()
        .collect();
    let blocks = group_members(&tab.project, group_id);
    let mut location_ids: HashSet<LocationId> = HashSet::new();
    let mut anchor_ids: HashSet<AnchorId> = HashSet::new();
    let mut note_ids: HashSet<NoteId> = HashSet::new();
    for block in &blocks {
        match block {
            BlockRef::Location(id) => {
                if let Some(location) = find_location(&tab.project, id) {
                    for anchor in &location.anchors {
                        anchor_ids.insert(anchor.id.clone());
                    }
                }
                location_ids.insert(id.clone());
            }
            BlockRef::Note(id) => {
                note_ids.insert(id.clone());
            }
        }
    }
    let before = tab.project.clone();
    {
        let Project {
            locations,
            paths,
            notes,
            groups,
            ..
        } = &mut tab.project;
        locations.retain(|location| !location_ids.contains(&location.id));
        paths.retain(|path| !path_uses_anchor(path, &anchor_ids));
        notes.retain(|note| !note_ids.contains(&note.id));
        groups.retain(|group| !removed.contains(&group.id));
        remove_empty_groups(groups, locations, notes);
    }
    clear_dangling_note_attachments(&mut tab.project);
    tab.history.record(before, &tab.project);
    tab.normalize_selection();
    drop_hidden_from_selection(tab);
    tab.prune_route_highlight();
    true
}

/// Задаёт родителя группы (`None` — корень дерева). Отклоняет самого себя,
/// несуществующего родителя, циклы и заблокированную группу; no-op возвращает
/// `false`. При изменении пишется одна запись истории.
pub fn set_group_parent(tab: &mut AtlasTab, group_id: &GroupId, parent: Option<&GroupId>) -> bool {
    let Some(group) = find_group(&tab.project, group_id) else {
        return false;
    };
    if let Some(parent_id) = parent {
        if parent_id == group_id || find_group(&tab.project, parent_id).is_none() {
            return false;
        }
        if group_descendant_ids(&tab.project, group_id)
            .iter()
            .any(|id| id == parent_id)
        {
            return false;
        }
    }
    if effective_group_locked(&tab.project, group_id) {
        return false;
    }
    if group.parent_id.as_ref() == parent {
        return false;
    }
    let new_parent = parent.cloned();
    let before = tab.project.clone();
    let mut next = tab.project.clone();
    if let Some(group) = find_group_mut(&mut next, group_id) {
        group.parent_id = new_parent;
    }
    {
        let Project {
            locations,
            notes,
            groups,
            ..
        } = &mut next;
        remove_empty_groups(groups, locations, notes);
    }
    if locked_note_targets_removed(&tab.project, &next) {
        return false;
    }
    clear_dangling_note_attachments(&mut next);
    if before == next {
        return false;
    }
    tab.project = next;
    let changed = tab.history.record(before, &tab.project);
    if changed {
        tab.normalize_selection();
        drop_hidden_from_selection(tab);
        tab.prune_route_highlight();
    }
    changed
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
    if effective_group_locked(&tab.project, group_id) {
        return false;
    }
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
    if effective_group_locked(&tab.project, group_id) {
        return false;
    }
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
    if effective_group_locked(&tab.project, group_id) || block_is_locked(&tab.project, block) {
        return false;
    }
    let before = tab.project.clone();
    let mut next = tab.project.clone();
    let mut removed = false;
    match block {
        BlockRef::Location(id) => {
            if let Some(location) = find_location_mut(&mut next, id)
                && location.group_id.as_ref() == Some(group_id)
            {
                location.group_id = None;
                removed = true;
            }
        }
        BlockRef::Note(id) => {
            if let Some(note) = find_note_mut(&mut next, id)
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
    {
        let Project {
            locations,
            notes,
            groups,
            ..
        } = &mut next;
        remove_empty_groups(groups, locations, notes);
    }
    if locked_note_targets_removed(&tab.project, &next) {
        return false;
    }
    clear_dangling_note_attachments(&mut next);
    tab.project = next;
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
    if blocks
        .iter()
        .any(|block| block_is_locked(&tab.project, block))
    {
        return false;
    }
    let location_ids: HashSet<LocationId> = blocks
        .iter()
        .filter_map(|block| block.location_id().cloned())
        .collect();
    if locked_attached_notes(&tab.project, &location_ids) {
        return false;
    }
    let before = tab.project.clone();
    if !apply_move_blocks(&mut tab.project, &blocks, dx, dy) {
        return false;
    }
    tab.history.record(before, &tab.project)
}

/// Перемещает все блоки группы и её поддерева на `(dx, dy)` как единое целое
/// (одна операция истории). Заблокированная группа или любой заблокированный
/// участник поддерева отклоняют перемещение без изменений.
pub fn move_group(tab: &mut AtlasTab, group_id: &GroupId, dx: f32, dy: f32) -> bool {
    if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
        return false;
    }
    if find_group(&tab.project, group_id).is_none() {
        return false;
    }
    if effective_group_locked(&tab.project, group_id) {
        return false;
    }
    let blocks = group_members(&tab.project, group_id);
    if blocks.is_empty() {
        return false;
    }
    if blocks
        .iter()
        .any(|block| block_is_locked(&tab.project, block))
    {
        return false;
    }
    let location_ids: HashSet<LocationId> = blocks
        .iter()
        .filter_map(|block| block.location_id().cloned())
        .collect();
    if locked_attached_notes(&tab.project, &location_ids) {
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
    if !drag_targets_mutable(&tab.project, &tab.selection, &kind) {
        return false;
    }
    let valid = match &kind {
        DragKind::Move | DragKind::Resize(_) | DragKind::ResizeNote(_) => true,
        DragKind::Anchor { location_id, .. } | DragKind::ResizeAnchor { location_id, .. } => {
            find_location(&tab.project, location_id).is_some_and(is_valid_location_geometry)
        }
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
    let (start_u, start_v) = match &kind {
        DragKind::Anchor {
            anchor_id,
            location_id,
        } => find_location(&tab.project, location_id)
            .and_then(|location| {
                location
                    .anchors
                    .iter()
                    .find(|anchor| &anchor.id == anchor_id)
            })
            .map(|anchor| (anchor.u, anchor.v))
            .unwrap_or((0.0, 0.0)),
        _ => (0.0, 0.0),
    };
    let start_size = match &kind {
        DragKind::ResizeAnchor {
            anchor_id,
            location_id,
        } => find_location(&tab.project, location_id)
            .and_then(|location| {
                location
                    .anchors
                    .iter()
                    .find(|anchor| &anchor.id == anchor_id)
            })
            .map(|anchor| anchor.size.unwrap_or(ANCHOR_RADIUS))
            .unwrap_or(ANCHOR_RADIUS),
        _ => 0.0,
    };
    tab.history.begin_transaction(&tab.project);
    tab.drag = Some(DragSession {
        kind,
        dx: 0.0,
        dy: 0.0,
        moved: false,
        start_height,
        start_u,
        start_v,
        start_size,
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
/// Для `ResizeAnchor` радиус считается от `start_size` как проекция суммарного
/// смещения указателя на диагональ ручки: `start_size + (dx + dy) / sqrt(2)`,
/// с ограничением `[MIN_ANCHOR_SIZE, MAX_ANCHOR_SIZE]`; в `Anchor.size` пишется
/// `Some(radius)` (если собственный размер уже `None` и радиус совпадает со стандартным,
/// остаётся `None`).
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
    if !drag_targets_mutable(&tab.project, &tab.selection, &kind) {
        return false;
    }
    let (start_u, start_v) = tab
        .drag
        .as_ref()
        .map_or((0.0, 0.0), |session| (session.start_u, session.start_v));
    let start_size = tab.drag.as_ref().map_or(0.0, |session| session.start_size);
    let Some(mut project) = tab.history.transaction_snapshot().cloned() else {
        return false;
    };
    let changed = match &kind {
        DragKind::Move => {
            let blocks = tab.selection.blocks(&project);
            apply_move_blocks(&mut project, &blocks, dx, dy)
        }
        DragKind::Anchor {
            anchor_id,
            location_id,
        } => {
            let Some(location) = find_location(&project, location_id) else {
                return false;
            };
            if !is_valid_location_geometry(location) {
                return false;
            }
            let width = location.width;
            let height = location.width / location.aspect;
            let u = (start_u + dx / width).clamp(0.0, 1.0);
            let v = (start_v + dy / height).clamp(0.0, 1.0);
            let Some((current_u, current_v)) = location
                .anchors
                .iter()
                .find(|anchor| &anchor.id == anchor_id)
                .map(|anchor| (anchor.u, anchor.v))
            else {
                return false;
            };
            if current_u == u && current_v == v {
                false
            } else {
                if let Some(location) = find_location_mut(&mut project, location_id)
                    && let Some(anchor) = location
                        .anchors
                        .iter_mut()
                        .find(|anchor| &anchor.id == anchor_id)
                {
                    anchor.u = u;
                    anchor.v = v;
                }
                sync_note_attachments_for_anchor(&mut project, anchor_id);
                true
            }
        }
        DragKind::ResizeAnchor {
            anchor_id,
            location_id,
        } => {
            let Some(location) = find_location(&project, location_id) else {
                return false;
            };
            let Some(current_size) = location
                .anchors
                .iter()
                .find(|anchor| &anchor.id == anchor_id)
                .map(|anchor| anchor.size)
            else {
                return false;
            };
            let radius =
                (start_size + (dx + dy) / 2.0_f32.sqrt()).clamp(MIN_ANCHOR_SIZE, MAX_ANCHOR_SIZE);
            let changed = match current_size {
                Some(current) => (current - radius).abs() > 1e-4,
                None => (radius - ANCHOR_RADIUS).abs() > 1e-4,
            };
            if !changed {
                false
            } else {
                if let Some(location) = find_location_mut(&mut project, location_id)
                    && let Some(anchor) = location
                        .anchors
                        .iter_mut()
                        .find(|anchor| &anchor.id == anchor_id)
                {
                    anchor.size = Some(radius);
                }
                sync_note_attachments_for_anchor(&mut project, anchor_id);
                true
            }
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
    if !inline_target_editable(&tab.project, &target) {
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
    let Some((target, current_text)) = tab
        .inline_edit
        .as_ref()
        .map(|edit| (edit.target.clone(), edit.text.clone()))
    else {
        return false;
    };
    let text = clamp_text(text, inline_limit(&target));
    if current_text == text {
        return false;
    }
    if !inline_target_editable(&tab.project, &target) {
        return false;
    }
    if let Some(edit) = &mut tab.inline_edit {
        edit.text.clone_from(&text);
    }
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
    if !inline_target_editable(&tab.project, &edit.target) {
        let _ = tab.history.cancel_transaction(&mut tab.project);
        return false;
    }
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

fn block_is_locked(project: &Project, block: &BlockRef) -> bool {
    match block {
        BlockRef::Location(id) => find_location(project, id)
            .is_some_and(|location| effective_location_locked(project, location)),
        BlockRef::Note(id) => {
            find_note(project, id).is_some_and(|note| effective_note_locked(project, note))
        }
    }
}

fn block_is_hidden(project: &Project, block: &BlockRef) -> bool {
    match block {
        BlockRef::Location(id) => find_location(project, id)
            .is_none_or(|location| effective_location_hidden(project, location)),
        BlockRef::Note(id) => {
            find_note(project, id).is_none_or(|note| effective_note_hidden(project, note))
        }
    }
}

fn attachment_target_exists(project: &Project, attachment: &NoteAttachment) -> bool {
    match attachment {
        NoteAttachment::Location { location_id, .. } => {
            find_location(project, location_id).is_some()
        }
        NoteAttachment::Anchor { anchor_id, .. } => find_anchor(project, anchor_id).is_some(),
        NoteAttachment::Path { path_id } => find_path(project, path_id).is_some(),
        NoteAttachment::Group { group_id } => find_group(project, group_id).is_some(),
    }
}

/// Есть ли среди эффективно заблокированных заметок такая, чья цель привязки
/// исчезнет при переходе `original` → `after` (Location/Anchor/Path/Group).
fn locked_note_targets_removed(original: &Project, after: &Project) -> bool {
    original.notes.iter().any(|note| {
        effective_note_locked(original, note)
            && note.attachment.as_ref().is_some_and(|attachment| {
                attachment_target_exists(original, attachment)
                    && !attachment_target_exists(after, attachment)
            })
    })
}

/// Снимает привязки заметок, чьи цели больше не существуют в проекте.
/// Заблокированные заметки не изменяются; позиция заметки сохраняется.
fn clear_dangling_note_attachments(project: &mut Project) -> bool {
    let mut to_clear: Vec<NoteId> = Vec::new();
    for note in &project.notes {
        if effective_note_locked(project, note) {
            continue;
        }
        if let Some(attachment) = note.attachment.as_ref()
            && !attachment_target_exists(project, attachment)
        {
            to_clear.push(note.id.clone());
        }
    }
    let changed = !to_clear.is_empty();
    for id in to_clear {
        if let Some(note) = find_note_mut(project, &id) {
            note.attachment = None;
        }
    }
    changed
}

/// Есть ли среди заметок, привязанных к локациям `location_ids` (Location) или
/// к якорям этих локаций (Anchor), эффективно заблокированная заметка.
fn locked_attached_notes(project: &Project, location_ids: &HashSet<LocationId>) -> bool {
    if location_ids.is_empty() {
        return false;
    }
    project.notes.iter().any(|note| {
        if !effective_note_locked(project, note) {
            return false;
        }
        match note.attachment.as_ref() {
            Some(NoteAttachment::Location { location_id, .. }) => {
                location_ids.contains(location_id)
            }
            Some(NoteAttachment::Anchor { anchor_id, .. }) => {
                project.locations.iter().any(|location| {
                    location_ids.contains(&location.id)
                        && location
                            .anchors
                            .iter()
                            .any(|anchor| &anchor.id == anchor_id)
                })
            }
            _ => false,
        }
    })
}

/// Есть ли эффективно заблокированная заметка с Anchor-целью на этом якоре.
fn locked_anchor_attached_notes(project: &Project, anchor_id: &AnchorId) -> bool {
    project.notes.iter().any(|note| {
        effective_note_locked(project, note)
            && matches!(
                note.attachment.as_ref(),
                Some(NoteAttachment::Anchor { anchor_id: target, .. }) if target == anchor_id
            )
    })
}

fn group_subtree_is_locked(project: &Project, group_id: &GroupId) -> bool {
    let descendants = group_descendant_ids(project, group_id);
    if descendants
        .iter()
        .any(|id| effective_group_locked(project, id))
    {
        return true;
    }
    group_members(project, group_id)
        .iter()
        .any(|block| block_is_locked(project, block))
}

/// Установлен ли флаг `hidden`/`locked` у группы или любого её предка.
fn group_chain_has_flag(project: &Project, group_id: Option<&GroupId>, hidden: bool) -> bool {
    let Some(group_id) = group_id else {
        return false;
    };
    group_ancestor_ids(project, group_id).iter().any(|id| {
        find_group(project, id).is_some_and(
            |group| {
                if hidden { group.hidden } else { group.locked }
            },
        )
    })
}

/// Снимает флаги `hidden`/`locked` у группы и всех её предков.
fn clear_group_chain_flag(project: &mut Project, group_id: Option<&GroupId>, hidden: bool) {
    let Some(group_id) = group_id else {
        return;
    };
    let ids = group_ancestor_ids(project, group_id);
    for id in ids {
        if let Some(group) = project.groups.iter_mut().find(|group| group.id == id) {
            if hidden {
                group.hidden = false;
            } else {
                group.locked = false;
            }
        }
    }
}

fn drag_targets_mutable(project: &Project, selection: &Selection, kind: &DragKind) -> bool {
    match kind {
        DragKind::Move if matches!(selection, Selection::Group(_)) => {
            let Selection::Group(group_id) = selection else {
                return false;
            };
            let unlocked = find_group(project, group_id).is_some_and(|_| {
                !effective_group_hidden(project, group_id)
                    && !effective_group_locked(project, group_id)
            });
            let blocks = group_members(project, group_id);
            let location_ids: HashSet<LocationId> = blocks
                .iter()
                .filter_map(|block| block.location_id().cloned())
                .collect();
            unlocked
                && !blocks.is_empty()
                && blocks.iter().all(|block| !block_is_locked(project, block))
                && !locked_attached_notes(project, &location_ids)
        }
        DragKind::Move => {
            let blocks = selection.blocks(project);
            if blocks.is_empty() {
                return false;
            }
            let allowed = blocks.iter().all(|block| match block {
                BlockRef::Location(id) => project
                    .locations
                    .iter()
                    .find(|location| &location.id == id)
                    .is_some_and(|location| {
                        !effective_location_hidden(project, location)
                            && !effective_location_locked(project, location)
                    }),
                BlockRef::Note(id) => project
                    .notes
                    .iter()
                    .find(|note| &note.id == id)
                    .is_some_and(|note| {
                        !effective_note_hidden(project, note)
                            && !effective_note_locked(project, note)
                    }),
            });
            if !allowed {
                return false;
            }
            let location_ids: HashSet<LocationId> = blocks
                .iter()
                .filter_map(|block| block.location_id().cloned())
                .collect();
            !locked_attached_notes(project, &location_ids)
        }
        DragKind::Anchor {
            anchor_id,
            location_id,
        } => project
            .locations
            .iter()
            .find(|location| &location.id == location_id)
            .is_some_and(|location| {
                !effective_location_hidden(project, location)
                    && !effective_location_locked(project, location)
                    && location
                        .anchors
                        .iter()
                        .any(|anchor| &anchor.id == anchor_id)
                    && !locked_anchor_attached_notes(project, anchor_id)
            }),
        DragKind::ResizeAnchor {
            anchor_id,
            location_id,
        } => project
            .locations
            .iter()
            .find(|location| &location.id == location_id)
            .is_some_and(|location| {
                !effective_location_hidden(project, location)
                    && !effective_location_locked(project, location)
                    && location
                        .anchors
                        .iter()
                        .any(|anchor| &anchor.id == anchor_id)
                    && !locked_anchor_attached_notes(project, anchor_id)
            }),
        DragKind::Resize(location_id) => project
            .locations
            .iter()
            .find(|location| &location.id == location_id)
            .is_some_and(|location| {
                !effective_location_hidden(project, location)
                    && !effective_location_locked(project, location)
                    && !locked_attached_notes(project, &HashSet::from([location_id.clone()]))
            }),
        DragKind::ResizeNote(note_id) => project
            .notes
            .iter()
            .find(|note| &note.id == note_id)
            .is_some_and(|note| {
                !effective_note_hidden(project, note) && !effective_note_locked(project, note)
            }),
        DragKind::Waypoint { path_id, .. } => project
            .paths
            .iter()
            .find(|path| &path.id == path_id)
            .is_some_and(|path| {
                !effective_path_hidden(project, path) && !effective_path_locked(project, path)
            }),
    }
}

fn inline_target_editable(project: &Project, target: &InlineTarget) -> bool {
    match target {
        InlineTarget::LocationTitle(id) => find_location(project, id).is_some_and(|location| {
            !effective_location_hidden(project, location)
                && !effective_location_locked(project, location)
        }),
        InlineTarget::PathName(id) | InlineTarget::PathDuration(id) => find_path(project, id)
            .is_some_and(|path| {
                !effective_path_hidden(project, path) && !effective_path_locked(project, path)
            }),
        InlineTarget::NoteTitle(id) | InlineTarget::NoteText(id) => find_note(project, id)
            .is_some_and(|note| {
                !effective_note_hidden(project, note) && !effective_note_locked(project, note)
            }),
    }
}

fn drop_hidden_from_selection(tab: &mut AtlasTab) {
    let next = {
        let project = &tab.project;
        match &tab.selection {
            Selection::None => Selection::None,
            Selection::Location(id) => project
                .locations
                .iter()
                .find(|location| &location.id == id)
                .filter(|location| !effective_location_hidden(project, location))
                .map(|location| Selection::Location(location.id.clone()))
                .unwrap_or(Selection::None),
            Selection::Anchor(id) => project
                .locations
                .iter()
                .find(|location| location.anchors.iter().any(|anchor| &anchor.id == id))
                .filter(|location| !effective_location_hidden(project, location))
                .map(|_| Selection::Anchor(id.clone()))
                .unwrap_or(Selection::None),
            Selection::Path(id) => project
                .paths
                .iter()
                .find(|path| &path.id == id)
                .filter(|path| !effective_path_hidden(project, path))
                .map(|path| Selection::Path(path.id.clone()))
                .unwrap_or(Selection::None),
            Selection::Note(id) => project
                .notes
                .iter()
                .find(|note| &note.id == id)
                .filter(|note| !effective_note_hidden(project, note))
                .map(|note| Selection::Note(note.id.clone()))
                .unwrap_or(Selection::None),
            Selection::Group(id) => project
                .groups
                .iter()
                .find(|group| &group.id == id)
                .filter(|_| !effective_group_hidden(project, id))
                .map(|group| Selection::Group(group.id.clone()))
                .unwrap_or(Selection::None),
            Selection::Multi(blocks) => {
                let kept = blocks
                    .iter()
                    .filter(|block| !block_is_hidden(project, block))
                    .cloned();
                Selection::from_blocks(kept)
            }
        }
    };
    tab.selection = next;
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

/// Синхронизирует позиции всех заметок с Location/Anchor-целями по текущему проекту:
/// Location — `loc.x + u*width`, `loc.y + v*height`; Anchor — `anchor_world + offset`.
/// Заметки с Path/Group-целями и без привязки не двигаются.
pub fn sync_note_attachments(project: &mut Project) {
    let mut updates: Vec<(NoteId, f32, f32)> = Vec::new();
    for note in &project.notes {
        let Some((x, y)) = synced_note_position(project, note) else {
            continue;
        };
        if x != note.x || y != note.y {
            updates.push((note.id.clone(), x, y));
        }
    }
    for (id, x, y) in updates {
        if let Some(note) = find_note_mut(project, &id) {
            note.x = x;
            note.y = y;
        }
    }
}

fn synced_note_position(project: &Project, note: &Note) -> Option<(f32, f32)> {
    match note.attachment.as_ref()? {
        NoteAttachment::Location { location_id, u, v } => {
            let location = find_location(project, location_id)?;
            if !is_valid_location_geometry(location) {
                return None;
            }
            Some(attached_note_pos(location, *u, *v))
        }
        NoteAttachment::Anchor {
            anchor_id,
            offset_x,
            offset_y,
        } => {
            let world = anchor_world_pos_by_id(project, anchor_id)?;
            Some((world[0] + offset_x, world[1] + offset_y))
        }
        NoteAttachment::Path { .. } | NoteAttachment::Group { .. } => None,
    }
}

/// Синхронизирует заметки, привязанные к локации (Location) или к якорям этой
/// локации (Anchor): позиция = `anchor_world + offset`.
fn sync_note_attachments_for_location(project: &mut Project, location_id: &LocationId) {
    let mut updates: Vec<(NoteId, f32, f32)> = Vec::new();
    for note in &project.notes {
        let position = match note.attachment.as_ref() {
            Some(NoteAttachment::Location {
                location_id: target,
                u,
                v,
            }) if target == location_id => find_location(project, target)
                .filter(|location| is_valid_location_geometry(location))
                .map(|location| attached_note_pos(location, *u, *v)),
            Some(NoteAttachment::Anchor {
                anchor_id,
                offset_x,
                offset_y,
            }) => {
                let belongs_here = find_anchor(project, anchor_id)
                    .is_some_and(|(location, _)| &location.id == location_id);
                if belongs_here {
                    anchor_world_pos_by_id(project, anchor_id)
                        .map(|world| (world[0] + offset_x, world[1] + offset_y))
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some((x, y)) = position
            && (x != note.x || y != note.y)
        {
            updates.push((note.id.clone(), x, y));
        }
    }
    for (id, x, y) in updates {
        if let Some(note) = find_note_mut(project, &id) {
            note.x = x;
            note.y = y;
        }
    }
}

/// Синхронизирует заметки с Anchor-целью на указанном якоре.
fn sync_note_attachments_for_anchor(project: &mut Project, anchor_id: &AnchorId) {
    let Some(world) = anchor_world_pos_by_id(project, anchor_id) else {
        return;
    };
    let mut updates: Vec<(NoteId, f32, f32)> = Vec::new();
    for note in &project.notes {
        if let Some(NoteAttachment::Anchor {
            anchor_id: target,
            offset_x,
            offset_y,
        }) = note.attachment.as_ref()
            && target == anchor_id
        {
            let (x, y) = (world[0] + offset_x, world[1] + offset_y);
            if x != note.x || y != note.y {
                updates.push((note.id.clone(), x, y));
            }
        }
    }
    for (id, x, y) in updates {
        if let Some(note) = find_note_mut(project, &id) {
            note.x = x;
            note.y = y;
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
    sync_note_attachments_for_location(project, location_id);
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
        let old_x = note.x;
        let old_y = note.y;
        let old_attachment = note.attachment.clone();
        let mut followed = false;
        if let Some(attachment) = &note.attachment {
            match attachment {
                NoteAttachment::Location { location_id, u, v } => {
                    if moved_locations.contains(location_id)
                        && let Some(location) = find_in_slice(locations, location_id)
                    {
                        let (x, y) = attached_note_pos(location, *u, *v);
                        note.x = x;
                        note.y = y;
                        followed = true;
                    }
                }
                NoteAttachment::Anchor {
                    anchor_id,
                    offset_x,
                    offset_y,
                } => {
                    if let Some((world, location_id)) =
                        anchor_world_in_locations(locations, anchor_id)
                        && moved_locations.contains(&location_id)
                    {
                        note.x = world[0] + offset_x;
                        note.y = world[1] + offset_y;
                        followed = true;
                    }
                }
                NoteAttachment::Path { .. } | NoteAttachment::Group { .. } => {}
            }
        }
        if !followed && selected {
            let mut new_x = old_x + dx;
            let mut new_y = old_y + dy;
            let mut new_attachment = note.attachment.clone();
            match new_attachment.as_mut() {
                Some(NoteAttachment::Location { location_id, u, v }) => {
                    if let Some(location) = find_in_slice(locations, location_id) {
                        let (raw_u, raw_v) = raw_attachment(location, new_x, new_y);
                        let cu = clamp_attach(raw_u);
                        let cv = clamp_attach(raw_v);
                        *u = cu;
                        *v = cv;
                        if cu != raw_u || cv != raw_v {
                            let (x, y) = attached_note_pos(location, cu, cv);
                            new_x = x;
                            new_y = y;
                        }
                    }
                }
                Some(NoteAttachment::Anchor {
                    anchor_id,
                    offset_x,
                    offset_y,
                }) => {
                    if let Some((world, _)) = anchor_world_in_locations(locations, anchor_id) {
                        *offset_x = new_x - world[0];
                        *offset_y = new_y - world[1];
                    }
                }
                _ => {}
            }
            note.x = new_x;
            note.y = new_y;
            note.attachment = new_attachment;
        }
        if note.x != old_x || note.y != old_y || note.attachment != old_attachment {
            changed = true;
        }
    }
    changed
}

/// Мировая позиция якоря и id его локации в срезе локаций (для `apply_move_blocks`).
fn anchor_world_in_locations(
    locations: &[Location],
    anchor_id: &AnchorId,
) -> Option<([f32; 2], LocationId)> {
    for location in locations {
        if let Some(anchor) = location
            .anchors
            .iter()
            .find(|anchor| &anchor.id == anchor_id)
        {
            return Some((anchor_world_pos(location, anchor), location.id.clone()));
        }
    }
    None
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
    loop {
        let remove: HashSet<GroupId> = groups
            .iter()
            .filter(|group| {
                let has_member = locations
                    .iter()
                    .any(|location| location.group_id.as_ref() == Some(&group.id))
                    || notes
                        .iter()
                        .any(|note| note.group_id.as_ref() == Some(&group.id));
                let has_child = groups
                    .iter()
                    .any(|other| other.parent_id.as_ref() == Some(&group.id));
                !has_member && !has_child
            })
            .map(|group| group.id.clone())
            .collect();
        if remove.is_empty() {
            break;
        }
        groups.retain(|group| !remove.contains(&group.id));
    }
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
