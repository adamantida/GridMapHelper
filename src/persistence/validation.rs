//! Валидация DTO `.gridmap` v1: структура, ссылки, лимиты, границы и изображения.

use std::collections::HashSet;

use chrono::DateTime;

use crate::assets::{DecodeError, decode_data_url, sniff_image_media_type};
use crate::model::GroupId;
use crate::model::limits::LOCATION_WIDTH_MIN;
use crate::model::limits::{LOCATION_ASPECT_MAX, LOCATION_ASPECT_MIN, LOCATION_WIDTH_MAX};
use crate::model::limits::{MAX_ANCHOR_SIZE, MIN_ANCHOR_SIZE};
use crate::model::limits::{MAX_ANCHORS_PER_LOCATION, MAX_GROUP_NAME_CHARS, MAX_GROUPS};
use crate::model::limits::{MAX_ATTACH, MAX_ID_CHARS, MAX_LOCATIONS, MAX_NOTES, MAX_PATHS};
use crate::model::limits::{MAX_NOTE_HEIGHT, MAX_NOTE_WIDTH, MIN_NOTE_HEIGHT, MIN_NOTE_WIDTH};
use crate::model::limits::{MAX_TEXT_CHARS, MAX_TITLE_CHARS, MAX_WAYPOINTS};
use crate::model::limits::{MAX_WAYPOINT_ACROSS, MAX_WAYPOINT_ALONG, MIN_ATTACH};
use crate::model::limits::{MIN_WAYPOINT_ACROSS, MIN_WAYPOINT_ALONG};

use super::error::LoadError;
use super::project_file::{FORMAT_ID, FORMAT_VERSION, ProjectDto, ProjectFile, RoadDto};

/// Полностью проверяет DTO `.gridmap`: формат, версию, структуру, ссылки, лимиты,
/// границы чисел, data URL, лимит, медиатип и сигнатуру изображений.
///
/// Пиксели не декодируются: недекодируемость проявится лениво при декодировании
/// в `WorkerPool`/`TextureCache`.
pub fn validate_project_file(file: &ProjectFile) -> Result<(), LoadError> {
    validate_structure(file)?;
    validate_images(file)
}

