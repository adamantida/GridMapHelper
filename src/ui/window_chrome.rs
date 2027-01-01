//! Тёмная шапка окна без системных украшений: меню «Файл» / «Вид» / «Репозиторий» /
//! «Справка», полоса вкладок с крестиками и «+», кнопка GitHub и кнопки окна.
//!
//! Шапка только рисует элементы и возвращает [`ChromeAction`]; бизнес-логика
//! (вкладки, подтверждения, файловые операции, вид) живёт в `app`. Перетаскивание
//! за свободную часть шапки и двойной клик обрабатываются здесь же через
//! `ViewportCommand::StartDrag` / `Maximized`; изменение размера за края и углы —
//! [`show_resize_borders`] через `ViewportCommand::BeginResize`.

use egui::{
    Align, Color32, Context, CornerRadius, CursorIcon, FontId, Layout, PointerButton, Rect,
    ResizeDirection, Sense, Stroke, Ui, UiBuilder, ViewportCommand, pos2, vec2,
};

use crate::app::{AppUiState, AtlasTab, TabSet};
use crate::theme::palette::CONTROL_RADIUS;
use crate::theme::{FontRole, palette, with_alpha};

use super::top_bar::{UiIcon, paint_ui_icon};
use super::widgets::{keyboard_activated, paint_focus_ring, paint_rounded_line};

pub use crate::app::files::projects_dir;

/// Высота собственной шапки окна.
pub const CHROME_HEIGHT: f32 = 32.0;

/// Ширина кнопки окна (свернуть / развернуть / закрыть).
const WINDOW_BUTTON_WIDTH: f32 = 46.0;
/// Ширина кнопки GitHub в правом блоке шапки.
const GITHUB_BUTTON_WIDTH: f32 = 32.0;
/// Ширина разделителя с вертикальной линией.
const CHROME_SEPARATOR_WIDTH: f32 = 3.0;

/// URL репозитория GitHub. Пока не настроен (`None`), кнопка GitHub неактивна
/// и показывает подсказку. Можно задать при сборке переменной окружения
/// `GRIDMAP_GITHUB_URL`.
pub const GITHUB_URL: Option<&str> = option_env!("GRIDMAP_GITHUB_URL");

/// Команда, выбранная в шапке окна или тулбаре атласа.
///
/// Обрабатывается в `GridMapApp::apply_chrome_action`; enum не зависит от egui и
/// пригоден для headless-тестов.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ChromeAction {
    /// Действия нет.
    #[default]
    None,
    /// «Создать проект» / «+»: новая пустая вкладка «Новый атлас».
    NewProject,
    /// Сделать вкладку активной.
    ActivateTab(crate::app::TabId),
    /// Закрыть вкладку (с подтверждением, если она грязная).
    CloseTab(crate::app::TabId),
    /// «Файл → Открыть…»: выбрать `.gridmap` и открыть (или активировать) вкладку.
    OpenProject,
    /// «Загрузить» / «Добавить изображение»: импорт изображений в текущую вкладку.
    ImportImages,
    /// «Сохранить» / «Файл → Сохранить…»: всегда открыть окно сохранения.
    Save,
    /// «Выход» или крестик окна: закрыть окно (с подтверждением для грязных вкладок).
    Exit,
    /// Свернуть окно.
    Minimize,
    /// Развернуть или восстановить окно.
    ToggleMaximize,
    /// Отменить последнее действие активной вкладки.
    Undo,
    /// Повторить отменённое действие активной вкладки.
    Redo,
    /// Приблизить полотно.
    ZoomIn,
    /// Отдалить полотно.
    ZoomOut,
    /// «Вписать всё».
    Fit,
    /// Показать или скрыть инспектор.
    ToggleInspector,
    /// Открыть или закрыть калькулятор маршрутов.
    ToggleRouteCalculator,
    /// Открыть папку проектов в проводнике.
    OpenProjectsFolder,
    /// Показать текущий файл в проводнике (`explorer /select,`).
    RevealCurrentFile,
    /// Скопировать путь текущего файла в буфер обмена.
    CopyPath,
    /// «Справка → Горячие клавиши».
    Shortcuts,
    /// «Справка → О программе».
    About,
    /// Открыть настроенный URL репозитория GitHub.
    OpenGithub,
}

