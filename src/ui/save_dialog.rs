//! Модальное окно «Сохранить атлас» (план §5.9).
//!
//! Окно всегда открывается по кнопке «Сохранить», `Ctrl+S` и «Файл → Сохранить…».
//! Здесь живёт чистая модель сохранения (slug имени файла, валидация имени и папки,
//! выбор режима «Новый файл» / «Сохранить в текущий», план сохранения и запись через
//! `persistence::write_project_file`) и сама отрисовка модалки. Файловую операцию
//! выполняет [`save_tab_to`] по возвращённому [`SaveDialogAction::Save`]; отмена не
//! меняет ни путь, ни снимок сохранения, ни проект.

use std::fmt;
use std::path::{Path, PathBuf};

use egui::{
    Align, Align2, Color32, Context, CornerRadius, FontId, Frame, Label, Layout, Margin, Rect,
    RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, pos2, vec2,
};

use crate::app::{AtlasTab, TabId, TabSet};
use crate::assets::AssetStatus;
use crate::model::limits::MAX_TITLE_CHARS;
use crate::persistence::{FileFormat, write_project_file};
use crate::theme::{BUTTON_HEIGHT, CONTROL_RADIUS, FontRole, PANEL_RADIUS, palette};

use super::modals::{FlatButtonKind, activated, flat_button, resizable_modal_shell};
use super::top_bar::{UiIcon, paint_ui_icon};
use super::widgets::{keyboard_activated, paint_focus_ring};

/// Расширение файла проекта без точки.
pub const GRIDMAP_EXTENSION: &str = "gridmap";
/// Расширение файла проекта с точкой.
pub const GRIDMAP_SUFFIX: &str = ".gridmap";
/// Максимальная длина slug имени файла (как в `slugify` макета).
pub const SLUG_MAX_CHARS: usize = 48;
/// Имя файла по умолчанию, если из названия не получилось slug.
pub const DEFAULT_FILE_SLUG: &str = "gridmap-atlas";
/// Максимальная длина имени файла без расширения.
pub const MAX_SAVE_NAME_CHARS: usize = 100;
/// Сколько последних папок хранит текущая сессия.
pub const MAX_RECENT_FOLDERS: usize = 6;
/// Ширина поверхности диалога сохранения по умолчанию (px).
pub(crate) const SAVE_DIALOG_DEFAULT_WIDTH: f32 = 520.0;
/// Высота поверхности диалога сохранения по умолчанию (px).
pub(crate) const SAVE_DIALOG_DEFAULT_HEIGHT: f32 = 520.0;
/// Минимальная ширина поверхности диалога сохранения (px).
pub(crate) const SAVE_DIALOG_MIN_WIDTH: f32 = 420.0;
/// Минимальная высота поверхности диалога сохранения (px).
pub(crate) const SAVE_DIALOG_MIN_HEIGHT: f32 = 320.0;

// ----------------------------------------------------------------------
// Чистые функции: slug, имя файла, папка, режим
// ----------------------------------------------------------------------

/// Строит slug имени файла из названия проекта.
///
/// Повторяет `slugify` макета: нижний регистр, транслитерация кириллицы, всё кроме
/// `a-z0-9` заменяется на `-`, повторные и крайние дефисы убираются, длина
/// ограничена [`SLUG_MAX_CHARS`]. Для пустого результата возвращается
/// [`DEFAULT_FILE_SLUG`].
#[must_use]
pub fn file_slug(title: &str) -> String {
    let mut slug = String::new();
    for ch in title.trim().chars().flat_map(char::to_lowercase) {
        let translit: Option<&str> = match ch {
            'а' => Some("a"),
            'б' => Some("b"),
            'в' => Some("v"),
            'г' | 'ґ' => Some("g"),
            'д' => Some("d"),
            'е' | 'ё' | 'э' => Some("e"),
            'ж' => Some("zh"),
            'з' => Some("z"),
            'и' | 'і' => Some("i"),
            'й' => Some("y"),
            'к' => Some("k"),
            'л' => Some("l"),
            'м' => Some("m"),
            'н' => Some("n"),
            'о' => Some("o"),
            'п' => Some("p"),
            'р' => Some("r"),
            'с' => Some("s"),
            'т' => Some("t"),
            'у' | 'ў' => Some("u"),
            'ф' => Some("f"),
            'х' => Some("h"),
            'ц' => Some("c"),
            'ч' => Some("ch"),
            'ш' => Some("sh"),
            'щ' => Some("sch"),
            'ъ' | 'ь' => Some(""),
            'ы' => Some("y"),
            'ю' => Some("yu"),
            'я' => Some("ya"),
            'є' => Some("ye"),
            'ї' => Some("yi"),
            'a'..='z' | '0'..='9' => None,
            _ => {
                push_slug_separator(&mut slug);
                continue;
            }
        };
        match translit {
            Some(text) => slug.push_str(text),
            None => slug.push(ch),
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.chars().count() > SLUG_MAX_CHARS {
        slug = slug.chars().take(SLUG_MAX_CHARS).collect();
        while slug.ends_with('-') {
            slug.pop();
        }
    }
    if slug.is_empty() {
        DEFAULT_FILE_SLUG.to_owned()
    } else {
        slug
    }
}

fn push_slug_separator(slug: &mut String) {
    if !slug.is_empty() && !slug.ends_with('-') {
        slug.push('-');
    }
}

/// Ошибка валидации имени файла атласа.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SaveNameError {
    /// Имя пустое (или состоит только из пробелов и расширения).
    Empty,
    /// Имя содержит разделитель пути `/` или `\`.
    PathSeparator,
    /// Имя содержит недопустимый в Windows символ (`< > : " | ? *` или управляющий).
    InvalidCharacter,
    /// Зарезервированное в Windows имя устройства (`CON`, `PRN`, `AUX`, `NUL`, `COM1`…).
    ReservedName,
    /// Имя оканчивается точкой (Windows не умеет создавать такие файлы).
    TrailingDot,
    /// Имя длиннее [`MAX_SAVE_NAME_CHARS`] символов.
    TooLong,
}

impl SaveNameError {
    /// Текст ошибки для пользователя.
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::Empty => "Введите имя файла.",
            Self::PathSeparator => "Имя файла не должно содержать разделители пути «/» или «\\».",
            Self::InvalidCharacter => {
                "Имя файла содержит недопустимые символы: < > : \" | ? * или управляющие."
            }
            Self::ReservedName => {
                "Это зарезервированное системой имя (CON, PRN, AUX, NUL, COM1–COM9, LPT1–LPT9)."
            }
            Self::TrailingDot => "Имя файла не может оканчиваться точкой.",
            Self::TooLong => "Имя файла слишком длинное: не более 100 символов без расширения.",
        }
    }
}

