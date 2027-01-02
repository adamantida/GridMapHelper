//! Плавающее окно «Калькулятор маршрутов»: альтернативные маршруты и матрица.
//!
//! Окно использует только `routes` (Йен/Дейкстра/Флойд—Уоршелл) и `model`;
//! выбранный маршрут подсвечивается через `AtlasTab::set_route_highlight`.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use egui::{
    Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Label, Margin, Pos2, Rect, Response,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::app::AtlasTab;
use crate::model::{MAX_ROUTE_ALTERNATIVES, PathId, Project, visible_project};
use crate::routes::{CostMatrix, Route, RouteError, RouteGraph, RouteNodeId, alternative_routes};
use crate::theme::{
    BUTTON_HEIGHT, CONTROL_RADIUS, FLOATING_RADIUS, FontRole, PANEL_RADIUS, palette,
};

use super::modals::{FlatButtonKind, activated, flat_button, floating_shadow, paint_resize_grip};
use super::plural_ru;
use super::top_bar::{UiIcon, paint_ui_icon};
use super::widgets::{
    anchor_full_label, field_label, flat_combo_scope, keyboard_activated, location_display_name,
    paint_focus_ring, truncate_text,
};

/// Высота шапки плавающего окна калькулятора (px).
const HEADER_HEIGHT: f32 = 36.0;
/// Ширина окна калькулятора по умолчанию (px).
pub(crate) const ROUTE_CALCULATOR_DEFAULT_WIDTH: f32 = 460.0;
/// Высота окна калькулятора по умолчанию (px).
pub(crate) const ROUTE_CALCULATOR_DEFAULT_HEIGHT: f32 = 420.0;
/// Минимальная ширина окна калькулятора (px).
pub(crate) const ROUTE_CALCULATOR_MIN_WIDTH: f32 = 420.0;
/// Минимальная высота окна калькулятора (px).
pub(crate) const ROUTE_CALCULATOR_MIN_HEIGHT: f32 = 340.0;
/// Максимальное число видимых точек, для которого строится матрица в режиме «Точки».
pub const MAX_POINT_MATRIX_NODES: usize = 200;

/// Активная вкладка калькулятора.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RouteTab {
    /// Список альтернативных маршрутов «Откуда → Куда».
    #[default]
    Routes,
    /// Матрица минимальных затрат времени между всеми локациями.
    Matrix,
}

/// Режим узлов калькулятора: точки привязки или агрегированные локации.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RouteNodeMode {
    /// Узлы графа — точки привязки (якоря); подписи «Локация · Точка».
    #[default]
    Points,
    /// Узлы графа — локации (агрегированный расчёт по локациям).
    Locations,
}

impl RouteNodeMode {
    /// Все режимы в порядке переключателя.
    pub const ALL: [Self; 2] = [Self::Points, Self::Locations];

    /// Короткая подпись режима для переключателя.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Points => "Точки",
            Self::Locations => "Локации",
        }
    }

    const fn selection_hint(self) -> &'static str {
        match self {
            Self::Points => "Выберите точку",
            Self::Locations => "Выберите локацию",
        }
    }
}

/// Состояние окна калькулятора маршрутов (хранится в `App`).
///
/// Кэш матрицы и отпечаток проекта приватны; для создания используйте
/// [`RouteDialogState::default`]. Поля можно читать и менять из `App`/тестов.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteDialogState {
    /// Окно открыто; `App` может убрать состояние, когда стало `false`.
    pub open: bool,
    /// Активная вкладка.
    pub tab: RouteTab,
    /// Режим узлов: точки (по умолчанию) или локации.
    pub mode: RouteNodeMode,
    /// Выбранный узел «Откуда» (локация или точка).
    pub from: Option<RouteNodeId>,
    /// Выбранный узел «Куда» (локация или точка).
    pub to: Option<RouteNodeId>,
    /// До 5 альтернативных маршрутов в порядке `routes`.
    pub routes: Vec<Route>,
    /// Индекс выбранного (подсвеченного) маршрута.
    pub selected: Option<usize>,
    /// Ошибка последнего расчёта.
    pub error: Option<RouteError>,
    /// Был ли выполнен расчёт для текущей пары (включая пустой результат).
    pub calculated: bool,
    /// Позиция окна из настроек, применяется один раз при первом показе.
    pub restore_pos: Option<[f32; 2]>,
    /// Размер окна из настроек, применяется один раз при первом показе.
    pub restore_size: Option<[f32; 2]>,
    /// Фактический прямоугольник окна в последнем кадре (для сохранения в настройки).
    pub last_rect: Option<egui::Rect>,
    fingerprint: Option<u64>,
    matrix_cache: Option<(u64, RouteNodeMode, CostMatrix)>,
    matrix_scroll: Vec2,
    matrix_selected_row: Option<usize>,
}

impl Default for RouteDialogState {
    fn default() -> Self {
        Self {
            open: true,
            tab: RouteTab::Routes,
            mode: RouteNodeMode::Points,
            from: None,
            to: None,
            routes: Vec::new(),
            selected: None,
            error: None,
            calculated: false,
            restore_pos: None,
            restore_size: None,
            last_rect: None,
            fingerprint: None,
            matrix_cache: None,
            matrix_scroll: Vec2::ZERO,
            matrix_selected_row: None,
        }
    }
}

/// Причина, по которой вместо списка маршрутов показывается пустое состояние.
#[derive(Debug, Clone, PartialEq)]
pub enum RoutesEmptyState {
    /// В атласе нет ни одной локации.
    NoLocations,
    /// В видимых локациях нет ни одной точки привязки (режим «Точки»).
    NoPoints,
    /// Выбраны не обе локации (или выбранной локации больше нет в проекте).
    IncompleteSelection,
    /// Выбраны не обе точки (или выбранной точки больше нет в проекте).
    IncompletePointSelection,
    /// «Откуда» и «Куда» совпадают.
    SameLocation,
    /// Выбранные точки «Откуда» и «Куда» совпадают.
    SamePoint,
    /// Расчёт ещё не запускался для текущей пары.
    NotCalculated,
    /// Расчёт по точкам ещё не запускался для текущей пары.
    NotCalculatedPoints,
    /// Расчёт выполнен, но маршрутов в нужном направлении нет.
    NoRoute,
    /// Расчёт по точкам выполнен, но маршрутов в нужном направлении нет.
    NoPointRoute,
    /// `routes` вернул ошибку.
    Error(RouteError),
}

impl RoutesEmptyState {
    /// Текст пустого состояния для окна калькулятора.
    pub fn message(&self) -> String {
        match self {
            Self::NoLocations => {
                "В атласе пока нет локаций. Добавьте локации и пути — тогда калькулятор построит маршруты."
                    .to_owned()
            }
            Self::NoPoints => {
                "В видимых локациях нет точек привязки. Добавьте точки на локации — тогда калькулятор построит маршруты между ними."
                    .to_owned()
            }
            Self::IncompleteSelection => {
                "Выберите, откуда и куда построить маршрут: нужны две разные локации.".to_owned()
            }
            Self::IncompletePointSelection => {
                "Выберите, откуда и куда построить маршрут: нужны две разные точки привязки."
                    .to_owned()
            }
            Self::SameLocation => {
                "Откуда и куда совпадают. Выберите разные локации.".to_owned()
            }
            Self::SamePoint => {
                "Откуда и куда совпадают. Выберите разные точки.".to_owned()
            }
            Self::NotCalculated => {
                "Выберите локации и нажмите «Рассчитать» — покажем до 5 вариантов пути.".to_owned()
            }
            Self::NotCalculatedPoints => {
                "Выберите точки и нажмите «Рассчитать» — покажем до 5 вариантов пути.".to_owned()
            }
            Self::NoRoute => {
                "Маршрут не найден: из выбранной локации нет пути в нужном направлении. Проверьте направление стрелок или выберите другую пару."
                    .to_owned()
            }
            Self::NoPointRoute => {
                "Маршрут не найден: из выбранной точки нет пути в нужном направлении. Проверьте направление стрелок или выберите другую пару точек."
                    .to_owned()
            }
            Self::Error(error) => format!("Не удалось рассчитать маршрут: {error}."),
        }
    }
}