impl ChromeAction {
    /// Есть ли действие (не [`ChromeAction::None`]).
    #[must_use]
    pub fn is_some(&self) -> bool {
        !matches!(self, Self::None)
    }
}

/// Настроен ли URL репозитория GitHub.
#[must_use]
pub fn github_available() -> bool {
    GITHUB_URL.is_some_and(|url| !url.trim().is_empty())
}

/// Заголовок окна: активный проект, маркер несохранённых изменений и имя приложения.
#[must_use]
pub fn window_title(tabs: &TabSet) -> String {
    match tabs.active() {
        Some(tab) => {
            let marker = if tab.dirty() { " •" } else { "" };
            format!("{}{} — GridMapHelper", tab.display_title(), marker)
        }
        None => "GridMapHelper".to_owned(),
    }
}

// ----------------------------------------------------------------------
// Отрисовка шапки
// ----------------------------------------------------------------------

/// Рисует шапку окна в `ui` (высота [`CHROME_HEIGHT`]).
///
/// `App` оборачивает вызов в `egui::Panel::top` с точной высотой. Свободная часть
/// шапки перетаскивает окно (`StartDrag`), двойной клик по ней возвращает
/// [`ChromeAction::ToggleMaximize`].
pub fn window_chrome(ui: &mut Ui, tabs: &TabSet, state: &AppUiState) -> ChromeAction {
    let p = palette();
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, CHROME_HEIGHT), Sense::hover());
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, CornerRadius::ZERO, p.chrome);
    painter.line_segment(
        [
            pos2(rect.left(), rect.bottom() - 0.5),
            pos2(rect.right(), rect.bottom() - 0.5),
        ],
        Stroke::new(1.0, p.line),
    );
    let ctx = ui.ctx().clone();
    let mut action = ChromeAction::None;

    // Фоновая поверхность перетаскивания: регистрируется до интерактивных
    // элементов, поэтому кнопки, меню и вкладки получают клик первыми.
    let drag = ui.interact(
        rect,
        ui.scope_id().with("gridmap_chrome_drag"),
        Sense::click_and_drag(),
    );
    if drag.double_clicked() {
        action = ChromeAction::ToggleMaximize;
    } else if drag.drag_started_by(PointerButton::Primary) {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }

    // Кнопки окна 46×32 и GitHub справа.
    let right_width = WINDOW_BUTTON_WIDTH * 3.0 + CHROME_SEPARATOR_WIDTH + GITHUB_BUTTON_WIDTH;
    let right_rect = Rect::from_min_max(
        pos2(rect.right() - right_width, rect.top()),
        pos2(rect.right(), rect.bottom()),
    );
    let maximized = state.maximized;
    let github_on = github_available();
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(right_rect)
            .layout(Layout::right_to_left(Align::Center)),
        |ui| {
            ui.set_clip_rect(right_rect);
            ui.spacing_mut().item_spacing.x = 0.0;
            if window_button(ui, UiIcon::Close, true, "Закрыть окно", true) {
                action = ChromeAction::Exit;
            }
            if window_button(
                ui,
                if maximized {
                    UiIcon::Restore
                } else {
                    UiIcon::Maximize
                },
                true,
                if maximized {
                    "Восстановить окно"
                } else {
                    "Развернуть окно"
                },
                false,
            ) {
                action = ChromeAction::ToggleMaximize;
            }
            if window_button(ui, UiIcon::Minimize, true, "Свернуть окно", false) {
                action = ChromeAction::Minimize;
            }
            chrome_separator(ui);
            let github_tip = if github_on {
                "Открыть репозиторий на GitHub"
            } else {
                "Репозиторий GitHub пока не настроен"
            };
            if github_button(ui, github_on, github_tip) {
                action = ChromeAction::OpenGithub;
            }
        },
    );

    // Меню слева.
    let menu_font = FontId::new(12.0, FontRole::Sans.family());
    let menu_labels = ["Файл", "Вид", "Репозиторий", "Справка"];
    let mut menus_w = 0.0_f32;
    for (index, label) in menu_labels.iter().enumerate() {
        let text_w = painter
            .layout_no_wrap((*label).to_owned(), menu_font.clone(), p.text_2)
            .size()
            .x;
        menus_w += text_w + 16.0;
        if index > 0 {
            menus_w += 2.0;
        }
    }
    let menus_left = rect.left() + 8.0;
    let menus_rect = Rect::from_min_max(
        pos2(menus_left, rect.top() + 4.0),
        pos2(menus_left + menus_w + 10.0, rect.bottom() - 4.0),
    );
    let has_file = tabs
        .active()
        .and_then(|tab| tab.current_path.as_ref())
        .is_some();
    let has_active = tabs.active().is_some();
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(menus_rect)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            ui.set_clip_rect(Rect::from_min_max(
                menus_rect.min,
                pos2(rect.right(), menus_rect.bottom()),
            ));
            let widgets = &mut ui.visuals_mut().widgets;
            widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            widgets.inactive.fg_stroke = Stroke::new(1.0, p.text_2);
            widgets.hovered.weak_bg_fill = p.surface_hover;
            widgets.hovered.bg_fill = p.surface_hover;
            widgets.hovered.fg_stroke = Stroke::new(1.0, p.text);
            widgets.active.weak_bg_fill = p.panel_3;
            widgets.active.bg_fill = p.panel_3;
            widgets.active.fg_stroke = Stroke::new(1.0, p.text);
            widgets.open.weak_bg_fill = p.panel_3;
            widgets.open.bg_fill = p.panel_3;
            widgets.open.fg_stroke = Stroke::new(1.0, p.text);
            for state in [
                &mut widgets.inactive,
                &mut widgets.hovered,
                &mut widgets.active,
                &mut widgets.open,
            ] {
                state.corner_radius = CornerRadius::same(CONTROL_RADIUS as u8);
            }
            ui.style_mut()
                .text_styles
                .insert(egui::TextStyle::Button, FontRole::Sans.font_id(12.0));
            ui.spacing_mut().button_padding = vec2(8.0, 3.0);
            ui.spacing_mut().interact_size.y = 24.0;
            ui.spacing_mut().item_spacing.x = 2.0;
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("Файл", |ui| {
                    ui.set_min_width(236.0);
                    if ui
                        .add(egui::Button::new("Создать проект").shortcut_text("Ctrl+N"))
                        .clicked()
                    {
                        action = ChromeAction::NewProject;
                        ui.close();
                    }
                    if ui
                        .add(egui::Button::new("Открыть…").shortcut_text("Ctrl+O"))
                        .clicked()
                    {
                        action = ChromeAction::OpenProject;
                        ui.close();
                    }
                    if ui
                        .add(egui::Button::new("Сохранить…").shortcut_text("Ctrl+S"))
                        .clicked()
                    {
                        action = ChromeAction::Save;
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .add_enabled(has_active, egui::Button::new("Закрыть вкладку"))
                        .clicked()
                    {
                        if let Some(tab_id) = tabs.active_id() {
                            action = ChromeAction::CloseTab(tab_id);
                        }
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Выход").clicked() {
                        action = ChromeAction::Exit;
                        ui.close();
                    }
                });
                ui.menu_button("Вид", |ui| {
                    ui.set_min_width(260.0);
                    if ui
                        .add_enabled(has_active, egui::Button::new("Приблизить"))
                        .clicked()
                    {
                        action = ChromeAction::ZoomIn;
                        ui.close();
                    }
                    if ui
                        .add_enabled(has_active, egui::Button::new("Отдалить"))
                        .clicked()
                    {
                        action = ChromeAction::ZoomOut;
                        ui.close();
                    }
                    if ui
                        .add_enabled(has_active, egui::Button::new("Вписать всё"))
                        .clicked()
                    {
                        action = ChromeAction::Fit;
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .add(egui::Button::new("Инспектор").selected(state.inspector_open))
                        .clicked()
                    {
                        action = ChromeAction::ToggleInspector;
                        ui.close();
                    }
                    if ui
                        .add(
                            egui::Button::new("Калькулятор маршрутов")
                                .selected(state.route_calculator_open),
                        )
                        .clicked()
                    {
                        action = ChromeAction::ToggleRouteCalculator;
                        ui.close();
                    }
                });
                ui.menu_button("Репозиторий", |ui| {
                    ui.set_min_width(310.0);
                    if ui.button("Открыть папку проектов").clicked() {
                        action = ChromeAction::OpenProjectsFolder;
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            has_file,
                            egui::Button::new("Показать текущий файл в проводнике"),
                        )
                        .clicked()
                    {
                        action = ChromeAction::RevealCurrentFile;
                        ui.close();
                    }
                    if ui
                        .add_enabled(has_file, egui::Button::new("Скопировать путь"))
                        .clicked()
                    {
                        action = ChromeAction::CopyPath;
                        ui.close();
                    }
                    ui.separator();
                    let label = if github_on {
                        "Открыть репозиторий на GitHub"
                    } else {
                        "GitHub пока не настроен"
                    };
                    if ui
                        .add_enabled(github_on, egui::Button::new(label))
                        .clicked()
                    {
                        action = ChromeAction::OpenGithub;
                        ui.close();
                    }
                });
                ui.menu_button("Справка", |ui| {
                    ui.set_min_width(210.0);
                    if ui.button("Горячие клавиши").clicked() {
                        action = ChromeAction::Shortcuts;
                        ui.close();
                    }
                    if ui.button("О программе").clicked() {
                        action = ChromeAction::About;
                        ui.close();
                    }
                });
            });
        },
    );

    // Полоса вкладок между меню и кнопками окна. Кнопка «+» зарезервирована
    // справа вне прокручиваемой области и всегда доступна; сами вкладки при
    // переполнении прокручиваются горизонтально.
    let tabs_left = menus_left + menus_w + 16.0;
    let tabs_right = right_rect.left() - 4.0;
    if tabs_right > tabs_left + 30.0 {
        let plus_size = 26.0;
        let plus_rect = Rect::from_min_size(
            pos2(tabs_right - plus_size, rect.center().y - plus_size * 0.5),
            vec2(plus_size, plus_size),
        );
        let scroll_rect = Rect::from_min_max(
            pos2(tabs_left, rect.top()),
            pos2(plus_rect.left() - 6.0, rect.bottom()),
        );
        if scroll_rect.width() > 8.0 {
            let last_active_key = egui::Id::unique("gridmap_tabs_last_active");
            let active_id = tabs.active_id();
            let last_active = ui
                .ctx()
                .data(|data| data.get_temp::<Option<crate::app::TabId>>(last_active_key))
                .flatten();
            let active_changed = last_active != active_id;
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(scroll_rect)
                    .layout(Layout::left_to_right(Align::Center)),
                |ui| {
                    ui.set_clip_rect(scroll_rect);
                    // Полоса только горизонтальная: обычное колесо мыши тоже должно
                    // прокручивать её по X (без Shift).
                    ui.style_mut().always_scroll_the_only_direction = true;
                    egui::ScrollArea::horizontal()
                        .id_salt("gridmap_tabs_scroll")
                        .auto_shrink([false, false])
                        .max_width(scroll_rect.width())
                        .max_height(scroll_rect.height())
                        // Мгновенное позиционирование active-вкладки без анимации:
                        // scroll_to_rect применяется в конце этого же кадра.
                        .animated(false)
                        .scroll_bar_visibility(
                            egui::containers::scroll_area::ScrollBarVisibility::AlwaysHidden,
                        )
                        .show(ui, |ui| {
                            let title_font = FontRole::SansBold.font_id(11.5);
                            ui.horizontal_centered(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                for tab in tabs.tabs() {
                                    let text_w = ui
                                        .painter()
                                        .layout_no_wrap(
                                            tab.display_title().to_owned(),
                                            title_font.clone(),
                                            Color32::WHITE,
                                        )
                                        .size()
                                        .x;
                                    let width = (text_w
                                        + 10.0
                                        + 8.0
                                        + 2.0
                                        + 22.0
                                        + if tab.dirty() { 11.0 } else { 0.0 })
                                    .clamp(96.0, 196.0);
                                    let active = active_id == Some(tab.tab_id);
                                    let (body_clicked, close_clicked, tab_rect) =
                                        tab_widget(ui, tab, width, active, tab.dirty());
                                    if active && active_changed {
                                        ui.scroll_to_rect(tab_rect, Some(Align::Center));
                                    }
                                    if close_clicked {
                                        action = ChromeAction::CloseTab(tab.tab_id);
                                    } else if body_clicked && !active {
                                        action = ChromeAction::ActivateTab(tab.tab_id);
                                    }
                                }
                            });
                        });
                },
            );
            ui.ctx()
                .data_mut(|data| data.insert_temp(last_active_key, active_id));
        }
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(plus_rect)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.set_clip_rect(plus_rect.expand(2.0));
                if plus_button(ui) {
                    action = ChromeAction::NewProject;
                }
            },
        );
    }
    action
}

