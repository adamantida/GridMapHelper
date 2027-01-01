//! Hit-test мировых объектов: локации, якоря, пути, подписи, заметки, ручка ресайза
//! и waypoint-маркеры.
//!
//! Приоритет сверху вниз: ручка ресайза выбранной локации → waypoint-маркеры
//! выбранного пути → якоря → подписи и блоки/пути в едином `z_index`-порядке.
//! Подпись наследует `z_index` своего пути и находится над его линией; при равном
//! `z_index`: пути, заметки, локации; внутри типа — обратный порядок массива.

use std::collections::HashMap;

use crate::model::{
    AnchorId, LayerKind, Location, LocationId, Note, NoteId, Path, PathId, PathRouting, PathShape,
    Project, layer_sort_key,
};

use super::base::{
    Rect, anchor_world_pos, anchor_world_pos_by_id, distance, location_card_rect, note_rect,
    note_width, resize_handle_center,
};
use super::labels::{PathLabel, estimate_label_size, layout_path_labels_from_geometries};
use super::path::{
    PATH_HIT_TOLERANCE, PathGeometry, all_path_geometries, path_geometry,
    resolved_waypoint_positions,
};

/// Радиус попадания в якорь (кнопка 28 px в макете).
pub const ANCHOR_HIT_RADIUS: f32 = 14.0;

/// Радиус попадания в маркер waypoint.
pub const WAYPOINT_HIT_RADIUS: f32 = 12.0;

/// Радиус попадания в ручку ресайза (кнопка 24 px в макете).
pub const RESIZE_HANDLE_RADIUS: f32 = 12.0;

/// Результат hit-test: тип объекта и его идентификатор(ы).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HitTarget {
    /// Ручка ресайза выбранной локации.
    ResizeHandle { location_id: LocationId },
    /// Маркер waypoint выбранного пути (`index` — индекс в эффективном списке).
    Waypoint { path_id: PathId, index: usize },
    /// Точка привязки на локации.
    Anchor {
        anchor_id: AnchorId,
        location_id: LocationId,
    },
    /// Подпись пути.
    PathLabel { path_id: PathId },
    /// Линия пути.
    Path { path_id: PathId },
    /// Заметка.
    Note { note_id: NoteId },
    /// Карточка локации (рамка с изображением и табличка).
    Location { location_id: LocationId },
}

fn locations_top_first(project: &Project) -> Vec<usize> {
    let mut indices: Vec<usize> = (0..project.locations.len()).collect();
    indices.sort_by_key(|&index| {
        std::cmp::Reverse(layer_sort_key(
            project.locations[index].z_index,
            LayerKind::Location,
            index,
        ))
    });
    indices
}

fn notes_top_first(project: &Project) -> Vec<usize> {
    let mut indices: Vec<usize> = (0..project.notes.len()).collect();
    indices.sort_by_key(|&index| {
        std::cmp::Reverse(layer_sort_key(
            project.notes[index].z_index,
            LayerKind::Note,
            index,
        ))
    });
    indices
}

fn paths_top_first(project: &Project) -> Vec<usize> {
    let mut indices: Vec<usize> = (0..project.paths.len()).collect();
    indices.sort_by_key(|&index| {
        std::cmp::Reverse(layer_sort_key(
            project.paths[index].z_index,
            LayerKind::Path,
            index,
        ))
    });
    indices
}

/// Попадание в якорь (верхний оверлей; якоря последних локаций выше).
pub fn hit_test_anchor(project: &Project, point: [f32; 2]) -> Option<(AnchorId, LocationId)> {
    for &location_index in &locations_top_first(project) {
        let location = &project.locations[location_index];
        for anchor in location.anchors.iter().rev() {
            if distance(point, anchor_world_pos(location, anchor)) <= ANCHOR_HIT_RADIUS {
                return Some((anchor.id.clone(), location.id.clone()));
            }
        }
    }
    None
}

