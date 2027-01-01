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
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Frame, Margin, Pos2, Rect, pos2, vec2};

use crate::assets::{
    AssetStatus, DecodedImage, JobToken, PipelineEvent, WorkerPool, asset_id_for_bytes,
    encode_data_url, register_pending_image_from_bytes, sniff_image_media_type,
};
use crate::canvas::{
    CanvasOverlay, CanvasRenderState, CanvasState, DOCK_WIDTH, InputOutcome, STATUS_BAR_HEIGHT,
    TextureCache, ZOOM_BUTTON_FACTOR, fit_atlas, handle_canvas_input_egui, paint_anchor_ghost,
    render_canvas, show_context_menu, show_delete_confirmation, show_empty_status_bar,
    show_empty_tool_dock, show_inline_editor, show_status_bar, show_tool_dock, zoom_by,
};
use crate::demo;
use crate::geometry::Camera;
use crate::model::AssetId;
use crate::model::limits::{MAX_IMAGE_BYTES, MAX_LOCATIONS};
use crate::persistence::read_project_file;
use crate::theme::palette;
use crate::ui::{
    CHROME_HEIGHT, ChromeAction, ConfirmChoice, ErrorDialog, GITHUB_URL, InspectorDeleteRequest,
    InspectorState, RouteDialogState, SaveDialogAction, SaveDialogError, SaveDialogState,
    SaveError, SaveMode, TOP_BAR_HEIGHT, add_recent_folder, check_target_not_open_elsewhere,
    save_tab_to, show_about_dialog, show_confirm_dialog, show_drop_overlay, show_empty_state,
    show_error_dialog, show_inspector_panel, show_resize_borders, show_route_calculator,
    show_save_dialog, show_shortcuts_dialog, show_toasts, show_top_bar, window_chrome,
    window_title,
};

pub mod actions;
pub mod files;
pub mod history;
pub mod state;
pub mod tab;
pub mod tabs;

pub use actions::*;
pub use files::*;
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
/// создаёт приложение с демо-вкладкой «Земли Семи Ветров», пустым кэшем текстур и
/// собственным пулом воркеров (отдельным от пула декодирования `TextureCache`).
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
            encoding: HashMap::new(),
            recent_folders: Vec::new(),
            toasts: Vec::new(),
            pending_after_save: None,
            pending_imports: HashMap::new(),
            exit_requested: false,
            last_viewport: Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 700.0)),
            toast_until: Vec::new(),
            last_window_title: String::new(),
        }
    }

    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        crate::theme::apply(&cc.egui_ctx);
        configure_style(&cc.egui_ctx);
        let mut app = Self::new_headless();
        app.app_icon = load_app_icon(&cc.egui_ctx);
        app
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
            ChromeAction::OpenGithub => self.open_github(ctx),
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
        self.canvas = CanvasState::new();
        self.switch_route_dialog(from, Some(new_id));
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
            self.canvas = CanvasState::new();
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
        if was_active {
            // Состояние закрытой активной вкладки больше не нужно; ниже восстановим
            // сессию калькулятора новой активной вкладки.
            self.route_dialog = None;
        }
        if self.tabs.is_empty() {
            // Последняя вкладка закрыта — оставляем пустой «Новый атлас».
            self.tabs.new_tab();
            self.canvas = CanvasState::new();
            self.restore_route_dialog_for_active();
        } else if was_active {
            self.canvas = CanvasState::new();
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
        }
        self.encoding.clear();
        self.pending_imports.clear();
        self.route_dialogs.clear();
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
                            let from = self.tabs.active_id();
                            self.tabs.activate(tab_id);
                            self.canvas = CanvasState::new();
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
                        self.canvas = CanvasState::new();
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
        let active_id = self.tabs.active_id();
        self.route_dialog = Some(
            active_id
                .and_then(|tab_id| self.route_dialogs.remove(&tab_id))
                .unwrap_or_default(),
        );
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
                self.route_dialog = Some(self.route_dialogs.remove(&to_id).unwrap_or_default());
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
        if self.ui.route_calculator_open || self.route_dialog.is_some() {
            self.close_route_dialog();
        } else {
            self.ui.route_calculator_open = true;
            let active_id = self.tabs.active_id();
            self.route_dialog = Some(
                active_id
                    .and_then(|tab_id| self.route_dialogs.remove(&tab_id))
                    .unwrap_or_default(),
            );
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
            }
        }
    }

    // ------------------------------------------------------------------
    // Сохранение
    // ------------------------------------------------------------------

    /// Открывает модальное окно «Сохранить атлас» для активной вкладки.
    pub fn open_save_dialog(&mut self) {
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
        save_dialog.open_for(tab, recent_folders.as_slice(), progress);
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
                let from = self.tabs.active_id();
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
                self.switch_route_dialog(from, Some(tab_id));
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
    /// декодирует. Ошибки чтения/формата/лимита возвращаются в [`ImportReport`] без
    /// показа диалогов; локации появляются после `poll_worker_events`.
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
    /// Проверяет размер и медиатип по сигнатуре, создаёт `Pending`-ассет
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
                            .enqueue_encode_asset(tab_id, asset_id, &mut tab.assets)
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
            .enqueue_encode_asset(tab_id, &asset_id, &mut tab.assets)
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
        self.handle_dropped_files(ctx);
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

        // 1. Шапка окна (32 px): меню, вкладки, «+», GitHub, кнопки окна.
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
                        .fill(palette().viewport)
                        .inner_margin(Margin::same(0)),
                )
                .show(ui, |ui| {
                    let viewport = ui.max_rect();
                    *last_viewport = viewport;
                    let Some(tab) = tabs.active_mut() else {
                        return;
                    };
                    let mut outcome = InputOutcome::default();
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
                    if let Some(ghost) = &canvas.ghost {
                        paint_anchor_ghost(&painter, viewport, tab.camera, ghost);
                    }
                    show_empty_state(ui, &tab.project);
                    let inline = show_inline_editor(&ctx, viewport, tab);
                    outcome.repaint |= inline.repaint;
                    outcome.merge(show_context_menu(&ctx, tab, canvas, viewport));
                    if !modal_open {
                        outcome.merge(show_delete_confirmation(&ctx, tab, canvas));
                    }
                    canvas_outcome = outcome;
                });
        }
        panel_outcome.merge(canvas_outcome);
        self.handle_input_outcome(&ctx, panel_outcome);

        // 7. Калькулятор маршрутов (плавающее окно).
        let mut route_window_closed = false;
        if self.ui.route_calculator_open && self.canvas.pending_delete.is_none() {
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
                route_window_closed = true;
            }
        }
        if route_window_closed {
            // Закрытие окна калькулятора завершает сессии маршрутов на всех вкладках:
            // сохранённые состояния удаляются, подсветка снимается.
            self.route_dialogs.clear();
            self.clear_all_route_highlights();
        }

        // 8. Модальные и справочные окна, тосты.
        self.show_modals(&ctx);

        // 9. Изменение размера окна за края и углы.
        if !self.ui.maximized && !self.any_modal_open() {
            show_resize_borders(&ctx);
        }

        show_toasts(&ctx, &self.toasts);
        show_drop_overlay(&ctx);
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }
}

/// Запускает нативное окно приложения без системных украшений.
pub fn run() -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("GridMapHelper")
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([1100.0, 700.0])
        .with_decorations(false)
        .with_drag_and_drop(true);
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
        Box::new(|cc| Ok(Box::new(GridMapApp::new(cc)))),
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

#[cfg(test)]
mod tests;
