//! Ассеты изображений: декодирование, AVIF-конвейер и хранилище.

use std::collections::HashMap;
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::model::AssetId;
use crate::model::limits::MAX_IMAGE_BYTES;

pub mod avif;
pub mod decode;
pub mod pipeline;

pub use crate::model::TabId;
pub use avif::{AVIF_QUALITY, AVIF_QUALITY_MAX, AVIF_QUALITY_MIN, AVIF_SPEED, AvifError};
pub use avif::{decode_avif, encode_avif, encode_avif_rgba};
pub use decode::{DecodeError, decode_image, probe_image_dimensions, sniff_image_media_type};
pub use pipeline::{ApplyOutcome, JobToken, PipelineEvent};
pub use pipeline::{THUMBNAIL_MAX_SIDE, WORKER_THREAD_LIMIT, WorkerPool};

/// Хранилище ассетов вкладки: `AssetId` → `ImageAsset`.
pub type AssetStore = HashMap<AssetId, ImageAsset>;

/// Декодированное растровое изображение в формате RGBA8 (по 4 байта на пиксель).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl DecodedImage {
    /// Создаёт изображение из буфера RGBA8.
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Self {
        Self {
            width,
            height,
            rgba,
        }
    }
}

/// Состояние ассета в конвейере AVIF.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AssetStatus {
    /// Ассет добавлен, кодирование AVIF ещё не запускалось.
    #[default]
    Pending,
    /// Идёт фоновое кодирование AVIF.
    Encoding,
    /// AVIF готов (или исходник уже был AVIF) и пригоден для сохранения.
    ///
    /// Инвариант: `avif_data_url.is_some()` ⇔ `status == AssetStatus::Ready`.
    Ready,
    /// Кодирование AVIF не удалось; `avif_data_url == None`, используется исходный data URL.
    Failed,
}

/// Ассет изображения: исходник, необязательный AVIF, размеры и превью.
///
/// Инвариант: `avif_data_url.is_some()` ⇔ `status == AssetStatus::Ready`;
/// у `Pending`/`Encoding`/`Failed` поле `avif_data_url` равно `None`. Запись
/// проекта дополнительно проверяет статус: AVIF выбирается только при `Ready`
/// и `Some`, иначе сохраняется `original_data_url`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageAsset {
    pub id: AssetId,
    pub content_hash: String,
    pub original_data_url: String,
    pub avif_data_url: Option<String>,
    pub width: u32,
    pub height: u32,
    pub thumbnail: Option<Arc<DecodedImage>>,
    pub status: AssetStatus,
}

/// Разобранный data URL изображения.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataUrl {
    pub media_type: String,
    pub bytes: Vec<u8>,
}