/// Попадание в карточку локации (самая верхняя по `z_index`).
pub fn hit_test_location(project: &Project, point: [f32; 2]) -> Option<LocationId> {
    for &index in &locations_top_first(project) {
        let location = &project.locations[index];
        if location_card_rect(location).contains(point) {
            return Some(location.id.clone());
        }
    }
    None
}

/// Попадание в заметку (самая верхняя по `z_index`).
pub fn hit_test_note(project: &Project, point: [f32; 2]) -> Option<NoteId> {
    for &index in &notes_top_first(project) {
        let note = &project.notes[index];
        if note_rect(note).contains(point) {
            return Some(note.id.clone());
        }
    }
    None
}

/// Попадание в линию пути по спрямлённой геометрии с допуском `tolerance` мировых px.
pub fn hit_test_path(project: &Project, point: [f32; 2], tolerance: f32) -> Option<PathId> {
    for &index in &paths_top_first(project) {
        let path = &project.paths[index];
        let Some(geometry) = path_geometry(project, path) else {
            continue;
        };
        if geometry.distance_to_point(point) <= tolerance {
            return Some(path.id.clone());
        }
    }
    None
}

/// Попадание в подпись пути по готовому списку размещённых подписей.
///
/// Без проекта доступен только порядок списка: при перекрытии побеждает более
/// поздняя подпись. Для ранжирования по `z_index` пути используйте
/// [`hit_test_path_labels_in_project`] или полный [`hit_test_with_labels`].
pub fn hit_test_path_labels(labels: &[PathLabel], point: [f32; 2]) -> Option<PathId> {
    for label in labels.iter().rev() {
        if label.rect.contains(point) {
            return Some(label.path_id.clone());
        }
    }
    None
}

/// Попадание в подпись пути с учётом `z_index` пути-владельца.
///
/// Перекрывающиеся подписи упорядочиваются по `z_index` пути, при равенстве —
/// по обратному порядку массива путей (поздний путь выше). Подписи путей,
/// отсутствующих в проекте, игнорируются.
pub fn hit_test_path_labels_in_project(
    project: &Project,
    labels: &[PathLabel],
    point: [f32; 2],
) -> Option<PathId> {
    let mut best: Option<((i32, usize, usize), PathId)> = None;
    for (label_index, label) in labels.iter().enumerate() {
        if !label.rect.contains(point) {
            continue;
        }
        let Some(path_index) = project
            .paths
            .iter()
            .position(|path| path.id == label.path_id)
        else {
            continue;
        };
        let rank = (project.paths[path_index].z_index, path_index, label_index);
        if best.as_ref().is_none_or(|(best_rank, _)| rank > *best_rank) {
            best = Some((rank, label.path_id.clone()));
        }
    }
    best.map(|(_, path_id)| path_id)
}

/// Попадание в ручку ресайза выбранной локации.
pub fn hit_test_resize_handle(
    project: &Project,
    selected_location: Option<&LocationId>,
    point: [f32; 2],
) -> Option<LocationId> {
    let selected = selected_location?;
    let location = project
        .locations
        .iter()
        .find(|location| &location.id == selected)?;
    if distance(point, resize_handle_center(location)) <= RESIZE_HANDLE_RADIUS {
        Some(location.id.clone())
    } else {
        None
    }
}

/// Попадание в waypoint-маркер выбранного пути (`Flex`/`Angular` + `Over`).
///
/// Индекс соответствует эффективному списку [`resolved_waypoint_positions`]
/// (сохранённые waypoints или дефолтные, если список пуст).
pub fn hit_test_waypoint(
    project: &Project,
    selected_path: Option<&PathId>,
    point: [f32; 2],
) -> Option<(PathId, usize)> {
    let selected = selected_path?;
    let path: &Path = project.paths.iter().find(|path| &path.id == selected)?;
    if path.routing != PathRouting::Over || path.shape == PathShape::Curved {
        return None;
    }
    let a = anchor_world_pos_by_id(project, &path.from)?;
    let b = anchor_world_pos_by_id(project, &path.to)?;
    let positions = resolved_waypoint_positions(a, b, path.shape, &path.waypoints);
    for (index, position) in positions.iter().enumerate().rev() {
        if distance(point, *position) <= WAYPOINT_HIT_RADIUS {
            return Some((path.id.clone(), index));
        }
    }
    None
}

