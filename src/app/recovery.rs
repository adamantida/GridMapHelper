//! Снимки несохранённых вкладок для восстановления после аварийного закрытия.
//!
//! Снимок пишется в формате вкладки (`tab.format`): валидный `.gridmap` v1 (JSON)
//! или v2 (сигнатура `GRIDMAP\0` + CBOR), рядом — прежний JSON-манифест с
//! идентификатором, заголовком, прежним путём и временем сохранения. Поля
//! манифеста не меняются, поэтому старые v1-снимки и манифесты остаются
//! совместимыми, а чтение само определяет формат по сигнатуре. Снимки пишутся
//! только для грязных вкладок не чаще раза в [`RECOVERY_INTERVAL`] (20 с), а
//! удаляются после сохранения вкладки, её чистого закрытия или отказа от
//! восстановления. Файлы пользователя при восстановлении не перезаписываются:
//! вкладка открывается грязной с прежним путём и сохраняется только явной
//! командой «Сохранить».
//!
//! В нативном приложении запись снимков выполняется в фоновом потоке
//! ([`RecoveryManager::tick_async`]) с коалесингом по вкладке: UI-поток только
//! ставит задачу, а сериализация `.gridmap`, проверка и `sync_all` идут в воркере.
//! Неизменившиеся вкладки повторно не перезаписываются. Синхронные функции
//! (`write_recovery_snapshot`, `RecoveryManager::tick`) оставлены для тестов.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::hash::{Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::assets::AssetStore;
use crate::geometry::Camera;
use crate::model::TabId;
use crate::persistence::{
    FileFormat, LoadError, ProjectFile, ProjectFileV2, read_project_file, validate_project_file,
    validate_project_file_v2,
};

use super::files::write_file_atomic as write_file_atomic_with_parents;
use super::tab::AtlasTab;
use super::tabs::TabSet;

/// Период автосохранения снимков грязных вкладок.
pub const RECOVERY_INTERVAL: Duration = Duration::from_secs(20);
/// Суффикс файла манифеста снимка.
const MANIFEST_SUFFIX: &str = ".recovery.json";
/// Расширение файла снимка `.gridmap`.
const SNAPSHOT_EXTENSION: &str = "gridmap";

/// Запись о сохранённом снимке восстановления.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryEntry {
    /// Идентификатор снимка (стабилен для вкладки в пределах запуска).
    pub id: String,
    /// Заголовок атласа на момент снимка.
    pub title: String,
    /// Прежний путь файла пользователя, если вкладка была сохранена в файл.
    pub source_path: Option<PathBuf>,
    /// Время снимка в ISO-8601 UTC.
    pub saved_at: String,
    /// Полный путь к файлу снимка `.gridmap`.
    pub recovery_file: PathBuf,
}

/// Решение пользователя по диалогу восстановления несохранённых атласов.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RecoveryChoice {
    /// Пользователь ещё не сделал выбор (диалог остаётся открытым).
    #[default]
    None,
    /// Восстановить все перечисленные вкладки.
    Restore,
    /// Отказаться от восстановления и удалить снимки.
    Discard,
}

/// Ошибка записи/чтения снимка восстановления.
#[derive(Debug, Error)]
pub enum RecoveryError {
    /// Ошибка файловой системы.
    #[error("ошибка файловой системы: {0}")]
    Io(#[from] io::Error),
    /// Ошибка сериализации/валидации `.gridmap` или его чтения.
    #[error("ошибка снимка .gridmap: {0}")]
    Project(#[from] LoadError),
    /// Ошибка сериализации манифеста.
    #[error("ошибка манифеста восстановления: {0}")]
    Manifest(#[from] serde_json::Error),
}

impl RecoveryError {
    /// Транзиентная ли ошибка: снимок/манифест не удаляются и попытка повторяется
    /// (например, файл занят другим процессом или нет места на диске).
    /// Ошибки разбора/валидации (`false`) означают повреждённые данные — их можно
    /// чистить. Сюда же относятся ошибки CBOR (`CborDecode`, `TrailingCborData`,
    /// `InvalidMagic`) и ассетов v2 (`ImageDecode`, `AssetHashMismatch`,
    /// `AssetIdMismatch`, `AssetMediaTypeMismatch`, `AssetTooLarge`, `UnusedAsset`):
    /// это повреждённый снимок, а не временная ошибка ввода-вывода.
    #[must_use]
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Io(error) => error.kind() != io::ErrorKind::NotFound,
            Self::Project(LoadError::IoRead { source, .. } | LoadError::IoWrite { source, .. }) => {
                !matches!(
                    source.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::InvalidData
                )
            }
            Self::Project(_) | Self::Manifest(_) => false,
        }
    }
}

/// Манифест снимка (JSON рядом с `.gridmap`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecoveryManifest {
    id: String,
    title: String,
    #[serde(default)]
    source_path: Option<PathBuf>,
    saved_at: String,
    recovery_file: String,
}

