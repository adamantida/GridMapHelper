//! DTO формата `.gridmap` v1, общие преобразования DTO↔домен и атомарная запись файлов.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

use crate::assets::{
    AssetError, AssetStatus, AssetStore, ImageAsset, register_loaded_image_from_data_url,
};
use crate::model::limits::{
    DEFAULT_BLOCK_Z, DEFAULT_PATH_Z, DEFAULT_TRAVEL_HOURS, NOTE_DEFAULT_WIDTH,
};
use crate::model::parse_duration_hours;
use crate::model::{
    Anchor, AnchorId, Group, GroupId, Location, LocationId, Note, NoteAttachment, NoteId, NoteTone,
    Path as DomainPath, PathId, PathKind, PathRouting, PathShape, PathWaypoint, Project, Viewport,
};

use super::FileFormat;
use super::error::LoadError;
use super::validation::validate_structure;

/// Идентификатор формата `.gridmap` (общий для v1 и v2).
pub const FORMAT_ID: &str = "gridmap-helper/project";

/// Поддерживаемая версия формата `.gridmap` v1 (JSON).
pub const FORMAT_VERSION_V1: u32 = 1;

/// Результат чтения файла проекта: доменный атлас, ассеты, необязательный viewport
/// и формат, из которого он прочитан.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedProject {
    pub project: Project,
    pub assets: AssetStore,
    pub viewport: Option<Viewport>,
    pub saved_at: String,
    pub format: FileFormat,
}

/// Корневой DTO файла `.gridmap` v1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectFile {
    pub format: String,
    pub version: u32,
    pub saved_at: String,
    pub project: ProjectDto,
    #[serde(default)]
    pub viewport: Option<Viewport>,
}

/// DTO проекта в wire-формате макета (`nodes`, `roads`, `notes`, `groups`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDto {
    pub title: String,
    #[serde(default)]
    pub groups: Vec<Group>,
    pub nodes: Vec<NodeDto>,
    pub roads: Vec<RoadDto>,
    pub notes: Vec<NoteDto>,
}

/// DTO локации в wire-формате (`src`, `w`, `aspect`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeDto {
    pub id: LocationId,
    pub title: String,
    pub description: String,
    pub src: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub aspect: f32,
    #[serde(default = "default_block_z")]
    pub z_index: i32,
    #[serde(default)]
    pub group_id: Option<GroupId>,
    #[serde(default, skip_serializing_if = "crate::model::is_false")]
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "crate::model::is_false")]
    pub locked: bool,
    #[serde(default)]
    pub anchors: Vec<AnchorDto>,
}

/// DTO точки привязки.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnchorDto {
    pub id: AnchorId,
    pub name: String,
    pub u: f32,
    pub v: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>,
}

/// DTO пути в wire-формате (`from`/`to`, `travelHours`, `waypoints`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoadDto {
    pub id: PathId,
    pub from: AnchorId,
    pub to: AnchorId,
    pub name: String,
    pub duration: String,
    #[serde(default)]
    pub travel_hours: Option<f32>,
    #[serde(default)]
    pub kind: PathKind,
    #[serde(default)]
    pub shape: PathShape,
    #[serde(default)]
    pub routing: PathRouting,
    #[serde(default)]
    pub bidirectional: bool,
    #[serde(default)]
    pub bend: f32,
    #[serde(default)]
    pub waypoints: Vec<PathWaypoint>,
    pub description: String,
    #[serde(default = "default_path_z")]
    pub z_index: i32,
    #[serde(default, skip_serializing_if = "crate::model::is_false")]
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "crate::model::is_false")]
    pub locked: bool,
}

impl RoadDto {
    /// Часы в пути: из разбираемой подписи `duration`, иначе `travelHours`,
    /// иначе `DEFAULT_TRAVEL_HOURS`.
    ///
    /// Подпись на стрелке — человекочитаемый источник времени; `travelHours`
    /// остаётся резервом для нераспознанных legacy-подписей.
    pub fn resolved_travel_hours(&self) -> f32 {
        parse_duration_hours(&self.duration)
            .or(self.travel_hours)
            .unwrap_or(DEFAULT_TRAVEL_HOURS)
    }
}