/// Проверяет формат, версию, структуру, ссылки, лимиты и границы чисел;
/// изображения проверяются отдельно в `validate_images`.
pub(crate) fn validate_structure(file: &ProjectFile) -> Result<(), LoadError> {
    if file.format != FORMAT_ID {
        return Err(LoadError::UnsupportedFormat {
            found: file.format.clone(),
            expected: FORMAT_ID,
        });
    }
    if file.version != FORMAT_VERSION {
        return Err(LoadError::UnsupportedVersion {
            found: file.version,
            supported: FORMAT_VERSION,
        });
    }
    if file.saved_at.trim().is_empty() || DateTime::parse_from_rfc3339(&file.saved_at).is_err() {
        return Err(LoadError::InvalidSavedAt(file.saved_at.clone()));
    }
    if let Some(viewport) = &file.viewport {
        check_finite("viewport.x", viewport.x)?;
        check_finite("viewport.y", viewport.y)?;
        check_positive("viewport.zoom", viewport.zoom)?;
    }

    let project = &file.project;
    check_text_len("project.title", &project.title, MAX_TITLE_CHARS)?;
    check_count("project.groups", project.groups.len(), MAX_GROUPS)?;
    check_count("project.nodes", project.nodes.len(), MAX_LOCATIONS)?;
    check_count("project.roads", project.roads.len(), MAX_PATHS)?;
    check_count("project.notes", project.notes.len(), MAX_NOTES)?;

    let mut ids: HashSet<&str> = HashSet::new();

    for group in &project.groups {
        register_id(&mut ids, "groups", group.id.as_str())?;
        check_text_len("groups.name", &group.name, MAX_GROUP_NAME_CHARS)?;
    }
    let group_ids: HashSet<&str> = project
        .groups
        .iter()
        .map(|group| group.id.as_str())
        .collect();
    validate_group_tree(project, &group_ids)?;

    let mut location_ids: HashSet<&str> = HashSet::with_capacity(project.nodes.len());
    let mut anchor_ids: HashSet<&str> = HashSet::new();
    for node in &project.nodes {
        register_id(&mut ids, "nodes", node.id.as_str())?;
        location_ids.insert(node.id.as_str());
        check_text_len("nodes.title", &node.title, MAX_TITLE_CHARS)?;
        check_text_len("nodes.description", &node.description, MAX_TEXT_CHARS)?;
        check_finite("nodes.x", node.x)?;
        check_finite("nodes.y", node.y)?;
        check_positive("nodes.w", node.w)?;
        check_range("nodes.w", node.w, LOCATION_WIDTH_MIN, LOCATION_WIDTH_MAX)?;
        check_positive("nodes.aspect", node.aspect)?;
        check_range(
            "nodes.aspect",
            node.aspect,
            LOCATION_ASPECT_MIN,
            LOCATION_ASPECT_MAX,
        )?;
        if let Some(group_id) = &node.group_id
            && !group_ids.contains(group_id.as_str())
        {
            return Err(LoadError::UnknownReference {
                field: "nodes.groupId",
                id: group_id.to_string(),
            });
        }
        check_count(
            "nodes.anchors",
            node.anchors.len(),
            MAX_ANCHORS_PER_LOCATION,
        )?;
        for anchor in &node.anchors {
            register_id(&mut ids, "anchors", anchor.id.as_str())?;
            anchor_ids.insert(anchor.id.as_str());
            check_text_len("anchors.name", &anchor.name, MAX_TITLE_CHARS)?;
            check_range("anchors.u", anchor.u, 0.0, 1.0)?;
            check_range("anchors.v", anchor.v, 0.0, 1.0)?;
            if let Some(size) = anchor.size {
                check_range("anchors.size", size, MIN_ANCHOR_SIZE, MAX_ANCHOR_SIZE)?;
            }
        }
    }

    let mut path_ids: HashSet<&str> = HashSet::with_capacity(project.roads.len());
    for road in &project.roads {
        validate_road(road, &mut ids, &anchor_ids)?;
        path_ids.insert(road.id.as_str());
    }

    for note in &project.notes {
        register_id(&mut ids, "notes", note.id.as_str())?;
        check_text_len("notes.title", &note.title, MAX_TITLE_CHARS)?;
        check_text_len("notes.text", &note.text, MAX_TEXT_CHARS)?;
        check_finite("notes.x", note.x)?;
        check_finite("notes.y", note.y)?;
        if let Some(width) = note.width {
            check_range("notes.width", width, MIN_NOTE_WIDTH, MAX_NOTE_WIDTH)?;
        }
        if let Some(height) = note.height {
            check_range("notes.height", height, MIN_NOTE_HEIGHT, MAX_NOTE_HEIGHT)?;
        }
        if let Some(group_id) = &note.group_id
            && !group_ids.contains(group_id.as_str())
        {
            return Err(LoadError::UnknownReference {
                field: "notes.groupId",
                id: group_id.to_string(),
            });
        }
        if let Some(target_id) = note.attached_to.as_deref() {
            let in_location = location_ids.contains(target_id);
            let in_anchor = anchor_ids.contains(target_id);
            let in_path = path_ids.contains(target_id);
            let in_group = group_ids.contains(target_id);
            let matches = usize::from(in_location)
                + usize::from(in_anchor)
                + usize::from(in_path)
                + usize::from(in_group);
            if matches == 0 {
                return Err(LoadError::UnknownReference {
                    field: "notes.attachedTo",
                    id: target_id.to_owned(),
                });
            }
            debug_assert_eq!(
                matches, 1,
                "глобальная уникальность ID должна оставлять ровно одну цель"
            );
        }
        check_range("notes.attachU", note.attach_u, MIN_ATTACH, MAX_ATTACH)?;
        check_range("notes.attachV", note.attach_v, MIN_ATTACH, MAX_ATTACH)?;
        check_finite("notes.offsetX", note.offset_x)?;
        check_finite("notes.offsetY", note.offset_y)?;
    }

    Ok(())
}

fn validate_road<'a>(
    road: &'a RoadDto,
    ids: &mut HashSet<&'a str>,
    anchor_ids: &HashSet<&'a str>,
) -> Result<(), LoadError> {
    register_id(ids, "roads", road.id.as_str())?;
    check_text_len("roads.name", &road.name, MAX_TITLE_CHARS)?;
    check_text_len("roads.duration", &road.duration, MAX_TITLE_CHARS)?;
    check_text_len("roads.description", &road.description, MAX_TEXT_CHARS)?;
    if !anchor_ids.contains(road.from.as_str()) {
        return Err(LoadError::UnknownReference {
            field: "roads.from",
            id: road.from.to_string(),
        });
    }
    if !anchor_ids.contains(road.to.as_str()) {
        return Err(LoadError::UnknownReference {
            field: "roads.to",
            id: road.to.to_string(),
        });
    }
    if let Some(hours) = road.travel_hours {
        check_positive("roads.travelHours", hours)?;
    }
    check_positive("roads.travelHours", road.resolved_travel_hours())?;
    check_finite("roads.bend", road.bend)?;
    check_count("roads.waypoints", road.waypoints.len(), MAX_WAYPOINTS)?;
    for waypoint in &road.waypoints {
        check_range(
            "roads.waypoints.along",
            waypoint.along,
            MIN_WAYPOINT_ALONG,
            MAX_WAYPOINT_ALONG,
        )?;
        check_range(
            "roads.waypoints.across",
            waypoint.across,
            MIN_WAYPOINT_ACROSS,
            MAX_WAYPOINT_ACROSS,
        )?;
    }
    Ok(())
}

