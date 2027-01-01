//! Атлас (проект) и параметры камеры.

use serde::{Deserialize, Serialize};

use super::group::{Group, effective_group_hidden, effective_group_locked};
use super::ids::AnchorId;
use super::location::Location;
use super::note::Note;
use super::path::Path;

/// Сохранённый атлас Мастера.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub title: String,
    pub locations: Vec<Location>,
    pub paths: Vec<Path>,
    pub notes: Vec<Note>,
    #[serde(default)]
    pub groups: Vec<Group>,
}

/// Позиция и масштаб камеры.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Viewport {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

/// Эффективно скрыта ли локация: собственная скрытость или скрытость её группы.
#[must_use]
pub fn effective_location_hidden(project: &Project, location: &Location) -> bool {
    location.hidden
        || location
            .group_id
            .as_ref()
            .is_some_and(|group_id| effective_group_hidden(project, group_id))
}

/// Эффективно заблокирована ли локация: собственная блокировка или блокировка её группы.
#[must_use]
pub fn effective_location_locked(project: &Project, location: &Location) -> bool {
    location.locked
        || location
            .group_id
            .as_ref()
            .is_some_and(|group_id| effective_group_locked(project, group_id))
}

/// Эффективно скрыта ли заметка: собственная скрытость или скрытость её группы.
#[must_use]
pub fn effective_note_hidden(project: &Project, note: &Note) -> bool {
    note.hidden
        || note
            .group_id
            .as_ref()
            .is_some_and(|group_id| effective_group_hidden(project, group_id))
}

/// Эффективно заблокирована ли заметка: собственная блокировка или блокировка её группы.
#[must_use]
pub fn effective_note_locked(project: &Project, note: &Note) -> bool {
    note.locked
        || note
            .group_id
            .as_ref()
            .is_some_and(|group_id| effective_group_locked(project, group_id))
}

/// Эффективно скрыт ли путь: собственная скрытость, скрытость локации любого
/// конца или отсутствующий якорь (считается скрытым).
#[must_use]
pub fn effective_path_hidden(project: &Project, path: &Path) -> bool {
    path.hidden
        || [&path.from, &path.to].iter().any(|anchor_id| {
            find_location_by_anchor(project, anchor_id)
                .is_none_or(|location| effective_location_hidden(project, location))
        })
}

/// Эффективно заблокирован ли путь.
#[must_use]
pub fn effective_path_locked(_project: &Project, path: &Path) -> bool {
    path.locked
}

/// Копия проекта без эффективно скрытых локаций, заметок, путей и якорей
/// скрытых локаций; группы сохраняются как есть.
#[must_use]
pub fn visible_project(project: &Project) -> Project {
    Project {
        title: project.title.clone(),
        locations: project
            .locations
            .iter()
            .filter(|location| !effective_location_hidden(project, location))
            .cloned()
            .collect(),
        paths: project
            .paths
            .iter()
            .filter(|path| !effective_path_hidden(project, path))
            .cloned()
            .collect(),
        notes: project
            .notes
            .iter()
            .filter(|note| !effective_note_hidden(project, note))
            .cloned()
            .collect(),
        groups: project.groups.clone(),
    }
}

fn find_location_by_anchor<'a>(project: &'a Project, anchor_id: &AnchorId) -> Option<&'a Location> {
    project.locations.iter().find(|location| {
        location
            .anchors
            .iter()
            .any(|anchor| &anchor.id == anchor_id)
    })
}