/// DTO заметки с плоскими полями привязки: `attachedTo` — ID цели среди
/// локаций/якорей/путей/групп; координаты `attachU`/`attachV` (Location) или
/// `offsetX`/`offsetY` (Anchor) пишутся только при ненулевом значении.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteDto {
    pub id: NoteId,
    pub x: f32,
    pub y: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f32>,
    pub tone: NoteTone,
    pub title: String,
    pub text: String,
    #[serde(default = "default_block_z")]
    pub z_index: i32,
    #[serde(default)]
    pub group_id: Option<GroupId>,
    #[serde(default)]
    pub attached_to: Option<String>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub attach_u: f32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub attach_v: f32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset_x: f32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset_y: f32,
    #[serde(default, skip_serializing_if = "crate::model::is_false")]
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "crate::model::is_false")]
    pub locked: bool,
}

pub(super) fn default_block_z() -> i32 {
    DEFAULT_BLOCK_Z
}

fn is_zero(value: &f32) -> bool {
    *value == 0.0
}

fn default_path_z() -> i32 {
    DEFAULT_PATH_Z
}

pub(super) fn now_iso8601() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// Выбирает сохраняемый data URL ассета: AVIF только для `AssetStatus::Ready`
/// с заданным `avif_data_url`, иначе оригинал. Единое правило для v1 (`src`) и v2 (`assets`).
pub(super) fn saved_image_data_url(asset: &ImageAsset) -> &str {
    if asset.status == AssetStatus::Ready {
        asset
            .avif_data_url
            .as_deref()
            .unwrap_or(asset.original_data_url.as_str())
    } else {
        asset.original_data_url.as_str()
    }
}

/// DTO точки привязки из доменной модели (общее преобразование v1/v2).
pub(super) fn anchor_dto_from_anchor(anchor: &Anchor) -> AnchorDto {
    AnchorDto {
        id: anchor.id.clone(),
        name: anchor.name.clone(),
        u: anchor.u,
        v: anchor.v,
        size: anchor.size,
    }
}

/// Доменная точка привязки из DTO (общее преобразование v1/v2).
pub(super) fn anchor_from_dto(anchor: &AnchorDto) -> Anchor {
    Anchor {
        id: anchor.id.clone(),
        name: anchor.name.clone(),
        u: anchor.u,
        v: anchor.v,
        size: anchor.size,
    }
}

/// DTO пути из доменной модели (общее преобразование v1/v2).
pub(super) fn road_dto_from_path(path: &DomainPath) -> RoadDto {
    RoadDto {
        id: path.id.clone(),
        from: path.from.clone(),
        to: path.to.clone(),
        name: path.name.clone(),
        duration: path.duration.clone(),
        travel_hours: Some(path.travel_hours),
        kind: path.kind,
        shape: path.shape,
        routing: path.routing,
        bidirectional: path.bidirectional,
        bend: path.bend,
        waypoints: path.waypoints.clone(),
        description: path.description.clone(),
        z_index: path.z_index,
        hidden: path.hidden,
        locked: path.locked,
    }
}

/// Доменный путь из DTO (общее преобразование v1/v2).
pub(super) fn path_from_road(road: &RoadDto) -> DomainPath {
    DomainPath {
        id: road.id.clone(),
        from: road.from.clone(),
        to: road.to.clone(),
        name: road.name.clone(),
        duration: road.duration.clone(),
        travel_hours: road.resolved_travel_hours(),
        kind: road.kind,
        shape: road.shape,
        routing: road.routing,
        bidirectional: road.bidirectional,
        bend: road.bend,
        waypoints: road.waypoints.clone(),
        description: road.description.clone(),
        z_index: road.z_index,
        hidden: road.hidden,
        locked: road.locked,
    }
}

/// DTO заметки из доменной модели (общее преобразование v1/v2).
pub(super) fn note_dto_from_note(note: &Note) -> NoteDto {
    let (attached_to, attach_u, attach_v, offset_x, offset_y) = match &note.attachment {
        None => (None, 0.0, 0.0, 0.0, 0.0),
        Some(NoteAttachment::Location { location_id, u, v }) => {
            (Some(location_id.to_string()), *u, *v, 0.0, 0.0)
        }
        Some(NoteAttachment::Anchor {
            anchor_id,
            offset_x,
            offset_y,
        }) => (Some(anchor_id.to_string()), 0.0, 0.0, *offset_x, *offset_y),
        Some(NoteAttachment::Path { path_id }) => (Some(path_id.to_string()), 0.0, 0.0, 0.0, 0.0),
        Some(NoteAttachment::Group { group_id }) => {
            (Some(group_id.to_string()), 0.0, 0.0, 0.0, 0.0)
        }
    };
    NoteDto {
        id: note.id.clone(),
        x: note.x,
        y: note.y,
        width: if note.width != NOTE_DEFAULT_WIDTH {
            Some(note.width)
        } else {
            None
        },
        height: note.height,
        tone: note.tone,
        title: note.title.clone(),
        text: note.text.clone(),
        z_index: note.z_index,
        group_id: note.group_id.clone(),
        attached_to,
        attach_u,
        attach_v,
        offset_x,
        offset_y,
        hidden: note.hidden,
        locked: note.locked,
    }
}