enum LoadIssue {
    /// Манифест исчез (NotFound) — можно просто пропустить.
    Missing,
    /// Битый JSON/некорректные поля/имя — данные можно чистить.
    Corrupt,
    /// Транзиентная ошибка чтения — файлы не трогаем.
    Transient,
}

enum SnapshotIssue {
    Missing,
    Corrupt,
    Transient,
}

/// Идентификатор снимка вкладки в текущем процессе.
#[must_use]
pub fn recovery_id(tab_id: TabId) -> String {
    format!("tab-{}-{}", tab_id.get(), std::process::id())
}

/// Записывает снимок вкладки синхронно: валидный `.gridmap` + манифест.
///
/// Снимок атомарный: сначала `.gridmap`, затем манифест; при ошибке записи
/// манифеста новый снимок удаляется только если манифеста ещё не было (старый
/// снимок/манифест не уничтожаются). `saved_at` — текущее время UTC.
pub fn write_recovery_snapshot(
    dir: &Path,
    tab_id: TabId,
    tab: &AtlasTab,
) -> Result<RecoveryEntry, RecoveryError> {
    let title = tab.display_title();
    let prepared = prepare_snapshot(
        &tab.project,
        &tab.assets,
        tab.camera,
        title,
        tab.current_path.as_deref(),
        tab.format,
    )?;
    write_prepared(dir, tab_id, prepared, title, tab.current_path.as_deref())
}