fn tab_widget(
    ui: &mut Ui,
    tab: &AtlasTab,
    width: f32,
    active: bool,
    dirty: bool,
) -> (bool, bool, Rect) {
    let p = palette();
    let title_font = FontRole::SansBold.font_id(11.5);
    let close_w = 22.0;
    // Между body и крестиком действует item_spacing = 2 px полосы вкладок.
    let body_w = (width - close_w - 2.0).max(40.0);
    let (body_rect, body_resp) =
        ui.allocate_exact_size(vec2(body_w, CHROME_HEIGHT), Sense::click());
    let (close_rect, close_resp) =
        ui.allocate_exact_size(vec2(close_w, CHROME_HEIGHT), Sense::click());
    let body_hovered = body_resp.hovered();
    let close_hovered = close_resp.hovered();
    let hovered = body_hovered || close_hovered;
    let body_keyboard = keyboard_activated(ui, &body_resp);
    let close_keyboard = keyboard_activated(ui, &close_resp);
    let show_close = active || hovered || body_resp.has_focus() || close_resp.has_focus();
    let tab_rect = body_rect.union(close_rect);
    let painter = ui.painter().clone();

    let text_color = if active || hovered { p.text } else { p.text_2 };
    let fill = if active {
        Some(p.panel_2)
    } else if hovered {
        Some(p.surface_hover)
    } else {
        None
    };
    if let Some(fill) = fill {
        painter.rect_filled(tab_rect, CornerRadius::ZERO, fill);
    }
    if active {
        painter.line_segment(
            [
                pos2(tab_rect.left(), tab_rect.bottom() - 1.0),
                pos2(tab_rect.right(), tab_rect.bottom() - 1.0),
            ],
            Stroke::new(2.0, p.accent),
        );
    }
    if body_resp.has_focus() {
        paint_focus_ring(&painter, body_rect.shrink(2.0), 2.0);
    }

    let mut text_left = body_rect.left() + 10.0;
    if dirty {
        painter.circle_filled(pos2(text_left + 3.0, body_rect.center().y), 3.0, p.accent);
        text_left += 11.0;
    }
    let max_text_w = (body_rect.right() - 8.0 - text_left).max(10.0);
    let title = super::widgets::truncate_text(
        &painter,
        tab.display_title(),
        title_font.clone(),
        max_text_w,
    );
    let galley = painter.layout_no_wrap(title, title_font, text_color);
    painter.galley(
        pos2(text_left, body_rect.center().y - galley.size().y * 0.5),
        galley,
        text_color,
    );
    let body_clicked = body_resp.clicked() || body_keyboard;
    let _ = body_resp.on_hover_text(format!(
        "{}{}",
        tab.display_title(),
        if dirty {
            " · есть несохранённые изменения"
        } else {
            ""
        }
    ));

    let close_bg = close_rect.shrink2(vec2(2.0, 6.0));
    if close_hovered {
        painter.rect_filled(
            close_bg,
            CornerRadius::same(CONTROL_RADIUS as u8),
            if active {
                p.danger_soft
            } else {
                p.surface_hover
            },
        );
    }
    if close_resp.has_focus() {
        paint_focus_ring(&painter, close_bg, CONTROL_RADIUS);
    }
    if show_close {
        let close_color = if close_hovered {
            p.danger_hover
        } else if active {
            p.text_2
        } else {
            p.muted
        };
        let center = close_rect.center();
        let d = 3.5;
        let close_stroke = Stroke::new(1.4, close_color);
        paint_rounded_line(
            &painter,
            &[
                pos2(center.x - d, center.y - d),
                pos2(center.x + d, center.y + d),
            ],
            close_stroke,
        );
        paint_rounded_line(
            &painter,
            &[
                pos2(center.x - d, center.y + d),
                pos2(center.x + d, center.y - d),
            ],
            close_stroke,
        );
    }
    let close_clicked = (close_resp.clicked() || close_keyboard) && show_close;
    let _ = close_resp.on_hover_text("Закрыть вкладку");
    (body_clicked, close_clicked, tab_rect)
}