/// Проверяет дерево групп: parentId существует, не указывает на саму группу
/// и не образует циклов.
fn validate_group_tree(project: &ProjectDto, group_ids: &HashSet<&str>) -> Result<(), LoadError> {
    for group in &project.groups {
        let Some(parent_id) = &group.parent_id else {
            continue;
        };
        if !group_ids.contains(parent_id.as_str()) {
            return Err(LoadError::UnknownReference {
                field: "groups.parentId",
                id: parent_id.to_string(),
            });
        }
        if parent_id == &group.id {
            return Err(LoadError::InvalidGroupParent {
                group: group.id.to_string(),
                reason: "группа не может быть родителем самой себе".to_owned(),
            });
        }
    }
    for group in &project.groups {
        let mut path: HashSet<&str> = HashSet::new();
        let mut current = Some(group.id.as_str());
        while let Some(id) = current {
            if !path.insert(id) {
                return Err(LoadError::InvalidGroupParent {
                    group: group.id.to_string(),
                    reason: "цикл в дереве групп".to_owned(),
                });
            }
            current = project
                .groups
                .iter()
                .find(|candidate| candidate.id.as_str() == id)
                .and_then(|candidate| candidate.parent_id.as_ref())
                .map(GroupId::as_str);
        }
    }
    Ok(())
}

/// Лёгкая проверка изображений: разбор data URL (base64/лимит/медиатип) и
/// сигнатура содержимого; пиксели не декодируются.
fn validate_images(file: &ProjectFile) -> Result<(), LoadError> {
    let mut checked: HashSet<&str> = HashSet::new();
    for (index, node) in file.project.nodes.iter().enumerate() {
        if !checked.insert(node.src.as_str()) {
            continue;
        }
        let field = format!("nodes[{index}].src");
        let payload = decode_data_url(&node.src).map_err(|error| LoadError::InvalidDataUrl {
            field: field.clone(),
            reason: error.to_string(),
        })?;
        if sniff_image_media_type(&payload.bytes).is_none() {
            return Err(LoadError::ImageDecode {
                field,
                source: DecodeError::UnsupportedFormat(
                    "не удалось определить формат по содержимому".to_owned(),
                ),
            });
        }
    }
    Ok(())
}

fn register_id<'a>(
    seen: &mut HashSet<&'a str>,
    entity: &'static str,
    id: &'a str,
) -> Result<(), LoadError> {
    if id.trim().is_empty() {
        return Err(LoadError::InvalidId {
            entity,
            reason: "идентификатор не может быть пустым".to_owned(),
        });
    }
    let length = id.chars().count();
    if length > MAX_ID_CHARS {
        return Err(LoadError::InvalidId {
            entity,
            reason: format!("длина {length} символов превышает максимум {MAX_ID_CHARS}"),
        });
    }
    if !seen.insert(id) {
        return Err(LoadError::DuplicateId {
            entity,
            id: id.to_owned(),
        });
    }
    Ok(())
}

fn check_count(field: &'static str, found: usize, max: usize) -> Result<(), LoadError> {
    if found > max {
        return Err(LoadError::TooManyItems { field, found, max });
    }
    Ok(())
}

fn check_text_len(field: &'static str, value: &str, max: usize) -> Result<(), LoadError> {
    let found = value.chars().count();
    if found > max {
        return Err(LoadError::TextTooLong { field, found, max });
    }
    Ok(())
}

fn check_finite(field: &'static str, value: f32) -> Result<(), LoadError> {
    if !value.is_finite() {
        return Err(LoadError::InvalidNumber {
            field: field.to_owned(),
            value,
        });
    }
    Ok(())
}

fn check_positive(field: &'static str, value: f32) -> Result<(), LoadError> {
    check_finite(field, value)?;
    if value <= 0.0 {
        return Err(LoadError::NotPositive {
            field: field.to_owned(),
            value,
        });
    }
    Ok(())
}

fn check_range(field: &'static str, value: f32, min: f32, max: f32) -> Result<(), LoadError> {
    check_finite(field, value)?;
    if value < min || value > max {
        return Err(LoadError::OutOfRange {
            field: field.to_owned(),
            value,
            min,
            max,
        });
    }
    Ok(())
}