/// Форматирует число часов без единицы измерения: `72`, `3,5`, `—` для неконечных.
pub fn format_hours_value(hours: f32) -> String {
    if !hours.is_finite() {
        return "—".to_owned();
    }
    let rounded = (hours * 100.0).round() / 100.0;
    if (rounded - rounded.round()).abs() < 0.005 {
        (rounded.round() as i64).to_string()
    } else {
        let text = format!("{rounded:.2}");
        text.trim_end_matches('0')
            .trim_end_matches('.')
            .replace('.', ",")
    }
}

/// Форматирует часы для шагов маршрута: `48 ч`, `3,5 ч`, `—` для неконечных.
pub fn format_hours(hours: f32) -> String {
    if !hours.is_finite() {
        return "—".to_owned();
    }
    format!("{} ч", format_hours_value(hours))
}

/// Значение ячейки матрицы: `0` на диагонали, `72`, `—` для недостижимых пар.
pub fn format_matrix_value(hours: Option<f32>) -> String {
    match hours {
        Some(value) if value.is_finite() => format_hours_value(value),
        _ => "—".to_owned(),
    }
}

/// Итог маршрута: `48 ч ≈ 2 дня`; для времени меньше суток — `8 ч`.
///
/// Дни округляются до десятых (дробная часть — через запятую) и согласуются
/// с числом: `1 день`, `2 дня`, `5 дней`; для дробных — `3,3 дня`.
pub fn format_hours_days(hours: f32) -> String {
    if !hours.is_finite() {
        return "—".to_owned();
    }
    let hours_text = format_hours(hours);
    if hours < 24.0 {
        return hours_text;
    }
    let days = hours / 24.0;
    let rounded = (days * 10.0).round() / 10.0;
    let is_integer = (rounded - rounded.round()).abs() < 0.05;
    let days_text = if is_integer {
        (rounded.round() as i64).to_string()
    } else {
        format!("{rounded:.1}").replace('.', ",")
    };
    let word = if is_integer {
        plural_ru(rounded.round() as u64, "день", "дня", "дней")
    } else {
        "дня"
    };
    format!("{hours_text} ≈ {days_text} {word}")
}

/// Пустое состояние вкладки «Маршруты» или `None`, если есть что показать.
pub fn routes_empty_state(project: &Project, state: &RouteDialogState) -> Option<RoutesEmptyState> {
    match state.mode {
        RouteNodeMode::Locations => routes_empty_state_locations(project, state),
        RouteNodeMode::Points => routes_empty_state_points(project, state),
    }
}

fn routes_empty_state_locations(
    project: &Project,
    state: &RouteDialogState,
) -> Option<RoutesEmptyState> {
    if project.locations.is_empty() {
        return Some(RoutesEmptyState::NoLocations);
    }
    if project.locations.len() < 2 {
        return Some(RoutesEmptyState::IncompleteSelection);
    }
    let exists = |node: &RouteNodeId| matches!(node, RouteNodeId::Location(id) if project.locations.iter().any(|location| &location.id == id));
    let (Some(from), Some(to)) = (&state.from, &state.to) else {
        return Some(RoutesEmptyState::IncompleteSelection);
    };
    if !exists(from) || !exists(to) {
        return Some(RoutesEmptyState::IncompleteSelection);
    }
    if from == to {
        return Some(RoutesEmptyState::SameLocation);
    }
    if let Some(error) = &state.error {
        return Some(RoutesEmptyState::Error(error.clone()));
    }
    if !state.calculated {
        return Some(RoutesEmptyState::NotCalculated);
    }
    if state.routes.is_empty() {
        return Some(RoutesEmptyState::NoRoute);
    }
    None
}

fn routes_empty_state_points(
    project: &Project,
    state: &RouteDialogState,
) -> Option<RoutesEmptyState> {
    if project.locations.is_empty() {
        return Some(RoutesEmptyState::NoLocations);
    }
    let nodes = route_nodes(project, RouteNodeMode::Points);
    if nodes.is_empty() {
        return Some(RoutesEmptyState::NoPoints);
    }
    if nodes.len() < 2 {
        return Some(RoutesEmptyState::IncompletePointSelection);
    }
    let (Some(from), Some(to)) = (&state.from, &state.to) else {
        return Some(RoutesEmptyState::IncompletePointSelection);
    };
    if !nodes.contains(from) || !nodes.contains(to) {
        return Some(RoutesEmptyState::IncompletePointSelection);
    }
    if from == to {
        return Some(RoutesEmptyState::SamePoint);
    }
    if let Some(error) = &state.error {
        return Some(RoutesEmptyState::Error(error.clone()));
    }
    if !state.calculated {
        return Some(RoutesEmptyState::NotCalculatedPoints);
    }
    if state.routes.is_empty() {
        return Some(RoutesEmptyState::NoPointRoute);
    }
    None
}

/// Показывает плавающее окно «Калькулятор маршрутов».
///
/// Состояние хранит `App` (`route_dialog: Option<RouteDialogState>`). При закрытии
/// крестиком `state.open` становится `false`, подсветка маршрута снимается.
/// Пересчёт при изменении проекта выполняется автоматически, если расчёт уже
/// выполнялся; смена пары «Откуда/Куда» сбрасывает результат до нажатия
/// «Рассчитать».
pub fn show_route_calculator(
    ctx: &egui::Context,
    state: &mut RouteDialogState,
    tab: &mut AtlasTab,
) {
    if !state.open {
        tab.clear_route_highlight();
        return;
    }
    sync_with_project(state, tab);
    // Расчёты, подсветка и кэш матрицы строятся только по видимому проекту:
    // эффективно скрытые локации/пути не участвуют в маршрутах и матрице.
    let mut visible = visible_project(&tab.project);
    ensure_matrix_cache(state, &visible);

    let p = palette();
    let window_id = Id::unique("gridmap_route_calculator");
    let drag_key = window_id.with("drag_pos");
    let pending_pos = ctx.data(|data| data.get_temp::<Pos2>(drag_key));
    let restore_pos = state
        .restore_pos
        .take()
        .filter(|pos| pos[0].is_finite() && pos[1].is_finite())
        .map(|pos| pos2(pos[0], pos[1]));
    let restore_size = state
        .restore_size
        .take()
        .filter(|size| size[0].is_finite() && size[1].is_finite() && size[0] > 0.0 && size[1] > 0.0)
        .map(|size| {
            vec2(
                size[0].max(ROUTE_CALCULATOR_MIN_WIDTH),
                size[1].max(ROUTE_CALCULATOR_MIN_HEIGHT),
            )
        });
    let applied_pos = restore_pos.or(pending_pos);
    if pending_pos.is_some() {
        ctx.data_mut(|data| data.remove_temp::<Pos2>(drag_key));
    }
    let origin = applied_pos
        .or_else(|| {
            ctx.memory(|memory| memory.area_rect(window_id))
                .map(|rect| rect.min)
        })
        .unwrap_or(pos2(340.0, 104.0));
    let mut close_requested = false;
    let mut drag_to = None;
    let mut window = egui::Window::new("Калькулятор маршрутов")
        .id(window_id)
        .title_bar(false)
        .movable(true)
        .collapsible(false)
        .resizable(true)
        .min_size(vec2(
            ROUTE_CALCULATOR_MIN_WIDTH,
            ROUTE_CALCULATOR_MIN_HEIGHT,
        ))
        .fade_in(false)
        .default_width(ROUTE_CALCULATOR_DEFAULT_WIDTH)
        .default_height(ROUTE_CALCULATOR_DEFAULT_HEIGHT)
        .default_pos(pos2(340.0, 104.0))
        .frame(
            Frame::new()
                .fill(p.panel_2)
                .stroke(Stroke::new(1.0, p.line))
                .corner_radius(CornerRadius::same(FLOATING_RADIUS as u8))
                .shadow(floating_shadow())
                .inner_margin(Margin::same(0)),
        );
    if let Some(pos) = applied_pos {
        window = window.current_pos(pos);
    }
    if let Some(size) = restore_size {
        // На кадре восстановления фиксируем желаемый размер в памяти `Resize`:
        // `max_size` подтягивает сохранённый `desired_size` к значению из настроек,
        // а со следующего кадра окно снова свободно меняет размер краями.
        window = window.default_size(size).max_size(size);
    }
    let shown = window.show(ctx, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        // Пустой фон перехватывает drag, чтобы окно перемещалось только за шапку,
        // а изменение размера шло через штатные края/угол `Window`.
        let _background = ui.interact(
            ui.max_rect(),
            window_id.with("content_bg"),
            Sense::click_and_drag(),
        );
        let width = ui.available_width();
        let (closed, moved) = window_header(ui, ctx, window_id, width, origin);
        close_requested = closed;
        drag_to = moved;
        Frame::new()
            .inner_margin(Margin {
                left: 14,
                right: 14,
                top: 10,
                bottom: 14,
            })
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                if let Some(new_mode) = mode_switch(ui, state.mode)
                    && new_mode != state.mode
                {
                    switch_mode(state, tab, new_mode);
                    sync_with_project(state, tab);
                    visible = visible_project(&tab.project);
                    ensure_matrix_cache(state, &visible);
                }
                ui.add_space(10.0);
                route_tabs(ui, state);
                ui.add_space(10.0);
                match state.tab {
                    RouteTab::Routes => routes_tab(ui, state, tab, &visible),
                    RouteTab::Matrix => matrix_tab(ui, state, &visible),
                }
            });
        let full_rect = ui.max_rect();
        let painter = ui.painter().with_clip_rect(full_rect);
        paint_resize_grip(&painter, full_rect, p.muted);
        // Заполняем оставшуюся высоту, чтобы `Window` сохранял размер после
        // изменения размера даже при коротком содержимом.
        let remaining = ui.available_size_before_wrap();
        if remaining.y > 0.0 {
            ui.allocate_space(vec2(remaining.x.max(0.0), remaining.y));
        }
    });
    if let Some(shown) = shown {
        state.last_rect = Some(shown.response.rect);
    }
    if let Some(next) = drag_to {
        ctx.data_mut(|data| data.insert_temp(drag_key, next));
    }
    if close_requested {
        state.open = false;
    }
    if !state.open {
        tab.clear_route_highlight();
    }
}