/// Полный hit-test полотна в мировых координатах.
///
/// `selected_location` и `selected_path` задают контекст выделения: ручка ресайза
/// проверяется только у выбранной локации, waypoint-маркеры — только у выбранного
/// пути. Подписи путей размещаются по размерам по умолчанию
/// ([`super::labels::layout_path_labels`]); для измеренных размеров используйте
/// [`hit_test_with_labels`].
pub fn hit_test(
    project: &Project,
    point: [f32; 2],
    selected_location: Option<&LocationId>,
    selected_path: Option<&PathId>,
) -> Option<HitTarget> {
    let geometries = all_path_geometries(project);
    let labels = layout_path_labels_from_geometries(
        project,
        |path| estimate_label_size(&path.name, &path.duration),
        &geometries,
    );
    hit_test_resolved(
        project,
        point,
        selected_location,
        selected_path,
        &labels,
        Some(&geometries),
        None,
    )
}

/// Полный hit-test полотна с готовым списком подписей (например, измеренных canvas).
///
/// Цепочка приоритетов та же, что у [`hit_test`]: ручка ресайза выбранной локации →
/// waypoint-маркеры выбранного пути → якоря → подписи и блоки/пути в едином
/// `z_index`-порядке. Подпись участвует в `z_index`-порядке своего пути (`z_index`
/// и позиция пути в массиве): блок с большим `z_index` перекрывает подпись;
/// перекрывающиеся подписи сортируются по `z_index` пути, при равенстве — обратный
/// порядок массива путей. Подписи путей, отсутствующих в проекте, игнорируются.
///
/// Геометрия путей вычисляется лениво — только для блоков, чей ранг может
/// перекрыть уже найденное попадание (подписи и блоки идут сверху вниз).
pub fn hit_test_with_labels(
    project: &Project,
    point: [f32; 2],
    selected_location: Option<&LocationId>,
    selected_path: Option<&PathId>,
    labels: &[PathLabel],
) -> Option<HitTarget> {
    hit_test_with_labels_and_note_heights(
        project,
        point,
        selected_location,
        selected_path,
        labels,
        None,
    )
}

/// Полный hit-test полотна с готовыми подписями и измеренными высотами заметок.
///
/// `note_heights` задаёт измеренную эффективную высоту заметок в мировых px
/// (например, из canvas-раскладки): для заметки из карты берётся
/// `Rect { x, y, width: note_width(note), height }`, иначе — оценка [`note_rect`].
/// Остальные правила приоритетов те же, что у [`hit_test_with_labels`].
pub fn hit_test_with_labels_and_note_heights(
    project: &Project,
    world: [f32; 2],
    selected_location: Option<&LocationId>,
    selected_path: Option<&PathId>,
    labels: &[PathLabel],
    note_heights: Option<&HashMap<NoteId, f32>>,
) -> Option<HitTarget> {
    hit_test_resolved(
        project,
        world,
        selected_location,
        selected_path,
        labels,
        None,
        note_heights,
    )
}