impl fmt::Display for SaveNameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for SaveNameError {}

/// Проверяет имя файла и возвращает полное имя с расширением `.gridmap`.
///
/// Расширение добавляется автоматически; `foo.gridmap` и `foo.GRIDMAP` не
/// дублируют его. Запрещены пустые имена, разделители пути, символы
/// `< > : " | ? *`, управляющие символы, завершающая точка и зарезервированные
/// имена устройств Windows. Пробелы по краям обрезаются.
pub fn validate_save_name(input: &str) -> Result<String, SaveNameError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(SaveNameError::Empty);
    }
    if trimmed.contains('/') || trimmed.contains('\\') {
        return Err(SaveNameError::PathSeparator);
    }
    let base = strip_gridmap_suffix(trimmed);
    if base.is_empty() || base.trim().is_empty() {
        return Err(SaveNameError::Empty);
    }
    if base
        .chars()
        .any(|ch| ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
    {
        return Err(SaveNameError::InvalidCharacter);
    }
    if base.ends_with('.') {
        return Err(SaveNameError::TrailingDot);
    }
    if is_reserved_device_name(base) {
        return Err(SaveNameError::ReservedName);
    }
    if base.chars().count() > MAX_SAVE_NAME_CHARS {
        return Err(SaveNameError::TooLong);
    }
    Ok(format!("{base}{GRIDMAP_SUFFIX}"))
}

fn strip_gridmap_suffix(name: &str) -> &str {
    let bytes = name.as_bytes();
    let suffix = GRIDMAP_SUFFIX.as_bytes();
    if bytes.len() >= suffix.len()
        && bytes[bytes.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
    {
        &name[..bytes.len() - suffix.len()]
    } else {
        name
    }
}

fn is_reserved_device_name(base: &str) -> bool {
    let upper = base.trim_end_matches(' ').to_ascii_uppercase();
    let stem = upper.split('.').next().unwrap_or(upper.as_str());
    if matches!(stem, "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    let bytes = stem.as_bytes();
    bytes.len() == 4
        && (stem.starts_with("COM") || stem.starts_with("LPT"))
        && bytes[3].is_ascii_digit()
        && bytes[3] != b'0'
}

/// Ошибка выбора папки для нового файла.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SavePathError {
    /// Папка ещё не выбрана.
    FolderNotChosen,
    /// Папка не существует или недоступна.
    FolderUnavailable(PathBuf),
    /// Путь существует, но это не папка.
    NotADirectory(PathBuf),
}

impl SavePathError {
    /// Текст ошибки для пользователя.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::FolderNotChosen => "Выберите папку для сохранения.".to_owned(),
            Self::FolderUnavailable(path) => {
                format!("Папка «{}» недоступна или не существует.", path.display())
            }
            Self::NotADirectory(path) => {
                format!("Путь «{}» не является папкой.", path.display())
            }
        }
    }
}

impl fmt::Display for SavePathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for SavePathError {}

/// Проверяет, что папка существует и является каталогом.
pub fn validate_save_folder(folder: &Path) -> Result<(), SavePathError> {
    match std::fs::metadata(folder) {
        Ok(metadata) if metadata.is_dir() => Ok(()),
        Ok(_) => Err(SavePathError::NotADirectory(folder.to_path_buf())),
        Err(_) => Err(SavePathError::FolderUnavailable(folder.to_path_buf())),
    }
}

/// Действие окна сохранения.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SaveMode {
    /// Создать новый `.gridmap` из текущего атласа (Save As). Доступно всегда.
    #[default]
    NewFile,
    /// Перезаписать файл, из которого открыт или в который сохранён атлас.
    /// Доступно только при наличии `current_path`.
    Current,
}

impl SaveMode {
    /// Подпись режима в окне.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::NewFile => "Новый файл",
            Self::Current => "Сохранить в текущий",
        }
    }
}

/// Режим по умолчанию: сохранённый файл — в текущий, новый атлас — в новый файл.
#[must_use]
pub fn default_save_mode(tab: &AtlasTab) -> SaveMode {
    if tab.current_path.is_some() {
        SaveMode::Current
    } else {
        SaveMode::NewFile
    }
}

/// Назначение окна сохранения: обычное сохранение или явная конвертация v1 → CBOR.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SavePurpose {
    /// Обычное сохранение: «Новый файл» или «Сохранить в текущий» в формате вкладки.
    #[default]
    Save,
    /// Явная конвертация активной v1-вкладки в новый файл CBOR v2.
    ConvertV1ToCbor,
}

/// Доступен ли режим для вкладки.
#[must_use]
pub fn mode_available(tab: &AtlasTab, mode: SaveMode) -> bool {
    match mode {
        SaveMode::NewFile => true,
        SaveMode::Current => tab.current_path.is_some(),
    }
}

/// Ошибка сохранения: валидация или запись файла.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveDialogError {
    /// Некорректное имя файла.
    Name(SaveNameError),
    /// Некорректная или невыбранная папка.
    Path(SavePathError),
    /// Режим «Сохранить в текущий» выбран, но у вкладки нет текущего файла.
    NoCurrentFile,
    /// В хранилище вкладки ещё идёт фоновое AVIF-кодирование.
    EncodingInProgress,
    /// Вкладка ещё импортирует изображения: идёт фоновое декодирование.
    ImportInProgress,
    /// Целевой файл уже открыт в другой вкладке (её `current_path` совпадает с целью).
    PathAlreadyOpen(PathBuf),
    /// При конвертации v1 → CBOR целевой файл совпадает с исходным v1-файлом.
    TargetIsSource(PathBuf),
}

impl SaveDialogError {
    /// Текст ошибки для пользователя.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::Name(error) => error.message().to_owned(),
            Self::Path(error) => error.message(),
            Self::NoCurrentFile => {
                "У этого атласа ещё нет текущего файла — выберите «Новый файл».".to_owned()
            }
            Self::EncodingInProgress => {
                "Идёт кодирование изображений в AVIF. Дождитесь завершения — сохранение пока недоступно."
                    .to_owned()
            }
            Self::ImportInProgress => {
                "Идёт импорт изображений: декодирование ещё не завершено. Дождитесь окончания — сохранение пока недоступно."
                    .to_owned()
            }
            Self::PathAlreadyOpen(path) => format!(
                "Этот файл уже открыт в другой вкладке: «{}». Закройте ту вкладку или выберите другое имя или папку.",
                path.display()
            ),
            Self::TargetIsSource(path) => format!(
                "Целевой файл совпадает с исходным файлом v1: «{}». Исходный файл должен остаться без изменений — выберите другое имя или папку.",
                path.display()
            ),
        }
    }
}