/// Перечисляет валидные снимки в `dir` (полная проверка `.gridmap`).
///
/// Невалидные манифесты и снимки пропускаются и удаляются; транзиентные
/// I/O-ошибки (файл занят/нет доступа) не приводят к удалению — запись просто
/// пропускается до следующего раза.
#[must_use]
pub fn list_recovery_entries(dir: &Path) -> Vec<RecoveryEntry> {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut manifests = Vec::new();
    let mut snapshot_files = Vec::new();
    for item in read_dir.flatten() {
        let path = item.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if name.ends_with(MANIFEST_SUFFIX) {
            manifests.push(path);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some(SNAPSHOT_EXTENSION) {
            snapshot_files.push(path);
        }
    }
    let mut entries = Vec::new();
    let mut referenced: HashSet<PathBuf> = HashSet::new();
    for manifest_file in manifests {
        let id_from_name = manifest_id_from_path(&manifest_file);
        match load_manifest(dir, &manifest_file) {
            Ok(manifest) => {
                let snapshot_path = dir.join(&manifest.recovery_file);
                match read_project_file(&snapshot_path) {
                    Ok(_) => {
                        let _ = referenced.insert(snapshot_path.clone());
                        entries.push(manifest_entry(&manifest, snapshot_path));
                    }
                    Err(error) => match classify_snapshot_error(&error) {
                        SnapshotIssue::Missing | SnapshotIssue::Corrupt => {
                            let _ = fs::remove_file(&manifest_file);
                            let _ = fs::remove_file(&snapshot_path);
                        }
                        SnapshotIssue::Transient => {
                            let _ = referenced.insert(snapshot_path);
                        }
                    },
                }
            }
            Err(LoadIssue::Corrupt) | Err(LoadIssue::Missing) => {
                let _ = fs::remove_file(&manifest_file);
                if let Some(id) = id_from_name {
                    let _ = fs::remove_file(dir.join(format!("{id}.{SNAPSHOT_EXTENSION}")));
                }
            }
            Err(LoadIssue::Transient) => {
                if let Some(id) = id_from_name {
                    let _ = referenced.insert(dir.join(format!("{id}.{SNAPSHOT_EXTENSION}")));
                }
            }
        }
    }
    for snapshot in snapshot_files {
        if !referenced.contains(&snapshot) {
            let _ = fs::remove_file(&snapshot);
        }
    }
    sort_entries(&mut entries);
    entries
}

/// Перечисляет снимки по манифестам без чтения/валидации `.gridmap` (лёгкий
/// старт приложения).
///
/// Проверяется только существование файла снимка; содержимое `.gridmap`
/// валидируется лениво в [`restore_tab_from_entry`]. Битые манифесты и
/// отсутствующие снимки чистятся, транзиентные I/O-ошибки не удаляют данные.
#[must_use]
pub fn list_recovery_entries_lazy(dir: &Path) -> Vec<RecoveryEntry> {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for item in read_dir.flatten() {
        let path = item.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if !name.ends_with(MANIFEST_SUFFIX) {
            continue;
        }
        let id_from_name = manifest_id_from_path(&path);
        match load_manifest(dir, &path) {
            Ok(manifest) => {
                let snapshot_path = dir.join(&manifest.recovery_file);
                match fs::metadata(&snapshot_path) {
                    Ok(metadata) if metadata.is_file() => {
                        entries.push(manifest_entry(&manifest, snapshot_path));
                    }
                    Ok(_) => {
                        let _ = fs::remove_file(&path);
                    }
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {
                        let _ = fs::remove_file(&path);
                    }
                    Err(_) => {}
                }
            }
            Err(LoadIssue::Corrupt) | Err(LoadIssue::Missing) => {
                let _ = fs::remove_file(&path);
                if let Some(id) = id_from_name {
                    let _ = fs::remove_file(dir.join(format!("{id}.{SNAPSHOT_EXTENSION}")));
                }
            }
            Err(LoadIssue::Transient) => {}
        }
    }
    sort_entries(&mut entries);
    entries
}

/// Удаляет снимок и его манифест; возвращает `true`, если что-то было удалено.
pub fn remove_recovery(dir: &Path, id: &str) -> bool {
    if !is_valid_id(id) {
        return false;
    }
    let manifest_removed = fs::remove_file(manifest_path(dir, id)).is_ok();
    let snapshot_removed = fs::remove_file(dir.join(format!("{id}.{SNAPSHOT_EXTENSION}"))).is_ok();
    manifest_removed || snapshot_removed
}

/// Восстанавливает вкладку из снимка.
///
/// Вкладка возвращается грязной (`dirty() == true`) с прежним `current_path`, чтобы
/// файл пользователя не перезаписался без явной команды «Сохранить». `tab_id`
/// возвращаемой вкладки — временный `TabId(0)`; приложение заменяет его id из
/// `TabSet` при добавлении вкладки. Формат вкладки берётся из
/// `LoadedProject::format`: снимок v1
/// восстанавливается как JSON v1, снимок v2 — как CBOR v2. Файлы снимка не
/// удаляются: при транзиентной ошибке вызывающий может повторить попытку, а
/// повреждённые данные чистит сам.
pub fn restore_tab_from_entry(entry: &RecoveryEntry) -> Result<AtlasTab, RecoveryError> {
    let loaded = read_project_file(&entry.recovery_file)?;
    let mut tab = AtlasTab::with_project_format(TabId(0), loaded.project, loaded.format);
    tab.assets = loaded.assets;
    if let Some(viewport) = loaded.viewport {
        tab.camera = Camera::from_viewport(&viewport);
    }
    tab.current_path = entry.source_path.clone();
    // Базовый снимок намеренно отличается от проекта: вкладка считается грязной
    // до явного сохранения, даже если история пуста.
    let mut baseline = tab.project.clone();
    baseline.title = format!("{}\u{0}recovery", baseline.title);
    tab.saved_snapshot = Some(baseline);
    Ok(tab)
}

struct RecoveryJob {
    tab_id: TabId,
    seq: u64,
    project: crate::model::Project,
    assets: AssetStore,
    camera: Camera,
    title: String,
    source_path: Option<PathBuf>,
    format: FileFormat,
}

enum RecoveryCommand {
    Write(Box<RecoveryJob>),
    Flush(Sender<()>),
    Shutdown,
}

#[derive(Default)]
struct WorkerState {
    next_seq: u64,
    latest_seq: HashMap<TabId, u64>,
}

struct WorkerShared {
    dir: PathBuf,
    state: Mutex<WorkerState>,
    /// Сериализует файловые операции воркера и синхронное удаление снимков вкладок.
    file_lock: Mutex<()>,
}

/// Менеджер автосохранения снимков и удаления снимков вкладок.
pub struct RecoveryManager {
    dir: PathBuf,
    last_snapshot: Option<Instant>,
    shared: Arc<WorkerShared>,
    command_tx: Option<Sender<RecoveryCommand>>,
    worker: Option<JoinHandle<()>>,
    error_tx: Sender<RecoveryError>,
    error_rx: Receiver<RecoveryError>,
    local_errors: Vec<RecoveryError>,
}

impl std::fmt::Debug for RecoveryManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecoveryManager")
            .field("dir", &self.dir)
            .field("last_snapshot", &self.last_snapshot)
            .finish()
    }
}