/// Шапка окна 36 px: заголовок Inter SemiBold 12.5 и линейная кнопка закрытия 16 px.
///
/// Возвращает `(закрыть, новая позиция окна при перетаскивании шапки)`.
fn window_header(
    ui: &mut Ui,
    ctx: &egui::Context,
    window_id: Id,
    width: f32,
    origin: Pos2,
) -> (bool, Option<Pos2>) {
    let p = palette();
    let (header_rect, _) = ui.allocate_exact_size(vec2(width, HEADER_HEIGHT), Sense::hover());
    let close_rect = Rect::from_center_size(
        pos2(header_rect.right() - 18.0, header_rect.center().y),
        vec2(28.0, 28.0),
    );
    let drag_rect = Rect::from_min_max(
        header_rect.min,
        pos2(
            (close_rect.left() - 4.0).max(header_rect.left()),
            header_rect.max.y,
        ),
    );
    let close_response = ui
        .interact(close_rect, window_id.with("close"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Закрыть");
    let drag_response = ui.interact(drag_rect, window_id.with("drag"), Sense::click_and_drag());
    let painter = ui.painter().with_clip_rect(header_rect);
    painter.line_segment(
        [
            pos2(header_rect.left(), header_rect.bottom() - 0.5),
            pos2(header_rect.right(), header_rect.bottom() - 0.5),
        ],
        Stroke::new(1.0, p.line),
    );
    let title = painter.layout_no_wrap(
        "Калькулятор маршрутов".to_owned(),
        FontId::new(12.5, FontRole::SansBold.family()),
        p.text,
    );
    painter.galley(
        pos2(
            header_rect.left() + 14.0,
            header_rect.center().y - title.size().y * 0.5,
        ),
        title,
        p.text,
    );
    let close_hovered = close_response.hovered();
    if close_hovered {
        painter.rect_filled(
            close_rect,
            CornerRadius::same(CONTROL_RADIUS as u8),
            p.surface_hover,
        );
    }
    if close_response.has_focus() {
        paint_focus_ring(&painter, close_rect, CONTROL_RADIUS);
    }
    paint_ui_icon(
        &painter,
        close_rect.center(),
        16.0,
        UiIcon::Close,
        if close_hovered { p.text } else { p.muted },
    );
    let moved = if drag_response.dragged() {
        ctx.request_repaint();
        Some(origin + drag_response.drag_delta())
    } else {
        None
    };
    (activated(ui, &close_response), moved)
}

fn routes_tab(ui: &mut Ui, state: &mut RouteDialogState, tab: &mut AtlasTab, visible: &Project) {
    let mode = state.mode;
    let choices = node_choices(visible, mode);
    let mut selection_changed = false;

    if choices.is_empty() {
        let empty = if mode == RouteNodeMode::Points && !visible.locations.is_empty() {
            RoutesEmptyState::NoPoints
        } else {
            RoutesEmptyState::NoLocations
        };
        empty_box(ui, &empty.message());
        return;
    }

    let width = ui.available_width();
    let swap_w = 34.0;
    let gap = 6.0;
    let combo_w = ((width - swap_w - gap * 2.0) / 2.0).max(100.0);
    let mut new_from = state.from.clone();
    let mut new_to = state.to.clone();
    let from_title = selected_title(&choices, state.from.as_ref(), mode);
    let to_title = selected_title(&choices, state.to.as_ref(), mode);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.vertical(|ui| {
            field_label(ui, "Откуда");
            ui.add_space(4.0);
            node_combo(
                ui,
                "gridmap_route_from",
                from_title,
                combo_w,
                &choices,
                &mut new_from,
                mode,
            );
        });
        ui.vertical(|ui| {
            ui.add_space(18.0);
            let swap = swap_button(ui, swap_w, BUTTON_HEIGHT);
            let swap_clicked = swap.clicked() || keyboard_activated(ui, &swap);
            let _ = swap.on_hover_text("Поменять местами");
            if swap_clicked {
                std::mem::swap(&mut new_from, &mut new_to);
            }
        });
        ui.vertical(|ui| {
            field_label(ui, "Куда");
            ui.add_space(4.0);
            node_combo(
                ui,
                "gridmap_route_to",
                to_title,
                combo_w,
                &choices,
                &mut new_to,
                mode,
            );
        });
    });
    if new_from != state.from || new_to != state.to {
        state.from = new_from;
        state.to = new_to;
        selection_changed = true;
    }
    if selection_changed {
        invalidate_routes(state, tab);
    }
    ui.add_space(8.0);
    let can_calculate = state.from.is_some() && state.to.is_some();
    let calculate = flat_button(
        ui,
        "Рассчитать",
        FlatButtonKind::Primary,
        width,
        can_calculate,
    );
    if can_calculate && activated(ui, &calculate) {
        recalculate(state, tab);
    }
    ui.add_space(10.0);

    if let Some(empty) = routes_empty_state(visible, state) {
        empty_box(ui, &empty.message());
        return;
    }

    let p = palette();
    let count = state.routes.len();
    let summary = format!("Найдено вариантов: {count} · максимум {MAX_ROUTE_ALTERNATIVES}");
    ui.add(
        Label::new(
            RichText::new(summary)
                .font(FontId::new(11.0, FontRole::Sans.family()))
                .color(p.muted),
        )
        .wrap(),
    );
    ui.add_space(6.0);
    let hint_text =
        "Нажмите на маршрут, чтобы подсветить его пути на полотне; остальные пути приглушаются.";
    let hint_font = FontId::new(11.0, FontRole::Sans.family());
    let hint_height = ui
        .painter()
        .layout(
            hint_text.to_owned(),
            hint_font.clone(),
            p.field_note,
            ui.available_width(),
        )
        .size()
        .y;
    let list_max_h = (ui.available_height() - hint_height - 8.0).max(56.0);
    let mut clicked_route = None;
    ScrollArea::vertical()
        .id_salt("gridmap_route_results")
        .max_height(list_max_h)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for (index, route) in state.routes.iter().enumerate() {
                let selected = state.selected == Some(index);
                if route_card(ui, route, index, selected, visible).clicked() {
                    clicked_route = Some(index);
                }
            }
        });
    if let Some(index) = clicked_route {
        select_route(state, tab, index);
    }
    ui.add_space(8.0);
    ui.add(Label::new(RichText::new(hint_text).font(hint_font).color(p.field_note)).wrap());
}