impl fmt::Display for SaveDialogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for SaveDialogError {}

impl From<SaveNameError> for SaveDialogError {
    fn from(error: SaveNameError) -> Self {
        Self::Name(error)
    }
}

impl From<SavePathError> for SaveDialogError {
    fn from(error: SavePathError) -> Self {
        Self::Path(error)
    }
}

/// Проверенный план сохранения: куда и в каком режиме писать.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveTarget {
    /// Полный путь итогового файла.
    pub path: PathBuf,
    /// Режим, в котором получен путь.
    pub mode: SaveMode,
    /// Имя файла (для режима `Current` — имя существующего файла).
    pub name: String,
    /// Формат, в котором будет записан файл.
    pub format: FileFormat,
}

/// Нужно ли подтверждение перезаписи: новый файл с таким путём уже существует.
#[must_use]
pub fn needs_overwrite(target: &SaveTarget) -> bool {
    target.mode == SaveMode::NewFile && target.path.exists()
}

/// Есть ли во вкладке ассеты в процессе фонового AVIF-кодирования.
#[must_use]
pub fn encoding_in_progress(tab: &AtlasTab) -> bool {
    tab.assets
        .values()
        .any(|asset| asset.status == AssetStatus::Encoding)
}

/// Базовое имя файла (без `.gridmap`) по умолчанию для конвертации v1 → CBOR:
/// `<stem>-v2`, а если такой файл уже есть в `folder` — `<stem>-v2-2`,
/// `<stem>-v2-3`, …; `stem` — имя исходного файла без расширения.
#[must_use]
pub fn convert_default_file_name(folder: &Path, source_path: &Path) -> String {
    let stem = source_path
        .file_stem()
        .map(|stem| stem.to_string_lossy().trim().to_owned())
        .filter(|stem| !stem.is_empty())
        .unwrap_or_else(|| DEFAULT_FILE_SLUG.to_owned());
    let mut attempt = 0u32;
    loop {
        let suffix = if attempt == 0 {
            "-v2".to_owned()
        } else {
            format!("-v2-{}", attempt + 1)
        };
        let available = MAX_SAVE_NAME_CHARS.saturating_sub(suffix.chars().count());
        let mut short_stem: String = stem.chars().take(available).collect();
        while short_stem.ends_with([' ', '.']) {
            short_stem.pop();
        }
        let base = if short_stem.is_empty() {
            DEFAULT_FILE_SLUG
        } else {
            short_stem.as_str()
        };
        let candidate = format!("{base}{suffix}");
        if !folder.join(format!("{candidate}{GRIDMAP_SUFFIX}")).exists() {
            return candidate;
        }
        attempt = attempt.saturating_add(1);
    }
}

/// Проверяет, что цель конвертации v1 → CBOR не совпадает с исходным
/// `current_path` вкладки.
///
/// Сравнение идёт через `app::files::paths_refer_to_same_file`: с канонизацией
/// существующего файла или папки и регистронезависимым сравнением на Windows.
pub fn check_convert_target(target: &SaveTarget, tab: &AtlasTab) -> Result<(), SaveDialogError> {
    let Some(source) = tab.current_path.as_deref() else {
        return Ok(());
    };
    if crate::app::files::paths_refer_to_same_file(&target.path, source) {
        return Err(SaveDialogError::TargetIsSource(source.to_path_buf()));
    }
    Ok(())
}

fn resolve_new_file_target(
    state: &SaveDialogState,
    format: FileFormat,
) -> Result<SaveTarget, SaveDialogError> {
    let folder = state
        .folder
        .as_deref()
        .ok_or(SavePathError::FolderNotChosen)?;
    validate_save_folder(folder)?;
    let name = validate_save_name(&state.file_name)?;
    let path = folder.join(&name);
    Ok(SaveTarget {
        path,
        mode: SaveMode::NewFile,
        name,
        format,
    })
}

fn resolve_target(state: &SaveDialogState, tab: &AtlasTab) -> Result<SaveTarget, SaveDialogError> {
    if state.purpose == SavePurpose::ConvertV1ToCbor {
        // Конвертация всегда создаёт новый файл CBOR v2, независимо от state.mode.
        let target = resolve_new_file_target(state, FileFormat::V2Cbor)?;
        check_convert_target(&target, tab)?;
        return Ok(target);
    }
    match state.mode {
        SaveMode::Current => {
            let path = tab
                .current_path
                .clone()
                .ok_or(SaveDialogError::NoCurrentFile)?;
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            Ok(SaveTarget {
                path,
                mode: SaveMode::Current,
                name,
                format: tab.format,
            })
        }
        SaveMode::NewFile => resolve_new_file_target(state, tab.format),
    }
}

/// План сохранения по текущему состоянию окна и вкладки.
///
/// Пока вкладка импортирует изображения (`pending_imports > 0`), возвращается
/// [`SaveDialogError::ImportInProgress`]; пока идёт AVIF-кодирование —
/// [`SaveDialogError::EncodingInProgress`]. Завершить запись нельзя, но окно можно
/// закрыть, а фоновая обработка продолжится.
pub fn plan_save(state: &SaveDialogState, tab: &AtlasTab) -> Result<SaveTarget, SaveDialogError> {
    if state.pending_imports > 0 {
        return Err(SaveDialogError::ImportInProgress);
    }
    if encoding_in_progress(tab) {
        return Err(SaveDialogError::EncodingInProgress);
    }
    resolve_target(state, tab)
}

fn check_target_against_open_paths(
    target: &SaveTarget,
    open_paths: &[PathBuf],
) -> Result<(), SaveDialogError> {
    for open in open_paths {
        if crate::app::files::paths_refer_to_same_file(&target.path, open) {
            return Err(SaveDialogError::PathAlreadyOpen(open.clone()));
        }
    }
    Ok(())
}

/// Проверяет, что целевой путь не совпадает с `current_path` другой открытой вкладки.
///
/// Сравнение путей идёт с канонизацией существующего файла или родительской папки
/// (`app::files::paths_refer_to_same_file`). При совпадении возвращается
/// [`SaveDialogError::PathAlreadyOpen`] с путём уже открытой вкладки.
pub fn check_target_not_open_elsewhere(
    target: &SaveTarget,
    tab_id: TabId,
    tabs: &TabSet,
) -> Result<(), SaveDialogError> {
    for other in tabs.tabs() {
        if other.tab_id == tab_id {
            continue;
        }
        let Some(open) = other.current_path.as_ref() else {
            continue;
        };
        if crate::app::files::paths_refer_to_same_file(&target.path, open) {
            return Err(SaveDialogError::PathAlreadyOpen(open.clone()));
        }
    }
    Ok(())
}

