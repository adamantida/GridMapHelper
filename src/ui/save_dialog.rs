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
    Align, Color32, Context, CornerRadius, FontId, Frame, Id, Label, Layout, Margin, RichText,
    Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, vec2,
};

use crate::app::{AtlasTab, TabId, TabSet};
use crate::assets::AssetStatus;
use crate::model::limits::MAX_TITLE_CHARS;
use crate::persistence::write_project_file;
use crate::theme::{FontRole, palette, with_alpha};

use super::top_bar::{UiIcon, paint_ui_icon};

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

fn resolve_target(state: &SaveDialogState, tab: &AtlasTab) -> Result<SaveTarget, SaveDialogError> {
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
            })
        }
        SaveMode::NewFile => {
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
            })
        }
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
    match state.mode {
        SaveMode::Current => tab
            .current_path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "Текущий файл не выбран".to_owned()),
        SaveMode::NewFile => match (&state.folder, validate_save_name(&state.file_name)) {
            (Some(folder), Ok(name)) => folder.join(name).display().to_string(),
            (Some(folder), Err(_)) => {
                format!("{} (проверьте имя файла)", folder.display())
            }
            (None, Ok(name)) => format!("Папка не выбрана · {name}"),
            (None, Err(_)) => "Выберите папку и укажите имя файла".to_owned(),
        },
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
    pub fn open_for(
        &mut self,
        tab: &AtlasTab,
        recent_folders: &[PathBuf],
        progress: Option<(usize, usize)>,
    ) {
        let title: String = tab.project.title.chars().take(MAX_TITLE_CHARS).collect();
        let mode = default_save_mode(tab);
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
        let (encoding_completed, encoding_total) = progress.unwrap_or((0, 0));
        self.open = true;
        self.tab_id = Some(tab.tab_id);
        self.other_open_paths.clear();
        self.title = title.clone();
        self.mode = mode;
        self.folder = folder;
        self.file_name = file_slug(&title);
        self.name_edited = false;
        self.recent_folders = recent_folders.to_vec();
        self.overwrite_pending = false;
        self.error = None;
        self.encoding_completed = encoding_completed;
        self.encoding_total = encoding_total;
        self.pending_imports = 0;
    }

    /// Закрывает окно, сбрасывая временные флаги; путь и снимок вкладки не трогаются.
    pub fn close(&mut self) {
        self.open = false;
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
        match self {
            Self::Write(message) => format!("Не удалось сохранить атлас: {message}"),
        }
    }
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for SaveError {}

/// Записывает атлас в `target.path` и только после успешной записи применяет
/// название проекта, обновляет `current_path` и `saved_snapshot`.
///
/// При ошибке записи проект, история, `current_path` и `saved_snapshot` остаются
/// прежними; ошибка возвращается вызывающему для inline-показа.
pub fn save_tab_to(tab: &mut AtlasTab, target: &SaveTarget, title: &str) -> Result<(), SaveError> {
    let new_title: String = title.chars().take(MAX_TITLE_CHARS).collect();
    let mut project = tab.project.clone();
    project.title = new_title.clone();
    write_project_file(
        &target.path,
        &project,
        &tab.assets,
        Some(tab.camera.to_viewport()),
    )
    .map_err(|error| SaveError::Write(error.to_string()))?;
    // Название применяется только после успешной записи файла и оформляется общей
    // командой `app::actions::set_project_title` (одна запись истории при изменении).
    let _ = crate::app::actions::set_project_title(tab, new_title);
    tab.mark_saved_to(target.path.clone());
    Ok(())
}

// ----------------------------------------------------------------------
// Отрисовка модального окна
// ----------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DialogButtonKind {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BoxKind {
    Info,
    Error,
}