fn matrix_tab(ui: &mut Ui, state: &mut RouteDialogState, visible: &Project) {
    let p = palette();
    if visible.locations.is_empty() {
        empty_box(ui, &RoutesEmptyState::NoLocations.message());
        return;
    }
    if state.mode == RouteNodeMode::Points {
        let points = visible_anchor_count(visible);
        if points == 0 {
            empty_box(ui, &RoutesEmptyState::NoPoints.message());
            return;
        }
        if points > MAX_POINT_MATRIX_NODES {
            let message = format!(
                "В видимых локациях {points} {} — это больше лимита матрицы по точкам ({MAX_POINT_MATRIX_NODES}). Переключитесь на режим «Локации» или скройте часть локаций; маршруты по точкам при этом продолжают считаться.",
                plural_ru(points as u64, "точка", "точки", "точек")
            );
            empty_box(ui, &message);
            return;
        }
    }
    let titles: Vec<String> = match &state.matrix_cache {
        Some((_, cached_mode, matrix)) if *cached_mode == state.mode => matrix
            .nodes
            .iter()
            .map(|node| route_node_display(visible, node))
            .collect(),
        _ => Vec::new(),
    };
    let intro = match state.mode {
        RouteNodeMode::Locations => {
            "Минимальное время в пути, часы. Строки — откуда, столбцы — куда; «—» — маршрута в этом направлении нет."
        }
        RouteNodeMode::Points => {
            "Минимальное время в пути между точками, часы. Строки — откуда, столбцы — куда; «—» — маршрута в этом направлении нет."
        }
    };
    ui.add(
        Label::new(
            RichText::new(intro)
                .font(FontId::new(11.0, FontRole::Sans.family()))
                .color(p.muted),
        )
        .wrap(),
    );
    ui.add_space(8.0);
    let footnote_text = "Колесо мыши — прокрутка, Shift+колесо — по горизонтали.";
    let footnote_font = FontId::new(11.0, FontRole::Sans.family());
    let footnote_height = ui
        .painter()
        .layout(
            footnote_text.to_owned(),
            footnote_font.clone(),
            p.field_note,
            ui.available_width(),
        )
        .size()
        .y;
    let max_body_h =
        (ui.available_height() - footnote_height - 6.0 - MATRIX_HEADER_H).max(MATRIX_MIN_BODY_H);
    if let Some((_, cached_mode, matrix)) = &state.matrix_cache
        && *cached_mode == state.mode
    {
        draw_matrix(
            ui,
            matrix,
            &titles,
            &mut state.matrix_scroll,
            &mut state.matrix_selected_row,
            max_body_h,
        );
    }
    ui.add_space(6.0);
    ui.add(
        Label::new(
            RichText::new(footnote_text)
                .font(footnote_font)
                .color(p.field_note),
        )
        .wrap(),
    );
}

