//! Валидация DTO `.gridmap` v1 (JSON) и v2 (CBOR): структура, ссылки, лимиты,
//! границы чисел, изображения v1 и таблица ассетов v2.

use std::collections::HashSet;

use chrono::DateTime;

use crate::assets::{
    DecodeError, asset_id_from_hash, content_hash, decode_data_url, sniff_image_media_type,
};
use crate::model::limits::LOCATION_WIDTH_MAX;
use crate::model::limits::{LOCATION_ASPECT_MAX, LOCATION_ASPECT_MIN, LOCATION_WIDTH_MIN};
use crate::model::limits::{MAX_ANCHOR_SIZE, MIN_ANCHOR_SIZE};
use crate::model::limits::{MAX_ANCHORS_PER_LOCATION, MAX_GROUP_NAME_CHARS, MAX_GROUPS};
use crate::model::limits::{
    MAX_ATTACH, MAX_ID_CHARS, MAX_IMAGE_BYTES, MAX_LOCATIONS, MAX_NOTES, MAX_PATHS,
};
use crate::model::limits::{MAX_NOTE_HEIGHT, MAX_NOTE_WIDTH, MIN_NOTE_HEIGHT, MIN_NOTE_WIDTH};
use crate::model::limits::{MAX_TEXT_CHARS, MAX_TITLE_CHARS, MAX_WAYPOINTS};
use crate::model::limits::{MAX_WAYPOINT_ACROSS, MAX_WAYPOINT_ALONG, MIN_ATTACH};
use crate::model::limits::{MIN_WAYPOINT_ACROSS, MIN_WAYPOINT_ALONG};
use crate::model::{Group, GroupId, LocationId, Viewport};

use super::error::LoadError;
use super::project_file::{
    AnchorDto, FORMAT_ID, FORMAT_VERSION_V1, NodeDto, NoteDto, ProjectFile, RoadDto,
};
use super::project_file_v2::{FORMAT_VERSION_V2, NodeDtoV2, ProjectFileV2};

/// Полностью проверяет DTO `.gridmap` v1: формат, версию, структуру, ссылки, лимиты,
/// границы чисел, data URL, лимит, медиатип и сигнатуру изображений.
///
/// Пиксели не декодируются: недекодируемость проявится лениво при декодировании
/// в `WorkerPool`/`TextureCache`.
pub fn validate_project_file(file: &ProjectFile) -> Result<(), LoadError> {
    validate_structure(file)?;
    validate_images(file)
}

/// Полностью проверяет DTO `.gridmap` v2: конверт, общие правила проекта и таблицу
/// ассетов (уникальность и каноничность id, SHA-256, медиатип, лимиты, ссылки узлов).
///
/// Пиксели не декодируются: проверяются SHA-256, размер и сигнатура формата байтов.
pub fn validate_project_file_v2(file: &ProjectFileV2) -> Result<(), LoadError> {
    validate_envelope(
        &file.format,
        file.version,
        FORMAT_VERSION_V2,
        &file.saved_at,
        file.viewport.as_ref(),
    )?;
    validate_project_fields(
        &file.project.title,
        &file.project.groups,
        file.project.nodes.len(),
        file.project.nodes.iter().map(NodeFields::from_v2),
        &file.project.roads,
        &file.project.notes,
    )?;
    validate_assets(file)
}

/// Проверяет формат, версию, структуру, ссылки, лимиты и границы чисел v1;
/// изображения проверяются отдельно в `validate_images`.
pub(crate) fn validate_structure(file: &ProjectFile) -> Result<(), LoadError> {
    validate_envelope(
        &file.format,
        file.version,
        FORMAT_VERSION_V1,
        &file.saved_at,
        file.viewport.as_ref(),
    )?;
    validate_project_fields(
        &file.project.title,
        &file.project.groups,
        file.project.nodes.len(),
        file.project.nodes.iter().map(NodeFields::from_v1),
        &file.project.roads,
        &file.project.notes,
    )
}

/// Общие для v1 и v2 проверки конверта: формат, поддерживаемая версия, `savedAt`,
/// конечность координат и положительность масштаба viewport.
fn validate_envelope(
    format: &str,
    version: u32,
    supported_version: u32,
    saved_at: &str,
    viewport: Option<&Viewport>,
) -> Result<(), LoadError> {
    if format != FORMAT_ID {
        return Err(LoadError::UnsupportedFormat {
            found: format.to_owned(),
            expected: FORMAT_ID,
        });
    }
    if version != supported_version {
        return Err(LoadError::UnsupportedVersion {
            found: version,
            supported: supported_version,
        });
    }
    if saved_at.trim().is_empty() || DateTime::parse_from_rfc3339(saved_at).is_err() {
        return Err(LoadError::InvalidSavedAt(saved_at.to_owned()));
    }
    if let Some(viewport) = viewport {
        check_finite("viewport.x", viewport.x)?;
        check_finite("viewport.y", viewport.y)?;
        check_positive("viewport.zoom", viewport.zoom)?;
    }
    Ok(())
}

/// Поля узла (локации), общие для DTO v1 и v2.
struct NodeFields<'a> {
    id: &'a LocationId,
    title: &'a str,
    description: &'a str,
    x: f32,
    y: f32,
    w: f32,
    aspect: f32,
    group_id: Option<&'a GroupId>,
    anchors: &'a [AnchorDto],
}

impl<'a> NodeFields<'a> {
    fn from_v1(node: &'a NodeDto) -> Self {
        Self {
            id: &node.id,
            title: &node.title,
            description: &node.description,
            x: node.x,
            y: node.y,
            w: node.w,
            aspect: node.aspect,
            group_id: node.group_id.as_ref(),
            anchors: &node.anchors,
        }
    }