fn plus_button(ui: &mut Ui) -> bool {
    let p = palette();
    let (rect, response) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    let hovered = response.hovered();
    let keyboard = keyboard_activated(ui, &response);
    let clicked = response.clicked() || keyboard;
    let painter = ui.painter().clone();
    let radius = CornerRadius::same(CONTROL_RADIUS as u8);
    if hovered {
        painter.rect_filled(rect, radius, p.surface_hover);
    }
    if response.has_focus() {
        paint_focus_ring(&painter, rect, CONTROL_RADIUS);
    }
    let color = if hovered { p.accent } else { p.text_2 };
    paint_ui_icon(&painter, rect.center(), 16.0, UiIcon::Plus, color);
    let _ = response.on_hover_text("Новый атлас");
    clicked
}

fn window_button(ui: &mut Ui, icon: UiIcon, enabled: bool, tooltip: &str, danger: bool) -> bool {
    let p = palette();
    let (rect, response) =
        ui.allocate_exact_size(vec2(WINDOW_BUTTON_WIDTH, CHROME_HEIGHT), Sense::click());
    let hovered = enabled && response.hovered();
    let keyboard = enabled && keyboard_activated(ui, &response);
    let clicked = enabled && (response.clicked() || keyboard);
    let painter = ui.painter().clone();
    if hovered {
        let fill = if danger {
            p.window_close_hover
        } else {
            p.surface_hover
        };
        painter.rect_filled(rect, CornerRadius::ZERO, fill);
    }
    if enabled && response.has_focus() {
        // Кольцо внутрь кнопки, чтобы не обрезалось границей шапки/окна.
        paint_focus_ring(&painter, rect.shrink(2.0), CONTROL_RADIUS);
    }
    let color = if !enabled {
        with_alpha(p.text_2, 82)
    } else if hovered {
        p.text
    } else {
        p.text_2
    };
    paint_ui_icon(&painter, rect.center(), 16.0, icon, color);
    let _ = response.on_hover_text(tooltip);
    clicked
}