fn route_tabs(ui: &mut Ui, state: &mut RouteDialogState) {
    let p = palette();
    let width = ui.available_width();
    let gap = 8.0;
    let tab_w = ((width - gap) / 2.0).max(80.0);
    let (row_rect, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
    let painter = ui.painter().with_clip_rect(row_rect.expand(3.0));
    painter.line_segment(
        [
            pos2(row_rect.left(), row_rect.bottom() - 0.5),
            pos2(row_rect.right(), row_rect.bottom() - 0.5),
        ],
        Stroke::new(1.0, p.line),
    );
    for (index, (tab, label)) in [
        (RouteTab::Routes, "Маршруты"),
        (RouteTab::Matrix, "Матрица"),
    ]
    .into_iter()
    .enumerate()
    {
        let left = row_rect.left() + index as f32 * (tab_w + gap);
        let tab_rect =
            Rect::from_min_size(pos2(left, row_rect.top()), vec2(tab_w, row_rect.height()));
        let response = ui
            .interact(
                tab_rect,
                ui.scope_id().with(("route_tab", index)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        let active = state.tab == tab;
        let hovered = response.hovered();
        if hovered && !active {
            painter.rect_filled(
                tab_rect.shrink2(vec2(0.0, 2.0)),
                CornerRadius::same(CONTROL_RADIUS as u8),
                p.surface_hover,
            );
        }
        if active {
            let underline = Rect::from_min_size(
                pos2(tab_rect.left(), tab_rect.bottom() - 2.0),
                vec2(tab_rect.width(), 2.0),
            );
            painter.rect_filled(underline, CornerRadius::ZERO, p.accent);
        }
        if response.has_focus() {
            paint_focus_ring(&painter, tab_rect, CONTROL_RADIUS);
        }
        let color = if active || hovered { p.text } else { p.text_2 };
        let galley = painter.layout_no_wrap(
            label.to_owned(),
            FontId::new(12.0, FontRole::SansMedium.family()),
            color,
        );
        painter.galley(
            pos2(
                tab_rect.center().x - galley.size().x * 0.5,
                tab_rect.top() + (tab_rect.height() - 2.0 - galley.size().y) * 0.5,
            ),
            galley,
            color,
        );
        if activated(ui, &response) {
            state.tab = tab;
        }
    }
}

fn route_card(
    ui: &mut Ui,
    route: &Route,
    index: usize,
    selected: bool,
    project: &Project,
) -> Response {
    let p = palette();
    let width = ui.available_width();
    let pad = 10.0;
    let header_h = 24.0;
    let leg_line_h = 16.0;
    let leg_gap = 4.0;
    let height =
        pad + header_h + 6.0 + route.legs.len() as f32 * (leg_line_h * 2.0 + leg_gap) + pad
            - leg_gap;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let hovered = response.hovered();
    let fill = if selected {
        p.accent_soft
    } else if hovered {
        p.surface_hover
    } else {
        p.panel
    };
    let stroke = if selected {
        p.accent
    } else if hovered {
        p.line_strong
    } else {
        p.line
    };
    let painter = ui.painter().with_clip_rect(rect);
    let radius = CornerRadius::same(PANEL_RADIUS as u8);
    painter.rect_filled(rect, radius, fill);
    painter.rect_stroke(rect, radius, Stroke::new(1.0, stroke), StrokeKind::Inside);
    if selected {
        let strip_radius = CornerRadius {
            nw: PANEL_RADIUS as u8,
            sw: PANEL_RADIUS as u8,
            ne: 0,
            se: 0,
        };
        let strip = Rect::from_min_max(rect.min, pos2(rect.left() + 2.0, rect.max.y));
        painter.rect_filled(strip, strip_radius, p.accent);
    }

    let left = rect.left() + pad;
    let top = rect.top() + pad;
    let badge = Rect::from_min_size(pos2(left, top + 1.0), vec2(22.0, 22.0));
    let badge_radius = CornerRadius::same(CONTROL_RADIUS as u8);
    painter.rect_filled(
        badge,
        badge_radius,
        if selected { p.accent } else { p.panel_3 },
    );
    let badge_font = FontId::new(10.0, FontRole::MonoBold.family());
    let badge_text = (index + 1).to_string();
    let badge_color = if selected { p.accent_ink } else { p.text_2 };
    let badge_galley = painter.layout_no_wrap(badge_text, badge_font, badge_color);
    painter.galley(
        badge.center() - badge_galley.size() * 0.5,
        badge_galley,
        badge_color,
    );
    let total_text = format_hours_days(route.total_hours);
    let total_font = FontId::new(13.0, FontRole::MonoBold.family());
    let total_color = if selected { p.accent_bright } else { p.text };
    let total_galley = painter.layout_no_wrap(total_text, total_font, total_color);
    let total_pos = pos2(
        badge.right() + 9.0,
        badge.center().y - total_galley.size().y * 0.5,
    );
    painter.galley(total_pos, total_galley, total_color);
    if selected {
        let mark_font = FontId::new(10.5, FontRole::SansMedium.family());
        let mark = painter.layout_no_wrap("выбран".to_owned(), mark_font, p.accent_bright);
        let mark_pos = pos2(
            rect.right() - pad - mark.size().x,
            badge.center().y - mark.size().y * 0.5,
        );
        painter.galley(mark_pos, mark, p.accent_bright);
    }

    let mut y = top + header_h + 6.0;
    for (leg_index, leg) in route.legs.iter().enumerate() {
        let step = leg_index + 1;
        let step_text = format!("{step}.");
        let mono_font = FontId::new(10.0, FontRole::Mono.family());
        let step_color = p.muted;
        let step_galley = painter.layout_no_wrap(step_text, mono_font, step_color);
        painter.galley(
            pos2(left + 1.0, y + (leg_line_h - step_galley.size().y) * 0.5),
            step_galley,
            step_color,
        );
        let hours_text = format_hours(leg.hours);
        let hours_font = FontId::new(10.5, FontRole::MonoBold.family());
        let hours_color = p.accent_bright;
        let hours_galley = painter.layout_no_wrap(hours_text, hours_font, hours_color);
        let hours_x = rect.right() - pad - hours_galley.size().x;
        painter.galley(
            pos2(hours_x, y + (leg_line_h - hours_galley.size().y) * 0.5),
            hours_galley,
            hours_color,
        );
        let name_font = FontId::new(11.5, FontRole::SansMedium.family());
        let name_x = left + 18.0;
        let name_max = (hours_x - 8.0 - name_x).max(30.0);
        let name = truncate_text(
            &painter,
            &path_display_name(project, &leg.path_id),
            name_font.clone(),
            name_max,
        );
        let name_color = p.text;
        let name_galley = painter.layout_no_wrap(name, name_font, name_color);
        painter.galley(
            pos2(name_x, y + (leg_line_h - name_galley.size().y) * 0.5),
            name_galley,
            name_color,
        );
        let route_line = format!(
            "{} — {}",
            route_node_display(project, &leg.from),
            route_node_display(project, &leg.to)
        );
        let sub_font = FontId::new(10.5, FontRole::Sans.family());
        let sub_max = (rect.right() - pad - name_x).max(30.0);
        let sub = truncate_text(&painter, &route_line, sub_font.clone(), sub_max);
        let sub_color = p.muted;
        let sub_galley = painter.layout_no_wrap(sub, sub_font, sub_color);
        let sub_y = y + leg_line_h;
        painter.galley(
            pos2(name_x, sub_y + (leg_line_h - sub_galley.size().y) * 0.5),
            sub_galley,
            sub_color,
        );
        y += leg_line_h * 2.0 + leg_gap;
    }
    response
}

fn sync_with_project(state: &mut RouteDialogState, tab: &mut AtlasTab) {
    let visible = visible_project(&tab.project);
    let fingerprint = project_fingerprint(&visible, state.mode);
    let project_changed = state.fingerprint != Some(fingerprint);
    let nodes = route_nodes(&visible, state.mode);
    let exists = |node: &RouteNodeId| nodes.contains(node);
    let mut selection_changed = false;
    if state.from.as_ref().is_none_or(|node| !exists(node)) {
        state.from = nodes.first().cloned();
        selection_changed = true;
    }
    if state.to.as_ref().is_none_or(|node| !exists(node)) {
        state.to = nodes.get(1).or_else(|| nodes.first()).cloned();
        selection_changed = true;
    }
    if project_changed {
        state.fingerprint = Some(fingerprint);
        state.matrix_cache = None;
        state.matrix_scroll = Vec2::ZERO;
        state.matrix_selected_row = None;
        state.routes.clear();
        state.selected = None;
        state.error = None;
        tab.clear_route_highlight();
    }
    if state.calculated && (project_changed || selection_changed) {
        recalculate(state, tab);
    }
}

fn project_fingerprint(project: &Project, mode: RouteNodeMode) -> u64 {
    let mut hasher = DefaultHasher::new();
    mode.hash(&mut hasher);
    project.locations.len().hash(&mut hasher);
    for location in &project.locations {
        location.id.hash(&mut hasher);
        for anchor in &location.anchors {
            anchor.id.hash(&mut hasher);
        }
    }
    project.paths.len().hash(&mut hasher);
    for path in &project.paths {
        path.id.hash(&mut hasher);
        path.from.hash(&mut hasher);
        path.to.hash(&mut hasher);
        path.travel_hours.to_bits().hash(&mut hasher);
        path.bidirectional.hash(&mut hasher);
    }
    hasher.finish()
}

fn invalidate_routes(state: &mut RouteDialogState, tab: &mut AtlasTab) {
    state.routes.clear();
    state.selected = None;
    state.error = None;
    state.calculated = false;
    tab.clear_route_highlight();
}

fn recalculate(state: &mut RouteDialogState, tab: &mut AtlasTab) {
    state.error = None;
    state.routes.clear();
    state.selected = None;
    let (Some(from), Some(to)) = (state.from.clone(), state.to.clone()) else {
        state.calculated = false;
        tab.clear_route_highlight();
        return;
    };
    state.calculated = true;
    if from == to {
        tab.clear_route_highlight();
        return;
    }
    let visible = visible_project(&tab.project);
    let nodes = route_nodes(&visible, state.mode);
    if !nodes.contains(&from) || !nodes.contains(&to) {
        tab.clear_route_highlight();
        return;
    }
    let graph = match state.mode {
        RouteNodeMode::Points => RouteGraph::from_project_points(&visible),
        RouteNodeMode::Locations => RouteGraph::from_project(&visible),
    };
    match alternative_routes(&graph, &from, &to) {
        Ok(routes) => {
            state.routes = routes;
            if state.routes.is_empty() {
                tab.clear_route_highlight();
            } else {
                select_route(state, tab, 0);
            }
        }
        Err(error) => {
            state.error = Some(error);
            tab.clear_route_highlight();
        }
    }
}

fn select_route(state: &mut RouteDialogState, tab: &mut AtlasTab, index: usize) {
    let Some(route) = state.routes.get(index) else {
        return;
    };
    let path_ids = route.path_ids();
    state.selected = Some(index);
    tab.set_route_highlight(path_ids);
}

/// Вариант выбора узла в ComboBox «Откуда/Куда».
#[derive(Debug, Clone)]
struct NodeChoice {
    node: RouteNodeId,
    label: String,
    group: Option<String>,
}

/// Узлы видимого проекта в порядке режима: локации или все их якоря.
fn route_nodes(project: &Project, mode: RouteNodeMode) -> Vec<RouteNodeId> {
    let mut nodes = Vec::new();
    match mode {
        RouteNodeMode::Locations => {
            for location in &project.locations {
                nodes.push(RouteNodeId::Location(location.id.clone()));
            }
        }
        RouteNodeMode::Points => {
            for location in &project.locations {
                for anchor in &location.anchors {
                    nodes.push(RouteNodeId::Anchor(anchor.id.clone()));
                }
            }
        }
    }
    nodes
}

fn visible_anchor_count(project: &Project) -> usize {
    project
        .locations
        .iter()
        .map(|location| location.anchors.len())
        .sum()
}

/// Подпись узла: название локации или «Локация · Точка».
fn route_node_display(project: &Project, node: &RouteNodeId) -> String {
    match node {
        RouteNodeId::Location(id) => project
            .locations
            .iter()
            .find(|location| &location.id == id)
            .map(location_display_name)
            .unwrap_or_else(|| "?".to_owned()),
        RouteNodeId::Anchor(id) => project
            .locations
            .iter()
            .find_map(|location| {
                location
                    .anchors
                    .iter()
                    .position(|anchor| &anchor.id == id)
                    .map(|index| anchor_full_label(location, index, &location.anchors[index]))
            })
            .unwrap_or_else(|| "?".to_owned()),
    }
}

fn node_choices(project: &Project, mode: RouteNodeMode) -> Vec<NodeChoice> {
    let mut choices = Vec::new();
    match mode {
        RouteNodeMode::Locations => {
            for location in &project.locations {
                choices.push(NodeChoice {
                    node: RouteNodeId::Location(location.id.clone()),
                    label: location_display_name(location),
                    group: None,
                });
            }
        }
        RouteNodeMode::Points => {
            for location in &project.locations {
                let group = location_display_name(location);
                for (index, anchor) in location.anchors.iter().enumerate() {
                    choices.push(NodeChoice {
                        node: RouteNodeId::Anchor(anchor.id.clone()),
                        label: anchor_full_label(location, index, anchor),
                        group: (index == 0).then(|| group.clone()),
                    });
                }
            }
        }
    }
    choices
}

fn selected_title(
    choices: &[NodeChoice],
    selected: Option<&RouteNodeId>,
    mode: RouteNodeMode,
) -> String {
    selected
        .and_then(|node| {
            choices
                .iter()
                .find(|choice| &choice.node == node)
                .map(|choice| choice.label.clone())
        })
        .unwrap_or_else(|| mode.selection_hint().to_owned())
}

/// Пересобирает кэш матрицы при смене отпечатка/режима; при превышении лимита
/// точек матрица не строится.
fn ensure_matrix_cache(state: &mut RouteDialogState, visible: &Project) {
    let fingerprint = project_fingerprint(visible, state.mode);
    let cache_fresh = state
        .matrix_cache
        .as_ref()
        .is_some_and(|(cached_fp, cached_mode, _)| {
            *cached_fp == fingerprint && *cached_mode == state.mode
        });
    if cache_fresh {
        return;
    }
    state.matrix_scroll = Vec2::ZERO;
    state.matrix_selected_row = None;
    if state.mode == RouteNodeMode::Points && visible_anchor_count(visible) > MAX_POINT_MATRIX_NODES
    {
        state.matrix_cache = None;
        return;
    }
    let matrix = match state.mode {
        RouteNodeMode::Points => CostMatrix::from_project_points(visible),
        RouteNodeMode::Locations => CostMatrix::from_project(visible),
    };
    state.matrix_cache = Some((fingerprint, state.mode, matrix));
}

/// Переключает режим узлов, сбрасывает выбор, результаты, подсветку и кэш матрицы.
fn switch_mode(state: &mut RouteDialogState, tab: &mut AtlasTab, mode: RouteNodeMode) {
    if state.mode == mode {
        return;
    }
    state.mode = mode;
    state.from = None;
    state.to = None;
    state.routes.clear();
    state.selected = None;
    state.error = None;
    state.calculated = false;
    state.fingerprint = None;
    state.matrix_cache = None;
    state.matrix_scroll = Vec2::ZERO;
    state.matrix_selected_row = None;
    tab.clear_route_highlight();
}

/// Сегментированный переключатель «Точки / Локации» с клавиатурой, фокусом и AccessKit.
fn mode_switch(ui: &mut Ui, current: RouteNodeMode) -> Option<RouteNodeMode> {
    let p = palette();
    let width = ui.available_width();
    let height = 30.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let outer_radius = CornerRadius::same(CONTROL_RADIUS as u8);
    let painter = ui.painter().with_clip_rect(rect.expand(3.0));
    painter.rect_filled(rect, outer_radius, p.segmented_bg);
    painter.rect_stroke(
        rect,
        outer_radius,
        Stroke::new(1.0, p.line),
        StrokeKind::Inside,
    );
    let padding = 2.0;
    let gap = 2.0;
    let count = RouteNodeMode::ALL.len() as f32;
    let seg_width = ((width - padding * 2.0 - gap * (count - 1.0)) / count).max(10.0);
    let seg_radius = CornerRadius::same((CONTROL_RADIUS - 1.0).max(0.0) as u8);
    let mut clicked = None;
    for (index, mode) in RouteNodeMode::ALL.into_iter().enumerate() {
        let seg_rect = Rect::from_min_size(
            pos2(
                rect.left() + padding + index as f32 * (seg_width + gap),
                rect.top() + padding,
            ),
            vec2(seg_width, height - padding * 2.0),
        );
        let response = ui
            .interact(
                seg_rect,
                ui.scope_id().with(("route_node_mode", index)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Узлы расчёта: точки привязки или локации");
        let active = mode == current;
        let hovered = response.hovered();
        let pressed = response.is_pointer_button_down_on();
        let focused = response.has_focus();
        let activated_click = response.clicked() || keyboard_activated(ui, &response);
        if response.clicked() {
            response.request_focus();
        }
        let fill = if active {
            p.segmented_active
        } else if pressed {
            p.panel_3
        } else if hovered {
            p.surface_hover
        } else {
            Color32::TRANSPARENT
        };
        if fill != Color32::TRANSPARENT {
            painter.rect_filled(seg_rect, seg_radius, fill);
        }
        if focused {
            paint_focus_ring(&painter, seg_rect, CONTROL_RADIUS);
        }
        let color = if active {
            p.segmented_active_text
        } else if hovered || pressed {
            p.text
        } else {
            p.segmented_text
        };
        let galley = painter.layout_no_wrap(
            mode.label().to_owned(),
            FontId::new(11.5, FontRole::SansMedium.family()),
            color,
        );
        painter.galley(seg_rect.center() - galley.size() * 0.5, galley, color);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, true, active, mode.label())
        });
        if activated_click {
            clicked = Some(mode);
        }
    }
    clicked
}

fn path_display_name(project: &Project, id: &PathId) -> String {
    project
        .paths
        .iter()
        .find(|path| &path.id == id)
        .map(|path| {
            let trimmed = path.name.trim();
            if trimmed.is_empty() {
                "Без названия".to_owned()
            } else {
                trimmed.to_owned()
            }
        })
        .unwrap_or_else(|| "?".to_owned())
}

fn empty_box(ui: &mut Ui, message: &str) {
    let p = palette();
    egui::Frame::new()
        .fill(p.panel)
        .stroke(Stroke::new(1.0, p.line))
        .corner_radius(CornerRadius::same(PANEL_RADIUS as u8))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                Label::new(
                    RichText::new(message)
                        .font(FontId::new(12.0, FontRole::Sans.family()))
                        .color(p.text_2),
                )
                .wrap(),
            );
        });
}