    fn from_v2(node: &'a NodeDtoV2) -> Self {
        Self {
            id: &node.id,
            title: &node.title,
            description: &node.description,
            x: node.x,
            y: node.y,
            w: node.w,
            aspect: node.aspect,
            group_id: node.group_id.as_ref(),
            anchors: &node.anchors,
        }
    }
}

/// Единые для v1 и v2 правила проекта: лимиты, строки, числа, глобальная
/// уникальность ID, дерево групп, ссылки путей/заметок и диапазоны.
fn validate_project_fields<'a>(
    title: &'a str,
    groups: &'a [Group],
    node_count: usize,
    nodes: impl IntoIterator<Item = NodeFields<'a>>,
    roads: &'a [RoadDto],
    notes: &'a [NoteDto],
) -> Result<(), LoadError> {
    check_text_len("project.title", title, MAX_TITLE_CHARS)?;
    check_count("project.groups", groups.len(), MAX_GROUPS)?;
    check_count("project.nodes", node_count, MAX_LOCATIONS)?;
    check_count("project.roads", roads.len(), MAX_PATHS)?;
    check_count("project.notes", notes.len(), MAX_NOTES)?;

    let mut ids: HashSet<&str> = HashSet::new();

    for group in groups {
        register_id(&mut ids, "groups", group.id.as_str())?;
        check_text_len("groups.name", &group.name, MAX_GROUP_NAME_CHARS)?;
    }
    let group_ids: HashSet<&str> = groups.iter().map(|group| group.id.as_str()).collect();
    validate_group_tree(groups, &group_ids)?;

    let mut location_ids: HashSet<&str> = HashSet::with_capacity(node_count);
    let mut anchor_ids: HashSet<&str> = HashSet::new();
    for node in nodes {
        register_id(&mut ids, "nodes", node.id.as_str())?;
        location_ids.insert(node.id.as_str());
        check_text_len("nodes.title", node.title, MAX_TITLE_CHARS)?;
        check_text_len("nodes.description", node.description, MAX_TEXT_CHARS)?;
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
        if let Some(group_id) = node.group_id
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
        for anchor in node.anchors {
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

    let mut path_ids: HashSet<&str> = HashSet::with_capacity(roads.len());
    for road in roads {
        validate_road(road, &mut ids, &anchor_ids)?;
        path_ids.insert(road.id.as_str());
    }

    for note in notes {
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
fn validate_group_tree(groups: &[Group], group_ids: &HashSet<&str>) -> Result<(), LoadError> {
    for group in groups {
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
    for group in groups {
        let mut path: HashSet<&str> = HashSet::new();
        let mut current = Some(group.id.as_str());
        while let Some(id) = current {
            if !path.insert(id) {
                return Err(LoadError::InvalidGroupParent {
                    group: group.id.to_string(),
                    reason: "цикл в дереве групп".to_owned(),
                });
            }
            current = groups
                .iter()
                .find(|candidate| candidate.id.as_str() == id)
                .and_then(|candidate| candidate.parent_id.as_ref())
                .map(GroupId::as_str);
        }
    }
    Ok(())
}

/// Проверяет таблицу ассетов v2: количество, уникальность и каноничность id,
/// SHA-256 и медиатип сохранённых байтов, лимит размера, ссылки узлов и
/// отсутствие неиспользуемых записей.
fn validate_assets(file: &ProjectFileV2) -> Result<(), LoadError> {
    check_count("assets", file.assets.len(), MAX_LOCATIONS)?;
    let mut asset_ids: HashSet<&str> = HashSet::with_capacity(file.assets.len());
    for asset in &file.assets {
        register_id(&mut asset_ids, "assets", asset.id.as_str())?;
        if asset.data.len() > MAX_IMAGE_BYTES {
            return Err(LoadError::AssetTooLarge {
                asset_id: asset.id.to_string(),
                size: asset.data.len(),
                max: MAX_IMAGE_BYTES,
            });
        }
        let computed = content_hash(&asset.data);
        if asset.sha256 != computed {
            return Err(LoadError::AssetHashMismatch {
                asset_id: asset.id.to_string(),
                declared: asset.sha256.clone(),
                computed,
            });
        }
        let canonical = asset_id_from_hash(&asset.sha256);
        if asset.id != canonical {
            return Err(LoadError::AssetIdMismatch {
                asset_id: asset.id.to_string(),
                expected: canonical.to_string(),
            });
        }
        let detected = sniff_image_media_type(&asset.data);
        if detected != Some(asset.media_type.as_str()) {
            return Err(LoadError::AssetMediaTypeMismatch {
                asset_id: asset.id.to_string(),
                declared: asset.media_type.clone(),
                detected: detected.unwrap_or("неизвестный формат").to_owned(),
            });
        }
    }

    let mut used: HashSet<&str> = HashSet::with_capacity(file.assets.len());
    for node in &file.project.nodes {
        if !asset_ids.contains(node.image_id.as_str()) {
            return Err(LoadError::MissingAsset {
                location_id: node.id.to_string(),
                asset_id: node.image_id.to_string(),
            });
        }
        used.insert(node.image_id.as_str());
    }
    for asset in &file.assets {
        if !used.contains(asset.id.as_str()) {
            return Err(LoadError::UnusedAsset {
                asset_id: asset.id.to_string(),
            });
        }
    }
    Ok(())
}

/// Лёгкая проверка изображений v1: разбор data URL (base64/лимит/медиатип) и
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
