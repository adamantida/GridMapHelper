//! Файловые и системные помощники оболочки: папка проектов, проводник, поиск уже
//! открытой вкладки по пути, ограниченное чтение изображений и типы отложенного
//! импорта. Вынесено из `app::mod`, чтобы отделить OS/IO от eframe-интеграции.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::geometry::Rect;
use crate::model::limits::MAX_IMAGE_BYTES;
use crate::model::{AssetId, TabId};

use super::tabs::TabSet;

/// Описание отложенного импорта изображения.
///
/// Создаётся при регистрации файла в `GridMapApp::import_image_bytes_async` и
/// хранится в `GridMapApp::pending_imports` под токеном задачи декодирования.
/// Когда `WorkerPool` возвращает `PipelineEvent::Decoded`, приложение добавляет
/// локацию с этими параметрами и фактическим `aspect` декодированного изображения.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingImport {
    /// Вкладка, в которую будет добавлена локация.
    pub tab_id: TabId,
    /// Ассет, зарегистрированный как `Pending` без декодирования.
    pub asset_id: AssetId,
    /// Заголовок будущей локации.
    pub title: String,
    /// Мировая X-координата левого верхнего угла.
    pub x: f32,
    /// Мировая Y-координата левого верхнего угла.
    pub y: f32,
    /// Ширина локации в мировых единицах.
    pub width: f32,
    /// Ассет создан именно этим импортом (`true`) или уже существовал в хранилище
    /// до него (`false`, например, на него ссылается снимок Undo). При откате по
    /// лимиту локаций удаляется только созданный этим импортом ассет.
    pub created_asset: bool,
}

/// Итог регистрации файлов для фонового импорта.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ImportReport {
    /// Сколько файлов принято в фоновую обработку (ассет зарегистрирован, задача
    /// декодирования поставлена в `WorkerPool`).
    pub queued: usize,
    /// Ошибки чтения/формата/лимита по файлам в виде `"<путь>: <сообщение>"`.
    pub errors: Vec<String>,
}

impl ImportReport {
    /// Были ли ошибки хотя бы по одному файлу.
    #[must_use]
    pub fn has_errors(&self) -> bool {
        !self.errors.is_empty()
    }
}

/// Папка проектов по умолчанию: `Документы/GridMapHelper` (или домашняя папка).
#[must_use]
pub fn projects_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from);
    let base = match home {
        Some(home) => {
            let documents = home.join("Documents");
            if documents.is_dir() { documents } else { home }
        }
        None => PathBuf::from("."),
    };
    base.join("GridMapHelper")
}

/// Папка данных приложения: `%APPDATA%/GridMapHelper`, при отсутствии `APPDATA` —
/// `GridMapHelper` в домашней папке пользователя.
#[must_use]
pub fn app_data_dir() -> PathBuf {
    let appdata = std::env::var_os("APPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let base = appdata
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        })
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("GridMapHelper")
}

/// Путь к файлу настроек приложения: `<app_data_dir>/settings.json`.
#[must_use]
pub fn settings_path() -> PathBuf {
    app_data_dir().join("settings.json")
}

/// Папка снимков несохранённых вкладок: `<app_data_dir>/recovery`.
#[must_use]
pub fn recovery_dir() -> PathBuf {
    app_data_dir().join("recovery")
}

/// Атомарно записывает файл, создавая недостающие родительские папки.
///
/// Сам писатель — канонический [`crate::persistence::write_file_atomic`]:
/// временный файл рядом с целевым → `sync_all` → `rename`; при ошибке
/// существующий файл не изменяется, временный удаляется.
pub fn write_file_atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    crate::persistence::write_file_atomic(path, contents)
}

/// Рабочие области всех мониторов в физических пикселях (Windows: Win32
/// `EnumDisplayMonitors` + `GetMonitorInfoW`, `rcWork` без панели задач).
/// На не-Windows возвращает пустой список (вызывающий использует fallback).
#[must_use]
pub fn monitor_work_areas() -> Vec<Rect> {
    #[cfg(target_os = "windows")]
    {
        win_monitors::work_areas_physical()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

#[cfg(target_os = "windows")]
mod win_monitors {
    use std::ffi::c_void;

    use crate::geometry::Rect;

    type Bool = i32;
    type Hmonitor = *mut c_void;
    type Hdc = *mut c_void;
    type Lparam = isize;

    #[repr(C)]
    struct WinRect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct MonitorInfo {
        cb_size: u32,
        rc_monitor: WinRect,
        rc_work: WinRect,
        dw_flags: u32,
    }

    type MonitorEnumProc = unsafe extern "system" fn(Hmonitor, Hdc, *mut WinRect, Lparam) -> Bool;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumDisplayMonitors(
            hdc: Hdc,
            clip: *const WinRect,
            callback: MonitorEnumProc,
            lparam: Lparam,
        ) -> Bool;
        fn GetMonitorInfoW(hmonitor: Hmonitor, info: *mut MonitorInfo) -> Bool;
    }

    unsafe extern "system" fn collect_monitor(
        hmonitor: Hmonitor,
        _hdc: Hdc,
        _clip: *mut WinRect,
        lparam: Lparam,
    ) -> Bool {
        let monitors = unsafe { &mut *(lparam as *mut Vec<Rect>) };
        let mut info = MonitorInfo {
            cb_size: std::mem::size_of::<MonitorInfo>() as u32,
            rc_monitor: WinRect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            rc_work: WinRect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            dw_flags: 0,
        };
        let ok = unsafe { GetMonitorInfoW(hmonitor, &mut info) };
        if ok != 0 {
            let work = info.rc_work;
            let width = (work.right - work.left) as f32;
            let height = (work.bottom - work.top) as f32;
            if width > 0.0 && height > 0.0 {
                monitors.push(Rect::new(work.left as f32, work.top as f32, width, height));
            }
        }
        1
    }

    pub(super) fn work_areas_physical() -> Vec<Rect> {
        let mut monitors: Vec<Rect> = Vec::new();
        let lparam = &mut monitors as *mut Vec<Rect> as Lparam;
        let ok = unsafe {
            EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                collect_monitor,
                lparam,
            )
        };
        if ok == 0 {
            monitors.clear();
        }
        monitors
    }
}

