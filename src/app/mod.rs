//! Состояние приложения и точка запуска eframe.
//!
//! `GridMapApp` связывает воедино вкладки и команды (`app`), полотно и ввод
//! (`canvas`), инспектор, калькулятор маршрутов, модальные окна (`ui`), файловые
//! операции (`persistence`, `rfd`) и фоновое AVIF-кодирование (`assets::WorkerPool`).
//! Бизнес-логика остаётся в `app::actions`/`TabSet`; шапка, тулбар и окно сохранения
//! только возвращают команды, которые применяет [`GridMapApp::apply_chrome_action`].

use std::collections::HashMap;
use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Frame, Margin, Pos2, Rect, pos2, vec2};

use crate::assets::{
    AssetStatus, DecodedImage, JobToken, PipelineEvent, WorkerPool, asset_id_for_bytes,
    encode_data_url, register_pending_image_from_bytes, sniff_image_media_type,
};
use crate::canvas::{
    CanvasOverlay, CanvasRenderState, CanvasState, DOCK_WIDTH, ExportOptions, ExportScale,
    InputOutcome, STATUS_BAR_HEIGHT, TextureCache, ZOOM_BUTTON_FACTOR, export_png, fit_atlas,
    handle_canvas_input_egui, paint_anchor_ghost, render_canvas, show_context_menu,
    show_delete_confirmation, show_empty_status_bar, show_empty_tool_dock, show_inline_editor,
    show_path_template_panel, show_status_bar, show_tool_dock, zoom_by,
};
use crate::demo;
use crate::geometry::Camera;
use crate::model::AssetId;
use crate::model::limits::{MAX_IMAGE_BYTES, MAX_LOCATIONS};
use crate::model::{
    Project, effective_group_hidden, effective_location_hidden, effective_note_hidden,
    effective_path_hidden,
};
use crate::persistence::{FileFormat, read_project_file};
use crate::theme::palette;
use crate::ui::{
    CHROME_HEIGHT, ChromeAction, ConfirmChoice, ErrorDialog, ExportDialogAction,
    InspectorDeleteRequest, InspectorState, RouteDialogState, SaveDialogAction, SaveDialogError,
    SaveDialogState, SaveError, SaveMode, SavePurpose, SearchAction, SearchUiState, TOP_BAR_HEIGHT,
    WelcomeAction, add_recent_folder, capture_modal_sizes, check_convert_target,
    check_target_not_open_elsewhere, restore_modal_sizes, save_tab_to, show_about_dialog,
    show_confirm_dialog, show_drop_overlay, show_empty_state, show_error_dialog,
    show_export_png_dialog, show_inspector_panel, show_recovery_dialog, show_resize_borders,
    show_route_calculator, show_save_dialog, show_search_palette, show_settings_dialog,
    show_shortcuts_dialog, show_toasts, show_top_bar, show_welcome_screen, window_chrome,
    window_title,
};

pub mod actions;
pub mod files;
pub mod history;
pub mod recovery;
pub mod search;
pub mod settings;
pub mod state;
pub mod tab;
pub mod tabs;

pub use actions::*;
pub use files::*;
pub use history::*;
pub use recovery::*;
pub use search::*;
pub use settings::*;
pub use state::*;
pub use tab::*;
pub use tabs::*;

/// Сколько живёт тост.
const TOAST_TTL: Duration = Duration::from_secs(4);
/// Сколько тостов показывается одновременно.
const MAX_VISIBLE_TOASTS: usize = 3;
/// Минимальный интервал между записями `settings.json` при частых изменениях
/// (перетаскивание окна/калькулятора); при закрытии настройки пишутся сразу.
const SETTINGS_SAVE_INTERVAL: Duration = Duration::from_secs(1);
/// Максимальная задержка повторной попытки записи настроек после ошибки.
const SETTINGS_SAVE_MAX_BACKOFF: Duration = Duration::from_secs(30);

/// UI-флаги оболочки, не относящиеся к домену.
#[derive(Debug, Clone, PartialEq)]
pub struct AppUiState {
    /// Правая панель инспектора видима.
    pub inspector_open: bool,
    /// Окно калькулятора маршрутов открыто.
    pub route_calculator_open: bool,
    /// Справочное окно «Горячие клавиши» открыто.
    pub shortcuts_open: bool,
    /// Окно «О программе» открыто.
    pub about_open: bool,
    /// Показывать скрытые объекты полупрозрачно («Вид → Показать скрытые»).
    pub show_hidden: bool,
    /// Показывать имена точек рядом с маркерами («Вид → Имена точек»).
    pub show_anchor_names: bool,
    /// Открыта палитра поиска (`Ctrl+F`).
    pub search_open: bool,
    /// Открыто окно настроек («Файл → Настройки…»).
    pub settings_open: bool,
    /// Открыто окно экспорта PNG («Файл → Экспорт PNG…»).
    pub export_open: bool,
    /// Окно развёрнуто (для иконки «развернуть/восстановить»).
    pub maximized: bool,
    /// Прогресс AVIF активной вкладки `(завершено, всего)` для тулбара.
    pub encoding: Option<(usize, usize)>,
}

impl Default for AppUiState {
    fn default() -> Self {
        Self {
            inspector_open: true,
            route_calculator_open: false,
            shortcuts_open: false,
            about_open: false,
            show_hidden: false,
            show_anchor_names: true,
            search_open: false,
            settings_open: false,
            export_open: false,
            maximized: false,
            encoding: None,
        }
    }
}

/// Глобальные горячие клавиши приложения, перехваченные в кадре.
///
/// `take_global_shortcuts` извлекает и потребляет эти события из `ctx.input`,
/// поэтому обработчик полотна не получает их повторно.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GlobalShortcuts {
    /// `Ctrl+S` — открыть окно сохранения (всегда, даже при фокусе в поле ввода).
    pub save: bool,
    /// `Ctrl+O` — открыть диалог выбора файла `.gridmap`.
    pub open: bool,
    /// `Ctrl+N` — создать новую пустую вкладку.
    pub new_tab: bool,
}

impl GlobalShortcuts {
    /// Не найдено ни одной глобальной горячей клавиши.
    #[must_use]
    pub fn is_empty(self) -> bool {
        !(self.save || self.open || self.new_tab)
    }
}

/// Извлекает глобальные `Ctrl+S` / `Ctrl+O` / `Ctrl+N` из событий кадра.
///
/// Срабатывает независимо от фокуса в текстовом поле, инспекторе или
/// inline-редакторе: события этих сочетаний потребляются из `ctx.input` (с
/// `Ctrl`/`Cmd`, без `Alt`). Остальные события не затрагиваются.
#[must_use]
pub fn take_global_shortcuts(ctx: &egui::Context) -> GlobalShortcuts {
    let mut shortcuts = GlobalShortcuts::default();
    ctx.input_mut(|input| {
        input.events.retain(|event| {
            let egui::Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } = event
            else {
                return true;
            };
            if !(modifiers.command || modifiers.ctrl) || modifiers.alt {
                return true;
            }
            match key {
                egui::Key::S => {
                    shortcuts.save = true;
                    false
                }
                egui::Key::O => {
                    shortcuts.open = true;
                    false
                }
                egui::Key::N => {
                    shortcuts.new_tab = true;
                    false
                }
                _ => true,
            }
        });
    });
    shortcuts
}

/// Прогресс фонового AVIF-кодирования вкладки (счётчики пула воркеров).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EncodingProgress {
    /// Сколько задач уже завершено в текущем поколении вкладки.
    pub completed: usize,
    /// Сколько задач поставлено в очередь в текущем поколении вкладки.
    pub total: usize,
}

/// Полноценное приложение «Атлас Мастера».
///
/// Поля публичны, чтобы QA мог проверять сценарии без окна: `GridMapApp::default()`
/// (и `new_headless()`) создаёт приложение с пустым стартом — без открытых вкладок,
/// пустым кэшем текстур и собственным пулом воркеров (отдельным от пула
/// декодирования `TextureCache`); демо-вкладку можно открыть `open_demo_tab()` или
/// получить старый старт через `new_headless_with_demo()`.
pub struct GridMapApp {
    /// Открытые вкладки.
    pub tabs: TabSet,
    /// Общий LRU-кэш текстур (ключ `(TabId, AssetId)`).
    pub textures: TextureCache,
    /// Кэшированная текстура иконки приложения 24 px из `assets/icon.png`.
    /// В headless-режиме может отсутствовать.
    pub app_icon: Option<egui::TextureHandle>,
    /// Состояние инспектора (свёрнутые секции, черновики полей).
    pub inspector: InspectorState,
    /// Окно калькулятора маршрутов; `None` — закрыто.
    pub route_dialog: Option<RouteDialogState>,
    /// Состояния калькулятора неактивных вкладок (активная хранится в `route_dialog`):
    /// переключение вкладок сохраняет выбранный маршрут и его подсветку.
    pub route_dialogs: HashMap<TabId, RouteDialogState>,
    /// Ожидающее подтверждение закрытия вкладки/окна.
    pub confirm: Option<ConfirmDialog>,
    /// Модальное окно ошибки.
    pub error: Option<ErrorDialog>,
    /// Модальное окно «Сохранить атлас».
    pub save_dialog: SaveDialogState,
    /// Состояние ввода активной вкладки (черновик пути, меню, захват, удаление).
    pub canvas: CanvasState,
    /// Пул фоновых AVIF-задач приложения.
    pub worker_pool: WorkerPool,
    /// UI-флаги оболочки.
    pub ui: AppUiState,
    /// Настройки приложения (`settings.json`): окно, калькулятор, модалки,
    /// шаблоны путей и качество AVIF.
    pub settings: AppSettings,
    /// Менеджер снимков несохранённых вкладок (автосохранение каждые 20 с).
    pub recovery: RecoveryManager,
    /// Снимки, ожидающие решения пользователя в диалоге восстановления при старте.
    pub recovery_prompt: Option<Vec<RecoveryEntry>>,
    /// Внутренний буфер обмена объектов (на сессию приложения, между вкладками).
    pub clipboard: ObjectClipboard,
    /// Счётчик вставок из буфера: смещение вставки `24 * (paste_seq + 1)` мировых px.
    pub paste_seq: u32,
    /// Состояние палитры поиска.
    pub search_ui: SearchUiState,
    /// Выбранный масштаб экспорта PNG.
    pub export_scale: ExportScale,
    /// Путь к `settings.json`; `None` в headless-режиме (без чтения/записи диска).
    pub settings_path: Option<PathBuf>,
    /// Автоматически делать периодические снимки recovery в `begin_frame`
    /// (включено в нативном приложении; в headless-тестах можно включить вручную).
    pub auto_recovery: bool,
    /// Последний известный прогресс кодирования по вкладкам.
    pub encoding: HashMap<TabId, EncodingProgress>,
    /// Недавние папки сохранения текущей сессии.
    pub recent_folders: Vec<PathBuf>,
    /// Активные тосты.
    pub toasts: Vec<Toast>,
    /// Действие, выполняемое после успешного сохранения из подтверждения закрытия.
    pub pending_after_save: Option<ConfirmAction>,
    /// Отложенные импорты изображений: токен задачи декодирования → параметры
    /// будущей локации (локация добавляется по событию `Decoded`).
    pub pending_imports: HashMap<JobToken, PendingImport>,
    /// Пользователь подтвердил выход — окно нужно закрыть.
    pub exit_requested: bool,
    /// Последняя известная область полотна (для команд зума/«Вписать» из меню).
    pub last_viewport: Rect,
    toast_until: Vec<Instant>,
    last_window_title: String,
    /// Headless-режим (тесты/`Default`): не трогает реальные файлы настроек и recovery.
    headless: bool,
    settings_dirty: bool,
    last_settings_save: Option<Instant>,
    settings_save_backoff: Duration,
    settings_error_reported: bool,
    window_clamp_pending: Option<WindowState>,
    /// Отложенное центрирование камеры после перехода из поиска, когда размер
    /// итогового viewport (с открытым инспектором) станет известен в следующем кадре.
    pending_search_focus: Option<[f32; 2]>,
}

impl Default for GridMapApp {
    fn default() -> Self {
        Self::new_headless()
    }
}

