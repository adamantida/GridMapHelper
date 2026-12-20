//! Типизированные ошибки чтения, записи и валидации `.gridmap`.

use std::io;
use std::path::PathBuf;

use thiserror::Error;

use crate::assets::DecodeError;

/// Ошибка чтения, записи или валидации файла проекта.
#[derive(Debug, Error)]
pub enum LoadError {
    #[error("Не удалось прочитать файл «{path}»: {source}")]
    IoRead {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("Не удалось записать файл «{path}»: {source}")]
    IoWrite {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("Некорректный путь файла проекта: «{0}»")]
    InvalidPath(PathBuf),
    #[error("Файл проекта содержит некорректный JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Неподдерживаемый формат файла: «{found}», ожидается «{expected}»")]
    UnsupportedFormat {
        found: String,
        expected: &'static str,
    },
    #[error("Неподдерживаемая версия формата: {found}, поддерживается версия {supported}")]
    UnsupportedVersion { found: u32, supported: u32 },
    #[error("Некорректная метка savedAt: «{0}»")]
    InvalidSavedAt(String),
    #[error("Некорректный идентификатор в «{entity}»: {reason}")]
    InvalidId {
        entity: &'static str,
        reason: String,
    },
    #[error("Повторяющийся идентификатор «{id}» в «{entity}»")]
    DuplicateId { entity: &'static str, id: String },
    #[error("Слишком много элементов в «{field}»: {found}, максимум {max}")]
    TooManyItems {
        field: &'static str,
        found: usize,
        max: usize,
    },
    #[error("Слишком длинное значение поля «{field}»: {found} символов, максимум {max}")]
    TextTooLong {
        field: &'static str,
        found: usize,
        max: usize,
    },
    #[error("Некорректное число в поле «{field}»: {value}")]
    InvalidNumber { field: String, value: f32 },
    #[error("Значение поля «{field}» вне диапазона: {value}, допустимо от {min} до {max}")]
    OutOfRange {
        field: String,
        value: f32,
        min: f32,
        max: f32,
    },
    #[error("Поле «{field}» должно быть положительным: получено {value}")]
    NotPositive { field: String, value: f32 },
    #[error("Ссылка «{field}» указывает на неизвестный идентификатор «{id}»")]
    UnknownReference { field: &'static str, id: String },
    #[error("Путь «{id}» дублирует уже существующий путь между «{from}» и «{to}»")]
    DuplicatePath {
        id: String,
        from: String,
        to: String,
    },
    #[error("Некорректный data URL в «{field}»: {reason}")]
    InvalidDataUrl { field: String, reason: String },
    #[error("Не удалось декодировать изображение в «{field}»: {source}")]
    ImageDecode {
        field: String,
        #[source]
        source: DecodeError,
    },
    #[error("Не найден ассет «{asset_id}» для локации «{location_id}»")]
    MissingAsset {
        location_id: String,
        asset_id: String,
    },
}