/// Полный план сохранения с учётом всех открытых вкладок: [`plan_save`] плюс запрет
/// сохранять в файл, уже открытый в другой вкладке.
pub fn plan_save_for_tabs(
    state: &SaveDialogState,
    tab: &AtlasTab,
    tabs: &TabSet,
) -> Result<SaveTarget, SaveDialogError> {
    let target = plan_save(state, tab)?;
    check_target_not_open_elsewhere(&target, tab.tab_id, tabs)?;
    Ok(target)
}

fn plan_dialog_save(
    state: &SaveDialogState,
    tab: &AtlasTab,
) -> Result<SaveTarget, SaveDialogError> {
    let target = plan_save(state, tab)?;
    check_target_against_open_paths(&target, &state.other_open_paths)?;
    Ok(target)
}

/// Сокращает длинный путь для компактной подписи, сохраняя начало и конец.
#[must_use]
pub fn shorten_path(path: &str, max_chars: usize) -> String {
    let count = path.chars().count();
    if count <= max_chars || max_chars < 9 {
        return path.to_owned();
    }
    let tail = (max_chars - 1) / 2;
    let head = max_chars - 1 - tail;
    let prefix: String = path.chars().take(head).collect();
    let suffix: String = path.chars().skip(count - tail).collect();
    format!("{prefix}…{suffix}")
}

/// Предпросмотр полного пути в окне сохранения.
#[must_use]
pub fn save_path_preview(state: &SaveDialogState, tab: &AtlasTab) -> String {
    if state.purpose == SavePurpose::ConvertV1ToCbor {
        return new_file_preview(state);
    }
    match state.mode {
        SaveMode::Current => tab
            .current_path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "Текущий файл не выбран".to_owned()),
        SaveMode::NewFile => new_file_preview(state),
    }
}

fn new_file_preview(state: &SaveDialogState) -> String {
    match (&state.folder, validate_save_name(&state.file_name)) {
        (Some(folder), Ok(name)) => folder.join(name).display().to_string(),
        (Some(folder), Err(_)) => {
            format!("{} (проверьте имя файла)", folder.display())
        }
        (None, Ok(name)) => format!("Папка не выбрана · {name}"),
        (None, Err(_)) => "Выберите папку и укажите имя файла".to_owned(),
    }
}

/// Добавляет папку в начало списка недавних (без дублей, не более [`MAX_RECENT_FOLDERS`]).
pub fn add_recent_folder(recent: &mut Vec<PathBuf>, folder: PathBuf) {
    recent.retain(|item| item != &folder);
    recent.insert(0, folder);
    recent.truncate(MAX_RECENT_FOLDERS);
}

// ----------------------------------------------------------------------
// Состояние окна
// ----------------------------------------------------------------------

/// Состояние модального окна «Сохранить атлас».
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SaveDialogState {
    /// Окно открыто.
    pub open: bool,
    /// Вкладка, для которой открыто окно.
    pub tab_id: Option<TabId>,
    /// Назначение окна: обычное сохранение или явная конвертация v1 → CBOR.
    pub purpose: SavePurpose,
    /// Пути `current_path` остальных открытых вкладок (заполняет `App`): в них
    /// записывать нельзя — файл уже открыт в другой вкладке.
    pub other_open_paths: Vec<PathBuf>,
    /// Поле «Название проекта» (применяется к проекту только при успешной записи).
    pub title: String,
    /// Выбранное действие: новый файл или сохранение в текущий.
    pub mode: SaveMode,
    /// Папка для нового файла.
    pub folder: Option<PathBuf>,
    /// Имя файла без обязательного расширения (пользователь может ввести и с `.gridmap`).
    pub file_name: String,
    /// Пользователь редактировал имя вручную — не перезаписывать slug при смене названия.
    pub name_edited: bool,
    /// Недавние папки текущей сессии.
    pub recent_folders: Vec<PathBuf>,
    /// Показано предупреждение о перезаписи существующего файла.
    pub overwrite_pending: bool,
    /// Inline-ошибка последней попытки сохранить.
    pub error: Option<String>,
    /// Сколько задач AVIF уже завершено (для прогресса в окне).
    pub encoding_completed: usize,
    /// Сколько задач AVIF запущено (для прогресса в окне).
    pub encoding_total: usize,
    /// Сколько импортов вкладки ещё ждут фонового декодирования (заполняет `App`).
    /// Пока значение больше нуля, запись блокируется [`SaveDialogError::ImportInProgress`].
    pub pending_imports: usize,
}

impl SaveDialogState {
    /// Готовит окно к открытию для вкладки `tab`.
    ///
    /// Поле названия берётся из `project.title`, имя файла — slug из названия,
    /// режим — [`default_save_mode`], папка — папка текущего файла или первая
    /// недавняя. `progress` — текущий прогресс AVIF `(завершено, всего)`.
    /// Назначение окна — обычное сохранение ([`SavePurpose::Save`]).
    pub fn open_for(
        &mut self,
        tab: &AtlasTab,
        recent_folders: &[PathBuf],
        progress: Option<(usize, usize)>,
    ) {
        self.open_for_purpose(tab, recent_folders, progress, SavePurpose::Save);
    }

    /// Готовит окно к открытию в явном назначении `purpose`.
    ///
    /// Для [`SavePurpose::ConvertV1ToCbor`] окно всегда нацелено на новый файл:
    /// папка по умолчанию — папка исходного `current_path`, имя — уникальное
    /// `<stem>-v2` (при занятости `-v2-2`, `-v2-3`, …), режим — «Новый файл».
    pub fn open_for_purpose(
        &mut self,
        tab: &AtlasTab,
        recent_folders: &[PathBuf],
        progress: Option<(usize, usize)>,
        purpose: SavePurpose,
    ) {
        let title: String = tab.project.title.chars().take(MAX_TITLE_CHARS).collect();
        let folder = tab
            .current_path
            .as_ref()
            .and_then(|path| path.parent().map(Path::to_path_buf))
            .filter(|path| !path.as_os_str().is_empty())
            .or_else(|| {
                recent_folders
                    .iter()
                    .find(|folder| folder.is_dir())
                    .cloned()
            });
        let (mode, file_name) = match purpose {
            SavePurpose::Save => (default_save_mode(tab), file_slug(&title)),
            SavePurpose::ConvertV1ToCbor => {
                let name = match (&folder, tab.current_path.as_deref()) {
                    (Some(folder), Some(source)) => convert_default_file_name(folder, source),
                    (None, Some(source)) => convert_default_file_name(Path::new("."), source),
                    (_, None) => format!("{}-v2", file_slug(&title)),
                };
                (SaveMode::NewFile, name)
            }
        };
        let (encoding_completed, encoding_total) = progress.unwrap_or((0, 0));
        self.open = true;
        self.tab_id = Some(tab.tab_id);
        self.purpose = purpose;
        self.other_open_paths.clear();
        self.title = title.clone();
        self.mode = mode;
        self.folder = folder;
        self.file_name = file_name;
        self.name_edited = false;
        self.recent_folders = recent_folders.to_vec();
        self.overwrite_pending = false;
        self.error = None;
        self.encoding_completed = encoding_completed;
        self.encoding_total = encoding_total;
        self.pending_imports = 0;
    }