impl GridMapApp {
    /// Создаёт приложение без окна с пустым стартом: ни одной открытой вкладки
    /// (в центральной области будет экран приветствия), инспектор открыт.
    #[must_use]
    pub fn new_headless() -> Self {
        let mut app = Self {
            tabs: TabSet::new(),
            textures: TextureCache::new(),
            app_icon: None,
            inspector: InspectorState::default(),
            route_dialog: None,
            route_dialogs: HashMap::new(),
            confirm: None,
            error: None,
            save_dialog: SaveDialogState::default(),
            canvas: CanvasState::new(),
            worker_pool: WorkerPool::new(),
            ui: AppUiState::default(),
            settings: AppSettings::default(),
            recovery: RecoveryManager::new(inert_headless_recovery_dir()),
            recovery_prompt: None,
            clipboard: ObjectClipboard::default(),
            paste_seq: 0,
            search_ui: SearchUiState::default(),
            export_scale: ExportScale::default(),
            settings_path: None,
            auto_recovery: false,
            encoding: HashMap::new(),
            recent_folders: Vec::new(),
            toasts: Vec::new(),
            pending_after_save: None,
            pending_imports: HashMap::new(),
            exit_requested: false,
            last_viewport: Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 700.0)),
            toast_until: Vec::new(),
            last_window_title: String::new(),
            headless: true,
            settings_dirty: false,
            last_settings_save: None,
            settings_save_backoff: SETTINGS_SAVE_INTERVAL,
            settings_error_reported: false,
            window_clamp_pending: None,
            pending_search_focus: None,
        };
        app.sync_canvas_from_settings();
        app
    }

    /// Создаёт приложение без окна со старым стартом: демо-вкладка «Земли Семи
    /// Ветров» уже открыта и активна (удобно для тестов и сценариев с демо).
    #[must_use]
    pub fn new_headless_with_demo() -> Self {
        let mut app = Self::new_headless();
        let _ = app.open_demo_tab();
        app
    }

    fn new(cc: &eframe::CreationContext<'_>, mut settings: AppSettings) -> Self {
        crate::theme::apply(&cc.egui_ctx);
        configure_style(&cc.egui_ctx);
        let mut app = Self::new_headless();
        app.headless = false;
        app.auto_recovery = true;
        app.app_icon = load_app_icon(&cc.egui_ctx);
        settings.normalize();
        app.window_clamp_pending = settings.window;
        app.settings = settings;
        app.settings_path = Some(settings_path());
        app.recovery = RecoveryManager::new(recovery_dir());
        restore_modal_sizes(&cc.egui_ctx, &app.settings.modal_sizes);
        app.sync_canvas_from_settings();
        // Снимки прошлого запуска: показываем диалог восстановления, если они есть.
        let _ = app.load_recovery_prompt();
        app
    }

    /// Проверяет снимки восстановления при старте: заполняет `recovery_prompt`,
    /// если есть снимки. Читает только манифесты (лёгкий старт); содержимое
    /// `.gridmap` валидируется лениво при восстановлении. Возвращает число снимков.
    pub fn load_recovery_prompt(&mut self) -> usize {
        let entries = self.recovery.list_lazy();
        let count = entries.len();
        self.recovery_prompt = if entries.is_empty() {
            None
        } else {
            Some(entries)
        };
        count
    }

    /// Забирает ошибки фоновой/синхронной записи снимков восстановления и
    /// показывает их пользователю тостом (не чаще одного тоста на ошибку).
    fn poll_recovery_errors(&mut self) {
        let errors = self.recovery.drain_errors();
        for error in errors {
            self.push_toast(Toast::alert(format!(
                "Не удалось сохранить снимок восстановления: {error}"
            )));
        }
    }

    /// Синхронизирует runtime-зеркало полотна (`CanvasState`) с настройками и
    /// UI-флагами: `show_hidden`, `path_templates`, `selected_path_template`.
    fn sync_canvas_from_settings(&mut self) {
        self.canvas.show_hidden = self.ui.show_hidden;
        self.canvas.path_templates = self.settings.path_templates;
        self.canvas.selected_path_template = self.settings.selected_template_index();
    }

    /// Сбрасывает состояние ввода полотна, сохраняя зеркало шаблонов и `show_hidden`.
    fn reset_canvas(&mut self) {
        self.canvas = CanvasState::new();
        self.pending_search_focus = None;
        self.sync_canvas_from_settings();
    }

    // ------------------------------------------------------------------
    // Команды оболочки
    // ------------------------------------------------------------------

    /// Применяет команду шапки окна или тулбара.
    pub fn apply_chrome_action(&mut self, ctx: &egui::Context, action: ChromeAction) {
        if self.canvas.pending_delete.is_some()
            && !matches!(
                action,
                ChromeAction::None | ChromeAction::Minimize | ChromeAction::ToggleMaximize
            )
        {
            // Подтверждение удаления — модальный шаг: не даём открыть поверх него
            // окно сохранения или выполнить другую команду, которая может изменить
            // проект либо перехватить ввод.
            return;
        }
        match action {
            ChromeAction::None => {}
            ChromeAction::NewProject => self.new_tab(),
            ChromeAction::ActivateTab(tab_id) => self.activate_tab(tab_id),
            ChromeAction::CloseTab(tab_id) => self.request_close_tab(ctx, tab_id),
            ChromeAction::OpenProject => self.open_project_dialog(ctx),
            ChromeAction::ImportImages => self.import_images_dialog(ctx),
            ChromeAction::Save => {
                self.pending_after_save = None;
                self.open_save_dialog();
            }
            ChromeAction::ConvertToCbor => self.open_convert_dialog(),
            ChromeAction::Exit => self.request_exit(ctx),
            ChromeAction::Minimize => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
            ChromeAction::ToggleMaximize => {
                let next = !self.ui.maximized;
                self.ui.maximized = next;
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(next));
            }
            ChromeAction::Undo => self.undo_active(),
            ChromeAction::Redo => self.redo_active(),
            ChromeAction::ZoomIn => {
                if let Some(tab) = self.tabs.active_mut() {
                    zoom_by(tab, self.last_viewport, ZOOM_BUTTON_FACTOR);
                }
            }
            ChromeAction::ZoomOut => {
                if let Some(tab) = self.tabs.active_mut() {
                    zoom_by(tab, self.last_viewport, 1.0 / ZOOM_BUTTON_FACTOR);
                }
            }
            ChromeAction::Fit => {
                if let Some(tab) = self.tabs.active_mut() {
                    fit_atlas(tab, self.last_viewport);
                }
            }
            ChromeAction::ToggleInspector => {
                if self.ui.inspector_open
                    && let Some(tab) = self.tabs.active_mut()
                {
                    self.inspector.commit_pending(tab);
                }
                self.ui.inspector_open = !self.ui.inspector_open;
            }
            ChromeAction::ToggleRouteCalculator => self.toggle_route_calculator(),
            ChromeAction::OpenProjectsFolder => self.open_projects_folder(),
            ChromeAction::RevealCurrentFile => self.reveal_current_file(),
            ChromeAction::CopyPath => self.copy_current_path(ctx),
            ChromeAction::Shortcuts => self.ui.shortcuts_open = true,
            ChromeAction::About => self.ui.about_open = true,
            ChromeAction::OpenSearch => self.open_search(),
            ChromeAction::ExportPng => self.open_export_dialog(),
            ChromeAction::OpenSettings => {
                self.ui.settings_open = true;
            }
            ChromeAction::ToggleShowHidden => self.toggle_show_hidden(),
            ChromeAction::ToggleAnchorNames => {
                self.ui.show_anchor_names = !self.ui.show_anchor_names;
            }
        }
        ctx.request_repaint();
    }

    /// Создаёт новую пустую вкладку «Новый атлас» и делает её активной.
    pub fn new_tab(&mut self) {
        let from = self.tabs.active_id();
        if let Some(tab) = self.tabs.active_mut() {
            self.inspector.commit_pending(tab);
        }
        let new_id = self.tabs.new_tab();
        self.reset_canvas();
        self.switch_route_dialog(from, Some(new_id));
    }

    /// Открывает демо-атлас «Земли Семи Ветров» в новой вкладке и делает её активной.
    ///
    /// Возвращает `TabId` новой вкладки. Камера и ассеты берутся из `demo::demo_tab`,
    /// состояние ввода полотна сбрасывается с сохранением настроек (шаблоны/ghost).
    pub fn open_demo_tab(&mut self) -> TabId {
        if let Some(tab) = self.tabs.active_mut() {
            self.inspector.commit_pending(tab);
        }
        let from = self.tabs.active_id();
        let tab_id = self.tabs.new_tab();
        if let Some(active) = self.tabs.active_mut() {
            *active = demo::demo_tab(tab_id);
        }
        self.reset_canvas();
        self.switch_route_dialog(from, Some(tab_id));
        tab_id
    }

    /// Переключает активную вкладку, фиксируя черновик инспектора прежней вкладки.
    pub fn activate_tab(&mut self, tab_id: TabId) {
        if self.tabs.active_id() == Some(tab_id) || self.tabs.index_of(tab_id).is_none() {
            return;
        }
        if let Some(current) = self.tabs.active_mut() {
            self.inspector.commit_pending(current);
        }
        let from = self.tabs.active_id();
        if self.tabs.activate(tab_id) {
            self.reset_canvas();
            self.switch_route_dialog(from, Some(tab_id));
        }
    }

    /// Запрашивает закрытие вкладки: чистую закрывает сразу, для грязной показывает
    /// подтверждение с кнопками «Сохранить…», «Закрыть без сохранения», «Отмена».
    pub fn request_close_tab(&mut self, ctx: &egui::Context, tab_id: TabId) {
        if self.tabs.index_of(tab_id).is_none() {
            return;
        }
        let was_active = self.tabs.active_id() == Some(tab_id);
        // Черновик инспектора должен стать частью проекта/history до проверки dirty;
        // это касается и закрываемой фоновой вкладки.
        if let Some(tab) = self.tabs.get_mut(tab_id) {
            self.inspector.commit_pending(tab);
        }
        match self.tabs.close_tab(tab_id) {
            CloseTabOutcome::Closed => self.after_tab_closed(tab_id, was_active),
            CloseTabOutcome::NeedsConfirmation(dialog) => {
                self.confirm = Some(dialog);
            }
            CloseTabOutcome::NotFound => {}
        }
        ctx.request_repaint();
    }

    fn after_tab_closed(&mut self, tab_id: TabId, was_active: bool) {
        self.textures.clear_tab(tab_id);
        self.worker_pool.cancel_tab(tab_id);
        let _ = self.encoding.remove(&tab_id);
        self.pending_imports.retain(|job, _| job.tab_id != tab_id);
        self.inspector.remove_tab(tab_id);
        let _ = self.route_dialogs.remove(&tab_id);
        // Закрытая вкладка (чистая или с отказом от сохранения) больше не
        // восстанавливается: её снимок удаляется.
        self.recovery.remove_for_tab(tab_id);
        if was_active {
            // Состояние закрытой активной вкладки больше не нужно; ниже восстановим
            // сессию калькулятора новой активной вкладки.
            self.route_dialog = None;
        }
        if self.tabs.is_empty() {
            // Последняя вкладка закрыта — пустой старт с экраном приветствия.
            // Калькулятор и его сессии/подсветка закрываются вместе с последней вкладкой.
            self.close_route_dialog();
            self.reset_canvas();
        } else if was_active {
            self.reset_canvas();
            self.restore_route_dialog_for_active();
        }
        self.push_toast(Toast::info("Вкладка закрыта"));
    }

    /// Фиксирует незавершённые черновики инспектора всех открытых вкладок.
    ///
    /// Вызывается перед проверкой `dirty` при закрытии окна: набранный в инспекторе
    /// текст становится частью проекта и истории, поэтому грязная вкладка попадает
    /// в список подтверждения, а чистый проект с одним лишь черновиком — тоже.
    fn commit_inspector_drafts(&mut self) {
        let tab_ids: Vec<TabId> = self.tabs.tabs().iter().map(|tab| tab.tab_id).collect();
        for tab_id in tab_ids {
            if let Some(tab) = self.tabs.get_mut(tab_id) {
                self.inspector.commit_pending(tab);
            }
        }
    }

    /// Запрос закрытия окна («Выход», крестик окна, системное закрытие).
    ///
    /// Если есть грязные вкладки — показывает подтверждение со списком их названий;
    /// иначе помечает приложение на выход и отправляет `ViewportCommand::Close`.
    pub fn request_exit(&mut self, ctx: &egui::Context) {
        if self.exit_requested {
            return;
        }
        // Сначала фиксируем черновики инспектора (включая активную вкладку), чтобы
        // введённый текст не потерялся при закрытии окна без подтверждения.
        self.commit_inspector_drafts();
        if let Some(dialog) = self.tabs.request_close_window() {
            self.confirm = Some(dialog);
        } else {
            self.begin_exit(ctx);
        }
        ctx.request_repaint();
    }

    fn begin_exit(&mut self, ctx: &egui::Context) {
        self.exit_requested = true;
        let tab_ids: Vec<TabId> = self.tabs.tabs().iter().map(|tab| tab.tab_id).collect();
        for tab_id in tab_ids {
            self.worker_pool.cancel_tab(tab_id);
            // Освобождаем состояние инспектора и текстуры миниатюр закрываемых вкладок.
            self.inspector.remove_tab(tab_id);
            // Чистое закрытие окна: снимки вкладок текущей сессии больше не нужны.
            self.recovery.remove_for_tab(tab_id);
        }
        self.encoding.clear();
        self.pending_imports.clear();
        self.route_dialogs.clear();
        self.textures.clear();
        self.save_dialog.close();
        self.persist_settings_now();
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// Применяет выбор пользователя в диалоге подтверждения закрытия.
    pub fn resolve_confirm(&mut self, ctx: &egui::Context, choice: ConfirmChoice) {
        let Some(dialog) = self.confirm.take() else {
            return;
        };
        match choice {
            ConfirmChoice::Cancel => {}
            ConfirmChoice::Confirm => match dialog.action {
                ConfirmAction::CloseTab(tab_id) => {
                    let was_active = self.tabs.active_id() == Some(tab_id);
                    if self.tabs.force_close_tab(tab_id) {
                        self.after_tab_closed(tab_id, was_active);
                    }
                }
                ConfirmAction::CloseWindow { .. } => self.begin_exit(ctx),
            },
            ConfirmChoice::Save => match dialog.action {
                ConfirmAction::CloseTab(tab_id) => {
                    if self.tabs.index_of(tab_id).is_some() {
                        if self.tabs.active_id() != Some(tab_id) {
                            if let Some(current) = self.tabs.active_mut() {
                                self.inspector.commit_pending(current);
                            }
                            let from = self.tabs.active_id();
                            self.tabs.activate(tab_id);
                            self.reset_canvas();
                            self.switch_route_dialog(from, Some(tab_id));
                        }
                        self.pending_after_save = Some(ConfirmAction::CloseTab(tab_id));
                        self.open_save_dialog();
                    }
                }
                ConfirmAction::CloseWindow { dirty_titles } => {
                    // «Сохранить активную…»: если активная вкладка чистая, сохраняем
                    // первую грязную (активная при этом становится ею).
                    if let Some(current) = self.tabs.active_mut() {
                        self.inspector.commit_pending(current);
                    }
                    let target = if self.tabs.active().is_some_and(|tab| tab.dirty()) {
                        self.tabs.active_id()
                    } else {
                        self.tabs.dirty_tabs().first().map(|tab| tab.tab_id)
                    };
                    let from = self.tabs.active_id();
                    if let Some(tab_id) = target
                        && self.tabs.active_id() != Some(tab_id)
                        && self.tabs.activate(tab_id)
                    {
                        self.reset_canvas();
                        self.switch_route_dialog(from, Some(tab_id));
                    }
                    self.pending_after_save = Some(ConfirmAction::CloseWindow { dirty_titles });
                    self.open_save_dialog();
                }
            },
        }
        ctx.request_repaint();
    }

    /// Восстанавливает состояние калькулятора для текущей активной вкладки.
    fn restore_route_dialog_for_active(&mut self) {
        if !self.ui.route_calculator_open {
            self.route_dialog = None;
            return;
        }
        let Some(active_id) = self.tabs.active_id() else {
            self.route_dialog = None;
            return;
        };
        let state = self.route_dialogs.remove(&active_id).unwrap_or_default();
        self.route_dialog = Some(self.route_state_with_saved_geometry(state));
    }

    /// Применяет сохранённую геометрию калькулятора к новому состоянию окна.
    fn route_state_with_saved_geometry(&self, mut state: RouteDialogState) -> RouteDialogState {
        if let Some(rect) = self.settings.calculator
            && state.last_rect.is_none()
            && state.restore_pos.is_none()
            && state.restore_size.is_none()
        {
            state.restore_pos = Some([rect.x, rect.y]);
            state.restore_size = Some([rect.width, rect.height]);
        }
        state
    }

    /// Запоминает состояние калькулятора покидаемой вкладки и восстанавливает
    /// состояние новой активной вкладки. Подсветка маршрута остаётся на вкладке и
    /// соответствует восстановленному выбору маршрута.
    fn switch_route_dialog(&mut self, from: Option<TabId>, to: Option<TabId>) {
        if from == to {
            return;
        }
        if let Some(from_id) = from
            && let Some(state) = self.route_dialog.take()
        {
            let _ = self.route_dialogs.insert(from_id, state);
        }
        if let Some(to_id) = to {
            if self.ui.route_calculator_open {
                let state = self.route_dialogs.remove(&to_id).unwrap_or_default();
                self.route_dialog = Some(self.route_state_with_saved_geometry(state));
            } else {
                let _ = self.route_dialogs.remove(&to_id);
                self.route_dialog = None;
            }
        } else {
            self.route_dialog = None;
        }
    }

    /// Полностью закрывает калькулятор: удаляет сессии всех вкладок и снимает
    /// подсветку маршрута на всех вкладках.
    fn close_route_dialog(&mut self) {
        self.route_dialog = None;
        self.ui.route_calculator_open = false;
        self.route_dialogs.clear();
        self.clear_all_route_highlights();
    }

    fn clear_all_route_highlights(&mut self) {
        let tab_ids: Vec<TabId> = self.tabs.tabs().iter().map(|tab| tab.tab_id).collect();
        for tab_id in tab_ids {
            if let Some(tab) = self.tabs.get_mut(tab_id) {
                tab.clear_route_highlight();
            }
        }
    }

    /// Переключает плавающее окно калькулятора маршрутов.
    pub fn toggle_route_calculator(&mut self) {
        if self.tabs.active().is_none() {
            if self.ui.route_calculator_open {
                self.close_route_dialog();
            }
            return;
        }
        if self.ui.route_calculator_open || self.route_dialog.is_some() {
            self.close_route_dialog();
        } else {
            self.ui.route_calculator_open = true;
            let active_id = self.tabs.active_id();
            let state = active_id
                .and_then(|tab_id| self.route_dialogs.remove(&tab_id))
                .unwrap_or_default();
            self.route_dialog = Some(self.route_state_with_saved_geometry(state));
        }
    }

    /// Отменяет последнее действие активной вкладки (с фиксацией черновика инспектора).
    pub fn undo_active(&mut self) {
        let Self {
            tabs,
            inspector,
            canvas,
            ui,
            settings,
            ..
        } = self;
        if let Some(tab) = tabs.active_mut() {
            let committed = inspector.commit_pending(tab);
            // Отмена во время inline-редактирования: сначала отменяем черновик
            // inline (не коммитим его скрыто), затем отменяем предыдущее действие.
            let cancelled_inline = if tab.inline_edit.is_some() {
                cancel_inline_edit(tab)
            } else {
                false
            };
            let undone = tab.undo();
            if committed || cancelled_inline || undone {
                *canvas = CanvasState::new();
                canvas.show_hidden = ui.show_hidden;
                canvas.path_templates = settings.path_templates;
                canvas.selected_path_template = settings.selected_template_index();
            }
        }
    }

    /// Повторяет отменённое действие активной вкладки.
    pub fn redo_active(&mut self) {
        let Self {
            tabs,
            inspector,
            canvas,
            ui,
            settings,
            ..
        } = self;
        if let Some(tab) = tabs.active_mut() {
            let committed = inspector.commit_pending(tab);
            // Повтор во время inline-редактирования: отменяем черновик inline, чтобы
            // он не закоммитился скрыто при потере фокуса, затем выполняем redo.
            let cancelled_inline = if tab.inline_edit.is_some() {
                cancel_inline_edit(tab)
            } else {
                false
            };
            let redone = tab.redo();
            if committed || cancelled_inline || redone {
                *canvas = CanvasState::new();
                canvas.show_hidden = ui.show_hidden;
                canvas.path_templates = settings.path_templates;
                canvas.selected_path_template = settings.selected_template_index();
            }
        }
    }

    // ------------------------------------------------------------------
    // Сохранение
    // ------------------------------------------------------------------

    /// Открывает модальное окно «Сохранить атлас» для активной вкладки.
    pub fn open_save_dialog(&mut self) {
        self.open_save_dialog_for(SavePurpose::Save);
    }

    /// Открывает окно явной конвертации активной v1-вкладки в новый файл CBOR.
    ///
    /// Аналог [`Self::open_save_dialog`], но только для вкладки в формате
    /// [`FileFormat::V1Json`]; для v2-вкладки или без активной вкладки ничего не
    /// делает. Фиксирует черновик инспектора и заполняет recent/other_open_paths/
    /// pending_imports/progress.
    pub fn open_convert_dialog(&mut self) {
        let Some(tab) = self.tabs.active() else {
            return;
        };
        if tab.format != FileFormat::V1Json {
            return;
        }
        self.pending_after_save = None;
        self.open_save_dialog_for(SavePurpose::ConvertV1ToCbor);
    }

    fn open_save_dialog_for(&mut self, purpose: SavePurpose) {
        let Some(active_id) = self.tabs.active_id() else {
            return;
        };
        let pending_count = self
            .pending_imports
            .values()
            .filter(|pending| pending.tab_id == active_id)
            .count();
        let other_open_paths: Vec<PathBuf> = self
            .tabs
            .tabs()
            .iter()
            .filter(|other| other.tab_id != active_id)
            .filter_map(|other| other.current_path.clone())
            .collect();
        let Self {
            tabs,
            inspector,
            save_dialog,
            recent_folders,
            encoding,
            ..
        } = self;
        let Some(tab) = tabs.active_mut() else {
            return;
        };
        inspector.commit_pending(tab);
        let progress = encoding_status_for(tab, encoding);
        match purpose {
            SavePurpose::Save => save_dialog.open_for(tab, recent_folders.as_slice(), progress),
            SavePurpose::ConvertV1ToCbor => {
                save_dialog.open_convert_for(tab, recent_folders.as_slice(), progress);
            }
        }
        save_dialog.other_open_paths = other_open_paths;
        save_dialog.pending_imports = pending_count;
    }

    /// Применяет результат окна сохранения: отмена, успешная запись или inline-ошибка.
    pub fn handle_save_action(&mut self, ctx: &egui::Context, action: SaveDialogAction) {
        match action {
            SaveDialogAction::None => {}
            SaveDialogAction::Cancel => {
                self.merge_recent_folders();
                self.save_dialog.close();
                self.pending_after_save = None;
            }
            SaveDialogAction::Save {
                tab_id,
                target,
                title,
            } => {
                let converting = self.save_dialog.purpose == SavePurpose::ConvertV1ToCbor;
                let mut target = target;
                if converting {
                    // Явная конвертация всегда пишет CBOR v2 в новый файл.
                    target.format = FileFormat::V2Cbor;
                }
                // Пока вкладка ещё декодирует импортированные изображения, запись
                // невозможна: новые локации появились бы уже после сохранения.
                if self
                    .pending_imports
                    .values()
                    .any(|pending| pending.tab_id == tab_id)
                {
                    self.save_dialog.error = Some(SaveDialogError::ImportInProgress.message());
                    self.save_dialog.overwrite_pending = false;
                    ctx.request_repaint();
                    return;
                }
                // При конвертации нельзя писать в исходный файл v1 (в том числе
                // с другим регистром/написанием пути на Windows).
                if converting {
                    let convert_check = self
                        .tabs
                        .get(tab_id)
                        .map(|tab| check_convert_target(&target, tab));
                    if let Some(Err(error)) = convert_check {
                        self.save_dialog.error = Some(error.message());
                        self.save_dialog.overwrite_pending = false;
                        ctx.request_repaint();
                        return;
                    }
                }
                // Файл, уже открытый в другой вкладке, перезаписывать нельзя.
                if let Err(error) = check_target_not_open_elsewhere(&target, tab_id, &self.tabs) {
                    self.save_dialog.error = Some(error.message());
                    self.save_dialog.overwrite_pending = false;
                    ctx.request_repaint();
                    return;
                }
                let result: Option<Result<(), SaveError>> = {
                    let Self {
                        tabs, inspector, ..
                    } = self;
                    // Строго по tab_id: никогда не сохраняем чужую/активную вкладку
                    // вместо той, для которой открыто окно сохранения.
                    match tabs.get_mut(tab_id) {
                        Some(tab) => {
                            inspector.commit_pending(tab);
                            Some(save_tab_to(tab, &target, &title))
                        }
                        None => None,
                    }
                };
                let Some(result) = result else {
                    self.merge_recent_folders();
                    self.save_dialog.close();
                    self.pending_after_save = None;
                    self.push_toast(Toast::alert("Вкладка для сохранения больше не открыта"));
                    ctx.request_repaint();
                    return;
                };
                match result {
                    Ok(()) => {
                        self.merge_recent_folders();
                        // Атлас сохранён — снимок восстановления этой вкладки больше не нужен.
                        self.recovery.remove_for_tab(tab_id);
                        let mode = target.mode;
                        let path = target.path.clone();
                        let pending = self.pending_after_save.take();
                        self.save_dialog.close();
                        if (mode == SaveMode::NewFile || converting)
                            && let Some(folder) = path
                                .parent()
                                .filter(|parent| !parent.as_os_str().is_empty())
                        {
                            add_recent_folder(&mut self.recent_folders, folder.to_path_buf());
                        }
                        let name = path
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_else(|| path.display().to_string());
                        let toast = if converting {
                            Toast::success(format!("Атлас переведён в формат CBOR: {name}"))
                        } else {
                            Toast::success(format!("Атлас сохранён: {name}"))
                        };
                        self.push_toast(toast);
                        match pending {
                            Some(ConfirmAction::CloseTab(id)) => {
                                let was_active = self.tabs.active_id() == Some(id);
                                if self.tabs.force_close_tab(id) {
                                    self.after_tab_closed(id, was_active);
                                }
                            }
                            Some(ConfirmAction::CloseWindow { .. }) => {
                                // После сохранения одной вкладки пересчитываем оставшиеся
                                // грязные: окно закрывается только когда их не осталось
                                // или пользователь явно подтвердил закрытие без сохранения.
                                if let Some(dialog) = self.tabs.request_close_window() {
                                    self.confirm = Some(dialog);
                                } else {
                                    self.begin_exit(ctx);
                                }
                            }
                            None => {}
                        }
                    }
                    Err(error) => {
                        self.save_dialog.error = Some(error.message_for(if converting {
                            SavePurpose::ConvertV1ToCbor
                        } else {
                            SavePurpose::Save
                        }));
                        self.save_dialog.overwrite_pending = false;
                    }
                }
            }
        }
        ctx.request_repaint();
    }

    fn merge_recent_folders(&mut self) {
        let recent = self.save_dialog.recent_folders.clone();
        for folder in recent.into_iter().rev() {
            add_recent_folder(&mut self.recent_folders, folder);
        }
    }

    // ------------------------------------------------------------------
    // Файловые операции
    // ------------------------------------------------------------------

    /// «Файл → Открыть…»: выбор `.gridmap` и открытие его новой вкладкой.
    pub fn open_project_dialog(&mut self, ctx: &egui::Context) {
        let start = self
            .tabs
            .active()
            .and_then(|tab| tab.current_path.as_ref())
            .and_then(|path| path.parent().map(FsPath::to_path_buf));
        let mut dialog = rfd::FileDialog::new()
            .add_filter("Атлас Мастера (*.gridmap)", &["gridmap"])
            .set_title("Открыть атлас");
        if let Some(directory) = start {
            dialog = dialog.set_directory(directory);
        }
        if let Some(path) = dialog.pick_file() {
            let _ = self.open_project_from_path(ctx, path);
        }
    }

    /// Открывает `.gridmap` из `path`, добавляя вкладку (или активируя уже открытую).
    ///
    /// Ошибка чтения показывается в `self.error`, существующие вкладки не меняются.
    pub fn open_project_from_path(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
    ) -> Result<TabId, String> {
        if let Some(existing) = find_open_tab(&self.tabs, &path) {
            self.activate_tab(existing);
            self.push_toast(Toast::info("Вкладка уже открыта"));
            ctx.request_repaint();
            return Ok(existing);
        }
        match read_project_file(&path) {
            Ok(loaded) => {
                if let Some(current) = self.tabs.active_mut() {
                    self.inspector.commit_pending(current);
                }
                let title = loaded.project.title.clone();
                let viewport = loaded.viewport;
                let format = loaded.format;
                // Если у файла нет viewport, «Вписать» считает по итоговой области
                // полотна: с учётом открытого инспектора (как в jump_to_search_target).
                let window_rect = ctx.content_rect();
                let fit_rect = if window_rect.is_positive() {
                    canvas_viewport_rect(
                        window_rect,
                        self.ui.inspector_open && self.canvas.pending_delete.is_none(),
                    )
                } else {
                    self.last_viewport
                };
                let from = self.tabs.active_id();
                let tab_id =
                    self.tabs
                        .open_project(loaded.project, loaded.assets, path.clone(), format);
                if let Some(tab) = self.tabs.get_mut(tab_id) {
                    match viewport {
                        Some(viewport) => tab.camera = Camera::from_viewport(&viewport),
                        None => {
                            fit_atlas(tab, fit_rect);
                        }
                    }
                }
                self.canvas = CanvasState::new();
                self.sync_canvas_from_settings();
                self.switch_route_dialog(from, Some(tab_id));
                let label = if title.trim().is_empty() {
                    path.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.display().to_string())
                } else {
                    title
                };
                self.push_toast(Toast::success(format!("Атлас «{label}» открыт")));
                if format == FileFormat::V1Json {
                    self.push_toast(Toast::info(
                        "Атлас открыт в формате v1 (JSON). Перевести его в формат CBOR можно через меню «Файл» — «Перевести в формат CBOR…».",
                    ));
                }
                ctx.request_repaint();
                Ok(tab_id)
            }
            Err(error) => {
                let message = format!("Не удалось открыть атлас «{}»: {error}", path.display());
                self.error = Some(
                    ErrorDialog::new(
                        "Не удалось открыть атлас",
                        "Файл не удалось прочитать или он повреждён. Открытые вкладки не изменены.",
                    )
                    .with_details(error.to_string()),
                );
                ctx.request_repaint();
                Err(message)
            }
        }
    }

    /// «Загрузить» / «Добавить изображение»: выбор изображений и фоновый импорт в
    /// активную вкладку. Декодирование и AVIF-кодирование идут в `WorkerPool`;
    /// локации добавляются по мере готовности (`poll_worker_events`).
    pub fn import_images_dialog(&mut self, ctx: &egui::Context) {
        let Some(paths) = rfd::FileDialog::new()
            .add_filter(
                "Изображения (PNG, JPEG, WebP, GIF, BMP, SVG, AVIF)",
                &["png", "jpg", "jpeg", "webp", "gif", "bmp", "svg", "avif"],
            )
            .set_title("Добавить изображения в атлас")
            .pick_files()
        else {
            return;
        };
        let report = self.import_image_files(&paths);
        self.report_import_result(ctx, report);
    }

    /// Показывает итог регистрации файлов для фонового импорта: ошибки — модальным
    /// окном, успешную постановку в очередь — тостом.
    fn report_import_result(&mut self, ctx: &egui::Context, report: ImportReport) {
        if report.has_errors() {
            self.error = Some(
                ErrorDialog::new(
                    "Не удалось добавить изображения",
                    format!(
                        "Принято в обработку: {}. Не удалось обработать файлов: {}.",
                        report.queued,
                        report.errors.len()
                    ),
                )
                .with_details(report.errors.join("\n")),
            );
        } else if report.queued > 0 {
            self.push_toast(Toast::success(format!("Импорт запущен: {}", report.queued)));
        }
        ctx.request_repaint();
    }

    /// Обрабатывает файлы, перетащенные в окно (egui `dropped_files`).
    ///
    /// Изображения ставятся в тот же фоновый импорт, что и через «Загрузить» /
    /// «Добавить изображение»; поддерживаются PNG, JPEG, WebP, GIF, BMP, SVG, AVIF.
    /// Во время модального диалога или подтверждения удаления drop отклоняется,
    /// чтобы файл не попал в атлас под модалкой.
    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let paths: Vec<PathBuf> = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect()
        });
        if paths.is_empty() {
            return;
        }
        if self.any_modal_open() || self.canvas.pending_delete.is_some() {
            self.push_toast(Toast::alert(
                "Сначала закройте открытый диалог, затем перетащите изображения ещё раз",
            ));
            ctx.request_repaint();
            return;
        }
        if self.tabs.active().is_none() {
            self.new_tab();
        }
        let report = self.import_image_files(&paths);
        self.report_import_result(ctx, report);
    }

    /// Регистрирует файлы изображений для фонового импорта в активную вкладку.
    ///
    /// Файлы читаются ограниченно (`read_image_file_bounded`), затем каждый
    /// передаётся в [`GridMapApp::import_image_bytes_async`]; UI-поток изображения не
    /// декодирует. Если активной вкладки нет (пустой старт), первый успешно
    /// прошедший проверку файл создаёт новую пустую вкладку. Ошибки
    /// чтения/формата/лимита возвращаются в [`ImportReport`] без показа диалогов;
    /// локации появляются после `poll_worker_events`.
    pub fn import_image_files(&mut self, paths: &[PathBuf]) -> ImportReport {
        let mut report = ImportReport::default();
        for path in paths {
            let title = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Новая локация".to_owned());
            let result = match read_image_file_bounded(path) {
                Ok(bytes) => self.import_image_bytes_async(&bytes, &title).map(|_| ()),
                Err(message) => Err(message),
            };
            match result {
                Ok(()) => report.queued += 1,
                Err(message) => report.errors.push(format!("{}: {message}", path.display())),
            }
        }
        report
    }

    /// Регистрирует изображение для фонового импорта без декодирования в UI-потоке.
    ///
    /// Проверяет размер и медиатип по сигнатуре; если активной вкладки нет
    /// (пустой старт), создаёт новую пустую вкладку и продолжает импорт. Создаёт `Pending`-ассет
    /// (`register_pending_image_from_bytes`, дедупликация по SHA-256) и ставит
    /// задачу `Decode` в `WorkerPool`. Возвращает токен задачи; параметры будущей
    /// локации сохраняются в [`GridMapApp::pending_imports`]. Локация добавляется в
    /// `poll_worker_events` при получении `PipelineEvent::Decoded` (с фактическим
    /// `aspect`), после чего для не-AVIF исходника ставится `EncodeAvif`.
    pub fn import_image_bytes_async(
        &mut self,
        bytes: &[u8],
        title: &str,
    ) -> Result<JobToken, String> {
        if bytes.is_empty() {
            return Err("файл пуст".to_owned());
        }
        if bytes.len() > MAX_IMAGE_BYTES {
            return Err(format!(
                "размер файла {} байт превышает лимит {} байт",
                bytes.len(),
                MAX_IMAGE_BYTES
            ));
        }
        let media_type = sniff_image_media_type(bytes).ok_or_else(|| {
            "неподдерживаемый формат изображения (ожидаются PNG, JPEG, WebP, GIF, BMP, SVG или AVIF)"
                .to_owned()
        })?;
        let data_url = encode_data_url(media_type, bytes);
        let created_tab = self.tabs.active().is_none();
        if created_tab {
            // Пустой старт: импорт изображения создаёт новую пустую вкладку.
            self.new_tab();
            if self.ui.inspector_open {
                // Welcome-кадр не резервировал место под инспектор; центрируем
                // новую локацию по итоговой видимой области полотна.
                self.last_viewport = shrink_viewport_for_inspector(self.last_viewport);
            }
        }
        let Self {
            tabs,
            worker_pool,
            last_viewport,
            pending_imports,
            ..
        } = self;
        let tab = tabs
            .active_mut()
            .ok_or_else(|| "нет открытой вкладки".to_owned())?;
        // Дедупликация могла вернуть существующий ассет (например, из снимка Undo):
        // при откате по лимиту локаций удаляем только созданный этим импортом.
        let preexisting = tab.assets.contains_key(&asset_id_for_bytes(bytes));
        let asset_id = register_pending_image_from_bytes(&mut tab.assets, &data_url, bytes)
            .map_err(|error| format!("не удалось зарегистрировать изображение: {error}"))?;
        let location_width = 340.0_f32;
        let viewport_w = last_viewport.width().max(1.0);
        let viewport_h = last_viewport.height().max(1.0);
        let world_center = tab
            .camera
            .screen_to_world([viewport_w * 0.5, viewport_h * 0.5]);
        let queued = pending_imports
            .values()
            .filter(|pending| pending.tab_id == tab.tab_id)
            .count();
        let cascade = ((tab.project.locations.len() + queued) % 6) as f32 * 28.0;
        let x = world_center[0] - location_width * 0.5 + cascade;
        let y = world_center[1] - location_width * 0.5 + cascade;
        let title = if title.trim().is_empty() {
            "Новая локация".to_owned()
        } else {
            title.trim().to_owned()
        };
        let tab_id = tab.tab_id;
        let job = worker_pool.enqueue_decode(tab_id, Some(asset_id.clone()), data_url);
        pending_imports.insert(
            job,
            PendingImport {
                tab_id,
                asset_id,
                title,
                x,
                y,
                width: location_width,
                created_asset: !preexisting,
            },
        );
        Ok(job)
    }

    /// Применяет результат фонового декодирования изображения (`PipelineEvent::Decoded`).
    ///
    /// Обновляет размеры и превью ассета; для отложенного импорта добавляет локацию
    /// с фактическим `aspect` (одна запись истории) и после этого ставит AVIF-кодирование
    /// (для исходного AVIF ассет сразу становится `Ready` без перекодирования).
    fn apply_decoded_image(
        &mut self,
        job: JobToken,
        asset_id: &AssetId,
        image: &Arc<DecodedImage>,
        thumbnail: &Arc<DecodedImage>,
    ) {
        let aspect = if image.width > 0 && image.height > 0 {
            image.width as f32 / image.height as f32
        } else {
            1.0
        };
        let import = self.pending_imports.remove(&job);
        let had_import = import.is_some();
        // Другие отложенные импорты тех же байтов (например, два одинаковых файла в пачке).
        let other_pending_same_asset = self
            .pending_imports
            .values()
            .any(|pending| pending.tab_id == job.tab_id && pending.asset_id == *asset_id);
        if import.as_ref().is_some_and(|import| import.created_asset)
            && other_pending_same_asset
            && let Some(next_owner) = self
                .pending_imports
                .values_mut()
                .find(|pending| pending.tab_id == job.tab_id && pending.asset_id == *asset_id)
        {
            // Ответственность за удаление созданного ассета переходит к последнему
            // ожидающему импорту тех же байтов: иначе после отказов обоих импортов
            // ассет остался бы в store без ссылок.
            next_owner.created_asset = true;
        }
        let mut added = false;
        let mut error_toast: Option<Toast> = None;
        {
            let Self {
                tabs,
                worker_pool,
                encoding,
                settings,
                ..
            } = self;
            if let Some(tab) = tabs.get_mut(job.tab_id) {
                let present = if let Some(asset) = tab.assets.get_mut(asset_id) {
                    asset.width = image.width;
                    asset.height = image.height;
                    asset.thumbnail = Some(Arc::clone(thumbnail));
                    let already_avif = asset.original_data_url.starts_with("data:image/avif")
                        || asset.avif_data_url.is_some();
                    if already_avif && asset.status != AssetStatus::Ready {
                        asset.avif_data_url = Some(asset.original_data_url.clone());
                        asset.status = AssetStatus::Ready;
                    }
                    true
                } else {
                    false
                };
                if present {
                    if let Some(import) = import {
                        match add_location(
                            tab,
                            import.title.as_str(),
                            asset_id.clone(),
                            import.x,
                            import.y,
                            import.width,
                            aspect,
                        ) {
                            Some(_) => added = true,
                            None => {
                                let referenced = tab
                                    .project
                                    .locations
                                    .iter()
                                    .any(|location| &location.image == asset_id);
                                // Созданный этим импортом ассет удаляем, только если на него
                                // никто не ссылается и нет других pending-импортов тех же байтов.
                                if import.created_asset && !referenced && !other_pending_same_asset
                                {
                                    let _ = tab.assets.remove(asset_id);
                                }
                                error_toast = Some(Toast::alert(format!(
                                    "Не удалось добавить локацию «{}»: достигнут лимит локаций ({MAX_LOCATIONS})",
                                    import.title
                                )));
                            }
                        }
                    }
                    if (!had_import || added) && tab.assets.contains_key(asset_id) {
                        let tab_id = tab.tab_id;
                        if worker_pool
                            .enqueue_encode_asset(
                                tab_id,
                                asset_id,
                                &mut tab.assets,
                                settings.avif_quality_f32(),
                            )
                            .is_some()
                        {
                            // Прогресс AVIF считаем только по фактически поставленным EncodeAvif.
                            encoding.entry(tab_id).or_default().total += 1;
                        }
                    }
                } else if let Some(import) = import {
                    // Ассет уже удалён предыдущим откатом по лимиту локаций: не выходим
                    // молча, а сообщаем пользователю, что локация не добавлена.
                    error_toast = Some(Toast::alert(format!(
                        "Не удалось добавить локацию «{}»: изображение недоступно",
                        import.title
                    )));
                }
            }
        }
        if let Some(toast) = error_toast {
            self.push_toast(toast);
        }
        if added && self.tabs.active_id() == Some(job.tab_id) {
            self.canvas.clear_tool_transients();
        }
    }

    /// Синхронный blocking-хелпер импорта изображения из байтов (только для тестов).
    ///
    /// Production-путь импорта — [`GridMapApp::import_image_files`] /
    /// [`GridMapApp::import_image_bytes_async`] через фоновый `WorkerPool`; этот
    /// метод декодирует изображение в вызывающем потоке и оставлен под `#[cfg(test)]`
    /// для программных сценариев одиночного импорта в тестах.
    #[cfg(test)]
    pub fn import_image_bytes(
        &mut self,
        bytes: &[u8],
        title: &str,
    ) -> Result<crate::model::LocationId, String> {
        if bytes.is_empty() {
            return Err("файл пуст".to_owned());
        }
        if bytes.len() > MAX_IMAGE_BYTES {
            return Err(format!(
                "размер файла {} байт превышает лимит {} байт",
                bytes.len(),
                MAX_IMAGE_BYTES
            ));
        }
        let media_type = sniff_image_media_type(bytes).ok_or_else(|| {
            "неподдерживаемый формат изображения (ожидаются PNG, JPEG, WebP, GIF, BMP, SVG или AVIF)"
                .to_owned()
        })?;
        let data_url = encode_data_url(media_type, bytes);
        let Self {
            tabs,
            worker_pool,
            last_viewport,
            canvas,
            encoding,
            settings,
            ..
        } = self;
        let tab = tabs
            .active_mut()
            .ok_or_else(|| "нет открытой вкладки".to_owned())?;
        let preexisting = tab.assets.contains_key(&asset_id_for_bytes(bytes));
        let asset_id = crate::assets::insert_image_from_bytes(&mut tab.assets, &data_url, bytes)
            .map_err(|error| format!("не удалось декодировать изображение: {error}"))?;
        let (width, height) = match tab.assets.get(&asset_id) {
            Some(asset) => (asset.width, asset.height),
            None => {
                return Err("изображение не найдено в хранилище после добавления".to_owned());
            }
        };
        let aspect = if width > 0 && height > 0 {
            width as f32 / height as f32
        } else {
            1.0
        };
        let location_width = 340.0_f32;
        let location_height = location_width / aspect.max(0.05);
        let viewport_w = last_viewport.width().max(1.0);
        let viewport_h = last_viewport.height().max(1.0);
        let world_center = tab
            .camera
            .screen_to_world([viewport_w * 0.5, viewport_h * 0.5]);
        let cascade = (tab.project.locations.len() % 6) as f32 * 28.0;
        let x = world_center[0] - location_width * 0.5 + cascade;
        let y = world_center[1] - location_height * 0.5 + cascade;
        let title = if title.trim().is_empty() {
            "Новая локация"
        } else {
            title.trim()
        };
        let Some(location_id) =
            add_location(tab, title, asset_id.clone(), x, y, location_width, aspect)
        else {
            if !preexisting
                && !tab
                    .project
                    .locations
                    .iter()
                    .any(|location| location.image == asset_id)
            {
                let _ = tab.assets.remove(&asset_id);
            }
            return Err(format!(
                "Достигнут лимит локаций ({MAX_LOCATIONS}): изображение не добавлено"
            ));
        };
        let tab_id = tab.tab_id;
        if worker_pool
            .enqueue_encode_asset(
                tab_id,
                &asset_id,
                &mut tab.assets,
                settings.avif_quality_f32(),
            )
            .is_some()
        {
            encoding.entry(tab_id).or_default().total += 1;
        }
        canvas.clear_tool_transients();
        Ok(location_id)
    }

    fn open_projects_folder(&mut self) {
        let dir = projects_dir();
        if let Err(error) = std::fs::create_dir_all(&dir) {
            self.error = Some(
                ErrorDialog::new(
                    "Не удалось открыть папку проектов",
                    format!("Не удалось создать папку «{}».", dir.display()),
                )
                .with_details(error.to_string()),
            );
            return;
        }
        if let Err(message) = open_in_file_manager(&dir, false) {
            self.error = Some(
                ErrorDialog::new(
                    "Не удалось открыть папку проектов",
                    "Проводник не запустился.",
                )
                .with_details(message),
            );
        }
    }

    fn reveal_current_file(&mut self) {
        let Some(path) = self.tabs.active().and_then(|tab| tab.current_path.clone()) else {
            self.push_toast(Toast::alert("Атлас ещё не сохранён в файл"));
            return;
        };
        if !path.exists() {
            self.push_toast(Toast::alert("Файл атласа не найден на диске"));
            return;
        }
        if let Err(message) = open_in_file_manager(&path, true) {
            self.error = Some(
                ErrorDialog::new(
                    "Не удалось показать файл в проводнике",
                    "Проводник не запустился.",
                )
                .with_details(message),
            );
        }
    }

    fn copy_current_path(&mut self, ctx: &egui::Context) {
        let Some(path) = self.tabs.active().and_then(|tab| tab.current_path.clone()) else {
            self.push_toast(Toast::alert("Атлас ещё не сохранён в файл"));
            return;
        };
        ctx.copy_text(path.display().to_string());
        self.push_toast(Toast::success("Путь к файлу скопирован"));
    }

    // ------------------------------------------------------------------
    // Ввод полотна, тосты, фоновые события
    // ------------------------------------------------------------------

    /// Обрабатывает глобальные `Ctrl+S` / `Ctrl+O` / `Ctrl+N` на уровне приложения.
    ///
    /// События этих сочетаний извлекаются и потребляются из `ctx.input` до обработки
    /// полотна, поэтому работают и при фокусе в текстовом поле/инспекторе/inline-
    /// редакторе и не дублируются вводом полотна. При открытом модальном или
    /// справочном окне события потребляются, но действий нет (rfd не вызывается).
    /// Возвращает набор обнаруженных сочетаний.
    pub fn handle_global_shortcuts(&mut self, ctx: &egui::Context) -> GlobalShortcuts {
        let shortcuts = take_global_shortcuts(ctx);
        if shortcuts.is_empty() || self.any_modal_open() || self.canvas.pending_delete.is_some() {
            return shortcuts;
        }
        if let Some(tab) = self.tabs.active_mut()
            && tab.inline_edit.is_some()
        {
            // Перед файловой командой фиксируем незавершённый inline-текст.
            let _ = commit_inline_edit(tab);
        }
        if shortcuts.save {
            self.pending_after_save = None;
            self.open_save_dialog();
        } else if shortcuts.new_tab {
            self.new_tab();
        } else if shortcuts.open {
            self.open_project_dialog(ctx);
        }
        ctx.request_repaint();
        shortcuts
    }

    /// Обрабатывает намерения, возвращённые вводом полотна, меню и панелью инструментов.
    pub fn handle_input_outcome(&mut self, ctx: &egui::Context, outcome: InputOutcome) {
        if outcome.reveal_inspector {
            self.ui.inspector_open = true;
        }
        if let Some(toast) = outcome.toast {
            self.push_toast(toast);
        }
        let mut action_repaint = false;
        if !self.any_modal_open() {
            if outcome.save_requested {
                self.pending_after_save = None;
                self.open_save_dialog();
            }
            if outcome.open_requested {
                self.open_project_dialog(ctx);
            }
            if outcome.add_image_requested {
                self.import_images_dialog(ctx);
            }
            if outcome.copy_requested {
                let _ = self.copy_selection_to_clipboard();
                action_repaint = true;
            }
            if outcome.paste_requested {
                let _ = self.paste_from_clipboard();
                action_repaint = true;
            }
            if outcome.duplicate_requested {
                let _ = self.duplicate_selection_in_tab();
                action_repaint = true;
            }
            if outcome.search_requested {
                self.open_search();
                action_repaint = true;
            }
        }
        if outcome.repaint || action_repaint {
            ctx.request_repaint();
        }
    }

    // ------------------------------------------------------------------
    // Буфер обмена, поиск, экспорт, настройки и восстановление
    // ------------------------------------------------------------------

    /// Открывает палитру поиска по атласу (`Ctrl+F`, «Вид → Найти…»).
    pub fn open_search(&mut self) {
        if self.tabs.active().is_some() {
            self.ui.search_open = true;
        }
    }

    /// Копирует текущее выделение активной вкладки во внутренний буфер обмена.
    ///
    /// Сбрасывает счётчик вставок, чтобы первая вставка шла со смещением +24 px.
    pub fn copy_selection_to_clipboard(&mut self) -> bool {
        let Some(tab) = self.tabs.active() else {
            return false;
        };
        let Some(clipboard) = copy_selection(&tab.project, &tab.assets, &tab.selection) else {
            return false;
        };
        self.clipboard = clipboard;
        self.paste_seq = 0;
        self.push_toast(Toast::info("Скопировано в буфер обмена"));
        true
    }

    /// Вставляет содержимое внутреннего буфера обмена в активную вкладку со
    /// смещением `24 * (paste_seq + 1)` мировых px; каждая следующая вставка
    /// сдвигается ещё на 24 px.
    pub fn paste_from_clipboard(&mut self) -> bool {
        if self.clipboard.is_empty() {
            self.push_toast(Toast::alert("Буфер обмена пуст"));
            return false;
        }
        let clipboard = self.clipboard.clone();
        let offset = 24.0 * (self.paste_seq as f32 + 1.0);
        let result = {
            let Self {
                tabs,
                worker_pool,
                settings,
                encoding,
                ..
            } = self;
            let Some(tab) = tabs.active_mut() else {
                return false;
            };
            match paste_clipboard(tab, &clipboard, (offset, offset)) {
                Ok(selection) => {
                    tab.selection = selection;
                    enqueue_pasted_encodes(worker_pool, settings, encoding, tab);
                    Ok(())
                }
                Err(error) => Err(error),
            }
        };
        match result {
            Ok(()) => {
                self.paste_seq = self.paste_seq.saturating_add(1);
                self.push_toast(Toast::success("Вставлено из буфера обмена"));
                true
            }
            Err(error) => {
                self.push_toast(Toast::alert(format!(
                    "Не удалось вставить из буфера обмена: {error}"
                )));
                false
            }
        }
    }

    /// Дублирует текущее выделение активной вкладки со смещением +24,+24.
    pub fn duplicate_selection_in_tab(&mut self) -> bool {
        let result = {
            let Self {
                tabs,
                worker_pool,
                settings,
                encoding,
                ..
            } = self;
            let Some(tab) = tabs.active_mut() else {
                return false;
            };
            let selection = tab.selection.clone();
            match duplicate_selection(tab, &selection) {
                Ok(next) => {
                    tab.selection = next;
                    enqueue_pasted_encodes(worker_pool, settings, encoding, tab);
                    Ok(())
                }
                Err(error) => Err(error),
            }
        };
        match result {
            Ok(()) => {
                self.paste_seq = 0;
                self.push_toast(Toast::success("Выделение продублировано"));
                true
            }
            Err(error) => {
                self.push_toast(Toast::alert(format!(
                    "Не удалось продублировать выделение: {error}"
                )));
                false
            }
        }
    }

    /// Переключает показ скрытых объектов («Вид → Показать скрытые»).
    ///
    /// При выключении эффективно скрытые объекты снимаются с выбора и
    /// подсветки маршрута (они снова недоступны для выбора).
    pub fn toggle_show_hidden(&mut self) {
        self.ui.show_hidden = !self.ui.show_hidden;
        self.canvas.show_hidden = self.ui.show_hidden;
        if !self.ui.show_hidden {
            // Черновик пути/якоря от скрытого объекта не должен пережить
            // выключение ghost-режима.
            self.canvas.clear_tool_transients();
            self.pending_search_focus = None;
            let tab_ids: Vec<TabId> = self.tabs.tabs().iter().map(|tab| tab.tab_id).collect();
            for tab_id in tab_ids {
                if let Some(tab) = self.tabs.get_mut(tab_id) {
                    clear_hidden_from_tab(tab);
                }
            }
        }
    }

    /// Переход к результату поиска: центрирует камеру на объекте, выделяет его,
    /// открывает инспектор; для эффективно скрытого объекта включает показ скрытых.
    pub fn jump_to_search_target(&mut self, ctx: &egui::Context, target: SearchTarget) {
        let window_rect = ctx.content_rect();
        let viewport = if window_rect.is_positive() {
            // Инспектор открывается этим переходом — центрируем по итоговой
            // области полотна с учётом его ширины.
            canvas_viewport_rect(window_rect, true)
        } else {
            self.last_viewport
        };
        let mut deferred_focus = None;
        let hidden = {
            let Some(tab) = self.tabs.active_mut() else {
                return;
            };
            let hidden = search_target_hidden(&tab.project, &target);
            if let Some(center) = search_target_focus(ctx, &tab.project, &target) {
                let width = viewport.width().max(1.0);
                let height = viewport.height().max(1.0);
                tab.camera.x = width * 0.5 - center[0] * tab.camera.zoom;
                tab.camera.y = height * 0.5 - center[1] * tab.camera.zoom;
                if !window_rect.is_positive() {
                    // Без известного размера окна (headless) точно центрируем
                    // на следующем кадре по фактическому viewport полотна.
                    deferred_focus = Some(center);
                }
            }
            tab.selection = match target {
                SearchTarget::Location(id) => Selection::Location(id),
                SearchTarget::Note(id) => Selection::Note(id),
                SearchTarget::Path(id) => Selection::Path(id),
                SearchTarget::Group(id) => Selection::Group(id),
            };
            hidden
        };
        if hidden {
            self.ui.show_hidden = true;
            self.canvas.show_hidden = true;
        }
        self.ui.inspector_open = true;
        self.pending_search_focus = deferred_focus;
        ctx.request_repaint();
    }

    /// Открывает диалог экспорта PNG («Файл → Экспорт PNG…»).
    pub fn open_export_dialog(&mut self) {
        if self.tabs.active().is_some() {
            self.ui.export_open = true;
        }
    }

    /// Экспортирует видимое содержимое активной вкладки в PNG: системный диалог
    /// выбора файла → `canvas::export_png` → запись. Ошибки показываются модально.
    pub fn export_active_png(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.active() else {
            self.push_toast(Toast::alert("Нет открытой вкладки для экспорта"));
            return;
        };
        let default_name = export_default_file_name(tab.display_title());
        let directory = tab
            .current_path
            .as_ref()
            .and_then(|path| path.parent().map(FsPath::to_path_buf))
            .filter(|dir| dir.is_dir());
        let mut dialog = rfd::FileDialog::new()
            .add_filter("PNG (*.png)", &["png"])
            .set_title("Экспорт PNG")
            .set_file_name(default_name);
        if let Some(dir) = directory {
            dialog = dialog.set_directory(dir);
        }
        let Some(mut path) = dialog.save_file() else {
            return;
        };
        if !path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
        {
            path.set_extension("png");
        }
        let scale = self.export_scale;
        let exported = match self.tabs.active() {
            Some(tab) => export_png(&tab.project, &tab.assets, ExportOptions { scale }),
            None => return,
        };
        match exported {
            Ok(bytes) => {
                if let Err(error) = std::fs::write(&path, &bytes) {
                    self.error = Some(
                        ErrorDialog::new(
                            "Не удалось сохранить PNG",
                            format!("Не удалось записать файл «{}».", path.display()),
                        )
                        .with_details(error.to_string()),
                    );
                    ctx.request_repaint();
                    return;
                }
                if let Some(folder) = path
                    .parent()
                    .filter(|parent| !parent.as_os_str().is_empty())
                {
                    add_recent_folder(&mut self.recent_folders, folder.to_path_buf());
                }
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                self.push_toast(Toast::success(format!("PNG сохранён: {name}")));
            }
            Err(error) => {
                self.error = Some(
                    ErrorDialog::new(
                        "Не удалось экспортировать PNG",
                        "Экспорт не выполнен: в атласе нет видимого содержимого или его не удалось отрисовать.",
                    )
                    .with_details(error.to_string()),
                );
            }
        }
        ctx.request_repaint();
    }

    /// Делает периодический снимок грязных вкладок по явному времени `now`
    /// (не чаще раза в 20 с); возвращает число записанных снимков.
    pub fn tick_recovery_at(&mut self, now: Instant) -> usize {
        if self.recovery_prompt.is_some() {
            return 0;
        }
        let written = self.recovery.tick(now, &self.tabs);
        self.poll_recovery_errors();
        written
    }

    /// Применяет решение диалога восстановления несохранённых атласов.
    ///
    /// `Restore` добавляет восстановленные вкладки грязными с прежним путём и
    /// удаляет снимки; `Discard` удаляет снимки без восстановления. Файлы
    /// пользователя не изменяются.
    pub fn resolve_recovery_choice(&mut self, ctx: &egui::Context, choice: RecoveryChoice) {
        if choice == RecoveryChoice::None {
            return;
        }
        let Some(entries) = self.recovery_prompt.take() else {
            return;
        };
        match choice {
            RecoveryChoice::None => {}
            RecoveryChoice::Discard => {
                for entry in &entries {
                    let _ = remove_recovery(self.recovery.dir(), &entry.id);
                }
                self.push_toast(Toast::info("Снимки несохранённых атласов удалены"));
            }
            RecoveryChoice::Restore => {
                let mut restored_ids = Vec::new();
                let mut failed = 0usize;
                let mut transient_failed = Vec::new();
                for entry in &entries {
                    match restore_tab_from_entry(entry) {
                        Ok(mut tab) => {
                            let new_id = self.tabs.new_tab();
                            tab.tab_id = new_id;
                            if let Some(active) = self.tabs.active_mut() {
                                *active = tab;
                            }
                            let _ = self.recovery.remove_entry(&entry.id);
                            restored_ids.push(new_id);
                        }
                        Err(error) => {
                            if error.is_transient() {
                                // Транзиентная ошибка чтения: снимок оставляем
                                // для повтора и возвращаем запись в диалог.
                                transient_failed.push(entry.clone());
                            } else {
                                // Повреждённые данные можно чистить.
                                let _ = self.recovery.remove_entry(&entry.id);
                                failed += 1;
                            }
                        }
                    }
                }
                if let Some(first) = restored_ids.first().copied() {
                    let from = self.tabs.active_id();
                    if self.tabs.activate(first) {
                        self.reset_canvas();
                        self.switch_route_dialog(from, Some(first));
                    }
                }
                if !restored_ids.is_empty() {
                    self.push_toast(Toast::success(format!(
                        "Восстановлено вкладок: {}",
                        restored_ids.len()
                    )));
                }
                if failed > 0 {
                    self.push_toast(Toast::alert(format!(
                        "Не удалось восстановить снимков: {failed}"
                    )));
                }
                if !transient_failed.is_empty() {
                    self.push_toast(Toast::alert(format!(
                        "Не удалось прочитать снимков: {}. Снимки сохранены для повтора.",
                        transient_failed.len()
                    )));
                    self.recovery_prompt = Some(transient_failed);
                }
            }
        }
        self.recovery.reset_timer();
        ctx.request_repaint();
    }

    /// Немедленно сохраняет настройки в `settings_path` (если путь задан).
    /// Возвращает `true` при успешной записи или в headless-режиме без пути.
    pub fn persist_settings_now(&mut self) -> bool {
        let now = Instant::now();
        match self.try_persist_settings(now) {
            Ok(()) => true,
            Err(message) => {
                if !self.settings_error_reported {
                    self.settings_error_reported = true;
                    self.push_toast(Toast::alert(format!(
                        "Не удалось сохранить настройки: {message}"
                    )));
                }
                false
            }
        }
    }

    /// Пытается записать настройки; при ошибке выставляет `last_settings_save`
    /// (троттлинг/backoff) и возвращает текст ошибки для тоста.
    fn try_persist_settings(&mut self, now: Instant) -> Result<(), String> {
        let Some(path) = self.settings_path.clone() else {
            self.settings_dirty = false;
            self.last_settings_save = Some(now);
            self.settings_error_reported = false;
            return Ok(());
        };
        self.settings.normalize();
        self.last_settings_save = Some(now);
        match save_settings_atomic(&path, &self.settings) {
            Ok(()) => {
                self.settings_dirty = false;
                self.settings_save_backoff = SETTINGS_SAVE_INTERVAL;
                self.settings_error_reported = false;
                Ok(())
            }
            Err(error) => Err(error.to_string()),
        }
    }

    /// Показывает тост и продлевает его жизнь.
    pub fn push_toast(&mut self, toast: Toast) {
        while self.toast_until.len() < self.toasts.len() {
            self.toast_until.push(Instant::now() + TOAST_TTL);
        }
        while self.toasts.len() >= MAX_VISIBLE_TOASTS {
            self.toasts.remove(0);
            if !self.toast_until.is_empty() {
                self.toast_until.remove(0);
            }
        }
        self.toasts.push(toast);
        self.toast_until.push(Instant::now() + TOAST_TTL);
    }

    /// Текущий прогресс AVIF активной вкладки для тулбара и окна сохранения.
    #[must_use]
    pub fn active_encoding(&self) -> Option<(usize, usize)> {
        let tab = self.tabs.active()?;
        encoding_status_for(tab, &self.encoding)
    }

    /// Забирает события пула AVIF-воркеров и применяет их к хранилищам вкладок.
    pub fn poll_worker_events(&mut self, ctx: &egui::Context) {
        let events = self.worker_pool.drain_events();
        let mut changed = !events.is_empty();
        for event in events {
            match &event {
                PipelineEvent::Decoded {
                    job,
                    asset_id,
                    image,
                    thumbnail,
                } => {
                    if !self.worker_pool.is_current(job.tab_id, job.generation) {
                        let _ = self.pending_imports.remove(job);
                    } else if let Some(asset_id) = asset_id {
                        self.apply_decoded_image(*job, asset_id, image, thumbnail);
                        changed = true;
                    }
                }
                PipelineEvent::DecodeFailed {
                    job,
                    asset_id,
                    error,
                } => {
                    if self.worker_pool.is_current(job.tab_id, job.generation) {
                        let pending = self.pending_imports.remove(job);
                        let title = pending.as_ref().map(|import| import.title.clone());
                        // Ассет, существовавший до импорта (например, в снимке Undo),
                        // не удаляем — только помечаем Failed.
                        let created_asset =
                            pending.as_ref().is_some_and(|import| import.created_asset);
                        let target_asset = asset_id
                            .clone()
                            .or_else(|| pending.as_ref().map(|import| import.asset_id.clone()));
                        if let Some(asset_id) = target_asset
                            && let Some(tab) = self.tabs.get_mut(job.tab_id)
                        {
                            let referenced = tab
                                .project
                                .locations
                                .iter()
                                .any(|location| location.image == asset_id);
                            let still_pending = self.pending_imports.values().any(|import| {
                                import.tab_id == job.tab_id && import.asset_id == asset_id
                            });
                            if (referenced || still_pending || !created_asset)
                                && let Some(asset) = tab.assets.get_mut(&asset_id)
                            {
                                asset.status = AssetStatus::Failed;
                                asset.avif_data_url = None;
                                asset.thumbnail = None;
                            } else {
                                let _ = tab.assets.remove(&asset_id);
                            }
                        }
                        let label = title.map(|title| format!(" «{title}»")).unwrap_or_default();
                        self.push_toast(Toast::alert(format!(
                            "Не удалось декодировать изображение{label}: {error}. Файл не добавлен в атлас."
                        )));
                        changed = true;
                    } else {
                        let _ = self.pending_imports.remove(job);
                    }
                }
                PipelineEvent::AvifEncoded { job, .. } => {
                    if self.worker_pool.is_current(job.tab_id, job.generation) {
                        if let Some(tab) = self.tabs.get_mut(job.tab_id) {
                            let _ = self.worker_pool.apply_event(&mut tab.assets, &event);
                        }
                        finish_encoding_job(&mut self.encoding, job.tab_id);
                        changed = true;
                    }
                }
                PipelineEvent::AvifFailed { job, error, .. } => {
                    if self.worker_pool.is_current(job.tab_id, job.generation) {
                        if let Some(tab) = self.tabs.get_mut(job.tab_id) {
                            let _ = self.worker_pool.apply_event(&mut tab.assets, &event);
                        }
                        finish_encoding_job(&mut self.encoding, job.tab_id);
                        self.push_toast(Toast::alert(format!(
                            "Не удалось преобразовать изображение в AVIF: {error}. При сохранении будет использован исходный формат."
                        )));
                        changed = true;
                    }
                }
                _ => {
                    if let Some(job) = event.job()
                        && self.worker_pool.is_current(job.tab_id, job.generation)
                        && let Some(tab) = self.tabs.get_mut(job.tab_id)
                    {
                        let _ = self.worker_pool.apply_event(&mut tab.assets, &event);
                        changed = true;
                    }
                }
            }
        }
        let encoding_left = self.tabs.tabs().iter().any(|tab| {
            tab.assets
                .values()
                .any(|asset| asset.status == AssetStatus::Encoding)
        });
        if encoding_left || self.worker_pool.active_jobs() > 0 {
            ctx.request_repaint_after(Duration::from_millis(90));
        }
        if changed {
            ctx.request_repaint();
        }
    }

    /// Открыто ли модальное окно или справочное окно, изолирующее ввод полотна.
    #[must_use]
    pub fn any_modal_open(&self) -> bool {
        self.confirm.is_some()
            || self.error.is_some()
            || self.save_dialog.open
            || self.ui.shortcuts_open
            || self.ui.about_open
            || self.ui.search_open
            || self.ui.settings_open
            || self.ui.export_open
            || self.recovery_prompt.is_some()
    }

    fn begin_frame(&mut self, ctx: &egui::Context) {
        if let Some(maximized) = ctx.input(|input| input.viewport().maximized) {
            self.ui.maximized = maximized;
        }
        if !self.headless {
            self.apply_pending_window_clamp(ctx);
            self.capture_window_state(ctx);
        }
        if self.exit_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if ctx.input(|input| input.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.request_exit(ctx);
        }
        self.poll_worker_events(ctx);
        self.handle_dropped_files(ctx);
        if self.auto_recovery {
            self.tick_recovery(ctx);
        }
        self.poll_recovery_errors();
        self.ui.encoding = self.active_encoding();
        let now = Instant::now();
        let toasts = std::mem::take(&mut self.toasts);
        let deadlines = std::mem::take(&mut self.toast_until);
        for (toast, deadline) in toasts.into_iter().zip(deadlines) {
            if deadline > now {
                self.toasts.push(toast);
                self.toast_until.push(deadline);
            }
        }
        if !self.toasts.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        if self.settings_path.is_some() {
            self.save_settings_if_due(ctx);
        }
        let title = window_title(&self.tabs);
        if title != self.last_window_title {
            self.last_window_title = title.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
    }

    fn show_modals(&mut self, ctx: &egui::Context) {
        if let Some(entries) = self.recovery_prompt.clone() {
            let choice = show_recovery_dialog(ctx, &entries);
            if choice != RecoveryChoice::None {
                self.resolve_recovery_choice(ctx, choice);
            }
        }
        let mut confirm_resolved = false;
        if let Some(dialog) = self.confirm.clone()
            && let Some(choice) = show_confirm_dialog(ctx, &dialog)
        {
            self.resolve_confirm(ctx, choice);
            confirm_resolved = true;
        }
        if let Some(dialog) = self.error.clone()
            && show_error_dialog(ctx, &dialog)
        {
            self.error = None;
        }
        // Окно сохранения, открытое выбором «Сохранить…» в подтверждении, рисуется
        // со следующего кадра — чтобы клик по кнопке подтверждения не попал в его backdrop.
        if self.save_dialog.open && !confirm_resolved {
            let mut action = SaveDialogAction::None;
            {
                let Self {
                    save_dialog,
                    tabs,
                    encoding,
                    pending_imports,
                    ..
                } = self;
                let target_id = save_dialog.tab_id;
                save_dialog.pending_imports = target_id
                    .map(|id| {
                        pending_imports
                            .values()
                            .filter(|pending| pending.tab_id == id)
                            .count()
                    })
                    .unwrap_or(0);
                save_dialog.other_open_paths = tabs
                    .tabs()
                    .iter()
                    .filter(|other| Some(other.tab_id) != target_id)
                    .filter_map(|other| other.current_path.clone())
                    .collect();
                let target = target_id.and_then(|tab_id| tabs.get_mut(tab_id));
                if let Some(tab) = target {
                    match encoding_status_for(tab, encoding) {
                        Some((done, total)) => {
                            save_dialog.encoding_completed = done;
                            save_dialog.encoding_total = total;
                        }
                        None => {
                            save_dialog.encoding_completed = 0;
                            save_dialog.encoding_total = 0;
                        }
                    }
                    action = show_save_dialog(ctx, save_dialog, tab);
                } else {
                    save_dialog.close();
                }
            }
            if action != SaveDialogAction::None {
                self.handle_save_action(ctx, action);
            }
        }
        if self.ui.shortcuts_open {
            let _ = show_shortcuts_dialog(ctx, &mut self.ui.shortcuts_open);
        }
        if self.ui.about_open {
            let _ = show_about_dialog(ctx, &mut self.ui.about_open);
        }
        if self.ui.settings_open {
            let mut open = self.ui.settings_open;
            let changed = show_settings_dialog(ctx, &mut open, &mut self.settings);
            self.ui.settings_open = open;
            if changed {
                self.settings.normalize();
                self.settings_dirty = true;
            }
            if !open && self.settings_dirty {
                let _ = self.persist_settings_now();
            }
        }
        if self.ui.export_open {
            let action =
                show_export_png_dialog(ctx, &mut self.ui.export_open, &mut self.export_scale);
            match action {
                ExportDialogAction::Export => {
                    self.ui.export_open = false;
                    self.export_active_png(ctx);
                }
                ExportDialogAction::Cancel => {
                    self.ui.export_open = false;
                }
                ExportDialogAction::None => {}
            }
        }
        // Запоминаем размеры растягиваемых модалок для settings.json.
        let modal_sizes = capture_modal_sizes(ctx);
        if modal_sizes != self.settings.modal_sizes {
            self.settings.modal_sizes = modal_sizes;
            self.settings_dirty = true;
        }
    }

    /// Применяет клампинг сохранённой геометрии окна к реальным рабочим областям
    /// мониторов при первом кадре (Windows: Win32 `rcWork`; иначе fallback по
    /// `monitor_size`).
    fn apply_pending_window_clamp(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.window_clamp_pending else {
            return;
        };
        if ctx.input(|input| input.viewport().minimized) == Some(true) {
            return;
        }
        let mut monitors: Vec<crate::geometry::Rect> = monitor_work_areas();
        if !monitors.is_empty() {
            // Win32 отдаёт рабочие области в физических пикселях; сохранённая
            // геометрия и `ViewportInfo` — в egui points (делим на pixels_per_point).
            let scale = ctx.pixels_per_point();
            let scale = if scale.is_finite() && scale > 0.0 {
                scale
            } else {
                1.0
            };
            monitors = monitors
                .into_iter()
                .map(|rect| {
                    crate::geometry::Rect::new(
                        rect.x / scale,
                        rect.y / scale,
                        rect.width / scale,
                        rect.height / scale,
                    )
                })
                .collect();
        } else if let Some(monitor) = ctx.input(|input| input.viewport().monitor_size)
            && monitor.x.is_finite()
            && monitor.y.is_finite()
            && monitor.x > 0.0
            && monitor.y > 0.0
        {
            monitors.push(crate::geometry::Rect::new(0.0, 0.0, monitor.x, monitor.y));
        }
        if monitors.is_empty() {
            // Размеры мониторов ещё неизвестны — попробуем в следующем кадре.
            return;
        }
        let clamped = clamp_window_state_with_monitors(&pending, &monitors);
        self.window_clamp_pending = None;
        if !pending.maximized && !self.ui.maximized {
            if (clamped.x - pending.x).abs() > 0.5 || (clamped.y - pending.y).abs() > 0.5 {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos2(
                    clamped.x, clamped.y,
                )));
            }
            if (clamped.width - pending.width).abs() > 0.5
                || (clamped.height - pending.height).abs() > 0.5
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(
                    clamped.width,
                    clamped.height,
                )));
            }
        }
        if clamped != pending {
            self.settings.window = Some(clamped);
            self.settings_dirty = true;
        }
    }

    /// Снимает текущую геометрию главного окна из `ViewportInfo` в настройки.
    fn capture_window_state(&mut self, ctx: &egui::Context) {
        let viewport = ctx.input(|input| input.viewport().clone());
        // Свёрнутое окно не даёт достоверной геометрии и может не сообщать
        // maximized; ничего не трогаем, чтобы не потерять координаты/флаг.
        if viewport.minimized == Some(true) {
            return;
        }
        let maximized = viewport.maximized.unwrap_or(self.ui.maximized);
        if let Some(value) = viewport.maximized {
            self.ui.maximized = value;
        }
        let mut window = self
            .settings
            .window
            .unwrap_or_else(WindowState::default_window);
        let mut changed = false;
        if !maximized {
            let position = viewport
                .outer_rect
                .map(|rect| rect.min)
                .or_else(|| viewport.inner_rect.map(|rect| rect.min));
            let size = viewport
                .inner_rect
                .map(|rect| rect.size())
                .or_else(|| viewport.outer_rect.map(|rect| rect.size()));
            if let (Some(position), Some(size)) = (position, size)
                && position.x.is_finite()
                && position.y.is_finite()
                && size.x.is_finite()
                && size.y.is_finite()
                && size.x >= 1.0
                && size.y >= 1.0
            {
                let x = position.x.round();
                let y = position.y.round();
                let width = size.x.round();
                let height = size.y.round();
                if window.x != x
                    || window.y != y
                    || window.width != width
                    || window.height != height
                {
                    window.x = x;
                    window.y = y;
                    window.width = width;
                    window.height = height;
                    changed = true;
                }
            }
        }
        if window.maximized != maximized {
            window.maximized = maximized;
            changed = true;
        }
        if changed {
            self.settings.window = Some(window);
            self.settings_dirty = true;
        }
    }

    /// Автосохранение снимков грязных вкладок раз в 20 с и планирование
    /// следующего пробуждения кадра, чтобы снимок случался и в простое.
    fn tick_recovery(&mut self, ctx: &egui::Context) {
        if self.recovery_prompt.is_some() {
            return;
        }
        let now = Instant::now();
        // Запись снимков — в фоновом потоке (коалесинг по вкладке), UI не блокируется.
        let _ = self.recovery.tick_async(now, &self.tabs);
        if let Some(due) = self.recovery.next_due() {
            ctx.request_repaint_after(due.saturating_duration_since(now).min(RECOVERY_INTERVAL));
        }
    }

    /// Периодически (троттлинг с backoff при ошибке) пишет изменённые настройки
    /// на диск и планирует следующее пробуждение кадра.
    fn save_settings_if_due(&mut self, ctx: &egui::Context) {
        if !self.settings_dirty || self.settings_path.is_none() {
            return;
        }
        let now = Instant::now();
        let due = self
            .last_settings_save
            .is_none_or(|last| now.saturating_duration_since(last) >= self.settings_save_backoff);
        if due {
            match self.try_persist_settings(now) {
                Ok(()) => {}
                Err(message) => {
                    self.settings_save_backoff =
                        (self.settings_save_backoff * 2).min(SETTINGS_SAVE_MAX_BACKOFF);
                    if !self.settings_error_reported {
                        self.settings_error_reported = true;
                        self.push_toast(Toast::alert(format!(
                            "Не удалось сохранить настройки: {message}"
                        )));
                    }
                }
            }
        }
        self.schedule_settings_save(ctx);
    }

    /// Планирует пробуждение кадра к моменту следующей попытки записи настроек.
    fn schedule_settings_save(&mut self, ctx: &egui::Context) {
        if !self.settings_dirty || self.settings_path.is_none() {
            return;
        }
        let now = Instant::now();
        let wait = self
            .last_settings_save
            .map(|last| {
                self.settings_save_backoff
                    .saturating_sub(now.saturating_duration_since(last))
            })
            .unwrap_or(Duration::ZERO);
        ctx.request_repaint_after(wait.max(Duration::from_millis(50)));
    }
}

