//! DTO формата `.gridmap` v1, преобразование в доменную модель и файловые операции.

use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

use crate::assets::{AssetError, AssetStatus, AssetStore, register_loaded_image_from_data_url};
use crate::model::limits::{
    DEFAULT_BLOCK_Z, DEFAULT_PATH_Z, DEFAULT_TRAVEL_HOURS, NOTE_DEFAULT_WIDTH,
};
use crate::model::parse_duration_hours;
use crate::model::{Anchor, AnchorId, Group, GroupId, Location, LocationId, Note, NoteAttachment};
use crate::model::{
    NoteId, NoteTone, Path as DomainPath, PathId, PathKind, PathRouting, PathShape, PathWaypoint,
};
use crate::model::{Project, Viewport};

use super::error::LoadError;
use super::validation::{validate_project_file, validate_structure};

/// Идентификатор формата `.gridmap` v1.
pub const FORMAT_ID: &str = "gridmap-helper/project";

/// Поддерживаемая версия формата `.gridmap`.
pub const FORMAT_VERSION: u32 = 1;

/// Результат чтения файла проекта: доменный атлас, ассеты и необязательный viewport.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedProject {
    pub project: Project,
    pub assets: AssetStore,
    pub viewport: Option<Viewport>,
    pub saved_at: String,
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

/// DTO заметки с плоскими полями привязки `attachedTo`/`attachU`/`attachV`.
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
    pub attached_to: Option<LocationId>,
    #[serde(default)]
    pub attach_u: f32,
    #[serde(default)]
    pub attach_v: f32,
    #[serde(default, skip_serializing_if = "crate::model::is_false")]
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "crate::model::is_false")]
    pub locked: bool,
}

fn default_block_z() -> i32 {
    DEFAULT_BLOCK_Z
}

fn default_path_z() -> i32 {
    DEFAULT_PATH_Z
}

fn now_iso8601() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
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
            let src = if asset.status == AssetStatus::Ready {
                asset
                    .avif_data_url
                    .as_deref()
                    .unwrap_or(asset.original_data_url.as_str())
            } else {
                asset.original_data_url.as_str()
            }
            .to_owned();
            let anchors: Vec<AnchorDto> = location
                .anchors
                .iter()
                .map(|anchor| AnchorDto {
                    id: anchor.id.clone(),
                    name: anchor.name.clone(),
                    u: anchor.u,
                    v: anchor.v,
                })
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

        let roads: Vec<RoadDto> = project
            .paths
            .iter()
            .map(|path| RoadDto {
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
            })
            .collect();

        let notes: Vec<NoteDto> = project
            .notes
            .iter()
            .map(|note| {
                let (attached_to, attach_u, attach_v) = match &note.attachment {
                    Some(attachment) => (
                        Some(attachment.location_id.clone()),
                        attachment.u,
                        attachment.v,
                    ),
                    None => (None, 0.0, 0.0),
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
                    hidden: note.hidden,
                    locked: note.locked,
                }
            })
            .collect();

        Ok(Self {
            format: FORMAT_ID.to_owned(),
            version: FORMAT_VERSION,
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
            let anchors: Vec<Anchor> = node
                .anchors
                .iter()
                .map(|anchor| Anchor {
                    id: anchor.id.clone(),
                    name: anchor.name.clone(),
                    u: anchor.u,
                    v: anchor.v,
                })
                .collect();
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

        let paths: Vec<DomainPath> = self
            .project
            .roads
            .iter()
            .map(|road| DomainPath {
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
            })
            .collect();

        let notes: Vec<Note> = self
            .project
            .notes
            .iter()
            .map(|note| Note {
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
                attachment: note.attached_to.as_ref().map(|location_id| NoteAttachment {
                    location_id: location_id.clone(),
                    u: note.attach_u,
                    v: note.attach_v,
                }),
                hidden: note.hidden,
                locked: note.locked,
            })
            .collect();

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
        })
    }
}

/// Читает и валидирует файл `.gridmap`, регистрируя ассеты в `AssetStore` с лёгким
/// probe размеров без декодирования пикселей.
pub fn read_project_file(path: impl AsRef<Path>) -> Result<LoadedProject, LoadError> {
    let path = path.as_ref();
    let text = fs::read_to_string(path).map_err(|source| LoadError::IoRead {
        path: path.to_path_buf(),
        source,
    })?;
    let file: ProjectFile = serde_json::from_str(&text)?;
    file.to_domain()
}

/// Записывает проект в `.gridmap` v1 атомарно: временный файл рядом с целевым → rename.
///
/// `savedAt` обновляется; AVIF записывается только при `status == AssetStatus::Ready`
/// и заданном `avif_data_url`, иначе используется `original_data_url`. При ошибке
/// существующий файл не изменяется.
pub fn write_project_file(
    path: impl AsRef<Path>,
    project: &Project,
    assets: &AssetStore,
    viewport: Option<Viewport>,
) -> Result<(), LoadError> {
    let path = path.as_ref();
    let file = ProjectFile::from_domain(project, assets, viewport)?;
    validate_project_file(&file)?;
    let mut json = serde_json::to_string_pretty(&file)?;
    json.push('\n');
    if path.file_name().is_none() {
        return Err(LoadError::InvalidPath(path.to_path_buf()));
    }
    write_file_atomic(path, json.as_bytes()).map_err(|source| LoadError::IoWrite {
        path: path.to_path_buf(),
        source,
    })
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
