//! Чтение, запись и валидация файлов `.gridmap` v1 (JSON) и v2 (CBOR).

pub mod error;
pub mod project_file;
pub mod project_file_v2;
pub mod validation;

use std::fs;
use std::io;
use std::path::Path;

use crate::assets::AssetStore;
use crate::model::{Project, Viewport};

pub use error::LoadError;
pub use project_file::{
    AnchorDto, FORMAT_ID, FORMAT_VERSION_V1, LoadedProject, NodeDto, NoteDto, ProjectDto,
    ProjectFile, RoadDto, write_file_atomic,
};
pub use project_file_v2::{
    AssetDto, FORMAT_MAGIC, FORMAT_VERSION_V2, NodeDtoV2, ProjectDtoV2, ProjectFileV2,
};
pub use validation::{validate_project_file, validate_project_file_v2};

/// Формат файла `.gridmap`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileFormat {
    /// JSON версии 1 (совместимый формат прежних сохранений).
    V1Json,
    /// Бинарный CBOR версии 2 с сигнатурой `GRIDMAP\0`.
    V2Cbor,
}

/// Результат канонического кодирования проекта в байты `.gridmap`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodedProjectFile {
    /// Полные байты файла: v1 — pretty JSON с завершающим `\n`, v2 — сигнатура
    /// `GRIDMAP\0` и один CBOR-элемент.
    pub bytes: Vec<u8>,
    /// Время записи `savedAt` (RFC3339 UTC), попавшее в байты.
    pub saved_at: String,
}

/// Читает и валидирует `.gridmap`: по сигнатуре `GRIDMAP\0` выбирает CBOR v2,
/// иначе читает JSON v1. Ассеты регистрируются в `AssetStore` без декодирования
/// пикселей.
pub fn read_project_file(path: impl AsRef<Path>) -> Result<LoadedProject, LoadError> {
    let path = path.as_ref();
    let bytes = fs::read(path).map_err(|source| LoadError::IoRead {
        path: path.to_path_buf(),
        source,
    })?;
    if bytes.starts_with(FORMAT_MAGIC) {
        ProjectFileV2::decode(&bytes)?.to_domain()
    } else {
        let text = std::str::from_utf8(&bytes).map_err(|error| LoadError::IoRead {
            path: path.to_path_buf(),
            source: io::Error::new(io::ErrorKind::InvalidData, error),
        })?;
        let file: ProjectFile = serde_json::from_str(text)?;
        file.to_domain()
    }
}

/// Собирает DTO выбранного формата, валидирует его до записи и кодирует проект
/// в байты `.gridmap`; `savedAt` обновляется.
///
/// Единый владелец канонической сериализации для записи файлов и снимков recovery:
/// v1 — pretty JSON с завершающим `\n`, v2 — сигнатура `GRIDMAP\0` и один
/// CBOR-элемент.
pub fn encode_project_file(
    project: &Project,
    assets: &AssetStore,
    viewport: Option<Viewport>,
    format: FileFormat,
) -> Result<EncodedProjectFile, LoadError> {
    match format {
        FileFormat::V1Json => {
            let file = ProjectFile::from_domain(project, assets, viewport)?;
            validate_project_file(&file)?;
            let saved_at = file.saved_at.clone();
            let mut json = serde_json::to_string_pretty(&file)?;
            json.push('\n');
            Ok(EncodedProjectFile {
                bytes: json.into_bytes(),
                saved_at,
            })
        }
        FileFormat::V2Cbor => {
            let file = ProjectFileV2::from_domain(project, assets, viewport)?;
            validate_project_file_v2(&file)?;
            let saved_at = file.saved_at.clone();
            Ok(EncodedProjectFile {
                bytes: file.encode()?,
                saved_at,
            })
        }
    }
}

/// Записывает проект в `.gridmap` выбранного формата атомарно: временный файл
/// рядом с целевым → `sync_all` → rename.
///
/// Байты готовит [`encode_project_file`]: `savedAt` обновляется, DTO собирается
/// и проверяется до записи, поэтому при ошибке существующий файл не изменяется.
pub fn write_project_file(
    path: impl AsRef<Path>,
    project: &Project,
    assets: &AssetStore,
    viewport: Option<Viewport>,
    format: FileFormat,
) -> Result<(), LoadError> {
    let path = path.as_ref();
    let encoded = encode_project_file(project, assets, viewport, format)?;
    if path.file_name().is_none() {
        return Err(LoadError::InvalidPath(path.to_path_buf()));
    }
    write_file_atomic(path, &encoded.bytes).map_err(|source| LoadError::IoWrite {
        path: path.to_path_buf(),
        source,
    })
}

#[cfg(test)]
mod tests;