fn hit_test_resolved(
    project: &Project,
    point: [f32; 2],
    selected_location: Option<&LocationId>,
    selected_path: Option<&PathId>,
    labels: &[PathLabel],
    geometries: Option<&HashMap<PathId, PathGeometry>>,
    note_heights: Option<&HashMap<NoteId, f32>>,
) -> Option<HitTarget> {
    if let Some(location_id) = hit_test_resize_handle(project, selected_location, point) {
        return Some(HitTarget::ResizeHandle { location_id });
    }
    if let Some((path_id, index)) = hit_test_waypoint(project, selected_path, point) {
        return Some(HitTarget::Waypoint { path_id, index });
    }
    if let Some((anchor_id, location_id)) = hit_test_anchor(project, point) {
        return Some(HitTarget::Anchor {
            anchor_id,
            location_id,
        });
    }
    let mut best: Option<(HitRank, HitTarget)> = None;
    for (label_index, label) in labels.iter().enumerate() {
        if !label.rect.contains(point) {
            continue;
        }
        let Some(path_index) = project
            .paths
            .iter()
            .position(|path| path.id == label.path_id)
        else {
            continue;
        };
        let (z, kind_rank, index) = layer_sort_key(
            project.paths[path_index].z_index,
            LayerKind::Path,
            path_index,
        );
        let rank = (z, kind_rank, index, 1, label_index);
        consider_hit(
            &mut best,
            rank,
            HitTarget::PathLabel {
                path_id: label.path_id.clone(),
            },
        );
    }
    for block in blocks_top_first(project) {
        let (z, kind_rank, index) = block.layer_key();
        let rank = (z, kind_rank, index, 0, 0);
        if best
            .as_ref()
            .is_some_and(|(best_rank, _)| rank <= *best_rank)
        {
            break;
        }
        match block {
            Block::Path(_, path) => {
                let geometry = if let Some(geometries) = geometries {
                    geometries.get(&path.id).cloned()
                } else {
                    path_geometry(project, path)
                };
                if let Some(geometry) = geometry
                    && geometry.distance_to_point(point) <= PATH_HIT_TOLERANCE
                {
                    consider_hit(
                        &mut best,
                        rank,
                        HitTarget::Path {
                            path_id: path.id.clone(),
                        },
                    );
                }
            }
            Block::Note(_, note) => {
                let rect = note_heights
                    .and_then(|heights| heights.get(&note.id))
                    .filter(|height| height.is_finite())
                    .map_or_else(
                        || note_rect(note),
                        |height| Rect::new(note.x, note.y, note_width(note), *height),
                    );
                if rect.contains(point) {
                    consider_hit(
                        &mut best,
                        rank,
                        HitTarget::Note {
                            note_id: note.id.clone(),
                        },
                    );
                }
            }
            Block::Location(_, location) => {
                if location_card_rect(location).contains(point) {
                    consider_hit(
                        &mut best,
                        rank,
                        HitTarget::Location {
                            location_id: location.id.clone(),
                        },
                    );
                }
            }
        }
    }
    best.map(|(_, target)| target)
}

/// Ранг попадания для выбора верхнего объекта: `(z_index, тип, индекс, подтип, порядок)`.
///
/// Тип: 0 — локация, 1 — заметка, 2 — путь/подпись. Подтип: 1 — подпись, 0 — линия
/// пути. Порядок — позиция подписи в переданном списке (поздняя выше).
type HitRank = (i32, u8, usize, u8, usize);

fn consider_hit(best: &mut Option<(HitRank, HitTarget)>, rank: HitRank, target: HitTarget) {
    if best.as_ref().is_none_or(|(best_rank, _)| rank > *best_rank) {
        *best = Some((rank, target));
    }
}

enum Block<'a> {
    Location(usize, &'a Location),
    Note(usize, &'a Note),
    Path(usize, &'a Path),
}

impl Block<'_> {
    fn layer_key(&self) -> (i32, u8, usize) {
        match self {
            Block::Location(index, location) => {
                layer_sort_key(location.z_index, LayerKind::Location, *index)
            }
            Block::Note(index, note) => layer_sort_key(note.z_index, LayerKind::Note, *index),
            Block::Path(index, path) => layer_sort_key(path.z_index, LayerKind::Path, *index),
        }
    }
}

fn blocks_top_first(project: &Project) -> Vec<Block<'_>> {
    let mut blocks: Vec<Block<'_>> =
        Vec::with_capacity(project.locations.len() + project.notes.len() + project.paths.len());
    for (index, location) in project.locations.iter().enumerate() {
        blocks.push(Block::Location(index, location));
    }
    for (index, note) in project.notes.iter().enumerate() {
        blocks.push(Block::Note(index, note));
    }
    for (index, path) in project.paths.iter().enumerate() {
        blocks.push(Block::Path(index, path));
    }
    blocks.sort_by_key(|block| std::cmp::Reverse(block.layer_key()));
    blocks
}