    /// Готовит окно к явной конвертации активной v1-вкладки в новый файл CBOR.
    pub fn open_convert_for(
        &mut self,
        tab: &AtlasTab,
        recent_folders: &[PathBuf],
        progress: Option<(usize, usize)>,
    ) {
        self.open_for_purpose(tab, recent_folders, progress, SavePurpose::ConvertV1ToCbor);
    }

    /// Закрывает окно, сбрасывая временные флаги; путь и снимок вкладки не трогаются.
    pub fn close(&mut self) {
        self.open = false;
        self.purpose = SavePurpose::Save;
        self.other_open_paths.clear();
        self.overwrite_pending = false;
        self.error = None;
        self.name_edited = false;
        self.pending_imports = 0;
    }
}

/// Результат кадра окна сохранения.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SaveDialogAction {
    /// Пользователь ещё ничего не завершил в этом кадре.
    #[default]
    None,
    /// «Отмена», `Esc` или клик по затемнению.
    Cancel,
    /// Подтверждённая попытка записи: `App` вызывает [`save_tab_to`].
    Save {
        /// Вкладка, для которой открыто окно.
        tab_id: TabId,
        /// Проверенный путь и режим.
        target: SaveTarget,
        /// Название проекта из поля окна (применяется при успешной записи).
        title: String,
    },
}

/// Ошибка записи файла проекта.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveError {
    /// Ошибка `write_project_file` (нет прав, папка недоступна, файл занят и т.п.).
    Write(String),
}

impl SaveError {
    /// Текст ошибки для inline-показа в окне сохранения.
    #[must_use]
    pub fn message(&self) -> String {
        self.message_for(SavePurpose::Save)
    }

    /// Текст ошибки для inline-показа с учётом назначения окна.
    ///
    /// Для обычного сохранения — «Не удалось сохранить атлас: …», для явной
    /// конвертации v1 → CBOR — «Не удалось перевести атлас в формат CBOR: …»;
    /// исходная причина записи сохраняется в обоих случаях.
    #[must_use]
    pub fn message_for(&self, purpose: SavePurpose) -> String {
        match self {
            Self::Write(message) => match purpose {
                SavePurpose::Save => format!("Не удалось сохранить атлас: {message}"),
                SavePurpose::ConvertV1ToCbor => {
                    format!("Не удалось перевести атлас в формат CBOR: {message}")
                }
            },
        }
    }
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for SaveError {}

/// Записывает атлас в `target.path` в формате `target.format` и только после
/// успешной записи применяет название проекта, обновляет `current_path`,
/// `format` и `saved_snapshot`.
///
/// При ошибке записи проект, история, `current_path`, `format` и `saved_snapshot`
/// остаются прежними; ошибка возвращается вызывающему для inline-показа.
pub fn save_tab_to(tab: &mut AtlasTab, target: &SaveTarget, title: &str) -> Result<(), SaveError> {
    let new_title: String = title.chars().take(MAX_TITLE_CHARS).collect();
    let mut project = tab.project.clone();
    project.title = new_title.clone();
    write_project_file(
        &target.path,
        &project,
        &tab.assets,
        Some(tab.camera.to_viewport()),
        target.format,
    )
    .map_err(|error| SaveError::Write(error.to_string()))?;
    // Название применяется только после успешной записи файла и оформляется общей
    // командой `app::actions::set_project_title` (одна запись истории при изменении).
    let _ = crate::app::actions::set_project_title(tab, new_title);
    tab.mark_saved_to_format(target.path.clone(), target.format);
    Ok(())
}

// ----------------------------------------------------------------------
// Отрисовка модального окна
// ----------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BoxKind {
    Info,
    Error,
}