/// Показывает модальное окно «Сохранить атлас».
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
    if state.mode == SaveMode::Current && tab.current_path.is_none() {
        state.mode = SaveMode::NewFile;
        state.overwrite_pending = false;
    }
    let p = palette();
    let has_current = mode_available(tab, SaveMode::Current);
    let modal = egui::Modal::new(Id::unique("gridmap_save_dialog"))
        .backdrop_color(with_alpha(p.bg, 172))
        .frame(
            Frame::new()
                .fill(p.panel_2)
                .stroke(Stroke::new(1.0, p.line_strong))
                .corner_radius(CornerRadius::same(22))
                .inner_margin(Margin::same(24)),
        );
    let mut action = SaveDialogAction::None;
    let mut pick_folder = false;
    let response = modal.show(ctx, |ui| {
        ui.set_width(520.0);
        ui.spacing_mut().item_spacing = Vec2::ZERO;

        // Заголовок.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            save_badge(ui);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add(Label::new(
                    RichText::new("СОХРАНЕНИЕ")
                        .font(FontId::new(9.5, FontRole::SansBold.family()))
                        .color(p.accent),
                ));
                ui.add(Label::new(
                    RichText::new("Сохранить атлас")
                        .font(FontId::new(24.0, FontRole::SerifBold.family()))
                        .color(p.text),
                ));
            });
        });
        ui.add_space(16.0);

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
            if !state.name_edited {
                state.file_name = file_slug(&state.title);
            }
        }
        ui.add_space(14.0);

        // 2. Действие.
        eyebrow(ui, "ДЕЙСТВИЕ");
        ui.add_space(7.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if choice_chip(
                ui,
                SaveMode::NewFile.label(),
                state.mode == SaveMode::NewFile,
                true,
            ) && state.mode != SaveMode::NewFile
            {
                state.mode = SaveMode::NewFile;
                state.error = None;
                state.overwrite_pending = false;
            }
            if choice_chip(
                ui,
                SaveMode::Current.label(),
                state.mode == SaveMode::Current,
                has_current,
            ) && state.mode != SaveMode::Current
                && has_current
            {
                state.mode = SaveMode::Current;
                state.error = None;
                state.overwrite_pending = false;
            }
        });
        if state.mode == SaveMode::Current
            && let Some(path) = &tab.current_path
        {
            ui.add_space(8.0);
            info_box(ui, &format!("Текущий файл: {}", path.display()), BoxKind::Info);
        }
        ui.add_space(14.0);

        // 3. Куда сохранить.
        eyebrow(ui, "КУДА СОХРАНИТЬ");
        ui.add_space(7.0);
        let editable = state.mode == SaveMode::NewFile;
        ui.add_enabled_ui(editable, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if dialog_button(ui, "Выбрать папку…", DialogButtonKind::Secondary).clicked() {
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
                ui.add(Label::new(
                    RichText::new(folder_text)
                        .font(FontId::new(11.0, FontRole::Mono.family()))
                        .color(color),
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
                        if small_chip(ui, &folder_label(&folder), selected) && editable {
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
                let field_width = (ui.available_width() - suffix_width - 6.0).max(120.0);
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
        let preview_color = if state.mode == SaveMode::NewFile && state.folder.is_none() {
            p.muted
        } else {
            p.text_2
        };
        Frame::new()
            .fill(p.input_bg)
            .stroke(Stroke::new(1.0, p.line))
            .corner_radius(CornerRadius::same(8))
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

        // Прогресс импорта: пока изображения декодируются в фоне, запись недоступна.
        if state.pending_imports > 0 {
            ui.add_space(10.0);
            let text = format!(
                "Идёт импорт изображений: осталось декодировать файлов — {}. Сохранение станет доступно после завершения; «Отмена» закроет окно, а импорт продолжится в фоне.",
                state.pending_imports
            );
            info_box(ui, &text, BoxKind::Info);
        }

        // Прогресс AVIF: пока кодирование идёт, запись недоступна.
        if encoding_in_progress(tab) {
            ui.add_space(10.0);
            let text = if state.encoding_total > 0 {
                let done = state.encoding_completed.min(state.encoding_total);
                format!(
                    "Кодирование AVIF: {done} из {}. Сохранение станет доступно после завершения; «Отмена» закроет окно, а кодирование продолжится в фоне.",
                    state.encoding_total
                )
            } else {
                "Идёт кодирование изображений в AVIF. Сохранение станет доступно после завершения; «Отмена» закроет окно, а кодирование продолжится в фоне.".to_owned()
            };
            info_box(ui, &text, BoxKind::Info);
        }

        // Inline-ошибка.
        if let Some(error) = state.error.clone() {
            ui.add_space(10.0);
            info_box(ui, &error, BoxKind::Error);
        }

        // 4. Подтверждение перезаписи.
        let mut confirm_overwrite = false;
        let mut dismiss_overwrite = false;
        if state.overwrite_pending {
            ui.add_space(10.0);
            let text = match resolve_target(state, tab) {
                Ok(target) => format!(
                    "Файл «{}» уже существует. Перезаписать его?",
                    target.path.display()
                ),
                Err(_) => "Файл уже существует. Перезаписать его?".to_owned(),
            };
            Frame::new()
                .fill(p.danger_soft)
                .stroke(Stroke::new(1.0, p.danger_border))
                .corner_radius(CornerRadius::same(9))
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
                        if dialog_button(ui, "Перезаписать", DialogButtonKind::Danger).clicked() {
                            confirm_overwrite = true;
                        }
                        if dialog_button(ui, "Отменить", DialogButtonKind::Ghost).clicked() {
                            dismiss_overwrite = true;
                        }
                    });
                });
        }

        // 6. Кнопки.
        ui.add_space(18.0);
        let mut primary_clicked = false;
        let mut cancel_clicked = false;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let primary_label = match state.mode {
                SaveMode::NewFile => "Создать и сохранить",
                SaveMode::Current => "Сохранить",
            };
            if dialog_button(ui, primary_label, DialogButtonKind::Primary).clicked() {
                primary_clicked = true;
            }
            if dialog_button(ui, "Отмена", DialogButtonKind::Ghost).clicked() {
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
        if primary_clicked && action == SaveDialogAction::None {
            match plan_dialog_save(state, tab) {
                Err(error) => {
                    state.overwrite_pending = false;
                    state.error = Some(error_text(&error, state));
                }
                Ok(target) => {
                    if needs_overwrite(&target) && !state.overwrite_pending {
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
    });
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
    let (rect, _) = ui.allocate_exact_size(vec2(42.0, 42.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(12), p.accent_soft);
    painter.rect_stroke(
        rect,
        CornerRadius::same(12),
        Stroke::new(1.0, p.accent_border),
        StrokeKind::Inside,
    );
    paint_ui_icon(
        &painter.with_clip_rect(rect),
        rect.center(),
        20.0,
        UiIcon::Save,
        p.accent_bright,
    );
}

fn eyebrow(ui: &mut Ui, text: &str) {
    let p = palette();
    ui.add(Label::new(
        RichText::new(text)
            .font(FontId::new(9.5, FontRole::SansBold.family()))
            .color(p.muted),
    ));
}

fn info_box(ui: &mut Ui, text: &str, kind: BoxKind) {
    let p = palette();
    let (fill, stroke, color) = match kind {
        BoxKind::Info => (p.accent_soft, p.accent_border, p.dirty_text),
        BoxKind::Error => (p.danger_soft, p.danger_border, p.danger_hover),
    };
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, stroke))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::symmetric(11, 9))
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
    let (rect, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
    let fill = if enabled {
        p.input_bg
    } else {
        p.input_bg_readonly
    };
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    let text_color = if enabled { p.text } else { p.muted };
    let font = FontId::new(12.5, FontRole::Sans.family());
    let response = ui.put(
        rect,
        TextEdit::singleline(value)
            .id_salt(id_salt)
            .frame(Frame::NONE)
            .background_color(Color32::TRANSPARENT)
            .margin(Margin::symmetric(9, 6))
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
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    enabled && response.changed()
}

fn choice_chip(ui: &mut Ui, label: &str, selected: bool, enabled: bool) -> bool {
    let p = palette();
    let font = FontId::new(12.0, FontRole::SansBold.family());
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), p.text);
    let width = galley.size().x + 34.0;
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), sense);
    let hovered = enabled && response.hovered();
    let (fill, stroke, text_color, dot_color) = if !enabled {
        (Color32::TRANSPARENT, p.line_soft, p.faint, p.faint)
    } else if selected {
        (
            p.accent_soft,
            p.accent_border_strong,
            p.text,
            p.accent_bright,
        )
    } else if hovered {
        (p.surface_hover, p.line_strong, p.text_2, p.muted)
    } else {
        (Color32::TRANSPARENT, p.line, p.text_2, p.muted)
    };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, CornerRadius::same(9), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(9),
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );
    let dot_center = egui::pos2(rect.left() + 13.0, rect.center().y);
    painter.circle_stroke(dot_center, 4.5, Stroke::new(1.2, dot_color));
    if selected {
        painter.circle_filled(dot_center, 2.2, dot_color);
    }
    let text_pos = egui::pos2(rect.left() + 24.0, rect.center().y - galley.size().y * 0.5);
    painter.galley(text_pos, galley, text_color);
    enabled && response.clicked()
}

