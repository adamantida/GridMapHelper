//! DTO формата `.gridmap` v2 (CBOR): сигнатура, конверт, таблица ассетов,
//! преобразование в доменную модель и обратно, CBOR-кодек.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::assets::{
    AssetStore, DecodeError, asset_id_from_hash, content_hash, decode_data_url, encode_data_url,
    register_loaded_image_from_bytes, sniff_image_media_type,
};
use crate::model::{AssetId, Group, GroupId, Location, LocationId, Project, Viewport};

use super::FileFormat;
use super::error::LoadError;
use super::project_file::{
    AnchorDto, AttachmentIndex, FORMAT_ID, LoadedProject, NoteDto, RoadDto, anchor_dto_from_anchor,
    anchor_from_dto, default_block_z, note_dto_from_note, note_from_dto, now_iso8601,
    path_from_road, road_dto_from_path, saved_image_data_url,
};
use super::validation::validate_project_file_v2;

/// Поддерживаемая версия формата `.gridmap` v2 (CBOR).
pub const FORMAT_VERSION_V2: u32 = 2;

/// Сигнатура бинарного файла `.gridmap` v2 (8 байт).
pub const FORMAT_MAGIC: &[u8; 8] = b"GRIDMAP\0";

/// Корневой DTO файла `.gridmap` v2.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectFileV2 {
    pub format: String,
    pub version: u32,
    pub saved_at: String,
    pub project: ProjectDtoV2,
    pub assets: Vec<AssetDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewport: Option<Viewport>,
}

/// DTO проекта v2: общие с v1 `groups`/`roads`/`notes` и узлы с `imageId`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDtoV2 {
    pub title: String,
    #[serde(default)]
    pub groups: Vec<Group>,
    pub nodes: Vec<NodeDtoV2>,
    pub roads: Vec<RoadDto>,
    pub notes: Vec<NoteDto>,
}

/// DTO локации v2: вместо `src` ссылается на запись таблицы `assets`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeDtoV2 {
    pub id: LocationId,
    pub title: String,
    pub description: String,
    pub image_id: AssetId,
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

/// Запись таблицы ассетов v2: сохранённые байты изображения, их SHA-256 и MIME.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetDto {
    pub id: AssetId,
    pub sha256: String,
    pub media_type: String,
    #[serde(with = "byte_string")]
    pub data: Vec<u8>,
}

/// Пишет `data` как CBOR byte string (`serde_bytes`) и при чтении принимает только
/// byte string: ciborium для byte buffer дополнительно допускает массив чисел,
/// но схема v2 требует именно бинарную строку.
mod byte_string {
    use std::fmt;

    use serde::de::{self, Visitor};
    use serde::{Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serde_bytes::serialize(bytes, serializer)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<u8>, D::Error> {
        struct ByteStringVisitor;

        impl Visitor<'_> for ByteStringVisitor {
            type Value = Vec<u8>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("CBOR byte string")
            }

            fn visit_bytes<E: de::Error>(self, bytes: &[u8]) -> Result<Self::Value, E> {
                Ok(bytes.to_vec())
            }

            fn visit_byte_buf<E: de::Error>(self, bytes: Vec<u8>) -> Result<Self::Value, E> {
                Ok(bytes)
            }
        }

        deserializer.deserialize_any(ByteStringVisitor)
    }
}