/// Текущая область полотна по размерам панелей: окно минус шапка, панель
/// документа, строка состояния, док и (если открыт) инспектор. Используется
/// строкой состояния и командами зума в кадре ресайза, не дожидаясь
/// обновления `last_viewport` из `CentralPanel`.
fn canvas_viewport_rect(window: Rect, inspector_open: bool) -> Rect {
    let inspector_w = if inspector_open {
        palette::InspectorDensity::for_window_width(window.width()).width
    } else {
        0.0
    };
    let left = window.left() + DOCK_WIDTH;
    let top = window.top() + CHROME_HEIGHT + TOP_BAR_HEIGHT;
    let right = (window.right() - inspector_w).max(left);
    let bottom = (window.bottom() - STATUS_BAR_HEIGHT).max(top);
    Rect::from_min_max(pos2(left, top), pos2(right, bottom))
}

/// Inert-каталог recovery для headless-приложения: уникальный несуществующий путь
/// в системном temp (реальный `%APPDATA%/GridMapHelper/recovery` не читается и не
/// чистится). Тесты могут заменить `app.recovery` на собственный tempdir.
fn inert_headless_recovery_dir() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    std::env::temp_dir().join(format!(
        "gridmap-headless-recovery-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

/// Сужает область полотна на ширину инспектора (для центрирования импорта,
/// созданного с пустого старта, где welcome-кадр рисовался без инспектора).
fn shrink_viewport_for_inspector(viewport: Rect) -> Rect {
    let mut inspector_w = palette::InspectorDensity::WIDE.width;
    for _ in 0..2 {
        let window_width = viewport.width() + DOCK_WIDTH + inspector_w;
        inspector_w = palette::InspectorDensity::for_window_width(window_width).width;
    }
    let right = (viewport.right() - inspector_w).max(viewport.left());
    Rect::from_min_max(viewport.min, pos2(right, viewport.bottom()))
}

impl eframe::App for GridMapApp {
    // В eframe 0.38 обязательный метод отрисовки называется `ui` (не `update`).
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.begin_frame(&ctx);
        self.handle_global_shortcuts(&ctx);

        // Область полотна текущего кадра (включая кадр ресайза): используется
        // командами меню/панели и строкой состояния до отрисовки CentralPanel.
        let window_rect = ctx.content_rect();
        if window_rect.is_positive() {
            self.last_viewport = canvas_viewport_rect(
                window_rect,
                self.ui.inspector_open
                    && self.canvas.pending_delete.is_none()
                    && self.tabs.active().is_some(),
            );
        }

        // 1. Шапка окна (32 px): меню, вкладки, «+», кнопки окна.
        let mut chrome_action = ChromeAction::None;
        {
            let tabs = &self.tabs;
            let ui_state = &self.ui;
            egui::Panel::top("gridmap_window_chrome")
                .resizable(false)
                .show_separator_line(false)
                .exact_size(CHROME_HEIGHT)
                .frame(
                    Frame::new()
                        .fill(palette().chrome)
                        .inner_margin(Margin::same(0)),
                )
                .show(ui, |ui| {
                    chrome_action = window_chrome(ui, tabs, ui_state);
                });
        }
        if chrome_action.is_some() {
            self.apply_chrome_action(&ctx, chrome_action);
        }

        // 2. Панель документа (48 px): иконка, название, статус, действия.
        let mut bar_action = ChromeAction::None;
        {
            let tabs = &self.tabs;
            let ui_state = &self.ui;
            let app_icon = self.app_icon.as_ref();
            egui::Panel::top("gridmap_top_bar")
                .resizable(false)
                .show_separator_line(false)
                .exact_size(TOP_BAR_HEIGHT)
                .frame(
                    Frame::new()
                        .fill(palette().chrome)
                        .inner_margin(Margin::same(0)),
                )
                .show(ui, |ui| {
                    bar_action = show_top_bar(ui, tabs, ui_state, app_icon);
                });
        }
        if bar_action.is_some() {
            self.apply_chrome_action(&ctx, bar_action);
        }

        // 3. Строка состояния (28 px) — до боковых панелей и полотна, чтобы
        //    занимать всю ширину окна под доком и инспектором.
        let mut panel_outcome = InputOutcome::default();
        {
            let Self {
                tabs,
                canvas,
                ui: ui_state,
                last_viewport,
                ..
            } = self;
            let encoding = ui_state.encoding;
            let window_rect = ctx.content_rect();
            let viewport = if window_rect.is_positive() {
                canvas_viewport_rect(
                    window_rect,
                    ui_state.inspector_open
                        && canvas.pending_delete.is_none()
                        && tabs.active().is_some(),
                )
            } else {
                *last_viewport
            };
            *last_viewport = viewport;
            egui::Panel::bottom("gridmap_status_bar")
                .resizable(false)
                .show_separator_line(false)
                .exact_size(STATUS_BAR_HEIGHT)
                .frame(
                    Frame::new()
                        .fill(palette().panel)
                        .inner_margin(Margin::same(0)),
                )
                .show(ui, |ui| {
                    if let Some(tab) = tabs.active_mut() {
                        panel_outcome.merge(show_status_bar(ui, tab, canvas, viewport, encoding));
                    } else {
                        show_empty_status_bar(ui);
                    }
                });
        }

        // 4. Левый док инструментов (48 px): занимает место в раскладке,
        //    полотно сдвигается вправо на ширину дока.
        {
            let Self { tabs, canvas, .. } = self;
            egui::Panel::left("gridmap_tool_dock")
                .resizable(false)
                .show_separator_line(false)
                .exact_size(DOCK_WIDTH)
                .frame(
                    Frame::new()
                        .fill(palette().panel)
                        .inner_margin(Margin::same(0)),
                )
                .show(ui, |ui| {
                    if let Some(tab) = tabs.active_mut() {
                        panel_outcome.merge(show_tool_dock(ui, tab, canvas));
                    } else {
                        show_empty_tool_dock(ui);
                    }
                });
        }

        // 5. Инспектор справа (сворачиваемая панель, если открыт).
        let mut inspector_delete: Option<InspectorDeleteRequest> = None;
        let mut hide_inspector = false;
        if self.ui.inspector_open && self.canvas.pending_delete.is_none() {
            let Self {
                tabs, inspector, ..
            } = self;
            if let Some(tab) = tabs.active_mut() {
                let response = show_inspector_panel(ui, tab, inspector);
                inspector_delete = response.delete_request;
                if response.hide_requested {
                    // Кнопка сворачивания в шапке панели: фиксируем черновик и
                    // скрываем панель со следующего кадра, чтобы полотно заняло
                    // освободившееся место без потери введённого текста.
                    inspector.commit_pending(tab);
                    hide_inspector = true;
                }
            }
        }
        if hide_inspector {
            self.ui.inspector_open = false;
        }

        // 6. Полотно: ввод → отрисовка → призрак якоря → пустое состояние →
        //    inline-редактор → контекстное меню → подтверждение удаления.
        // При открытом модальном/справочном окне ввод полотна не обрабатывается:
        // модалки изолируют клавиатуру (Delete, Ctrl+Z/Y/G, инструменты, зум и т.д.).
        let modal_open = self.any_modal_open();
        let mut canvas_outcome = InputOutcome::default();
        let mut templates_changed = false;
        let mut welcome_action = WelcomeAction::None;
        {
            let Self {
                tabs,
                textures,
                canvas,
                last_viewport,
                settings,
                ui: app_ui,
                pending_search_focus,
                ..
            } = self;
            egui::CentralPanel::default()
                .frame(
                    Frame::new()
                        .fill(palette().viewport)
                        .inner_margin(Margin::same(0)),
                )
                .show(ui, |ui| {
                    let viewport = ui.max_rect();
                    *last_viewport = viewport;
                    let Some(tab) = tabs.active_mut() else {
                        let _ = pending_search_focus.take();
                        welcome_action = show_welcome_screen(ui);
                        return;
                    };
                    // Runtime-зеркало настроек и UI-флагов перед обработкой ввода.
                    canvas.show_hidden = app_ui.show_hidden;
                    canvas.path_templates = settings.path_templates;
                    canvas.selected_path_template = settings.selected_template_index();
                    let templates_before = (canvas.path_templates, canvas.selected_path_template);
                    let mut outcome = InputOutcome::default();
                    // Отложенный переход из поиска: центрируем по фактическому
                    // viewport кадра (уже с открытым инспектором).
                    if let Some(focus) = pending_search_focus.take() {
                        let width = viewport.width().max(1.0);
                        let height = viewport.height().max(1.0);
                        tab.camera.x = width * 0.5 - focus[0] * tab.camera.zoom;
                        tab.camera.y = height * 0.5 - focus[1] * tab.camera.zoom;
                        outcome.repaint = true;
                    }
                    if let Some(request) = inspector_delete.take()
                        && canvas.pending_delete.is_none()
                    {
                        outcome.merge(request_inspector_delete(tab, canvas, request));
                    }
                    if !modal_open && canvas.pending_delete.is_none() && tab.inline_edit.is_none() {
                        outcome.merge(handle_canvas_input_egui(&ctx, viewport, tab, canvas));
                    }
                    let painter = ui.painter().clone();
                    let mut overlay = CanvasOverlay::new();
                    overlay.apply_selection(&tab.selection, &tab.project);
                    overlay.show_resize_handles =
                        tab.tool == Tool::Select && matches!(tab.selection, Selection::Location(_));
                    overlay.show_anchor_resize_handle =
                        tab.tool == Tool::Select && matches!(tab.selection, Selection::Anchor(_));
                    canvas.apply_to_overlay(&mut overlay);
                    let render_state = CanvasRenderState {
                        project: &tab.project,
                        assets: &tab.assets,
                        camera: tab.camera,
                        tab_id: tab.tab_id,
                        overlay: &overlay,
                        route_highlight: tab.route_highlight.as_ref(),
                        show_hidden: canvas.show_hidden,
                        show_anchor_names: app_ui.show_anchor_names,
                    };
                    let _frame_info = render_canvas(&painter, viewport, &render_state, textures);
                    if let Some(ghost) = &canvas.ghost {
                        paint_anchor_ghost(&painter, viewport, tab.camera, ghost);
                    }
                    // Компактная панель шаблонов пути при активном инструменте R.
                    if tab.tool == Tool::Road && !modal_open && canvas.pending_delete.is_none() {
                        outcome.merge(show_path_template_panel(&ctx, viewport, canvas));
                    }
                    show_empty_state(ui, &tab.project);
                    let inline = show_inline_editor(&ctx, viewport, tab);
                    outcome.repaint |= inline.repaint;
                    outcome.merge(show_context_menu(&ctx, tab, canvas, viewport));
                    if !modal_open {
                        outcome.merge(show_delete_confirmation(&ctx, tab, canvas));
                    }
                    if (canvas.path_templates, canvas.selected_path_template) != templates_before {
                        settings.path_templates = canvas.path_templates;
                        settings.selected_path_template =
                            canvas.selected_path_template.min(PATH_TEMPLATE_COUNT - 1);
                        templates_changed = true;
                    }
                    canvas_outcome = outcome;
                });
        }
        if templates_changed {
            self.settings_dirty = true;
        }
        if !modal_open {
            let acted = match welcome_action {
                WelcomeAction::None => false,
                WelcomeAction::NewAtlas => {
                    self.new_tab();
                    true
                }
                WelcomeAction::OpenTest => {
                    let _ = self.open_demo_tab();
                    true
                }
            };
            if acted {
                ctx.request_repaint();
            }
        }
        panel_outcome.merge(canvas_outcome);
        self.handle_input_outcome(&ctx, panel_outcome);

        // 7. Калькулятор маршрутов (плавающее окно).
        let mut route_window_closed = false;
        let mut route_rect: Option<Rect> = None;
        if self.ui.route_calculator_open
            && self.canvas.pending_delete.is_none()
            && self.tabs.active().is_some()
        {
            let Self {
                tabs,
                route_dialog,
                ui: ui_state,
                settings,
                ..
            } = self;
            let state = route_dialog.get_or_insert_with(|| {
                let mut state = RouteDialogState::default();
                if let Some(rect) = settings.calculator {
                    state.restore_pos = Some([rect.x, rect.y]);
                    state.restore_size = Some([rect.width, rect.height]);
                }
                state
            });
            state.open = true;
            if let Some(tab) = tabs.active_mut() {
                show_route_calculator(&ctx, state, tab);
            }
            route_rect = state.last_rect;
            let closed = !state.open;
            if closed {
                *route_dialog = None;
                ui_state.route_calculator_open = false;
                route_window_closed = true;
            }
        }
        if let Some(rect) = route_rect
            && rect.is_positive()
            && rect.min.x.is_finite()
            && rect.min.y.is_finite()
            && rect.width().is_finite()
            && rect.height().is_finite()
        {
            let next = RectState {
                x: rect.min.x.round(),
                y: rect.min.y.round(),
                width: rect.width().round(),
                height: rect.height().round(),
            };
            if sanitize_rect_state(&next).is_some() && self.settings.calculator != Some(next) {
                self.settings.calculator = Some(next);
                self.settings_dirty = true;
            }
        }
        if route_window_closed {
            // Закрытие окна калькулятора завершает сессии маршрутов на всех вкладках:
            // сохранённые состояния удаляются, подсветка снимается.
            self.route_dialogs.clear();
            self.clear_all_route_highlights();
            if self.settings_dirty {
                let _ = self.persist_settings_now();
            }
        }

        // 7b. Палитра поиска по атласу (overlay поверх полотна).
        if self.ui.search_open {
            let mut search_action = SearchAction::None;
            {
                let Self {
                    tabs,
                    search_ui,
                    ui: ui_state,
                    ..
                } = self;
                if let Some(tab) = tabs.active() {
                    search_action = show_search_palette(
                        &ctx,
                        &tab.project,
                        search_ui,
                        &mut ui_state.search_open,
                    );
                } else {
                    ui_state.search_open = false;
                }
            }
            match search_action {
                SearchAction::Jump(target) => self.jump_to_search_target(&ctx, target),
                SearchAction::Close => self.ui.search_open = false,
                SearchAction::None => {}
            }
        }

        // 8. Модальные и справочные окна, тосты.
        self.show_modals(&ctx);

        // 9. Изменение размера окна за края и углы.
        if !self.ui.maximized && !self.any_modal_open() {
            show_resize_borders(&ctx);
        }

        show_toasts(&ctx, &self.toasts);
        show_drop_overlay(&ctx);
        self.schedule_settings_save(&ctx);
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }
}

/// Запускает нативное окно приложения без системных украшений.
pub fn run() -> eframe::Result {
    // Настройки читаются до создания окна, чтобы сразу применить его геометрию.
    let settings = load_settings(settings_path());
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("GridMapHelper")
        .with_inner_size([DEFAULT_WINDOW_WIDTH, DEFAULT_WINDOW_HEIGHT])
        .with_min_inner_size([MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT])
        .with_decorations(false)
        .with_drag_and_drop(true);
    if let Some(window) = settings
        .window
        .and_then(|window| sanitize_window_state(&window))
    {
        viewport = viewport
            .with_inner_size([window.width, window.height])
            .with_position([window.x, window.y]);
        if window.maximized {
            viewport = viewport.with_maximized(true);
        }
    }
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "GridMapHelper",
        options,
        Box::new(move |cc| Ok(Box::new(GridMapApp::new(cc, settings)))),
    )
}