/// Показывает модальное окно «Сохранить атлас» (или «Перевести в формат CBOR»
/// при [`SavePurpose::ConvertV1ToCbor`]).
///
/// Возвращает [`SaveDialogAction::Save`] только после проверки имени, папки,
/// режима, отсутствия активного AVIF-кодирования и подтверждения перезаписи.
/// Саму запись выполняет `App` через [`save_tab_to`].
pub fn show_save_dialog(
    ctx: &Context,
    state: &mut SaveDialogState,
    tab: &mut AtlasTab,
) -> SaveDialogAction {
    if !state.open {
        return SaveDialogAction::None;
    }
    let converting = state.purpose == SavePurpose::ConvertV1ToCbor;
    if !converting && state.mode == SaveMode::Current && tab.current_path.is_none() {
        state.mode = SaveMode::NewFile;
        state.overwrite_pending = false;
    }
    let p = palette();
    let has_current = mode_available(tab, SaveMode::Current);
    let mut action = SaveDialogAction::None;
    let mut pick_folder = false;
    let response = resizable_modal_shell(
        ctx,
        "gridmap_save_dialog",
        [SAVE_DIALOG_DEFAULT_WIDTH, SAVE_DIALOG_DEFAULT_HEIGHT],
        vec2(SAVE_DIALOG_MIN_WIDTH, SAVE_DIALOG_MIN_HEIGHT),
        |ui| {
            // Заголовок.
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                save_badge(ui);
                let heading = if converting {
                    "Перевести в формат CBOR"
                } else {
                    "Сохранить атлас"
                };
                ui.add(Label::new(
                    RichText::new(heading)
                        .font(FontId::new(17.0, FontRole::SansBold.family()))
                        .color(p.text),
                ));
            });
            ui.add_space(14.0);
            let mut confirm_overwrite = false;
            let mut dismiss_overwrite = false;
            let content_width = ui.available_width();

            // Закреплённые уведомления над футером: всегда видны и не прокручиваются.
            let convert_text = converting.then(|| {
                "Исходный файл v1 останется без изменений. Новый файл не откроется в старых версиях GridMapHelper. Сохраняется текущее состояние вкладки, включая несохранённые правки.".to_owned()
            });
            let import_text = (state.pending_imports > 0).then(|| {
                format!(
                    "Идёт импорт изображений: осталось декодировать файлов — {}. Сохранение станет доступно после завершения; «Отмена» закроет окно, а импорт продолжится в фоне.",
                    state.pending_imports
                )
            });
            let encoding_text = encoding_in_progress(tab).then(|| {
                if state.encoding_total > 0 {
                    let done = state.encoding_completed.min(state.encoding_total);
                    format!(
                        "Кодирование AVIF: {done} из {}. Сохранение станет доступно после завершения; «Отмена» закроет окно, а кодирование продолжится в фоне.",
                        state.encoding_total
                    )
                } else {
                    "Идёт кодирование изображений в AVIF. Сохранение станет доступно после завершения; «Отмена» закроет окно, а кодирование продолжится в фоне.".to_owned()
                }
            });
            let pinned_error = state.error.clone();
            let overwrite_text =
                state
                    .overwrite_pending
                    .then(|| match resolve_target(state, tab) {
                        Ok(target) => format!(
                            "Файл «{}» уже существует. Перезаписать его?",
                            target.path.display()
                        ),
                        Err(_) => "Файл уже существует. Перезаписать его?".to_owned(),
                    });
            let mut pinned_height = 0.0;
            for text in [&convert_text, &import_text, &encoding_text, &pinned_error]
                .into_iter()
                .flatten()
            {
                pinned_height += 10.0 + info_box_height(ui, text, content_width);
            }
            if let Some(text) = &overwrite_text {
                pinned_height += 10.0 + overwrite_box_height(ui, text, content_width);
            }
            let footer_h = 16.0 + BUTTON_HEIGHT;
            let body_max_h = (ui.available_height() - pinned_height - footer_h).max(96.0);
            egui::ScrollArea::vertical()
                .id_salt("gridmap_save_body")
                .auto_shrink([false, false])
                .max_height(body_max_h.max(1.0))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.spacing_mut().item_spacing = Vec2::ZERO;

                    // 1. Название проекта.
                    super::widgets::field_label(ui, "Название проекта");
                    ui.add_space(6.0);
                    let width = ui.available_width();
                    if text_input(
                        ui,
                        "gridmap_save_title",
                        &mut state.title,
                        "Название атласа",
                        true,
                        MAX_TITLE_CHARS,
                        width,
                    ) {
                        state.error = None;
                        state.overwrite_pending = false;
                        if !state.name_edited && state.purpose == SavePurpose::Save {
                            state.file_name = file_slug(&state.title);
                        }
                    }
                    ui.add_space(14.0);

                    // 2. Действие.
                    // При конвертации переключатель скрыт: всегда новый файл CBOR.
                    if !converting {
                        section_label(ui, "ДЕЙСТВИЕ");
                        ui.add_space(8.0);
                        mode_switch(ui, state, has_current);
                        if state.mode == SaveMode::Current
                            && let Some(path) = &tab.current_path
                        {
                            ui.add_space(8.0);
                            info_box(
                                ui,
                                &format!("Текущий файл: {}", path.display()),
                                BoxKind::Info,
                            );
                        }
                        ui.add_space(14.0);
                    }

                    // 3. Куда сохранить.
                    section_label(ui, "КУДА СОХРАНИТЬ");
                    ui.add_space(8.0);
                    let editable = converting || state.mode == SaveMode::NewFile;
                    ui.add_enabled_ui(editable, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if dialog_button(ui, "Выбрать папку…", FlatButtonKind::Secondary)
                            {
                                pick_folder = true;
                            }
                            let folder_text = state
                                .folder
                                .as_ref()
                                .map(|folder| shorten_path(&folder.display().to_string(), 44))
                                .unwrap_or_else(|| "Папка не выбрана".to_owned());
                            let color = if state.folder.is_some() {
                                p.text_2
                            } else {
                                p.muted
                            };
                            let folder_font = FontId::new(11.0, FontRole::Mono.family());
                            let remaining = (ui.available_width() - 4.0).max(40.0);
                            let folder_text = super::widgets::truncate_text(
                                ui.painter(),
                                &folder_text,
                                folder_font.clone(),
                                remaining,
                            );
                            ui.add(Label::new(
                                RichText::new(folder_text).font(folder_font).color(color),
                            ));
                        });
                        if !state.recent_folders.is_empty() {
                            ui.add_space(7.0);
                            let recent = state.recent_folders.clone();
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                                ui.add(Label::new(
                                    RichText::new("Недавние:")
                                        .font(FontId::new(10.5, FontRole::Sans.family()))
                                        .color(p.muted),
                                ));
                                for folder in recent {
                                    let selected = state.folder.as_ref() == Some(&folder);
                                    if small_chip(ui, &folder_label(&folder), selected) && editable
                                    {
                                        state.folder = Some(folder);
                                        state.error = None;
                                        state.overwrite_pending = false;
                                    }
                                }
                            });
                        }
                        ui.add_space(10.0);
                        super::widgets::field_label(ui, "Имя файла");
                        ui.add_space(5.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let suffix_width = 76.0;
                            let field_width =
                                (ui.available_width() - suffix_width - 6.0).max(120.0);
                            if text_input(
                                ui,
                                "gridmap_save_name",
                                &mut state.file_name,
                                "имя-файла",
                                editable,
                                MAX_SAVE_NAME_CHARS,
                                field_width,
                            ) {
                                state.name_edited = true;
                                state.error = None;
                                state.overwrite_pending = false;
                            }
                            ui.add(Label::new(
                                RichText::new(GRIDMAP_SUFFIX)
                                    .font(FontId::new(11.5, FontRole::Mono.family()))
                                    .color(p.accent),
                            ));
                        });
                    });
                    ui.add_space(10.0);
                    let preview = save_path_preview(state, tab);
                    let preview_color = if editable && state.folder.is_none() {
                        p.muted
                    } else {
                        p.text_2
                    };
                    Frame::new()
                        .fill(p.input_bg)
                        .stroke(Stroke::new(1.0, p.line))
                        .corner_radius(CornerRadius::same(CONTROL_RADIUS as u8))
                        .inner_margin(Margin::symmetric(9, 7))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(
                                Label::new(
                                    RichText::new(preview)
                                        .font(FontId::new(11.0, FontRole::Mono.family()))
                                        .color(preview_color),
                                )
                                .wrap(),
                            );
                        });
                });

            // Закреплённые уведомления над футером: всегда видны, не прокручиваются.
            if let Some(text) = &convert_text {
                ui.add_space(10.0);
                info_box(ui, text, BoxKind::Info);
            }
            if let Some(text) = &import_text {
                ui.add_space(10.0);
                info_box(ui, text, BoxKind::Info);
            }
            if let Some(text) = &encoding_text {
                ui.add_space(10.0);
                info_box(ui, text, BoxKind::Info);
            }
            if let Some(error) = &pinned_error {
                ui.add_space(10.0);
                info_box(ui, error, BoxKind::Error);
            }
            if let Some(text) = &overwrite_text {
                ui.add_space(10.0);
                Frame::new()
                    .fill(p.danger_soft)
                    .stroke(Stroke::new(1.0, p.danger_border))
                    .corner_radius(CornerRadius::same(PANEL_RADIUS as u8))
                    .inner_margin(Margin::symmetric(11, 9))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing = vec2(0.0, 8.0);
                        ui.add(
                            Label::new(
                                RichText::new(text)
                                    .font(FontId::new(12.0, FontRole::Sans.family()))
                                    .color(p.danger_text),
                            )
                            .wrap(),
                        );
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if dialog_button(ui, "Перезаписать", FlatButtonKind::Danger)
                            {
                                confirm_overwrite = true;
                            }
                            if dialog_button(ui, "Отменить", FlatButtonKind::Secondary) {
                                dismiss_overwrite = true;
                            }
                        });
                    });
            }

            // 6. Кнопки.
            ui.add_space(16.0);
            let mut primary_clicked = false;
            let mut cancel_clicked = false;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let primary_label = if converting {
                    "Перевести в CBOR"
                } else {
                    match state.mode {
                        SaveMode::NewFile => "Создать и сохранить",
                        SaveMode::Current => "Сохранить",
                    }
                };
                if dialog_button_enabled(
                    ui,
                    primary_label,
                    FlatButtonKind::Primary,
                    !state.overwrite_pending,
                ) {
                    primary_clicked = true;
                }
                if dialog_button(ui, "Отмена", FlatButtonKind::Secondary) {
                    cancel_clicked = true;
                }
            });

            if cancel_clicked {
                action = SaveDialogAction::Cancel;
            }
            if dismiss_overwrite {
                state.overwrite_pending = false;
            }
            if confirm_overwrite {
                match plan_dialog_save(state, tab) {
                    Ok(target) => {
                        state.error = None;
                        action = SaveDialogAction::Save {
                            tab_id: state.tab_id.unwrap_or(tab.tab_id),
                            target,
                            title: state.title.clone(),
                        };
                    }
                    Err(error) => {
                        state.overwrite_pending = false;
                        state.error = Some(error_text(&error, state));
                    }
                }
            }
            if primary_clicked && action == SaveDialogAction::None && !state.overwrite_pending {
                match plan_dialog_save(state, tab) {
                    Err(error) => {
                        state.overwrite_pending = false;
                        state.error = Some(error_text(&error, state));
                    }
                    Ok(target) => {
                        if needs_overwrite(&target) {
                            state.error = None;
                            state.overwrite_pending = true;
                        } else {
                            state.error = None;
                            action = SaveDialogAction::Save {
                                tab_id: state.tab_id.unwrap_or(tab.tab_id),
                                target,
                                title: state.title.clone(),
                            };
                        }
                    }
                }
            }
        },
    );
    if response.should_close() && action == SaveDialogAction::None {
        action = SaveDialogAction::Cancel;
    }
    if pick_folder && action == SaveDialogAction::None {
        let start = state.folder.clone().or_else(|| {
            tab.current_path
                .as_ref()
                .and_then(|path| path.parent().map(Path::to_path_buf))
        });
        let mut dialog = rfd::FileDialog::new().set_title("Куда сохранить атлас");
        if let Some(directory) = start {
            dialog = dialog.set_directory(directory);
        }
        if let Some(folder) = dialog.pick_folder() {
            add_recent_folder(&mut state.recent_folders, folder.clone());
            state.folder = Some(folder);
            state.error = None;
            state.overwrite_pending = false;
            ctx.request_repaint();
        }
    }
    action
}