/// Индекс целей привязки заметок по глобально уникальным ID (общий для v1 и v2).
pub(super) struct AttachmentIndex<'a> {
    locations: HashSet<&'a str>,
    anchors: HashSet<&'a str>,
    paths: HashSet<&'a str>,
    groups: HashSet<&'a str>,
}

impl<'a> AttachmentIndex<'a> {
    pub(super) fn new(
        locations: impl IntoIterator<Item = &'a str>,
        anchors: impl IntoIterator<Item = &'a str>,
        paths: impl IntoIterator<Item = &'a str>,
        groups: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        Self {
            locations: locations.into_iter().collect(),
            anchors: anchors.into_iter().collect(),
            paths: paths.into_iter().collect(),
            groups: groups.into_iter().collect(),
        }
    }
}

/// Собирает доменную заметку из DTO по индексу целей привязки (общее правило v1/v2).
pub(super) fn note_from_dto(
    index: &AttachmentIndex<'_>,
    note: &NoteDto,
) -> Result<Note, LoadError> {
    let attachment = match note.attached_to.as_deref() {
        None => None,
        Some(target_id) => {
            if index.locations.contains(target_id) {
                Some(NoteAttachment::Location {
                    location_id: LocationId::new(target_id),
                    u: note.attach_u,
                    v: note.attach_v,
                })
            } else if index.anchors.contains(target_id) {
                Some(NoteAttachment::Anchor {
                    anchor_id: AnchorId::new(target_id),
                    offset_x: note.offset_x,
                    offset_y: note.offset_y,
                })
            } else if index.paths.contains(target_id) {
                Some(NoteAttachment::Path {
                    path_id: PathId::new(target_id),
                })
            } else if index.groups.contains(target_id) {
                Some(NoteAttachment::Group {
                    group_id: GroupId::new(target_id),
                })
            } else {
                return Err(LoadError::UnknownReference {
                    field: "notes.attachedTo",
                    id: target_id.to_owned(),
                });
            }
        }
    };
    Ok(Note {
        id: note.id.clone(),
        x: note.x,
        y: note.y,
        width: note.width.unwrap_or(NOTE_DEFAULT_WIDTH),
        height: note.height,
        tone: note.tone,
        title: note.title.clone(),
        text: note.text.clone(),
        z_index: note.z_index,
        group_id: note.group_id.clone(),
        attachment,
        hidden: note.hidden,
        locked: note.locked,
    })
}

impl ProjectFile {
    /// Собирает DTO `.gridmap` v1 из доменных данных; `savedAt` — текущее время UTC.
    ///
    /// В `src` попадает `avif_data_url`, только если `asset.status == AssetStatus::Ready`
    /// и AVIF задан; иначе используется `original_data_url`.
    pub fn from_domain(
        project: &Project,
        assets: &AssetStore,
        viewport: Option<Viewport>,
    ) -> Result<Self, LoadError> {
        let mut nodes = Vec::with_capacity(project.locations.len());
        for location in &project.locations {
            let asset = assets
                .get(&location.image)
                .ok_or_else(|| LoadError::MissingAsset {
                    location_id: location.id.to_string(),
                    asset_id: location.image.to_string(),
                })?;
            let src = saved_image_data_url(asset).to_owned();
            let anchors: Vec<AnchorDto> = location
                .anchors
                .iter()
                .map(anchor_dto_from_anchor)
                .collect();
            nodes.push(NodeDto {
                id: location.id.clone(),
                title: location.title.clone(),
                description: location.description.clone(),
                src,
                x: location.x,
                y: location.y,
                w: location.width,
                aspect: location.aspect,
                z_index: location.z_index,
                group_id: location.group_id.clone(),
                hidden: location.hidden,
                locked: location.locked,
                anchors,
            });
        }

        let roads: Vec<RoadDto> = project.paths.iter().map(road_dto_from_path).collect();
        let notes: Vec<NoteDto> = project.notes.iter().map(note_dto_from_note).collect();

        Ok(Self {
            format: FORMAT_ID.to_owned(),
            version: FORMAT_VERSION_V1,
            saved_at: now_iso8601(),
            project: ProjectDto {
                title: project.title.clone(),
                groups: project.groups.clone(),
                nodes,
                roads,
                notes,
            },
            viewport,
        })
    }