/// Иконка окна/панели задач из встроенного PNG (тот же рисунок, что в `.ico`).
fn load_window_icon() -> Option<egui::IconData> {
    let image = image::load_from_memory(include_bytes!("../../assets/icon.png")).ok()?;
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    Some(egui::IconData {
        rgba: rgba.into_raw(),
        width,
        height,
    })
}

/// Иконка приложения для панели документа: `assets/icon.png` уменьшается до
/// 48 px (показывается как 24 px) и один раз загружается в текстуру egui.
/// Возвращает `None`, если PNG не декодируется.
fn load_app_icon(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    const ICON_PX: u32 = 48;
    let image = image::load_from_memory(include_bytes!("../../assets/icon.png")).ok()?;
    let rgba = image.to_rgba8();
    let resized = image::imageops::resize(
        &rgba,
        ICON_PX,
        ICON_PX,
        image::imageops::FilterType::Lanczos3,
    );
    let color_image = egui::ColorImage::from_rgba_unmultiplied(
        [ICON_PX as usize, ICON_PX as usize],
        resized.as_raw(),
    );
    Some(ctx.load_texture(
        "gridmap_app_icon",
        color_image,
        egui::TextureOptions::LINEAR,
    ))
}

/// Задаёт базовые размеры текста и отступы стандартных виджетов egui (меню, поля).
fn configure_style(ctx: &egui::Context) {
    use egui::{FontFamily, FontId, TextStyle};
    ctx.all_styles_mut(|style| {
        let _ = style
            .text_styles
            .insert(TextStyle::Body, FontId::new(12.5, FontFamily::Proportional));
        let _ = style.text_styles.insert(
            TextStyle::Button,
            FontId::new(12.0, FontFamily::Proportional),
        );
        let _ = style.text_styles.insert(
            TextStyle::Small,
            FontId::new(10.5, FontFamily::Proportional),
        );
        let _ = style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(18.0, FontFamily::Proportional),
        );
        let _ = style.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(11.0, FontFamily::Monospace),
        );
        style.spacing.item_spacing = vec2(6.0, 5.0);
        style.spacing.button_padding = vec2(8.0, 4.0);
    });
}

