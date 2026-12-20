//! Состояние приложения и точка запуска eframe.
//!
//! `GridMapApp` связывает воедино вкладки и команды (`app`), полотно и ввод
//! (`canvas`), инспектор, калькулятор маршрутов, модальные окна (`ui`), файловые
//! операции (`persistence`, `rfd`) и фоновое AVIF-кодирование (`assets::WorkerPool`).
//! Бизнес-логика остаётся в `app::actions`/`TabSet`; шапка, тулбар и окно сохранения
//! только возвращают команды, которые применяет [`GridMapApp::apply_chrome_action`].

use std::collections::HashMap;
use std::path::{Path as FsPath, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Frame, Margin, Pos2, Rect, vec2};

use crate::assets::{
    AssetStatus, PipelineEvent, WorkerPool, encode_data_url, insert_image_from_bytes,
};
use crate::canvas::{
    CanvasOverlay, CanvasRenderState, CanvasState, InputOutcome, TextureCache, ZOOM_BUTTON_FACTOR,
    fit_atlas, handle_canvas_input_egui, render_canvas, reset_zoom_100, show_context_menu,
    show_delete_confirmation, show_inline_editor, show_tool_rail, zoom_by,
};
use crate::demo;
use crate::geometry::Camera;
use crate::model::LocationId;
use crate::model::limits::{MAX_IMAGE_BYTES, MAX_LOCATIONS, MAX_TITLE_CHARS};
use crate::persistence::read_project_file;
use crate::theme::palette;
use crate::ui::{
    CHROME_HEIGHT, ChromeAction, ConfirmChoice, ErrorDialog, GITHUB_URL, InspectorDeleteRequest,
    InspectorState, RouteDialogState, SaveDialogAction, SaveDialogState, SaveError, SaveMode,
    TOP_BAR_HEIGHT, add_recent_folder, projects_dir, save_tab_to, show_about_dialog,
    show_confirm_dialog, show_empty_state, show_error_dialog, show_inspector_panel,
    show_resize_borders, show_route_calculator, show_save_dialog, show_shortcuts_dialog,
    show_toasts, show_top_bar, window_chrome, window_title,
};

pub mod actions;
pub mod history;
pub mod state;
pub mod tab;
pub mod tabs;

pub use actions::*;
pub use history::*;
pub use state::*;
pub use tab::*;
pub use tabs::*;

/// Сколько живёт тост.
const TOAST_TTL: Duration = Duration::from_secs(4);
/// Сколько тостов показывается одновременно.
const MAX_VISIBLE_TOASTS: usize = 3;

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
            maximized: false,
            encoding: None,
        }
    }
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
/// создаёт приложение с демо-вкладкой «Земли Семи Ветров», пустым кэшем текстур и
/// собственным пулом воркеров (отдельным от пула декодирования `TextureCache`).
pub struct GridMapApp {
    /// Открытые вкладки.
    pub tabs: TabSet,
    /// Общий LRU-кэш текстур (ключ `(TabId, AssetId)`).
    pub textures: TextureCache,
    /// Состояние инспектора (свёрнутые секции, черновики полей).
    pub inspector: InspectorState,
    /// Окно калькулятора маршрутов; `None` — закрыто.
    pub route_dialog: Option<RouteDialogState>,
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
    /// Последний известный прогресс кодирования по вкладкам.
    pub encoding: HashMap<TabId, EncodingProgress>,
    /// Недавние папки сохранения текущей сессии.
    pub recent_folders: Vec<PathBuf>,
    /// Активные тосты.
    pub toasts: Vec<Toast>,
    /// Действие, выполняемое после успешного сохранения из подтверждения закрытия.
    pub pending_after_save: Option<ConfirmAction>,
    /// Пользователь подтвердил выход — окно нужно закрыть.
    pub exit_requested: bool,
    /// Последняя известная область полотна (для команд зума/«Вписать» из меню).
    pub last_viewport: Rect,
    toast_until: Vec<Instant>,
    last_window_title: String,
}

impl Default for GridMapApp {
    fn default() -> Self {
        Self::new_headless()
    }
}