fn small_chip(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let p = palette();
    let font = FontId::new(10.5, FontRole::Sans.family());
    let text = super::widgets::truncate_text(ui.painter(), label, font.clone(), 140.0);
    let galley = ui.painter().layout_no_wrap(text, font, p.text_2);
    let width = (galley.size().x + 16.0).max(34.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 22.0), Sense::click());
    let (fill, stroke, color) = if selected {
        (p.accent_soft, p.accent_border_strong, p.accent_bright)
    } else if response.hovered() {
        (p.surface_hover, p.line_strong, p.text)
    } else {
        (p.panel_3, p.line, p.text_2)
    };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, CornerRadius::same(6), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );
    painter.galley(rect.center() - galley.size() * 0.5, galley, color);
    response.clicked()
}

fn dialog_button(ui: &mut Ui, label: &str, kind: DialogButtonKind) -> egui::Response {
    let p = palette();
    let font = FontId::new(12.0, FontRole::SansBold.family());
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), p.text);
    let width = (galley.size().x + 26.0).max(88.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click());
    let hovered = response.hovered();
    let (fill, stroke, text) = match kind {
        DialogButtonKind::Primary => (
            if hovered {
                p.button_primary_hover_top
            } else {
                p.button_primary_top
            },
            p.accent_border_strong,
            p.accent_ink,
        ),
        DialogButtonKind::Secondary => (
            if hovered { p.panel_3 } else { p.panel_2 },
            if hovered {
                p.accent_border
            } else {
                p.line_strong
            },
            p.text,
        ),
        DialogButtonKind::Ghost => (
            if hovered {
                p.surface_hover
            } else {
                Color32::TRANSPARENT
            },
            if hovered { p.line_strong } else { p.line },
            p.text_2,
        ),
        DialogButtonKind::Danger => (
            if hovered {
                with_alpha(p.danger, 52)
            } else {
                p.danger_soft
            },
            p.danger_border,
            if hovered {
                p.danger_hover
            } else {
                p.danger_text
            },
        ),
    };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, CornerRadius::same(9), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(9),
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );
    let galley = painter.layout_no_wrap(label.to_owned(), font, text);
    let pos = rect.center() - galley.size() * 0.5;
    painter.galley(pos, galley, text);
    response
}