impl RecoveryManager {
    /// Создаёт менеджер для папки снимков `dir` (фоновый поток запускается
    /// лениво при первом [`Self::tick_async`]).
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        let dir = dir.into();
        let shared = Arc::new(WorkerShared {
            dir: dir.clone(),
            state: Mutex::new(WorkerState::default()),
            file_lock: Mutex::new(()),
        });
        let (error_tx, error_rx) = mpsc::channel();
        Self {
            dir,
            last_snapshot: None,
            shared,
            command_tx: None,
            worker: None,
            error_tx,
            error_rx,
            local_errors: Vec::new(),
        }
    }

    /// Папка снимков.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Момент последнего периодического снимка (если он уже был).
    #[must_use]
    pub fn last_snapshot_at(&self) -> Option<Instant> {
        self.last_snapshot
    }

    /// Когда наступит следующий периодический снимок.
    #[must_use]
    pub fn next_due(&self) -> Option<Instant> {
        self.last_snapshot.map(|last| last + RECOVERY_INTERVAL)
    }

    /// Сбрасывает таймер, чтобы следующий тик сделал снимок сразу.
    pub fn reset_timer(&mut self) {
        self.last_snapshot = None;
    }

    /// Периодический синхронный тик по явному времени `now` (для тестов): пишет
    /// снимки грязных вкладок не чаще раза в [`RECOVERY_INTERVAL`] и удаляет
    /// снимки чистых. Ошибки накапливаются до [`Self::drain_errors`].
    pub fn tick(&mut self, now: Instant, tabs: &TabSet) -> usize {
        if let Some(last) = self.last_snapshot
            && now.saturating_duration_since(last) < RECOVERY_INTERVAL
        {
            return 0;
        }
        self.last_snapshot = Some(now);
        self.snapshot_dirty_tabs_collect(tabs)
    }

    /// Периодический фоновый тик: ставит в очередь снимки грязных вкладок
    /// (коалесинг по вкладке — запись выполняет только последняя задача), удаляет
    /// снимки чистых вкладок. Возвращает число поставленных в очередь вкладок.
    pub fn tick_async(&mut self, now: Instant, tabs: &TabSet) -> usize {
        if let Some(last) = self.last_snapshot
            && now.saturating_duration_since(last) < RECOVERY_INTERVAL
        {
            return 0;
        }
        self.last_snapshot = Some(now);
        if !self.ensure_worker() {
            return self.snapshot_dirty_tabs_collect(tabs);
        }
        let mut queued = 0;
        for tab in tabs.tabs() {
            if tab.dirty() {
                if self.enqueue_tab(tab) {
                    queued += 1;
                }
            } else {
                let _ = self.remove_for_tab(tab.tab_id);
            }
        }
        queued
    }

    /// Безусловно пишет снимки всех грязных вкладок и удаляет снимки чистых
    /// синхронно; возвращает число успешно записанных.
    pub fn snapshot_dirty_tabs(&self, tabs: &TabSet) -> usize {
        let mut written = 0;
        for tab in tabs.tabs() {
            if tab.dirty() {
                if write_recovery_snapshot(&self.dir, tab.tab_id, tab).is_ok() {
                    written += 1;
                }
            } else {
                let _ = remove_recovery(&self.dir, &recovery_id(tab.tab_id));
            }
        }
        written
    }

    fn snapshot_dirty_tabs_collect(&mut self, tabs: &TabSet) -> usize {
        let mut written = 0;
        for tab in tabs.tabs() {
            if tab.dirty() {
                match write_recovery_snapshot(&self.dir, tab.tab_id, tab) {
                    Ok(_) => written += 1,
                    Err(error) => self.local_errors.push(error),
                }
            } else {
                let _ = remove_recovery(&self.dir, &recovery_id(tab.tab_id));
            }
        }
        written
    }

    /// Удаляет снимок вкладки (после сохранения, закрытия или отказа).
    ///
    /// Инвалидирует ещё не выполненные фоновые задачи этой вкладки и дожидается
    /// завершения уже идущей записи, чтобы снимок не «воскрес» после удаления.
    pub fn remove_for_tab(&mut self, tab_id: TabId) -> bool {
        {
            let mut state = lock_state(&self.shared.state);
            state.next_seq = state.next_seq.wrapping_add(1);
            let seq = state.next_seq;
            state.latest_seq.insert(tab_id, seq);
        }
        let _guard = lock_file(&self.shared.file_lock);
        remove_recovery(&self.dir, &recovery_id(tab_id))
    }

    /// Список валидных снимков с полной проверкой `.gridmap`.
    #[must_use]
    pub fn list(&self) -> Vec<RecoveryEntry> {
        list_recovery_entries(&self.dir)
    }

    /// Список снимков по манифестам без чтения `.gridmap` (лёгкий старт).
    #[must_use]
    pub fn list_lazy(&self) -> Vec<RecoveryEntry> {
        list_recovery_entries_lazy(&self.dir)
    }

    /// Удаляет снимок по идентификатору.
    pub fn remove_entry(&mut self, id: &str) -> bool {
        remove_recovery(&self.dir, id)
    }

    /// Ждёт завершения всех ранее поставленных фоновых задач записи.
    pub fn flush(&mut self) {
        if let Some(tx) = &self.command_tx {
            let (ack_tx, ack_rx) = mpsc::channel();
            if tx.send(RecoveryCommand::Flush(ack_tx)).is_ok() {
                let _ = ack_rx.recv();
            }
        }
    }

    /// Забирает накопленные ошибки записи снимков (фоновые и синхронные).
    pub fn drain_errors(&mut self) -> Vec<RecoveryError> {
        let mut errors = std::mem::take(&mut self.local_errors);
        while let Ok(error) = self.error_rx.try_recv() {
            errors.push(error);
        }
        errors
    }

    fn ensure_worker(&mut self) -> bool {
        if self.command_tx.is_some() {
            return true;
        }
        let (tx, rx) = mpsc::channel::<RecoveryCommand>();
        let shared = Arc::clone(&self.shared);
        let error_tx = self.error_tx.clone();
        let worker = thread::Builder::new()
            .name("gridmap-recovery".to_owned())
            .spawn(move || worker_loop(&rx, &shared, &error_tx));
        match worker {
            Ok(handle) => {
                self.command_tx = Some(tx);
                self.worker = Some(handle);
                true
            }
            Err(error) => {
                self.local_errors.push(RecoveryError::Io(error));
                false
            }
        }
    }

    fn enqueue_tab(&mut self, tab: &AtlasTab) -> bool {
        let Some(tx) = self.command_tx.as_ref() else {
            return false;
        };
        let seq = {
            let mut state = lock_state(&self.shared.state);
            state.next_seq = state.next_seq.wrapping_add(1);
            let seq = state.next_seq;
            state.latest_seq.insert(tab.tab_id, seq);
            seq
        };
        let job = RecoveryJob {
            tab_id: tab.tab_id,
            seq,
            project: tab.project.clone(),
            assets: tab.assets.clone(),
            camera: tab.camera,
            title: tab.display_title().to_owned(),
            source_path: tab.current_path.clone(),
            format: tab.format,
        };
        match tx.send(RecoveryCommand::Write(Box::new(job))) {
            Ok(()) => true,
            Err(_) => {
                self.local_errors.push(RecoveryError::Io(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "фоновый поток recovery остановлен",
                )));
                false
            }
        }
    }
}