impl GridMapApp {
    /// Создаёт приложение без окна: демо-вкладка «Земли Семи Ветров», инспектор открыт.
    #[must_use]
    pub fn new_headless() -> Self {
        let mut tabs = TabSet::new();
        let demo_id = tabs.new_tab();
        if let Some(active) = tabs.active_mut() {
            *active = demo::demo_tab(demo_id);
        }
        Self {
            tabs,
            textures: TextureCache::new(),
            inspector: InspectorState::default(),
            route_dialog: None,
            confirm: None,
            error: None,
            save_dialog: SaveDialogState::default(),
            canvas: CanvasState::new(),
            worker_pool: WorkerPool::new(),
            ui: AppUiState::default(),
            encoding: HashMap::new(),
            recent_folders: Vec::new(),
            toasts: Vec::new(),
            pending_after_save: None,
            exit_requested: false,
            last_viewport: Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 700.0)),
            toast_until: Vec::new(),
            last_window_title: String::new(),
        }
    }

    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        crate::theme::apply(&cc.egui_ctx);
        configure_style(&cc.egui_ctx);
        Self::new_headless()
    }

    // ------------------------------------------------------------------
    // Команды оболочки
    // ------------------------------------------------------------------

    /// Применяет команду шапки окна или тулбара.
    pub fn apply_chrome_action(&mut self, ctx: &egui::Context, action: ChromeAction) {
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
            ChromeAction::ResetZoom => {
                if let Some(tab) = self.tabs.active_mut() {
                    reset_zoom_100(tab, self.last_viewport);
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
            ChromeAction::OpenGithub => self.open_github(ctx),
        }
        ctx.request_repaint();
    }

    /// Создаёт новую пустую вкладку «Новый атлас» и делает её активной.
    pub fn new_tab(&mut self) {
        if let Some(tab) = self.tabs.active_mut() {
            self.inspector.commit_pending(tab);
        }
        self.tabs.new_tab();
        self.canvas = CanvasState::new();
        self.close_route_dialog();
    }

    /// Переключает активную вкладку, фиксируя черновик инспектора прежней вкладки.
    pub fn activate_tab(&mut self, tab_id: TabId) {
        if self.tabs.active_id() == Some(tab_id) || self.tabs.index_of(tab_id).is_none() {
            return;
        }
        if let Some(current) = self.tabs.active_mut() {
            self.inspector.commit_pending(current);
        }
        if self.tabs.activate(tab_id) {
            self.canvas = CanvasState::new();
            self.close_route_dialog();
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
        self.inspector.remove_tab(tab_id);
        if self.tabs.is_empty() {
            // Последняя вкладка закрыта — оставляем пустой «Новый атлас».
            self.tabs.new_tab();
            self.canvas = CanvasState::new();
            self.close_route_dialog();
        } else if was_active {
            self.canvas = CanvasState::new();
            self.close_route_dialog();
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
        }
        self.encoding.clear();
        self.textures.clear();
        self.save_dialog.close();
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
                            self.tabs.activate(tab_id);
                            self.canvas = CanvasState::new();
                            self.close_route_dialog();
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
                    if let Some(tab_id) = target
                        && self.tabs.active_id() != Some(tab_id)
                        && self.tabs.activate(tab_id)
                    {
                        self.canvas = CanvasState::new();
                        self.close_route_dialog();
                    }
                    self.pending_after_save = Some(ConfirmAction::CloseWindow { dirty_titles });
                    self.open_save_dialog();
                }
            },
        }
        ctx.request_repaint();
    }

    fn close_route_dialog(&mut self) {
        self.route_dialog = None;
        self.ui.route_calculator_open = false;
    }

    /// Переключает плавающее окно калькулятора маршрутов.
    pub fn toggle_route_calculator(&mut self) {
        if self.ui.route_calculator_open || self.route_dialog.is_some() {
            self.close_route_dialog();
            if let Some(tab) = self.tabs.active_mut() {
                tab.clear_route_highlight();
            }
        } else {
            self.ui.route_calculator_open = true;
            self.route_dialog = Some(RouteDialogState::default());
        }
    }

    /// Отменяет последнее действие активной вкладки (с фиксацией черновика инспектора).
    pub fn undo_active(&mut self) {
        let Self {
            tabs,
            inspector,
            canvas,
            ..
        } = self;
        if let Some(tab) = tabs.active_mut() {
            let committed = inspector.commit_pending(tab);
            let undone = tab.undo();
            if committed || undone {
                *canvas = CanvasState::new();
            }
        }
    }

    /// Повторяет отменённое действие активной вкладки.
    pub fn redo_active(&mut self) {
        let Self {
            tabs,
            inspector,
            canvas,
            ..
        } = self;
        if let Some(tab) = tabs.active_mut() {
            let committed = inspector.commit_pending(tab);
            let redone = tab.redo();
            if committed || redone {
                *canvas = CanvasState::new();
            }
        }
    }

    // ------------------------------------------------------------------
    // Сохранение
    // ------------------------------------------------------------------

    /// Открывает модальное окно «Сохранить атлас» для активной вкладки.
    pub fn open_save_dialog(&mut self) {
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
        save_dialog.open_for(tab, recent_folders.as_slice(), progress);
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
                let result: Result<(), SaveError> = {
                    let Self {
                        tabs, inspector, ..
                    } = self;
                    let use_fallback = tabs.index_of(tab_id).is_none();
                    let tab = if use_fallback {
                        tabs.active_mut()
                    } else {
                        tabs.get_mut(tab_id)
                    };
                    match tab {
                        Some(tab) => {
                            inspector.commit_pending(tab);
                            save_tab_to(tab, &target, &title)
                        }
                        None => Err(SaveError::Write(
                            "вкладка для сохранения больше не открыта".to_owned(),
                        )),
                    }
                };
                match result {
                    Ok(()) => {
                        self.merge_recent_folders();
                        let mode = target.mode;
                        let path = target.path.clone();
                        let pending = self.pending_after_save.take();
                        self.save_dialog.close();
                        if mode == SaveMode::NewFile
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
                        self.push_toast(Toast::success(format!("Атлас сохранён: {name}")));
                        match pending {
                            Some(ConfirmAction::CloseTab(id)) => {
                                let was_active = self.tabs.active_id() == Some(id);
                                if self.tabs.force_close_tab(id) {
                                    self.after_tab_closed(id, was_active);
                                }
                            }
                            Some(ConfirmAction::CloseWindow { .. }) => self.begin_exit(ctx),
                            None => {}
                        }
                    }
                    Err(error) => {
                        self.save_dialog.error = Some(error.message());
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
                let fit_rect = self.last_viewport;
                let tab_id = self
                    .tabs
                    .open_project(loaded.project, loaded.assets, path.clone());
                if let Some(tab) = self.tabs.get_mut(tab_id) {
                    match viewport {
                        Some(viewport) => tab.camera = Camera::from_viewport(&viewport),
                        None => {
                            fit_atlas(tab, fit_rect);
                        }
                    }
                }
                self.canvas = CanvasState::new();
                self.close_route_dialog();
                let label = if title.trim().is_empty() {
                    path.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.display().to_string())
                } else {
                    title
                };
                self.push_toast(Toast::success(format!("Атлас «{label}» открыт")));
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

    /// «Загрузить» / «Добавить изображение»: выбор изображений и импорт в активную вкладку.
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
        let mut added = 0usize;
        let mut errors: Vec<String> = Vec::new();
        for path in paths {
            let title = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Новая локация".to_owned());
            match std::fs::read(&path) {
                Ok(bytes) => match self.import_image_bytes(&bytes, &title) {
                    Ok(_) => added += 1,
                    Err(message) => errors.push(format!("{}: {message}", path.display())),
                },
                Err(error) => errors.push(format!("{}: {error}", path.display())),
            }
        }
        if !errors.is_empty() {
            self.error = Some(
                ErrorDialog::new(
                    "Не удалось добавить изображения",
                    format!(
                        "Добавлено изображений: {added}. Не удалось обработать файлов: {}.",
                        errors.len()
                    ),
                )
                .with_details(errors.join("\n")),
            );
        } else if added > 0 {
            self.push_toast(Toast::success(format!("Добавлено изображений: {added}")));
        }
        ctx.request_repaint();
    }

    /// Импортирует изображение из байтов в активную вкладку как новую локацию.
    ///
    /// Формат определяется по содержимому; байты сохраняются как data URL,
    /// локация добавляется командой `add_location` в центр видимой области с
    /// каскадным смещением, после чего для не-AVIF исходника ставится фоновая
    /// задача AVIF-кодирования (`WorkerPool::enqueue_encode_asset`).
    pub fn import_image_bytes(&mut self, bytes: &[u8], title: &str) -> Result<LocationId, String> {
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
        let media_type = sniff_image_media_type(bytes)?;
        let data_url = encode_data_url(media_type, bytes);
        let Self {
            tabs,
            worker_pool,
            last_viewport,
            canvas,
            encoding,
            ..
        } = self;
        let tab = tabs
            .active_mut()
            .ok_or_else(|| "нет открытой вкладки".to_owned())?;
        let asset_id = insert_image_from_bytes(&mut tab.assets, &data_url, bytes)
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
            if !tab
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
            .enqueue_encode_asset(tab_id, &asset_id, &mut tab.assets)
            .is_some()
        {
            encoding.entry(tab_id).or_default();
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

    fn open_github(&mut self, ctx: &egui::Context) {
        if let Some(url) = GITHUB_URL.filter(|url| !url.trim().is_empty()) {
            ctx.open_url(egui::OpenUrl::new_tab(url));
        } else {
            self.push_toast(Toast::info("Репозиторий GitHub пока не настроен"));
        }
    }

    // ------------------------------------------------------------------
    // Ввод полотна, тосты, фоновые события
    // ------------------------------------------------------------------

    /// Обрабатывает намерения, возвращённые вводом полотна, меню и панелью инструментов.
    pub fn handle_input_outcome(&mut self, ctx: &egui::Context, outcome: InputOutcome) {
        if outcome.reveal_inspector {
            self.ui.inspector_open = true;
        }
        if let Some(toast) = outcome.toast {
            self.push_toast(toast);
        }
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
        }
        if outcome.repaint {
            ctx.request_repaint();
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
                PipelineEvent::Progress {
                    tab_id,
                    generation,
                    completed,
                    total,
                } => {
                    if self.worker_pool.is_current(*tab_id, *generation) {
                        let _ = self.encoding.insert(
                            *tab_id,
                            EncodingProgress {
                                completed: *completed,
                                total: *total,
                            },
                        );
                        changed = true;
                    }
                }
                PipelineEvent::AvifFailed { job, error, .. } => {
                    if self.worker_pool.is_current(job.tab_id, job.generation) {
                        if let Some(tab) = self.tabs.get_mut(job.tab_id) {
                            let _ = self.worker_pool.apply_event(&mut tab.assets, &event);
                        }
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

    fn any_modal_open(&self) -> bool {
        self.confirm.is_some() || self.error.is_some() || self.save_dialog.open
    }

    fn begin_frame(&mut self, ctx: &egui::Context) {
        if let Some(maximized) = ctx.input(|input| input.viewport().maximized) {
            self.ui.maximized = maximized;
        }
        if self.exit_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if ctx.input(|input| input.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.request_exit(ctx);
        }
        self.poll_worker_events(ctx);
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
        let title = window_title(&self.tabs);
        if title != self.last_window_title {
            self.last_window_title = title.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
    }

    fn show_modals(&mut self, ctx: &egui::Context) {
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
                    ..
                } = self;
                if let Some(tab) = tabs.active_mut() {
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
    }
}

impl eframe::App for GridMapApp {
    // В eframe 0.38 обязательный метод отрисовки называется `ui` (не `update`).
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.begin_frame(&ctx);

        // 1. Шапка окна: меню, вкладки, «+», GitHub, кнопки окна.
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
                        .fill(palette().chrome_top)
                        .inner_margin(Margin::same(0)),
                )
                .show(ui, |ui| {
                    chrome_action = window_chrome(ui, tabs, ui_state);
                });
        }
        if chrome_action.is_some() {
            self.apply_chrome_action(&ctx, chrome_action);
        }

        // 2. Тулбар атласа.
        let mut bar_action = ChromeAction::None;
        {
            let tabs = &self.tabs;
            let ui_state = &self.ui;
            egui::Panel::top("gridmap_top_bar")
                .resizable(false)
                .show_separator_line(false)
                .exact_size(TOP_BAR_HEIGHT)
                .frame(
                    Frame::new()
                        .fill(palette().chrome_top)
                        .inner_margin(Margin::same(0)),
                )
                .show(ui, |ui| {
                    bar_action = show_top_bar(ui, tabs, ui_state);
                });
        }
        if bar_action.is_some() {
            self.apply_chrome_action(&ctx, bar_action);
        }

        // 3. Инспектор справа.
        let mut inspector_delete: Option<InspectorDeleteRequest> = None;
        if self.ui.inspector_open {
            let Self {
                tabs, inspector, ..
            } = self;
            if let Some(tab) = tabs.active_mut() {
                inspector_delete = show_inspector_panel(ui, tab, inspector).delete_request;
            }
        }

        // 4. Полотно: ввод → отрисовка → пустое состояние → inline-редактор →
        //    контекстное меню → панель инструментов → подтверждение удаления.
        let mut canvas_outcome = InputOutcome::default();
        {
            let Self {
                tabs,
                textures,
                canvas,
                last_viewport,
                ..
            } = self;
            egui::CentralPanel::default()
                .frame(
                    Frame::new()
                        .fill(palette().bg)
                        .inner_margin(Margin::same(0)),
                )
                .show(ui, |ui| {
                    let viewport = ui.max_rect();
                    *last_viewport = viewport;
                    let Some(tab) = tabs.active_mut() else {
                        return;
                    };
                    let mut outcome = InputOutcome::default();
                    if let Some(request) = inspector_delete.take() {
                        outcome.merge(request_inspector_delete(tab, canvas, request));
                    }
                    outcome.merge(handle_canvas_input_egui(&ctx, viewport, tab, canvas));

                    let painter = ui.painter().clone();
                    let mut overlay = CanvasOverlay::new();
                    overlay.apply_selection(&tab.selection, &tab.project);
                    overlay.show_resize_handles =
                        tab.tool == Tool::Select && matches!(tab.selection, Selection::Location(_));
                    canvas.apply_to_overlay(&mut overlay);
                    let render_state = CanvasRenderState {
                        project: &tab.project,
                        assets: &tab.assets,
                        camera: tab.camera,
                        tab_id: tab.tab_id,
                        overlay: &overlay,
                        route_highlight: tab.route_highlight.as_ref(),
                    };
                    let _frame_info = render_canvas(&painter, viewport, &render_state, textures);
                    show_empty_state(ui, &tab.project);
                    let inline = show_inline_editor(&ctx, viewport, tab);
                    outcome.repaint |= inline.repaint;
                    outcome.merge(show_context_menu(&ctx, tab, canvas, viewport));
                    outcome.merge(show_tool_rail(&ctx, tab, canvas, viewport));
                    outcome.merge(show_delete_confirmation(&ctx, tab, canvas));
                    canvas_outcome = outcome;
                });
        }
        self.handle_input_outcome(&ctx, canvas_outcome);

        // 5. Калькулятор маршрутов (плавающее окно).
        if self.ui.route_calculator_open {
            let Self {
                tabs,
                route_dialog,
                ui: ui_state,
                ..
            } = self;
            let state = route_dialog.get_or_insert_with(RouteDialogState::default);
            state.open = true;
            if let Some(tab) = tabs.active_mut() {
                show_route_calculator(&ctx, state, tab);
            }
            let closed = !state.open;
            if closed {
                *route_dialog = None;
                ui_state.route_calculator_open = false;
            }
        }

        // 6. Модальные и справочные окна, тосты.
        self.show_modals(&ctx);

        // 7. Изменение размера окна за края и углы.
        if !self.ui.maximized && !self.any_modal_open() {
            show_resize_borders(&ctx);
        }

        show_toasts(&ctx, &self.toasts);
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }
}

/// Запускает нативное окно приложения без системных украшений.
pub fn run() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("GridMapHelper")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([1100.0, 700.0])
            .with_decorations(false),
        ..Default::default()
    };

    eframe::run_native(
        "GridMapHelper",
        options,
        Box::new(|cc| Ok(Box::new(GridMapApp::new(cc)))),
    )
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

/// Меняет название проекта одной записью истории (для окна сохранения и тестов).
///
/// В `app::actions` отдельного действия для названия проекта нет; функция
/// записывает снимок `before` в `History` и обрезает название до `MAX_TITLE_CHARS`.
pub fn set_project_title(tab: &mut AtlasTab, title: impl Into<String>) -> bool {
    let title: String = title.into().chars().take(MAX_TITLE_CHARS).collect();
    if tab.project.title == title {
        return false;
    }
    let before = tab.project.clone();
    tab.project.title = title;
    tab.history.record(before, &tab.project)
}

/// Обрабатывает запрос удаления из инспектора по тем же правилам, что и `Delete`
/// на полотне: каскадные удаления — через подтверждение (`state.pending_delete`),
/// путь и заметка — сразу; все изменения идут через `app::actions`.
pub fn request_inspector_delete(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    request: InspectorDeleteRequest,
) -> InputOutcome {
    match request {
        InspectorDeleteRequest::Location(id) => {
            crate::canvas::request_delete_location(tab, state, &id)
        }
        InspectorDeleteRequest::Anchor(id) => crate::canvas::request_delete_anchor(tab, state, &id),
        InspectorDeleteRequest::Path(id) => crate::canvas::request_delete_path(tab, state, &id),
        InspectorDeleteRequest::Note(id) => crate::canvas::request_delete_note(tab, state, &id),
    }
}

/// Прогресс AVIF-кодирования вкладки для показа в тулбаре и окне сохранения.
///
/// Возвращает `Some((завершено, всего))`, пока в хранилище есть ассеты в статусе
/// `Encoding`. Счётчики пула накапливаются по поколению вкладки, поэтому
/// незавершённые ассеты добавляются к уже известному `total`.
#[must_use]
pub fn encoding_status_for(
    tab: &AtlasTab,
    progress: &HashMap<TabId, EncodingProgress>,
) -> Option<(usize, usize)> {
    let encoding_now = tab
        .assets
        .values()
        .filter(|asset| asset.status == AssetStatus::Encoding)
        .count();
    if encoding_now == 0 {
        return None;
    }
    let stored = progress.get(&tab.tab_id).copied().unwrap_or_default();
    let done = stored.completed.min(stored.total);
    let total = stored.total.max(done + encoding_now);
    Some((done, total))
}

fn find_open_tab(tabs: &TabSet, path: &FsPath) -> Option<TabId> {
    if let Some(tab_id) = tabs.find_by_path(path) {
        return Some(tab_id);
    }
    let canonical = std::fs::canonicalize(path).ok()?;
    tabs.tabs()
        .iter()
        .find(|tab| {
            tab.current_path
                .as_ref()
                .and_then(|open| std::fs::canonicalize(open).ok())
                .as_deref()
                == Some(canonical.as_path())
        })
        .map(|tab| tab.tab_id)
}

/// Определяет медиатип изображения по сигнатуре содержимого.
fn sniff_image_media_type(bytes: &[u8]) -> Result<&'static str, String> {
    let stripped = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let prefix_len = stripped.len().min(4096);
    let prefix = String::from_utf8_lossy(&stripped[..prefix_len]);
    let trimmed = prefix.trim_start();
    if trimmed.starts_with('<') && trimmed.to_ascii_lowercase().contains("<svg") {
        return Ok("image/svg+xml");
    }
    if crate::assets::decode::is_avif_bytes(bytes) {
        return Ok("image/avif");
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Ok("image/png");
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Ok("image/jpeg");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Ok("image/gif");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Ok("image/webp");
    }
    if bytes.starts_with(b"BM") {
        return Ok("image/bmp");
    }
    Err(
        "неподдерживаемый формат изображения (ожидаются PNG, JPEG, WebP, GIF, BMP, SVG или AVIF)"
            .to_owned(),
    )
}

/// Открывает папку или выделяет файл в системном файловом менеджере.
fn open_in_file_manager(path: &FsPath, select: bool) -> Result<(), String> {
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

#[cfg(test)]
mod tests;