// ----------------------------------------------------------------------
// Свободные функции интеграции
// ----------------------------------------------------------------------

/// Обрабатывает запрос удаления из инспектора по тем же правилам, что и `Delete`
/// на полотне: каскадные удаления — через подтверждение (`state.pending_delete`),
/// путь и заметка — сразу; все изменения идут через `app::actions`.
///
/// Если запрос создал новое подтверждение, выставляется `pending_delete_fresh`:
/// первый `Enter`/`Space` (тот, что активировал кнопку инспектора) не подтверждает
/// удаление в том же кадре — подтверждение требует отдельного действия.
pub fn request_inspector_delete(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    request: InspectorDeleteRequest,
) -> InputOutcome {
    let had_pending = state.pending_delete.is_some();
    let outcome = match request {
        InspectorDeleteRequest::Location(id) => {
            crate::canvas::request_delete_location(tab, state, &id)
        }
        InspectorDeleteRequest::Anchor(id) => crate::canvas::request_delete_anchor(tab, state, &id),
        InspectorDeleteRequest::Path(id) => crate::canvas::request_delete_path(tab, state, &id),
        InspectorDeleteRequest::Note(id) => crate::canvas::request_delete_note(tab, state, &id),
    };
    if !had_pending && state.pending_delete.is_some() {
        state.pending_delete_fresh = true;
    }
    outcome
}

