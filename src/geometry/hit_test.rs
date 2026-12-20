//! Hit-test мировых объектов: локации, якоря, пути, подписи, заметки, ручка ресайза
//! и waypoint-маркеры.
//!
//! Приоритет сверху вниз: ручка ресайза выбранной локации → waypoint-маркеры
//! выбранного пути → якоря → подписи путей → блоки и пути по `z_index`
//! (при равенстве: пути, заметки, локации; внутри типа — обратный порядок массива).

use crate::model::{
    AnchorId, Location, LocationId, Note, NoteId, Path, PathId, PathRouting, PathShape, Project,
};

use super::base::{
    anchor_world_pos, anchor_world_pos_by_id, distance, location_card_rect, note_rect,
    resize_handle_center,
};
use super::labels::{PathLabel, layout_path_labels};
use super::path::{PATH_HIT_TOLERANCE, path_geometry, resolved_waypoint_positions};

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
    indices.sort_by(|&a, &b| {
        project.locations[b]
            .z_index
            .cmp(&project.locations[a].z_index)
            .then_with(|| b.cmp(&a))
    });
    indices
}

fn notes_top_first(project: &Project) -> Vec<usize> {
    let mut indices: Vec<usize> = (0..project.notes.len()).collect();
    indices.sort_by(|&a, &b| {
        project.notes[b]
            .z_index
            .cmp(&project.notes[a].z_index)
            .then_with(|| b.cmp(&a))
    });
    indices
}

fn paths_top_first(project: &Project) -> Vec<usize> {
    let mut indices: Vec<usize> = (0..project.paths.len()).collect();
    indices.sort_by(|&a, &b| {
        project.paths[b]
            .z_index
            .cmp(&project.paths[a].z_index)
            .then_with(|| b.cmp(&a))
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
pub fn hit_test_path_labels(labels: &[PathLabel], point: [f32; 2]) -> Option<PathId> {
    for label in labels.iter().rev() {
        if label.rect.contains(point) {
            return Some(label.path_id.clone());
        }
    }
    None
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
/// пути. Подписи путей размещаются по размерам по умолчанию ([`layout_path_labels`]);
/// для измеренных размеров используйте [`hit_test_path_labels`] с готовым списком.
pub fn hit_test(
    project: &Project,
    point: [f32; 2],
    selected_location: Option<&LocationId>,
    selected_path: Option<&PathId>,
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
    let labels = layout_path_labels(project);
    if let Some(path_id) = hit_test_path_labels(&labels, point) {
        return Some(HitTarget::PathLabel { path_id });
    }
    for block in blocks_top_first(project) {
        match block {
            Block::Path(_, path) => {
                if let Some(geometry) = path_geometry(project, path)
                    && geometry.distance_to_point(point) <= PATH_HIT_TOLERANCE
                {
                    return Some(HitTarget::Path {
                        path_id: path.id.clone(),
                    });
                }
            }
            Block::Note(_, note) => {
                if note_rect(note).contains(point) {
                    return Some(HitTarget::Note {
                        note_id: note.id.clone(),
                    });
                }
            }
            Block::Location(_, location) => {
                if location_card_rect(location).contains(point) {
                    return Some(HitTarget::Location {
                        location_id: location.id.clone(),
                    });
                }
            }
        }
    }
    None
}

enum Block<'a> {
    Location(usize, &'a Location),
    Note(usize, &'a Note),
    Path(usize, &'a Path),
}

impl Block<'_> {
    fn sort_key(&self) -> (i32, u8, usize) {
        match self {
            Block::Location(index, location) => (location.z_index, 0, *index),
            Block::Note(index, note) => (note.z_index, 1, *index),
            Block::Path(index, path) => (path.z_index, 2, *index),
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
    blocks.sort_by_key(|block| std::cmp::Reverse(block.sort_key()));
    blocks
}