fn github_button(ui: &mut Ui, enabled: bool, tooltip: &str) -> bool {
    let p = palette();
    let (rect, response) =
        ui.allocate_exact_size(vec2(GITHUB_BUTTON_WIDTH, CHROME_HEIGHT), Sense::click());
    let hovered = enabled && response.hovered();
    let keyboard = enabled && keyboard_activated(ui, &response);
    let clicked = enabled && (response.clicked() || keyboard);
    let painter = ui.painter().clone();
    let hover_rect = rect.shrink2(vec2(3.0, 4.0));
    if hovered {
        painter.rect_filled(
            hover_rect,
            CornerRadius::same(CONTROL_RADIUS as u8),
            p.surface_hover,
        );
    }
    if enabled && response.has_focus() {
        paint_focus_ring(&painter, hover_rect, CONTROL_RADIUS);
    }
    let color = if !enabled {
        with_alpha(p.text_2, 82)
    } else if hovered {
        p.text
    } else {
        p.text_2
    };
    paint_ui_icon(&painter, rect.center(), 16.0, UiIcon::Github, color);
    let _ = response.on_hover_text(tooltip);
    clicked
}

fn chrome_separator(ui: &mut Ui) {
    let p = palette();
    let (rect, _) =
        ui.allocate_exact_size(vec2(CHROME_SEPARATOR_WIDTH, CHROME_HEIGHT), Sense::hover());
    ui.painter().line_segment(
        [
            pos2(rect.center().x, rect.center().y - 8.0),
            pos2(rect.center().x, rect.center().y + 8.0),
        ],
        Stroke::new(1.0, p.line),
    );
}