impl Drop for RecoveryManager {
    fn drop(&mut self) {
        if let Some(tx) = self.command_tx.take() {
            let _ = tx.send(RecoveryCommand::Shutdown);
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn worker_loop(
    rx: &Receiver<RecoveryCommand>,
    shared: &WorkerShared,
    error_tx: &Sender<RecoveryError>,
) {
    let mut last_hashes: HashMap<TabId, SnapshotKey> = HashMap::new();
    while let Ok(command) = rx.recv() {
        match command {
            RecoveryCommand::Write(job) => {
                if !is_latest(shared, job.tab_id, job.seq) {
                    continue;
                }
                let prepared = prepare_snapshot(
                    &job.project,
                    &job.assets,
                    job.camera,
                    &job.title,
                    job.source_path.as_deref(),
                    job.format,
                );
                let prepared = match prepared {
                    Ok(value) => value,
                    Err(error) => {
                        let _ = error_tx.send(error);
                        continue;
                    }
                };
                let key = SnapshotKey {
                    hash: prepared.hash,
                    format: prepared.format,
                };
                let id = recovery_id(job.tab_id);
                let snapshot_file = shared.dir.join(format!("{id}.{SNAPSHOT_EXTENSION}"));
                let manifest_file = manifest_path(&shared.dir, &id);
                if is_unchanged(
                    &last_hashes,
                    job.tab_id,
                    key,
                    &snapshot_file,
                    &manifest_file,
                ) {
                    continue;
                }
                let _guard = lock_file(&shared.file_lock);
                if !is_latest(shared, job.tab_id, job.seq) {
                    continue;
                }
                if is_unchanged(
                    &last_hashes,
                    job.tab_id,
                    key,
                    &snapshot_file,
                    &manifest_file,
                ) {
                    continue;
                }
                match write_prepared(
                    &shared.dir,
                    job.tab_id,
                    prepared,
                    &job.title,
                    job.source_path.as_deref(),
                ) {
                    Ok(_) => {
                        let _ = last_hashes.insert(job.tab_id, key);
                    }
                    Err(error) => {
                        let _ = error_tx.send(error);
                    }
                }
            }
            RecoveryCommand::Flush(ack) => {
                let _ = ack.send(());
            }
            RecoveryCommand::Shutdown => break,
        }
    }
}

fn is_latest(shared: &WorkerShared, tab_id: TabId, seq: u64) -> bool {
    let state = lock_state(&shared.state);
    state.latest_seq.get(&tab_id) == Some(&seq)
}

/// Ключ неизменности снимка: хэш логического содержимого (не зависит от
/// кодировки и `savedAt`) и формат, в котором снимок должен лежать на диске.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SnapshotKey {
    hash: u64,
    format: FileFormat,
}

fn is_unchanged(
    last_hashes: &HashMap<TabId, SnapshotKey>,
    tab_id: TabId,
    key: SnapshotKey,
    snapshot_file: &Path,
    manifest_file: &Path,
) -> bool {
    last_hashes.get(&tab_id) == Some(&key) && snapshot_file.is_file() && manifest_file.is_file()
}

fn lock_state(mutex: &Mutex<WorkerState>) -> MutexGuard<'_, WorkerState> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn lock_file(mutex: &Mutex<()>) -> MutexGuard<'_, ()> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Подготовленный к записи снимок: байты в формате вкладки, время снимка,
/// хэш коалесинга и формат.
struct PreparedSnapshot {
    bytes: Vec<u8>,
    saved_at: String,
    hash: u64,
    format: FileFormat,
}

fn prepare_snapshot(
    project: &crate::model::Project,
    assets: &AssetStore,
    camera: Camera,
    title: &str,
    source_path: Option<&Path>,
    format: FileFormat,
) -> Result<PreparedSnapshot, RecoveryError> {
    let viewport = Some(camera.to_viewport());
    // `savedAt` меняется при каждой записи; для сравнения «не изменилось» хэшируем
    // логическое содержимое DTO v1 без него. Это представление не зависит от
    // кодировки (JSON v1 или CBOR v2), поэтому один и тот же проект даёт один хэш.
    let mut hash_file = ProjectFile::from_domain(project, assets, viewport)?;
    validate_project_file(&hash_file)?;
    let v1_saved_at = hash_file.saved_at.clone();
    hash_file.saved_at.clear();
    let mut hasher = DefaultHasher::new();
    serde_json::to_string(&hash_file)?.hash(&mut hasher);
    title.hash(&mut hasher);
    source_path.hash(&mut hasher);
    let hash = hasher.finish();
    let (bytes, saved_at) = match format {
        FileFormat::V1Json => {
            hash_file.saved_at = v1_saved_at;
            let mut json = serde_json::to_string_pretty(&hash_file)?;
            json.push('\n');
            (json.into_bytes(), hash_file.saved_at)
        }
        FileFormat::V2Cbor => {
            let file = ProjectFileV2::from_domain(project, assets, viewport)?;
            validate_project_file_v2(&file)?;
            let saved_at = file.saved_at.clone();
            (file.encode()?, saved_at)
        }
    };
    Ok(PreparedSnapshot {
        bytes,
        saved_at,
        hash,
        format,
    })
}

fn write_prepared(
    dir: &Path,
    tab_id: TabId,
    prepared: PreparedSnapshot,
    title: &str,
    source_path: Option<&Path>,
) -> Result<RecoveryEntry, RecoveryError> {
    fs::create_dir_all(dir)?;
    let id = recovery_id(tab_id);
    let snapshot_name = format!("{id}.{SNAPSHOT_EXTENSION}");
    let recovery_file = dir.join(&snapshot_name);
    let saved_at = prepared.saved_at;
    // Байты уже полностью сериализованы и проверены в формате вкладки
    // (v1 — pretty JSON с завершающим `\n`, v2 — сигнатура + CBOR); запись
    // атомарная: временный файл рядом → sync_all → rename.
    write_file_atomic_with_parents(&recovery_file, &prepared.bytes)?;
    let entry = RecoveryEntry {
        id: id.clone(),
        title: title.to_owned(),
        source_path: source_path.map(Path::to_path_buf),
        saved_at: saved_at.clone(),
        recovery_file: recovery_file.clone(),
    };
    let manifest = RecoveryManifest {
        id: id.clone(),
        title: entry.title.clone(),
        source_path: entry.source_path.clone(),
        saved_at,
        recovery_file: snapshot_name,
    };
    let mut manifest_json = serde_json::to_string_pretty(&manifest)?;
    manifest_json.push('\n');
    let manifest_file = manifest_path(dir, &entry.id);
    let manifest_existed = manifest_file.exists();
    if let Err(error) = write_file_atomic_with_parents(&manifest_file, manifest_json.as_bytes()) {
        // F2: если манифеста ещё не было, недописанный снимок не нужен; при
        // существующем старом манифесте новый валидный снимок сохраняется, чтобы
        // не уничтожить предыдущий снимок из-за ошибки записи манифеста.
        if !manifest_existed {
            let _ = fs::remove_file(&recovery_file);
        }
        return Err(RecoveryError::Io(error));
    }
    Ok(entry)
}

fn manifest_path(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}{MANIFEST_SUFFIX}"))
}

fn manifest_id_from_path(manifest_file: &Path) -> Option<String> {
    manifest_file
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_suffix(MANIFEST_SUFFIX))
        .filter(|id| is_valid_id(id))
        .map(str::to_owned)
}

fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn is_safe_file_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('/') && !name.contains('\\') && !name.contains("..")
}

fn load_manifest(dir: &Path, manifest_file: &Path) -> Result<RecoveryManifest, LoadIssue> {
    let text = match fs::read_to_string(manifest_file) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(LoadIssue::Missing),
        Err(error) if error.kind() == io::ErrorKind::InvalidData => return Err(LoadIssue::Corrupt),
        Err(_) => return Err(LoadIssue::Transient),
    };
    let manifest: RecoveryManifest = serde_json::from_str(&text).map_err(|_| LoadIssue::Corrupt)?;
    if !is_valid_id(&manifest.id) || !is_safe_file_name(&manifest.recovery_file) {
        return Err(LoadIssue::Corrupt);
    }
    if manifest.recovery_file != format!("{}.{SNAPSHOT_EXTENSION}", manifest.id) {
        return Err(LoadIssue::Corrupt);
    }
    if manifest_file != manifest_path(dir, &manifest.id) {
        return Err(LoadIssue::Corrupt);
    }
    Ok(manifest)
}

fn manifest_entry(manifest: &RecoveryManifest, recovery_file: PathBuf) -> RecoveryEntry {
    RecoveryEntry {
        id: manifest.id.clone(),
        title: manifest.title.clone(),
        source_path: manifest.source_path.clone(),
        saved_at: manifest.saved_at.clone(),
        recovery_file,
    }
}

fn classify_snapshot_error(error: &LoadError) -> SnapshotIssue {
    match error {
        LoadError::IoRead { source, .. } => match source.kind() {
            io::ErrorKind::NotFound => SnapshotIssue::Missing,
            io::ErrorKind::InvalidData => SnapshotIssue::Corrupt,
            _ => SnapshotIssue::Transient,
        },
        _ => SnapshotIssue::Corrupt,
    }
}

fn sort_entries(entries: &mut [RecoveryEntry]) {
    entries.sort_by(|left, right| {
        left.saved_at
            .cmp(&right.saved_at)
            .then_with(|| left.id.cmp(&right.id))
    });
}