/// ComboBox выбора узла (локации или точки, с группировкой точек по локациям).
fn node_combo(
    ui: &mut Ui,
    id_salt: &str,
    selected: String,
    width: f32,
    choices: &[NodeChoice],
    selection: &mut Option<RouteNodeId>,
    mode: RouteNodeMode,
) {
    let p = palette();
    flat_combo_scope(ui, BUTTON_HEIGHT, |ui| {
        egui::ComboBox::from_id_salt(id_salt)
            .selected_text(selected)
            .width(width)
            .icon(|ui, rect, visuals, _open| {
                let center = rect.center();
                let stroke = Stroke::new(1.5, visuals.fg_stroke.color);
                let half = 4.0;
                ui.painter().line_segment(
                    [
                        pos2(center.x - half, center.y - half * 0.55),
                        pos2(center.x, center.y + half * 0.55),
                    ],
                    stroke,
                );
                ui.painter().line_segment(
                    [
                        pos2(center.x, center.y + half * 0.55),
                        pos2(center.x + half, center.y - half * 0.55),
                    ],
                    stroke,
                );
            })
            .show_ui(ui, |ui| {
                if choices.is_empty() {
                    ui.label(RichText::new("Нет доступных узлов").color(p.muted));
                    return;
                }
                if mode == RouteNodeMode::Points {
                    let mut current_group: Option<&str> = None;
                    for choice in choices {
                        if let Some(group) = choice.group.as_deref()
                            && current_group != Some(group)
                        {
                            current_group = Some(group);
                            ui.add_space(3.0);
                            ui.label(
                                RichText::new(group)
                                    .font(FontId::new(10.5, FontRole::SansMedium.family()))
                                    .color(p.muted),
                            );
                        }
                        ui.selectable_value(selection, Some(choice.node.clone()), &choice.label);
                    }
                } else {
                    for choice in choices {
                        ui.selectable_value(selection, Some(choice.node.clone()), &choice.label);
                    }
                }
            });
    })
}