/// Читает файл изображения, не превышая `MAX_IMAGE_BYTES`.
///
/// Сначала проверяет размер через `metadata` и отклоняет слишком большие файлы, не
/// читая их; затем читает не более `MAX_IMAGE_BYTES + 1` байт, поэтому файл,
/// выросший после проверки, тоже будет отклонён без чтения остатка и без
/// гигантского буфера. Возвращает понятную ошибку с путём/лимитом.
pub fn read_image_file_bounded(path: &Path) -> Result<Vec<u8>, String> {
    let metadata = std::fs::metadata(path).map_err(|error| error.to_string())?;
    if metadata.len() > MAX_IMAGE_BYTES as u64 {
        return Err(format!(
            "размер файла {} байт превышает лимит {} байт",
            metadata.len(),
            MAX_IMAGE_BYTES
        ));
    }
    let file = File::open(path).map_err(|error| error.to_string())?;
    let capacity = metadata.len().min(MAX_IMAGE_BYTES as u64) as usize;
    let mut bytes = Vec::with_capacity(capacity);
    let mut limited = file.take(MAX_IMAGE_BYTES as u64 + 1);
    limited
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(format!(
            "размер файла {} байт превышает лимит {} байт",
            bytes.len(),
            MAX_IMAGE_BYTES
        ));
    }
    Ok(bytes)
}

/// Ищет уже открытую вкладку с тем же файлом.
///
/// Сравнивает пути через [`paths_refer_to_same_file`]: точный путь, канонические
/// пути (чтобы `dir\.\file.gridmap` совпадал с уже открытым `dir\file.gridmap`)
/// и регистронезависимо на Windows (`DIR\FILE.GRIDMAP` совпадает с `dir\file.gridmap`).
#[must_use]
pub fn find_open_tab(tabs: &TabSet, path: &Path) -> Option<TabId> {
    tabs.tabs()
        .iter()
        .find(|tab| {
            tab.current_path
                .as_ref()
                .is_some_and(|open| paths_refer_to_same_file(open, path))
        })
        .map(|tab| tab.tab_id)
}

/// Канонический идентификатор пути для сравнения файлов.
///
/// Для существующего файла — `canonicalize`; для ещё не созданного — канонизация
/// родительской папки (или `.`) плюс имя файла. `None`, если у пути нет имени или
/// родитель недоступен.
#[must_use]
pub fn path_identity(path: &Path) -> Option<PathBuf> {
    if let Ok(canonical) = std::fs::canonicalize(path) {
        return Some(canonical);
    }
    let name = path.file_name()?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let canonical_parent = std::fs::canonicalize(parent).ok()?;
    Some(canonical_parent.join(name))
}

/// Указывают ли два пути на один и тот же файл.
///
/// Учитывает точное совпадение, канонизацию существующего файла или
/// существующей родительской папки и регистронезависимое сравнение путей на
/// Windows (включая кириллицу).
#[must_use]
pub fn paths_refer_to_same_file(a: &Path, b: &Path) -> bool {
    if a == b || same_path_ignoring_case(a, b) {
        return true;
    }
    match (path_identity(a), path_identity(b)) {
        (Some(left), Some(right)) => left == right || same_path_ignoring_case(&left, &right),
        _ => false,
    }
}

#[cfg(target_os = "windows")]
fn same_path_ignoring_case(a: &Path, b: &Path) -> bool {
    let mut left = a.components();
    let mut right = b.components();
    loop {
        match (left.next(), right.next()) {
            (None, None) => return true,
            (Some(left_part), Some(right_part)) => {
                if left_part.as_os_str().to_string_lossy().to_lowercase()
                    != right_part.as_os_str().to_string_lossy().to_lowercase()
                {
                    return false;
                }
            }
            _ => return false,
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn same_path_ignoring_case(_a: &Path, _b: &Path) -> bool {
    false
}

/// Открывает папку или выделяет файл в системном файловом менеджере.
///
/// Windows: `explorer.exe <папка>` или `explorer.exe /select,"<файл>"`;
/// macOS: `open` / `open -R`; Unix: `xdg-open` (для файла — его папка).
pub fn open_in_file_manager(path: &Path, select: bool) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut command = std::process::Command::new("explorer.exe");
        if select {
            command.raw_arg(format!("/select,\"{}\"", path.display()));
        } else {
            command.arg(path);
        }
        command
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
    #[cfg(target_os = "macos")]
    {
        let mut command = std::process::Command::new("open");
        if select {
            command.arg("-R");
        }
        command
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let target = if select {
            path.parent().unwrap_or(path)
        } else {
            path
        };
        std::process::Command::new("xdg-open")
            .arg(target)
            .spawn()
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}