/// Ошибки разбора data URL.
#[derive(Debug, Error)]
pub enum DataUrlError {
    #[error("data URL должен начинаться с «data:»")]
    MissingPrefix,
    #[error("в data URL отсутствует разделитель «,»")]
    MissingComma,
    #[error("неподдерживаемый медиатип data URL: «{0}»")]
    UnsupportedMediaType(String),
    #[error("изображение в data URL должно быть закодировано в base64")]
    Base64Required,
    #[error("некорректный base64 в data URL: {0}")]
    InvalidBase64(#[from] base64::DecodeError),
    #[error("некорректное percent-кодирование в data URL")]
    InvalidPercentEncoding,
    #[error("данные изображения в data URL пусты")]
    EmptyPayload,
    #[error("размер изображения {size} байт превышает лимит {max} байт")]
    TooLarge { size: usize, max: usize },
}

/// Ошибки добавления изображения в хранилище.
#[derive(Debug, Error)]
pub enum AssetError {
    #[error(transparent)]
    DataUrl(#[from] DataUrlError),
    #[error(transparent)]
    Decode(#[from] DecodeError),
}

/// Медиатипы изображений, допустимые в `.gridmap` v1.
pub const SUPPORTED_MEDIA_TYPES: [&str; 7] = [
    "image/avif",
    "image/svg+xml",
    "image/png",
    "image/jpeg",
    "image/webp",
    "image/gif",
    "image/bmp",
];

/// Кодирует байты в data URL с base64.
pub fn encode_data_url(media_type: &str, bytes: &[u8]) -> String {
    format!("data:{media_type};base64,{}", STANDARD.encode(bytes))
}

/// Разбирает data URL изображения: base64 для всех форматов, percent-encoding для SVG.
pub fn decode_data_url(src: &str) -> Result<DataUrl, DataUrlError> {
    let rest = src
        .strip_prefix("data:")
        .ok_or(DataUrlError::MissingPrefix)?;
    let (meta, payload) = rest.split_once(',').ok_or(DataUrlError::MissingComma)?;

    let mut parts = meta.split(';');
    let media_type = parts.next().unwrap_or_default().trim().to_ascii_lowercase();
    if !is_supported_media_type(&media_type) {
        return Err(DataUrlError::UnsupportedMediaType(media_type));
    }
    let is_base64 = parts.any(|part| part.trim().eq_ignore_ascii_case("base64"));

    let bytes = if is_base64 {
        STANDARD.decode(payload)?
    } else if media_type == "image/svg+xml" {
        percent_decode(payload)?
    } else {
        return Err(DataUrlError::Base64Required);
    };

    if bytes.is_empty() {
        return Err(DataUrlError::EmptyPayload);
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(DataUrlError::TooLarge {
            size: bytes.len(),
            max: MAX_IMAGE_BYTES,
        });
    }
    Ok(DataUrl { media_type, bytes })
}

fn is_supported_media_type(media_type: &str) -> bool {
    SUPPORTED_MEDIA_TYPES.contains(&media_type)
}

fn percent_decode(input: &str) -> Result<Vec<u8>, DataUrlError> {
    let input = input.as_bytes();
    let mut out = Vec::with_capacity(input.len());
    let mut index = 0;
    while index < input.len() {
        if input[index] == b'%' {
            if index + 2 >= input.len() {
                return Err(DataUrlError::InvalidPercentEncoding);
            }
            let high = hex_value(input[index + 1]).ok_or(DataUrlError::InvalidPercentEncoding)?;
            let low = hex_value(input[index + 2]).ok_or(DataUrlError::InvalidPercentEncoding)?;
            out.push((high << 4) | low);
            index += 3;
        } else {
            out.push(input[index]);
            index += 1;
        }
    }
    Ok(out)
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// SHA-256 содержимого в шестнадцатеричном виде (нижний регистр).
pub fn content_hash(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = Sha256::digest(bytes);
    let hash_bytes: &[u8] = digest.as_ref();
    let mut hex = String::with_capacity(hash_bytes.len() * 2);
    for &byte in hash_bytes {
        hex.push(HEX[usize::from(byte >> 4)] as char);
        hex.push(HEX[usize::from(byte & 0x0f)] as char);
    }
    hex
}

/// Идентификатор ассета по уже вычисленному SHA-256 содержимого: `asset-<hash>`.
pub fn asset_id_from_hash(content_hash: &str) -> AssetId {
    AssetId::new(format!("asset-{content_hash}"))
}

/// Идентификатор ассета по байтам содержимого без декодирования изображения.
pub fn asset_id_for_bytes(bytes: &[u8]) -> AssetId {
    asset_id_from_hash(&content_hash(bytes))
}

/// Находит ассет с указанным хешем содержимого.
pub fn find_asset_by_hash(store: &AssetStore, content_hash: &str) -> Option<AssetId> {
    store
        .values()
        .find(|asset| asset.content_hash == content_hash)
        .map(|asset| asset.id.clone())
}

/// Добавляет изображение из уже раскодированных байтов; одинаковые байты
/// переиспользуют существующий `AssetId` (дедупликация по SHA-256).
pub fn insert_image_from_bytes(
    store: &mut AssetStore,
    original_data_url: &str,
    bytes: &[u8],
) -> Result<AssetId, DecodeError> {
    let hash = content_hash(bytes);
    if let Some(existing) = find_asset_by_hash(store, &hash) {
        return Ok(existing);
    }

    let decoded = decode_image(bytes)?;
    let is_avif = decode::is_avif_bytes(bytes);
    let id = asset_id_from_hash(&hash);
    let asset = ImageAsset {
        id: id.clone(),
        content_hash: hash,
        original_data_url: original_data_url.to_owned(),
        avif_data_url: is_avif.then(|| original_data_url.to_owned()),
        width: decoded.width,
        height: decoded.height,
        thumbnail: None,
        status: if is_avif {
            AssetStatus::Ready
        } else {
            AssetStatus::Pending
        },
    };
    store.insert(id.clone(), asset);
    Ok(id)
}

/// Регистрирует изображение в хранилище как `Pending` без декодирования.
///
/// Используется асинхронным импортом: UI-поток не декодирует пиксели, а лишь
/// проверяет размер, определяет медиатип по сигнатуре ([`sniff_image_media_type`])
/// и дедуплицирует содержимое по SHA-256. Новый ассет получает `width = 0`,
/// `height = 0`, `thumbnail = None`, `avif_data_url = None` и статус
/// [`AssetStatus::Pending`]; размеры и превью заполняются после фонового
/// декодирования (`PipelineEvent::Decoded`). Если байты уже есть в хранилище,
/// возвращается существующий `AssetId` без изменения ассета.
pub fn register_pending_image_from_bytes(
    store: &mut AssetStore,
    original_data_url: &str,
    bytes: &[u8],
) -> Result<AssetId, DecodeError> {
    if bytes.is_empty() {
        return Err(DecodeError::Empty);
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(DecodeError::TooLarge {
            size: bytes.len(),
            max: MAX_IMAGE_BYTES,
        });
    }
    let hash = content_hash(bytes);
    if let Some(existing) = find_asset_by_hash(store, &hash) {
        return Ok(existing);
    }
    if sniff_image_media_type(bytes).is_none() {
        return Err(DecodeError::UnsupportedFormat(
            "не удалось определить формат по содержимому".to_owned(),
        ));
    }
    let id = asset_id_from_hash(&hash);
    let asset = ImageAsset {
        id: id.clone(),
        content_hash: hash,
        original_data_url: original_data_url.to_owned(),
        avif_data_url: None,
        width: 0,
        height: 0,
        thumbnail: None,
        status: AssetStatus::Pending,
    };
    store.insert(id.clone(), asset);
    Ok(id)
}

/// Регистрирует изображение из уже раскодированных байтов для загрузки проекта
/// без декодирования пикселей.
///
/// Проверяет размер, сигнатуру ([`sniff_image_media_type`]) и дедуплицирует по
/// SHA-256; размеры определяет лёгким probe ([`probe_image_dimensions`]), при
/// повреждённом заголовке оставляет `width = 0`, `height = 0`. AVIF-исходник
/// сразу получает `AssetStatus::Ready` и `avif_data_url = original_data_url`,
/// остальные форматы — `Pending`, `avif_data_url = None`, `thumbnail = None`.
/// Пиксели не декодируются: ошибка проявится лениво при `decode_image`/`Decode`.
pub fn register_loaded_image_from_bytes(
    store: &mut AssetStore,
    original_data_url: &str,
    bytes: &[u8],
) -> Result<AssetId, DecodeError> {
    if bytes.is_empty() {
        return Err(DecodeError::Empty);
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(DecodeError::TooLarge {
            size: bytes.len(),
            max: MAX_IMAGE_BYTES,
        });
    }
    let hash = content_hash(bytes);
    if let Some(existing) = find_asset_by_hash(store, &hash) {
        return Ok(existing);
    }
    let Some(media_type) = sniff_image_media_type(bytes) else {
        return Err(DecodeError::UnsupportedFormat(
            "не удалось определить формат по содержимому".to_owned(),
        ));
    };
    let (width, height) = probe_image_dimensions(bytes).unwrap_or((0, 0));
    let is_avif = media_type == "image/avif";
    let id = asset_id_from_hash(&hash);
    let asset = ImageAsset {
        id: id.clone(),
        content_hash: hash,
        original_data_url: original_data_url.to_owned(),
        avif_data_url: is_avif.then(|| original_data_url.to_owned()),
        width,
        height,
        thumbnail: None,
        status: if is_avif {
            AssetStatus::Ready
        } else {
            AssetStatus::Pending
        },
    };
    store.insert(id.clone(), asset);
    Ok(id)
}

/// Разбирает data URL и регистрирует изображение для загрузки проекта без
/// декодирования пикселей (см. [`register_loaded_image_from_bytes`]).
pub fn register_loaded_image_from_data_url(
    store: &mut AssetStore,
    data_url: &str,
) -> Result<AssetId, AssetError> {
    let payload = decode_data_url(data_url)?;
    let id = register_loaded_image_from_bytes(store, data_url, &payload.bytes)?;
    Ok(id)
}

/// Разбирает data URL изображения и добавляет его в хранилище с дедупликацией.
pub fn insert_image_from_data_url(
    store: &mut AssetStore,
    data_url: &str,
) -> Result<AssetId, AssetError> {
    let payload = decode_data_url(data_url)?;
    let id = insert_image_from_bytes(store, data_url, &payload.bytes)?;
    Ok(id)
}

#[cfg(test)]
mod tests;