// ----------------------------------------------------------------------
// Изменение размера окна за края и углы
// ----------------------------------------------------------------------

/// Невидимые зоны изменения размера вдоль краёв и в углах окна.
///
/// Вызывается в конце кадра `App::ui`, когда нет модальных окон и окно не
/// развёрнуто. Нажатие с перетаскиванием в зоне отправляет
/// `ViewportCommand::BeginResize` соответствующего направления.
pub fn show_resize_borders(ctx: &Context) {
    let bounds = ctx.content_rect();
    if bounds.width() <= 0.0 || bounds.height() <= 0.0 {
        return;
    }
    const EDGE: f32 = 5.0;
    const CORNER: f32 = 12.0;
    let zones: [(ResizeDirection, Rect, CursorIcon); 8] = [
        (
            ResizeDirection::West,
            Rect::from_min_max(
                bounds.min,
                pos2(bounds.left() + EDGE, bounds.bottom() - CORNER),
            ),
            CursorIcon::ResizeHorizontal,
        ),
        (
            ResizeDirection::East,
            Rect::from_min_max(
                pos2(bounds.right() - EDGE, bounds.top() + CORNER),
                pos2(bounds.right(), bounds.bottom() - CORNER),
            ),
            CursorIcon::ResizeHorizontal,
        ),
        (
            ResizeDirection::North,
            Rect::from_min_max(
                pos2(bounds.left() + CORNER, bounds.top()),
                pos2(bounds.right() - CORNER, bounds.top() + EDGE),
            ),
            CursorIcon::ResizeVertical,
        ),
        (
            ResizeDirection::South,
            Rect::from_min_max(
                pos2(bounds.left() + CORNER, bounds.bottom() - EDGE),
                pos2(bounds.right() - CORNER, bounds.bottom()),
            ),
            CursorIcon::ResizeVertical,
        ),
        (
            ResizeDirection::NorthWest,
            Rect::from_min_size(bounds.min, vec2(CORNER, CORNER)),
            CursorIcon::ResizeNwSe,
        ),
        (
            ResizeDirection::NorthEast,
            Rect::from_min_max(
                pos2(bounds.right() - CORNER, bounds.top()),
                pos2(bounds.right(), bounds.top() + CORNER),
            ),
            CursorIcon::ResizeNeSw,
        ),
        (
            ResizeDirection::SouthWest,
            Rect::from_min_max(
                pos2(bounds.left(), bounds.bottom() - CORNER),
                pos2(bounds.left() + CORNER, bounds.bottom()),
            ),
            CursorIcon::ResizeNeSw,
        ),
        (
            ResizeDirection::SouthEast,
            Rect::from_min_max(
                pos2(bounds.right() - CORNER, bounds.bottom() - CORNER),
                bounds.max,
            ),
            CursorIcon::ResizeNwSe,
        ),
    ];
    for (index, (direction, rect, cursor)) in zones.into_iter().enumerate() {
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            continue;
        }
        let id = egui::Id::unique(("gridmap_resize_border", index));
        let response = egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .movable(false)
            .interactable(true)
            .constrain(false)
            .show(ctx, |ui| {
                let (_, response) = ui.allocate_exact_size(rect.size(), Sense::drag());
                response
            })
            .inner;
        if response.hovered() || response.dragged() {
            ctx.set_cursor_icon(cursor);
        }
        if response.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }
}