/// Учитывает завершение задачи AVIF-кодирования (`AvifEncoded`/`AvifFailed`):
/// увеличивает `completed` и удаляет запись вкладки, когда все поставленные
/// кодирования завершены (`completed == total`).
fn finish_encoding_job(encoding: &mut HashMap<TabId, EncodingProgress>, tab_id: TabId) {
    let finished = match encoding.get_mut(&tab_id) {
        Some(entry) => {
            entry.completed += 1;
            entry.completed >= entry.total
        }
        None => false,
    };
    if finished {
        let _ = encoding.remove(&tab_id);
    }
}

/// Прогресс AVIF-кодирования вкладки для показа в тулбаре и окне сохранения.
///
/// Учитывает только задачи `EncodeAvif`: `App` увеличивает `total` при успешной
/// постановке кодирования (`enqueue_encode_asset`) и `completed` по событиям
/// `AvifEncoded`/`AvifFailed`; запись удаляется, когда `completed == total`.
/// Декодирование импорта в счётчик «AVIF N из M» не входит. Возвращает
/// `Some((завершено, всего))`, пока есть незавершённые задачи кодирования.
#[must_use]
pub fn encoding_status_for(
    tab: &AtlasTab,
    progress: &HashMap<TabId, EncodingProgress>,
) -> Option<(usize, usize)> {
    let stored = progress.get(&tab.tab_id).copied()?;
    if stored.total == 0 || stored.completed >= stored.total {
        return None;
    }
    Some((stored.completed.min(stored.total), stored.total))
}