impl ProjectFileV2 {
    /// Собирает DTO `.gridmap` v2 из доменных данных; `savedAt` — текущее время UTC.
    ///
    /// Выбранный data URL (AVIF только для `AssetStatus::Ready` с заданным
    /// `avif_data_url`, иначе оригинал) декодируется в сырые байты; канонические
    /// `id`/`sha256`/`imageId` считаются по этим байтам, поэтому AVIF-производная
    /// не наследует id исходника. Одинаковые байты дают одну запись `assets`,
    /// записи упорядочены по `id`, порядок локаций сохраняется.
    pub fn from_domain(
        project: &Project,
        assets: &AssetStore,
        viewport: Option<Viewport>,
    ) -> Result<Self, LoadError> {
        let mut records: BTreeMap<AssetId, AssetDto> = BTreeMap::new();
        let mut resolved_by_source: HashMap<&str, AssetId> = HashMap::new();
        let mut nodes = Vec::with_capacity(project.locations.len());
        for (index, location) in project.locations.iter().enumerate() {
            let asset = assets
                .get(&location.image)
                .ok_or_else(|| LoadError::MissingAsset {
                    location_id: location.id.to_string(),
                    asset_id: location.image.to_string(),
                })?;
            let source = saved_image_data_url(asset);
            let image_id = if let Some(id) = resolved_by_source.get(source) {
                id.clone()
            } else {
                let field = format!("locations[{index}].image");
                let payload =
                    decode_data_url(source).map_err(|error| LoadError::InvalidDataUrl {
                        field: field.clone(),
                        reason: error.to_string(),
                    })?;
                let media_type = sniff_image_media_type(&payload.bytes).ok_or_else(|| {
                    LoadError::ImageDecode {
                        field,
                        source: DecodeError::UnsupportedFormat(
                            "не удалось определить формат по содержимому".to_owned(),
                        ),
                    }
                })?;
                let sha256 = content_hash(&payload.bytes);
                let id = asset_id_from_hash(&sha256);
                records.entry(id.clone()).or_insert_with(|| AssetDto {
                    id: id.clone(),
                    sha256,
                    media_type: media_type.to_owned(),
                    data: payload.bytes,
                });
                resolved_by_source.insert(source, id.clone());
                id
            };
            let anchors: Vec<AnchorDto> = location
                .anchors
                .iter()
                .map(anchor_dto_from_anchor)
                .collect();
            nodes.push(NodeDtoV2 {
                id: location.id.clone(),
                title: location.title.clone(),
                description: location.description.clone(),
                image_id,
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
            version: FORMAT_VERSION_V2,
            saved_at: now_iso8601(),
            project: ProjectDtoV2 {
                title: project.title.clone(),
                groups: project.groups.clone(),
                nodes,
                roads,
                notes,
            },
            assets: records.into_values().collect(),
            viewport,
        })
    }

    /// Преобразует DTO в доменные данные: проверяет конверт, общие правила и
    /// таблицу ассетов, затем регистрирует байты в `AssetStore` без декодирования
    /// пикселей (data URL через `encode_data_url`, размеры — лёгкий probe).
    pub fn to_domain(&self) -> Result<LoadedProject, LoadError> {
        validate_project_file_v2(self)?;

        let mut assets = AssetStore::default();
        let mut registered_ids: HashMap<&str, AssetId> = HashMap::with_capacity(self.assets.len());
        for (index, asset) in self.assets.iter().enumerate() {
            let data_url = encode_data_url(&asset.media_type, &asset.data);
            let registered = register_loaded_image_from_bytes(&mut assets, &data_url, &asset.data)
                .map_err(|source| LoadError::ImageDecode {
                    field: format!("assets[{index}].data"),
                    source,
                })?;
            registered_ids.insert(asset.id.as_str(), registered);
        }

        let mut locations = Vec::with_capacity(self.project.nodes.len());
        for node in &self.project.nodes {
            let image = registered_ids
                .get(node.image_id.as_str())
                .cloned()
                .ok_or_else(|| LoadError::MissingAsset {
                    location_id: node.id.to_string(),
                    asset_id: node.image_id.to_string(),
                })?;
            let anchors = node.anchors.iter().map(anchor_from_dto).collect();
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

        let paths = self.project.roads.iter().map(path_from_road).collect();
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
        let notes = self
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
            format: FileFormat::V2Cbor,
        })
    }

    /// Кодирует конверт в байты файла: сигнатура `GRIDMAP\0` + один CBOR-элемент.
    pub fn encode(&self) -> Result<Vec<u8>, LoadError> {
        let mut bytes = Vec::with_capacity(FORMAT_MAGIC.len());
        bytes.extend_from_slice(FORMAT_MAGIC);
        ciborium::ser::into_writer(self, &mut bytes)?;
        Ok(bytes)
    }

    /// Декодирует файл `.gridmap` v2: проверяет сигнатуру, ровно один CBOR-элемент
    /// и отсутствие лишних байтов после него.
    pub fn decode(bytes: &[u8]) -> Result<Self, LoadError> {
        let payload = bytes
            .strip_prefix(FORMAT_MAGIC.as_slice())
            .ok_or(LoadError::InvalidMagic)?;
        let mut reader = payload;
        let file: Self = ciborium::de::from_reader(&mut reader)?;
        if !reader.is_empty() {
            return Err(LoadError::TrailingCborData {
                found: reader.len(),
            });
        }
        Ok(file)
    }
}