fn error_text(error: &SaveDialogError, state: &SaveDialogState) -> String {
    match error {
        SaveDialogError::EncodingInProgress if state.encoding_total > 0 => {
            let done = state.encoding_completed.min(state.encoding_total);
            format!("{} ({} из {})", error.message(), done, state.encoding_total)
        }
        SaveDialogError::ImportInProgress if state.pending_imports > 0 => {
            format!(
                "{} (осталось файлов: {})",
                error.message(),
                state.pending_imports
            )
        }
        _ => error.message(),
    }
}

fn folder_label(folder: &Path) -> String {
    folder
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| folder.display().to_string())
}

fn save_badge(ui: &mut Ui) {
    let p = palette();
    let (rect, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
    let painter = ui.painter().with_clip_rect(rect);
    let radius = CornerRadius::same(PANEL_RADIUS as u8);
    painter.rect_filled(rect, radius, p.panel_3);
    painter.rect_stroke(rect, radius, Stroke::new(1.0, p.line), StrokeKind::Inside);
    paint_ui_icon(&painter, rect.center(), 20.0, UiIcon::Save, p.text_2);
}

fn section_label(ui: &mut Ui, text: &str) {
    let p = palette();
    ui.add(Label::new(
        RichText::new(text)
            .font(FontId::new(11.5, FontRole::SansBold.family()))
            .color(p.section_label),
    ));
}

fn info_box(ui: &mut Ui, text: &str, kind: BoxKind) {
    let p = palette();
    let (fill, stroke, color) = match kind {
        BoxKind::Info => (p.panel_3, p.line, p.text_2),
        BoxKind::Error => (p.danger_soft, p.danger_border, p.danger_text),
    };
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, stroke))
        .corner_radius(CornerRadius::same(PANEL_RADIUS as u8))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                Label::new(
                    RichText::new(text)
                        .font(FontId::new(12.0, FontRole::Sans.family()))
                        .color(color),
                )
                .wrap(),
            );
        });
}

/// Высота информационного блока `info_box` с учётом рамки 1 px, отступов
/// `Margin::symmetric(12, 10)` и переноса текста (px).
fn info_box_height(ui: &Ui, text: &str, width: f32) -> f32 {
    let p = palette();
    let wrap_width = (width - 26.0).max(40.0);
    let text_height = ui
        .painter()
        .layout(
            text.to_owned(),
            FontId::new(12.0, FontRole::Sans.family()),
            p.text_2,
            wrap_width,
        )
        .size()
        .y;
    text_height + 22.0
}