    /// Преобразует DTO в доменные данные, проверяя структуру и регистрируя ассеты
    /// без декодирования пикселей: data URL разбирается, размеры определяются лёгким
    /// probe по заголовку/метаданным (при повреждённом заголовке — `0×0`).
    pub fn to_domain(&self) -> Result<LoadedProject, LoadError> {
        validate_structure(self)?;

        let mut assets = AssetStore::default();
        let mut locations = Vec::with_capacity(self.project.nodes.len());
        for (index, node) in self.project.nodes.iter().enumerate() {
            let field = format!("nodes[{index}].src");
            let image =
                register_loaded_image_from_data_url(&mut assets, &node.src).map_err(|error| {
                    match error {
                        AssetError::DataUrl(error) => LoadError::InvalidDataUrl {
                            field,
                            reason: error.to_string(),
                        },
                        AssetError::Decode(source) => LoadError::ImageDecode { field, source },
                    }
                })?;
            let anchors: Vec<Anchor> = node.anchors.iter().map(anchor_from_dto).collect();
            locations.push(Location {
                id: node.id.clone(),
                title: node.title.clone(),
                description: node.description.clone(),
                image,
                x: node.x,
                y: node.y,
                width: node.w,
                aspect: node.aspect,
                anchors,
                z_index: node.z_index,
                group_id: node.group_id.clone(),
                hidden: node.hidden,
                locked: node.locked,
            });
        }

        let paths: Vec<DomainPath> = self.project.roads.iter().map(path_from_road).collect();

        let index = AttachmentIndex::new(
            self.project.nodes.iter().map(|node| node.id.as_str()),
            self.project
                .nodes
                .iter()
                .flat_map(|node| node.anchors.iter())
                .map(|anchor| anchor.id.as_str()),
            self.project.roads.iter().map(|road| road.id.as_str()),
            self.project.groups.iter().map(|group| group.id.as_str()),
        );
        let notes: Vec<Note> = self
            .project
            .notes
            .iter()
            .map(|note| note_from_dto(&index, note))
            .collect::<Result<Vec<_>, LoadError>>()?;

        Ok(LoadedProject {
            project: Project {
                title: self.project.title.clone(),
                locations,
                paths,
                notes,
                groups: self.project.groups.clone(),
            },
            assets,
            viewport: self.viewport,
            saved_at: self.saved_at.clone(),
            format: FileFormat::V1Json,
        })
    }
}

/// Атомарно записывает байты в файл: временный файл рядом с целевым → `sync_all` → rename.
///
/// При ошибке записи или rename существующий файл не изменяется, временный файл
/// удаляется. Это единственный канонический писатель атомарных файлов в проекте
/// (используется и `write_project_file`, и файловыми помощниками приложения).
pub fn write_file_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let file_name = path.file_name().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "некорректный путь файла: отсутствует имя файла",
        )
    })?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let (temp_path, mut file) = create_temp_file(parent, file_name)?;

    if let Err(source) = write_temp_contents(&mut file, bytes) {
        drop(file);
        let _ = fs::remove_file(&temp_path);
        return Err(source);
    }
    drop(file);

    if let Err(source) = fs::rename(&temp_path, path) {
        let _ = fs::remove_file(&temp_path);
        return Err(source);
    }
    Ok(())
}

fn create_temp_file(parent: &Path, file_name: &OsStr) -> io::Result<(PathBuf, File)> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let name = file_name.to_string_lossy();
    for _ in 0..16 {
        let sequence = COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(
            ".{name}.tmp-{}-{nonce}-{sequence}",
            std::process::id()
        ));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(source) if source.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(source) => return Err(source),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "не удалось создать временный файл рядом с целевым",
    ))
}

fn write_temp_contents(file: &mut File, contents: &[u8]) -> io::Result<()> {
    file.write_all(contents)?;
    file.flush()?;
    file.sync_all()
}