/// Эффективно скрыт ли блок (локация или заметка) с учётом наследования групп.
fn block_effectively_hidden(project: &Project, block: &BlockRef) -> bool {
    match block {
        BlockRef::Location(id) => project
            .locations
            .iter()
            .find(|location| &location.id == id)
            .is_some_and(|location| effective_location_hidden(project, location)),
        BlockRef::Note(id) => project
            .notes
            .iter()
            .find(|note| &note.id == id)
            .is_some_and(|note| effective_note_hidden(project, note)),
    }
}

/// Снимает эффективно скрытые объекты с выбора вкладки и чистит подсветку
/// скрытых путей (при выключении режима «Показать скрытые»).
fn clear_hidden_from_tab(tab: &mut AtlasTab) {
    let (selection_hidden, anchor_hidden, visible_blocks) = {
        let project = &tab.project;
        let selection_hidden = match &tab.selection {
            Selection::None | Selection::Anchor(_) => false,
            Selection::Location(id) => project
                .locations
                .iter()
                .find(|location| &location.id == id)
                .is_some_and(|location| effective_location_hidden(project, location)),
            Selection::Note(id) => project
                .notes
                .iter()
                .find(|note| &note.id == id)
                .is_some_and(|note| effective_note_hidden(project, note)),
            Selection::Path(id) => project
                .paths
                .iter()
                .find(|path| &path.id == id)
                .is_some_and(|path| effective_path_hidden(project, path)),
            Selection::Group(id) => effective_group_hidden(project, id),
            Selection::Multi(blocks) => blocks
                .iter()
                .any(|block| block_effectively_hidden(project, block)),
        };
        let anchor_hidden = match &tab.selection {
            Selection::Anchor(anchor_id) => project.locations.iter().any(|location| {
                effective_location_hidden(project, location)
                    && location
                        .anchors
                        .iter()
                        .any(|anchor| &anchor.id == anchor_id)
            }),
            _ => false,
        };
        let visible_blocks = match &tab.selection {
            Selection::Multi(blocks) => blocks
                .iter()
                .filter(|block| !block_effectively_hidden(project, block))
                .cloned()
                .collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        (selection_hidden, anchor_hidden, visible_blocks)
    };
    if anchor_hidden {
        tab.selection = Selection::None;
    } else if selection_hidden {
        if matches!(tab.selection, Selection::Multi(_)) {
            tab.selection = Selection::from_blocks(visible_blocks);
        } else {
            tab.selection = Selection::None;
        }
    }
    tab.prune_route_highlight();
}

/// Эффективно скрыта ли цель поиска (для включения показа скрытых при переходе).
fn search_target_hidden(project: &Project, target: &SearchTarget) -> bool {
    match target {
        SearchTarget::Location(id) => project
            .locations
            .iter()
            .find(|location| &location.id == id)
            .is_some_and(|location| effective_location_hidden(project, location)),
        SearchTarget::Note(id) => project
            .notes
            .iter()
            .find(|note| &note.id == id)
            .is_some_and(|note| effective_note_hidden(project, note)),
        SearchTarget::Path(id) => project
            .paths
            .iter()
            .find(|path| &path.id == id)
            .is_some_and(|path| effective_path_hidden(project, path)),
        SearchTarget::Group(id) => effective_group_hidden(project, id),
    }
}

/// Мировая точка фокуса цели поиска: для заметки — с измеренной высотой текста
/// (если layout доступен), иначе — `search::target_focus`.
fn search_target_focus(
    ctx: &egui::Context,
    project: &Project,
    target: &SearchTarget,
) -> Option<[f32; 2]> {
    if let SearchTarget::Note(id) = target
        && let Some(note) = project.notes.iter().find(|note| &note.id == id)
    {
        let width = crate::geometry::note_width(note);
        let height = crate::canvas::layout::note_effective_height_world(ctx, note);
        return Some([note.x + width * 0.5, note.y + height * 0.5]);
    }
    target_focus(project, target)
}

/// После успешной вставки/дублирования ставит в очередь AVIF-кодирование новых
/// `Pending`-ассетов целевой вкладки и учитывает токены в прогрессе кодирования.
///
/// Уже готовые (дедуплицированные) ассеты `enqueue_pending` пропускает, поэтому
/// лишних задач для них не возникает.
fn enqueue_pasted_encodes(
    worker_pool: &WorkerPool,
    settings: &AppSettings,
    encoding: &mut HashMap<TabId, EncodingProgress>,
    tab: &mut AtlasTab,
) {
    let tokens =
        worker_pool.enqueue_pending(tab.tab_id, &mut tab.assets, settings.avif_quality_f32());
    if !tokens.is_empty() {
        encoding.entry(tab.tab_id).or_default().total += tokens.len();
    }
}

/// Имя файла PNG по умолчанию для экспорта: заголовок атласа без запрещённых
/// символов с расширением `.png`.
fn export_default_file_name(title: &str) -> String {
    let mut name = String::new();
    for ch in title.trim().chars() {
        if ch.is_control() || matches!(ch, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            name.push('_');
        } else {
            name.push(ch);
        }
    }
    let trimmed = name.trim().trim_matches('.').trim();
    let base = if trimmed.is_empty() { "atlas" } else { trimmed };
    format!("{base}.png")
}

#[cfg(test)]
mod tests;