/// Высота блока подтверждения перезаписи с рамкой 1 px, отступами
/// `Margin::symmetric(11, 9)`, текстом и кнопками (px).
fn overwrite_box_height(ui: &Ui, text: &str, width: f32) -> f32 {
    let p = palette();
    let wrap_width = (width - 24.0).max(40.0);
    let text_height = ui
        .painter()
        .layout(
            text.to_owned(),
            FontId::new(12.0, FontRole::Sans.family()),
            p.danger_text,
            wrap_width,
        )
        .size()
        .y;
    text_height + 20.0 + 8.0 + BUTTON_HEIGHT
}

fn text_input(
    ui: &mut Ui,
    id_salt: &str,
    value: &mut String,
    hint: &str,
    enabled: bool,
    limit: usize,
    width: f32,
) -> bool {
    let p = palette();
    let (rect, _) = ui.allocate_exact_size(vec2(width, BUTTON_HEIGHT), Sense::hover());
    let fill = if enabled {
        p.input_bg
    } else {
        p.input_bg_readonly
    };
    let radius = CornerRadius::same(CONTROL_RADIUS as u8);
    ui.painter().rect_filled(rect, radius, fill);
    let text_color = if enabled { p.text } else { p.muted };
    let font = FontId::new(12.5, FontRole::Sans.family());
    let response = ui.put(
        rect,
        TextEdit::singleline(value)
            .id_salt(id_salt)
            .frame(
                Frame::new()
                    .fill(Color32::TRANSPARENT)
                    .inner_margin(Margin::symmetric(9, 6)),
            )
            .align(Align2::LEFT_CENTER)
            .desired_width(f32::INFINITY)
            .char_limit(limit)
            .font(font)
            .text_color(text_color)
            .hint_text(hint.to_owned())
            .interactive(enabled),
    );
    let border = if !enabled {
        p.line
    } else if response.has_focus() {
        p.accent
    } else if response.hovered() {
        p.line_strong
    } else {
        p.line
    };
    let painter = ui.painter().with_clip_rect(rect.expand(3.0));
    if enabled && response.has_focus() {
        paint_focus_ring(&painter, rect, CONTROL_RADIUS);
    }
    ui.painter()
        .rect_stroke(rect, radius, Stroke::new(1.0, border), StrokeKind::Inside);
    enabled && response.changed()
}

fn mode_switch(ui: &mut Ui, state: &mut SaveDialogState, has_current: bool) {
    let p = palette();
    let font = FontId::new(12.0, FontRole::SansMedium.family());
    let entries = [
        (SaveMode::NewFile, SaveMode::NewFile.label(), true),
        (SaveMode::Current, SaveMode::Current.label(), has_current),
    ];
    let widths: Vec<f32> = entries
        .iter()
        .map(|(_, label, _)| {
            let galley = ui
                .painter()
                .layout_no_wrap((*label).to_owned(), font.clone(), p.text);
            galley.size().x + 28.0
        })
        .collect();
    let total_w = widths.iter().sum::<f32>() + 4.0;
    let (rect, _) = ui.allocate_exact_size(vec2(total_w, BUTTON_HEIGHT), Sense::hover());
    let container_radius = CornerRadius::same(CONTROL_RADIUS as u8);
    let painter = ui.painter().with_clip_rect(rect.expand(3.0));
    painter.rect_filled(rect, container_radius, p.segmented_bg);
    painter.rect_stroke(
        rect,
        container_radius,
        Stroke::new(1.0, p.line),
        StrokeKind::Inside,
    );
    let seg_radius = CornerRadius::same((CONTROL_RADIUS as u8).saturating_sub(2));
    let mut x = rect.left() + 2.0;
    for ((mode, label, enabled), width) in entries.into_iter().zip(widths) {
        let seg = Rect::from_min_size(pos2(x, rect.top() + 2.0), vec2(width, rect.height() - 4.0));
        x += width;
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let response = ui.interact(seg, ui.scope_id().with(("save_mode", label)), sense);
        let selected = state.mode == mode;
        let hovered = enabled && response.hovered();
        let fill = if selected {
            p.segmented_active
        } else if hovered {
            p.surface_hover
        } else {
            Color32::TRANSPARENT
        };
        let text_color = if !enabled {
            p.faint
        } else if selected {
            p.segmented_active_text
        } else if hovered {
            p.text
        } else {
            p.segmented_text
        };
        painter.rect_filled(seg, seg_radius, fill);
        if selected {
            painter.rect_stroke(
                seg,
                seg_radius,
                Stroke::new(1.0, p.accent_border),
                StrokeKind::Inside,
            );
        }
        if enabled && response.has_focus() {
            paint_focus_ring(&painter, seg, CONTROL_RADIUS - 2.0);
        }
        let galley = painter.layout_no_wrap(label.to_owned(), font.clone(), text_color);
        painter.galley(seg.center() - galley.size() * 0.5, galley, text_color);
        if enabled
            && (response.clicked() || keyboard_activated(ui, &response))
            && state.mode != mode
        {
            state.mode = mode;
            state.error = None;
            state.overwrite_pending = false;
        }
    }
}

fn small_chip(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let p = palette();
    let font = FontId::new(10.5, FontRole::Sans.family());
    let text = super::widgets::truncate_text(ui.painter(), label, font.clone(), 140.0);
    let galley = ui.painter().layout_no_wrap(text, font, p.text_2);
    let width = (galley.size().x + 16.0).max(34.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 24.0), Sense::click());
    let (fill, stroke, color) = if selected {
        (p.accent_soft, p.accent_border_strong, p.accent_bright)
    } else if response.hovered() {
        (p.surface_hover, p.line_strong, p.text)
    } else {
        (p.segmented_bg, p.line, p.segmented_text)
    };
    let painter = ui.painter().with_clip_rect(rect.expand(3.0));
    let radius = CornerRadius::same(CONTROL_RADIUS as u8);
    painter.rect_filled(rect, radius, fill);
    painter.rect_stroke(rect, radius, Stroke::new(1.0, stroke), StrokeKind::Inside);
    if response.has_focus() {
        paint_focus_ring(&painter, rect, CONTROL_RADIUS);
    }
    painter.galley(rect.center() - galley.size() * 0.5, galley, color);
    response.clicked() || keyboard_activated(ui, &response)
}

fn dialog_button(ui: &mut Ui, label: &str, kind: FlatButtonKind) -> bool {
    dialog_button_enabled(ui, label, kind, true)
}

fn dialog_button_enabled(ui: &mut Ui, label: &str, kind: FlatButtonKind, enabled: bool) -> bool {
    let p = palette();
    let font = FontId::new(12.5, FontRole::SansMedium.family());
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, p.text);
    let width = (galley.size().x + 28.0).max(88.0);
    let response = flat_button(ui, label, kind, width, enabled);
    enabled && activated(ui, &response)
}