/// Кнопка смены направлений «Откуда/Куда»: линейная векторная иконка 16 px.
fn swap_button(ui: &mut Ui, width: f32, height: f32) -> Response {
    let p = palette();
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();
    let fill = if pressed {
        p.panel_3
    } else if hovered {
        p.surface_hover
    } else {
        p.input_bg
    };
    let stroke = if hovered || pressed {
        p.line_strong
    } else {
        p.line
    };
    let painter = ui.painter().with_clip_rect(rect.expand(3.0));
    let radius = CornerRadius::same(CONTROL_RADIUS as u8);
    painter.rect_filled(rect, radius, fill);
    painter.rect_stroke(rect, radius, Stroke::new(1.0, stroke), StrokeKind::Inside);
    if response.has_focus() {
        paint_focus_ring(&painter, rect, CONTROL_RADIUS);
    }
    let color = if hovered || pressed { p.text } else { p.text_2 };
    let center = rect.center();
    let stroke = Stroke::new(1.5, color);
    let y_top = center.y - 3.0;
    let y_bottom = center.y + 3.0;
    painter.line_segment(
        [pos2(center.x - 6.0, y_top), pos2(center.x + 6.0, y_top)],
        stroke,
    );
    painter.line_segment(
        [
            pos2(center.x + 6.0, y_top),
            pos2(center.x + 3.0, y_top - 3.0),
        ],
        stroke,
    );
    painter.line_segment(
        [
            pos2(center.x + 6.0, y_top),
            pos2(center.x + 3.0, y_top + 3.0),
        ],
        stroke,
    );
    painter.line_segment(
        [
            pos2(center.x - 6.0, y_bottom),
            pos2(center.x + 6.0, y_bottom),
        ],
        stroke,
    );
    painter.line_segment(
        [
            pos2(center.x - 6.0, y_bottom),
            pos2(center.x - 3.0, y_bottom - 3.0),
        ],
        stroke,
    );
    painter.line_segment(
        [
            pos2(center.x - 6.0, y_bottom),
            pos2(center.x - 3.0, y_bottom + 3.0),
        ],
        stroke,
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

const MATRIX_HEADER_H: f32 = 28.0;
const MATRIX_ROW_H: f32 = 28.0;
const MATRIX_ROW_HEADER_W: f32 = 132.0;
const MATRIX_CELL_W: f32 = 94.0;
const MATRIX_MIN_BODY_H: f32 = 84.0;

#[allow(clippy::needless_range_loop)]
fn draw_matrix(
    ui: &mut Ui,
    matrix: &CostMatrix,
    titles: &[String],
    scroll: &mut Vec2,
    selected_row: &mut Option<usize>,
    max_body_h: f32,
) {
    let p = palette();
    let count = matrix.size();
    if count == 0 {
        return;
    }
    if selected_row.is_some_and(|row| row >= count) {
        *selected_row = None;
    }
    let avail = ui.available_width();
    let table_w = MATRIX_ROW_HEADER_W + count as f32 * MATRIX_CELL_W;
    let max_x = (table_w - avail).max(0.0);
    let body_content_h = count as f32 * MATRIX_ROW_H;
    let body_h = body_content_h.min(max_body_h.max(1.0));
    let max_y = (body_content_h - body_h).max(0.0);
    scroll.x = scroll.x.clamp(0.0, max_x);
    scroll.y = scroll.y.clamp(0.0, max_y);
    let total_h = MATRIX_HEADER_H + body_h;
    let (rect, response) = ui.allocate_exact_size(vec2(avail, total_h), Sense::click());
    if response.hovered() {
        let (delta, shift) = ui.input(|input| (input.smooth_scroll_delta, input.modifiers.shift));
        if shift && delta.x == 0.0 {
            scroll.x = (scroll.x - delta.y).clamp(0.0, max_x);
        } else {
            scroll.x = (scroll.x - delta.x).clamp(0.0, max_x);
            scroll.y = (scroll.y - delta.y).clamp(0.0, max_y);
        }
    }

    let painter = ui.painter().with_clip_rect(rect);
    let left = rect.left();
    let top = rect.top();
    let data_left = left + MATRIX_ROW_HEADER_W;
    let body_top = top + MATRIX_HEADER_H;
    let body_bottom = body_top + body_h;
    let header_bottom = body_top;
    let body_rect = Rect::from_min_max(pos2(left, body_top), pos2(rect.right(), body_bottom));
    painter.rect_filled(body_rect, CornerRadius::ZERO, p.panel);

    let first_row = ((scroll.y / MATRIX_ROW_H).floor() as usize).min(count);
    let last_row = (((scroll.y + body_h) / MATRIX_ROW_H).ceil() as usize).min(count);
    let body_clip = Rect::from_min_max(pos2(left, body_top), pos2(rect.right(), body_bottom));
    let pointer = ui.input(|input| input.pointer.hover_pos());
    let hovered_row = pointer.and_then(|pos| {
        if body_clip.contains(pos) {
            let row = ((pos.y - body_top + scroll.y) / MATRIX_ROW_H).floor() as isize;
            if row >= 0 && (row as usize) < count {
                return Some(row as usize);
            }
        }
        None
    });
    if response.clicked()
        && let Some(pos) = response.interact_pointer_pos()
        && body_clip.contains(pos)
    {
        let row = ((pos.y - body_top + scroll.y) / MATRIX_ROW_H).floor() as isize;
        if row >= 0 && (row as usize) < count {
            let row = row as usize;
            *selected_row = if *selected_row == Some(row) {
                None
            } else {
                Some(row)
            };
        }
    }

    let data_clip = Rect::from_min_max(pos2(data_left, body_top), pos2(rect.right(), body_bottom));
    let data_painter = painter.with_clip_rect(data_clip);
    for row in first_row..last_row {
        let y = body_top + row as f32 * MATRIX_ROW_H - scroll.y;
        let row_rect = Rect::from_min_max(
            pos2(data_left, y),
            pos2(rect.right(), (y + MATRIX_ROW_H).min(body_bottom)),
        );
        let row_fill = if *selected_row == Some(row) {
            Some(p.surface_selected)
        } else if hovered_row == Some(row) {
            Some(p.surface_hover)
        } else if row & 1 == 1 {
            Some(p.bg_2)
        } else {
            None
        };
        if let Some(fill) = row_fill {
            data_painter.rect_filled(row_rect, CornerRadius::ZERO, fill);
        }
        for col in 0..count {
            let x = data_left + col as f32 * MATRIX_CELL_W - scroll.x;
            if x + MATRIX_CELL_W <= data_left || x >= rect.right() {
                continue;
            }
            let cost = matrix.cost_at(row, col);
            let cell = Rect::from_min_size(pos2(x, y), vec2(MATRIX_CELL_W, MATRIX_ROW_H));
            if row == col {
                data_painter.rect_filled(cell, CornerRadius::ZERO, p.accent_soft);
            }
            let value = format_matrix_value(cost);
            let color = match cost {
                None => p.muted,
                Some(_) if row == col => p.text_2,
                Some(_) => p.text,
            };
            let font = FontId::new(10.5, FontRole::MonoBold.family());
            let galley = data_painter.layout_no_wrap(value, font, color);
            let pos = pos2(
                cell.center().x - galley.size().x * 0.5,
                cell.center().y - galley.size().y * 0.5,
            );
            data_painter.galley(pos, galley, color);
        }
        data_painter.line_segment(
            [
                pos2(data_left, y + MATRIX_ROW_H),
                pos2(rect.right(), y + MATRIX_ROW_H),
            ],
            Stroke::new(1.0, p.line_soft),
        );
    }
    for col in 0..=count {
        let x = data_left + col as f32 * MATRIX_CELL_W - scroll.x;
        if x >= data_left - 1.0 && x <= rect.right() + 1.0 {
            data_painter.line_segment(
                [pos2(x, body_top), pos2(x, body_bottom)],
                Stroke::new(1.0, p.line_soft),
            );
        }
    }

    let row_header_rect = Rect::from_min_max(pos2(left, body_top), pos2(data_left, body_bottom));
    let row_painter = painter.with_clip_rect(row_header_rect);
    row_painter.rect_filled(row_header_rect, CornerRadius::ZERO, p.panel_2);
    for row in first_row..last_row {
        let y = body_top + row as f32 * MATRIX_ROW_H - scroll.y;
        let row_rect = Rect::from_min_max(
            pos2(left, y),
            pos2(data_left, (y + MATRIX_ROW_H).min(body_bottom)),
        );
        if *selected_row == Some(row) {
            row_painter.rect_filled(row_rect, CornerRadius::ZERO, p.surface_selected);
            let strip_h = (body_bottom - y).clamp(0.0, MATRIX_ROW_H);
            row_painter.rect_filled(
                Rect::from_min_size(pos2(left, y), vec2(2.0, strip_h)),
                CornerRadius::ZERO,
                p.accent,
            );
        } else if hovered_row == Some(row) {
            row_painter.rect_filled(row_rect, CornerRadius::ZERO, p.surface_hover);
        }
        let title = titles.get(row).map(String::as_str).unwrap_or("?");
        let font = FontId::new(10.5, FontRole::MonoBold.family());
        let text = truncate_text(
            &row_painter,
            title,
            font.clone(),
            MATRIX_ROW_HEADER_W - 18.0,
        );
        let color = if *selected_row == Some(row) {
            p.text
        } else {
            p.text_2
        };
        let galley = row_painter.layout_no_wrap(text, font, color);
        row_painter.galley(
            pos2(left + 10.0, y + (MATRIX_ROW_H - galley.size().y) * 0.5),
            galley,
            color,
        );
        row_painter.line_segment(
            [
                pos2(left, y + MATRIX_ROW_H),
                pos2(data_left, y + MATRIX_ROW_H),
            ],
            Stroke::new(1.0, p.line_soft),
        );
    }

    let col_header_rect =
        Rect::from_min_max(pos2(data_left, top), pos2(rect.right(), header_bottom));
    let col_painter = painter.with_clip_rect(col_header_rect);
    col_painter.rect_filled(col_header_rect, CornerRadius::ZERO, p.panel_2);
    for col in 0..count {
        let x = data_left + col as f32 * MATRIX_CELL_W - scroll.x;
        if x + MATRIX_CELL_W <= data_left || x >= rect.right() {
            continue;
        }
        let title = titles.get(col).map(String::as_str).unwrap_or("?");
        let font = FontId::new(10.0, FontRole::MonoBold.family());
        let text = truncate_text(&col_painter, title, font.clone(), MATRIX_CELL_W - 12.0);
        let color = p.text_2;
        let galley = col_painter.layout_no_wrap(text, font, color);
        col_painter.galley(
            pos2(
                x + (MATRIX_CELL_W - galley.size().x) * 0.5,
                top + (MATRIX_HEADER_H - galley.size().y) * 0.5,
            ),
            galley,
            color,
        );
        col_painter.line_segment(
            [pos2(x, top), pos2(x, header_bottom)],
            Stroke::new(1.0, p.line_soft),
        );
    }

    let corner = Rect::from_min_size(pos2(left, top), vec2(MATRIX_ROW_HEADER_W, MATRIX_HEADER_H));
    painter.rect_filled(corner, CornerRadius::ZERO, p.panel_3);
    let corner_font = FontId::new(9.0, FontRole::MonoBold.family());
    let corner_galley = painter.layout_no_wrap("ОТКУДА \\ КУДА".to_owned(), corner_font, p.muted);
    painter.galley(
        corner.center() - corner_galley.size() * 0.5,
        corner_galley,
        p.muted,
    );
    painter.line_segment(
        [pos2(left, header_bottom), pos2(rect.right(), header_bottom)],
        Stroke::new(1.0, p.line_strong),
    );
    painter.line_segment(
        [pos2(data_left, top), pos2(data_left, body_bottom)],
        Stroke::new(1.0, p.line_strong),
    );
    painter.rect_stroke(
        Rect::from_min_max(pos2(left, top), pos2(rect.right(), body_bottom)),
        CornerRadius::same(PANEL_RADIUS as u8),
        Stroke::new(1.0, p.line),
        StrokeKind::Inside,
    );

    if max_y > 0.0 {
        let track_top = body_top + 2.0;
        let track_h = (body_h - 4.0).max(1.0);
        let thumb_h = (track_h * body_h / body_content_h).clamp(18.0_f32.min(track_h), track_h);
        let scroll_range = track_h - thumb_h;
        let mut thumb_y = track_top + scroll_range * (scroll.y / max_y);
        let hit_rect = Rect::from_min_size(pos2(rect.right() - 10.0, thumb_y), vec2(10.0, thumb_h));
        let bar_response = ui
            .interact(
                hit_rect,
                ui.scope_id().with("matrix_vertical_scrollbar"),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::ResizeVertical);
        if bar_response.dragged() && scroll_range > 0.0 {
            scroll.y =
                (scroll.y + bar_response.drag_delta().y * max_y / scroll_range).clamp(0.0, max_y);
            thumb_y = track_top + scroll_range * (scroll.y / max_y);
        }
        let active = bar_response.dragged() || bar_response.hovered();
        let thumb = Rect::from_min_size(pos2(rect.right() - 4.0, thumb_y), vec2(4.0, thumb_h));
        painter.rect_filled(
            thumb,
            CornerRadius::same(2),
            if active { p.accent } else { p.line_strong },
        );
    }
    if max_x > 0.0 {
        let track_left = data_left + 2.0;
        let track_w = (rect.right() - track_left - 2.0).max(10.0);
        let thumb_w = (track_w * avail / table_w).clamp(18.0_f32.min(track_w), track_w);
        let scroll_range = track_w - thumb_w;
        let mut thumb_x = track_left + scroll_range * (scroll.x / max_x);
        let hit_rect = Rect::from_min_size(pos2(thumb_x, body_bottom - 10.0), vec2(thumb_w, 10.0));
        let bar_response = ui
            .interact(
                hit_rect,
                ui.scope_id().with("matrix_horizontal_scrollbar"),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::ResizeHorizontal);
        if bar_response.dragged() && scroll_range > 0.0 {
            scroll.x =
                (scroll.x + bar_response.drag_delta().x * max_x / scroll_range).clamp(0.0, max_x);
            thumb_x = track_left + scroll_range * (scroll.x / max_x);
        }
        let active = bar_response.dragged() || bar_response.hovered();
        let thumb = Rect::from_min_size(pos2(thumb_x, body_bottom - 4.0), vec2(thumb_w, 4.0));
        painter.rect_filled(
            thumb,
            CornerRadius::same(2),
            if active { p.accent } else { p.line_strong },
        );
    }
}
