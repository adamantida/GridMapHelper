//! Плавающее окно «Калькулятор маршрутов»: альтернативные маршруты и матрица.
//!
//! Окно использует только `routes` (Йен/Дейкстра/Флойд—Уоршелл) и `model`;
//! выбранный маршрут подсвечивается через `AtlasTab::set_route_highlight`.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use egui::{
    Color32, CornerRadius, CursorIcon, FontId, Id, Label, Rect, Response, RichText, ScrollArea,
    Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::app::AtlasTab;
use crate::model::{LocationId, MAX_ROUTE_ALTERNATIVES, PathId, Project};
use crate::routes::{CostMatrix, Route, RouteError, RouteGraph, alternative_routes};
use crate::theme::{BUTTON_HEIGHT, FontRole, palette, with_alpha};

use super::plural_ru;
use super::widgets::{display_title, field_label, truncate_text};

/// Активная вкладка калькулятора.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RouteTab {
    /// Список альтернативных маршрутов «Откуда → Куда».
    #[default]
    Routes,
    /// Матрица минимальных затрат времени между всеми локациями.
    Matrix,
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
    /// Выбранная локация «Откуда».
    pub from: Option<LocationId>,
    /// Выбранная локация «Куда».
    pub to: Option<LocationId>,
    /// До 5 альтернативных маршрутов в порядке `routes`.
    pub routes: Vec<Route>,
    /// Индекс выбранного (подсвеченного) маршрута.
    pub selected: Option<usize>,
    /// Ошибка последнего расчёта.
    pub error: Option<RouteError>,
    /// Был ли выполнен расчёт для текущей пары (включая пустой результат).
    pub calculated: bool,
    fingerprint: Option<u64>,
    matrix_cache: Option<(u64, CostMatrix)>,
    matrix_scroll: Vec2,
}

impl Default for RouteDialogState {
    fn default() -> Self {
        Self {
            open: true,
            tab: RouteTab::Routes,
            from: None,
            to: None,
            routes: Vec::new(),
            selected: None,
            error: None,
            calculated: false,
            fingerprint: None,
            matrix_cache: None,
            matrix_scroll: Vec2::ZERO,
        }
    }
}

/// Причина, по которой вместо списка маршрутов показывается пустое состояние.
#[derive(Debug, Clone, PartialEq)]
pub enum RoutesEmptyState {
    /// В атласе нет ни одной локации.
    NoLocations,
    /// Выбраны не обе локации (или выбранной локации больше нет в проекте).
    IncompleteSelection,
    /// «Откуда» и «Куда» совпадают.
    SameLocation,
    /// Расчёт ещё не запускался для текущей пары.
    NotCalculated,
    /// Расчёт выполнен, но маршрутов в нужном направлении нет.
    NoRoute,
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
            Self::IncompleteSelection => {
                "Выберите, откуда и куда построить маршрут: нужны две разные локации.".to_owned()
            }
            Self::SameLocation => {
                "Откуда и куда совпадают. Выберите разные локации.".to_owned()
            }
            Self::NotCalculated => {
                "Выберите локации и нажмите «Рассчитать» — покажем до 5 вариантов пути.".to_owned()
            }
            Self::NoRoute => {
                "Маршрут не найден: из выбранной локации нет пути в нужном направлении. Проверьте направление стрелок или выберите другую пару."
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
    if project.locations.is_empty() {
        return Some(RoutesEmptyState::NoLocations);
    }
    if project.locations.len() < 2 {
        return Some(RoutesEmptyState::IncompleteSelection);
    }
    let exists = |id: &LocationId| project.locations.iter().any(|location| &location.id == id);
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
    let fingerprint = state
        .fingerprint
        .unwrap_or_else(|| project_fingerprint(&tab.project));
    if state
        .matrix_cache
        .as_ref()
        .is_none_or(|(cached, _)| *cached != fingerprint)
    {
        state.matrix_cache = Some((fingerprint, CostMatrix::from_project(&tab.project)));
    }

    let mut open = state.open;
    let window = egui::Window::new("Калькулятор маршрутов")
        .id(Id::unique("gridmap_route_calculator"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .fade_in(false)
        .default_width(460.0)
        .default_pos(pos2(340.0, 104.0));
    let _ = window.show(ctx, |ui| {
        ui.set_min_width(420.0);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        route_tabs(ui, state);
        ui.add_space(10.0);
        match state.tab {
            RouteTab::Routes => routes_tab(ui, state, tab),
            RouteTab::Matrix => matrix_tab(ui, state, tab),
        }
    });
    state.open = open;
    if !state.open {
        tab.clear_route_highlight();
    }
}

fn routes_tab(ui: &mut Ui, state: &mut RouteDialogState, tab: &mut AtlasTab) {
    let locations: Vec<(LocationId, String)> = tab
        .project
        .locations
        .iter()
        .map(|location| (location.id.clone(), display_title(&location.title)))
        .collect();
    let mut selection_changed = false;

    if locations.is_empty() {
        empty_box(ui, &RoutesEmptyState::NoLocations.message());
        return;
    }

    let width = ui.available_width();
    let swap_w = 34.0;
    let gap = 6.0;
    let combo_w = ((width - swap_w - gap * 2.0) / 2.0).max(100.0);
    let mut new_from = state.from.clone();
    let mut new_to = state.to.clone();
    let from_title = selected_title(&locations, state.from.as_ref());
    let to_title = selected_title(&locations, state.to.as_ref());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.vertical(|ui| {
            field_label(ui, "Откуда");
            ui.add_space(4.0);
            egui::ComboBox::from_id_salt("gridmap_route_from")
                .selected_text(from_title)
                .width(combo_w)
                .show_ui(ui, |ui| {
                    for (id, title) in &locations {
                        ui.selectable_value(&mut new_from, Some(id.clone()), title);
                    }
                });
        });
        ui.vertical(|ui| {
            ui.add_space(18.0);
            if small_button(ui, "↔", swap_w, BUTTON_HEIGHT)
                .on_hover_text("Поменять местами")
                .clicked()
            {
                std::mem::swap(&mut new_from, &mut new_to);
            }
        });
        ui.vertical(|ui| {
            field_label(ui, "Куда");
            ui.add_space(4.0);
            egui::ComboBox::from_id_salt("gridmap_route_to")
                .selected_text(to_title)
                .width(combo_w)
                .show_ui(ui, |ui| {
                    for (id, title) in &locations {
                        ui.selectable_value(&mut new_to, Some(id.clone()), title);
                    }
                });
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
    if primary_button(ui, "Рассчитать", width, can_calculate).clicked() {
        recalculate(state, tab);
    }
    ui.add_space(10.0);

    if let Some(empty) = routes_empty_state(&tab.project, state) {
        empty_box(ui, &empty.message());
        return;
    }

    let p = palette();
    let count = state.routes.len();
    let summary = format!("Найдено вариантов: {count} · максимум {MAX_ROUTE_ALTERNATIVES}");
    ui.add(
        Label::new(
            RichText::new(summary)
                .font(FontId::new(10.5, FontRole::Sans.family()))
                .color(p.muted),
        )
        .wrap(),
    );
    ui.add_space(6.0);
    let mut clicked_route = None;
    ScrollArea::vertical()
        .id_salt("gridmap_route_results")
        .max_height(370.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for (index, route) in state.routes.iter().enumerate() {
                let selected = state.selected == Some(index);
                if route_card(ui, route, index, selected, &tab.project).clicked() {
                    clicked_route = Some(index);
                }
            }
        });
    if let Some(index) = clicked_route {
        select_route(state, tab, index);
    }
    ui.add_space(8.0);
    ui.add(
        Label::new(
            RichText::new("Нажмите на маршрут, чтобы подсветить его пути на полотне; остальные пути приглушаются.")
                .font(FontId::new(10.5, FontRole::Sans.family()))
                .color(p.field_note),
        )
        .wrap(),
    );
}

fn matrix_tab(ui: &mut Ui, state: &mut RouteDialogState, tab: &mut AtlasTab) {
    let p = palette();
    if tab.project.locations.is_empty() {
        empty_box(ui, &RoutesEmptyState::NoLocations.message());
        return;
    }
    let titles: Vec<String> = match &state.matrix_cache {
        Some((_, matrix)) => matrix
            .locations
            .iter()
            .map(|id| {
                tab.project
                    .locations
                    .iter()
                    .find(|location| &location.id == id)
                    .map(|location| display_title(&location.title))
                    .unwrap_or_else(|| "?".to_owned())
            })
            .collect(),
        None => Vec::new(),
    };
    ui.add(
        Label::new(
            RichText::new("Минимальное время в пути, часы. Строки — откуда, столбцы — куда; «—» — маршрута в этом направлении нет.")
                .font(FontId::new(10.5, FontRole::Sans.family()))
                .color(p.muted),
        )
        .wrap(),
    );
    ui.add_space(8.0);
    if let Some((_, matrix)) = &state.matrix_cache {
        draw_matrix(ui, matrix, &titles, &mut state.matrix_scroll);
    }
    ui.add_space(6.0);
    ui.add(
        Label::new(
            RichText::new("Колесо мыши — прокрутка, Shift+колесо — по горизонтали.")
                .font(FontId::new(10.5, FontRole::Sans.family()))
                .color(p.field_note),
        )
        .wrap(),
    );
}

fn route_tabs(ui: &mut Ui, state: &mut RouteDialogState) {
    let p = palette();
    let width = ui.available_width();
    let gap = 4.0;
    let tab_w = ((width - gap) / 2.0).max(80.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (tab, label) in [
            (RouteTab::Routes, "Маршруты"),
            (RouteTab::Matrix, "Матрица"),
        ] {
            let active = state.tab == tab;
            let (rect, response) =
                ui.allocate_exact_size(vec2(tab_w, BUTTON_HEIGHT), Sense::click());
            let hovered = response.hovered();
            let fill = if active {
                p.segmented_active
            } else if hovered {
                p.surface_hover
            } else {
                Color32::TRANSPARENT
            };
            let stroke = if active {
                p.line_strong
            } else {
                Color32::TRANSPARENT
            };
            let painter = ui.painter().with_clip_rect(rect);
            painter.rect_filled(rect, CornerRadius::same(8), fill);
            painter.rect_stroke(
                rect,
                CornerRadius::same(8),
                Stroke::new(1.0, stroke),
                StrokeKind::Inside,
            );
            let color = if active { p.text } else { p.segmented_text };
            let font = FontId::new(12.0, FontRole::SansBold.family());
            let galley = painter.layout_no_wrap(label.to_owned(), font, color);
            let pos = rect.center() - galley.size() * 0.5;
            painter.galley(pos, galley, color);
            if response.clicked() {
                state.tab = tab;
            }
        }
    });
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
        p.surface_selected
    } else if hovered {
        p.panel_3
    } else {
        p.panel_2
    };
    let stroke = if selected {
        p.accent_border_strong
    } else if hovered {
        p.line_strong
    } else {
        p.line
    };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, CornerRadius::same(10), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(10),
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );

    let left = rect.left() + pad;
    let top = rect.top() + pad;
    let badge = Rect::from_min_size(pos2(left, top + 1.0), vec2(22.0, 22.0));
    painter.rect_filled(
        badge,
        CornerRadius::same(7),
        if selected { p.accent_soft } else { p.panel_3 },
    );
    let badge_font = FontId::new(10.0, FontRole::MonoBold.family());
    let badge_text = (index + 1).to_string();
    let badge_galley = painter.layout_no_wrap(badge_text, badge_font, p.accent_bright);
    painter.galley(
        badge.center() - badge_galley.size() * 0.5,
        badge_galley,
        p.accent_bright,
    );
    let total_text = format_hours_days(route.total_hours);
    let total_font = FontId::new(16.0, FontRole::SerifBold.family());
    let total_color = if selected { p.accent_bright } else { p.text };
    let total_galley = painter.layout_no_wrap(total_text, total_font, total_color);
    let total_pos = pos2(
        badge.right() + 9.0,
        badge.center().y - total_galley.size().y * 0.5,
    );
    painter.galley(total_pos, total_galley, total_color);
    if selected {
        let mark_font = FontId::new(10.0, FontRole::SansBold.family());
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
        let mono_font = FontId::new(10.0, FontRole::MonoBold.family());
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
        let name_font = FontId::new(11.0, FontRole::SansBold.family());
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
            location_display_title(project, &leg.from_location),
            location_display_title(project, &leg.to_location)
        );
        let sub_font = FontId::new(10.0, FontRole::Sans.family());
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
    let fingerprint = project_fingerprint(&tab.project);
    let project_changed = state.fingerprint != Some(fingerprint);
    let ids: Vec<LocationId> = tab
        .project
        .locations
        .iter()
        .map(|location| location.id.clone())
        .collect();
    let mut selection_changed = false;
    if state.from.as_ref().is_none_or(|id| !ids.contains(id)) {
        state.from = ids.first().cloned();
        selection_changed = true;
    }
    if state.to.as_ref().is_none_or(|id| !ids.contains(id)) {
        state.to = ids.get(1).or_else(|| ids.first()).cloned();
        selection_changed = true;
    }
    if project_changed {
        state.fingerprint = Some(fingerprint);
        state.matrix_cache = None;
        state.matrix_scroll = Vec2::ZERO;
        tab.prune_route_highlight();
    }
    if state.calculated && (project_changed || selection_changed) {
        recalculate(state, tab);
    }
}

fn project_fingerprint(project: &Project) -> u64 {
    let mut hasher = DefaultHasher::new();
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
    let graph = RouteGraph::from_project(&tab.project);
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

fn selected_title(locations: &[(LocationId, String)], selected: Option<&LocationId>) -> String {
    selected
        .and_then(|id| {
            locations
                .iter()
                .find(|(candidate, _)| candidate == id)
                .map(|(_, title)| title.clone())
        })
        .unwrap_or_else(|| "Выберите локацию".to_owned())
}

fn location_display_title(project: &Project, id: &LocationId) -> String {
    project
        .locations
        .iter()
        .find(|location| &location.id == id)
        .map(|location| display_title(&location.title))
        .unwrap_or_else(|| "?".to_owned())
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
        .fill(with_alpha(p.text, 4))
        .stroke(Stroke::new(1.0, p.line_strong))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(egui::Margin::symmetric(11, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                Label::new(
                    RichText::new(message)
                        .font(FontId::new(11.5, FontRole::Sans.family()))
                        .color(p.text_2),
                )
                .wrap(),
            );
        });
}

fn primary_button(ui: &mut Ui, label: &str, width: f32, enabled: bool) -> Response {
    let p = palette();
    let (rect, response) = ui.allocate_exact_size(
        vec2(width, BUTTON_HEIGHT),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && response.hovered();
    let fill = if !enabled {
        p.panel_2
    } else if hovered {
        p.button_primary_hover_top
    } else {
        p.button_primary_top
    };
    let stroke = if enabled {
        p.accent_border_strong
    } else {
        p.line
    };
    let color = if enabled { p.accent_ink } else { p.muted };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, CornerRadius::same(8), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );
    let font = FontId::new(12.0, FontRole::SansBold.family());
    let galley = painter.layout_no_wrap(label.to_owned(), font, color);
    painter.galley(rect.center() - galley.size() * 0.5, galley, color);
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

fn small_button(ui: &mut Ui, label: &str, width: f32, height: f32) -> Response {
    let p = palette();
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let hovered = response.hovered();
    let fill = if hovered { p.panel_3 } else { p.panel_2 };
    let stroke = if hovered { p.accent_border } else { p.line };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, CornerRadius::same(8), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );
    let font = FontId::new(13.0, FontRole::MonoBold.family());
    let color = if hovered { p.text } else { p.text_2 };
    let galley = painter.layout_no_wrap(label.to_owned(), font, color);
    painter.galley(rect.center() - galley.size() * 0.5, galley, color);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

const MATRIX_HEADER_H: f32 = 28.0;
const MATRIX_ROW_H: f32 = 28.0;
const MATRIX_ROW_HEADER_W: f32 = 132.0;
const MATRIX_CELL_W: f32 = 94.0;
const MATRIX_MAX_BODY_H: f32 = 340.0;

#[allow(clippy::needless_range_loop)]
fn draw_matrix(ui: &mut Ui, matrix: &CostMatrix, titles: &[String], scroll: &mut Vec2) {
    let p = palette();
    let count = matrix.size();
    if count == 0 {
        return;
    }
    let avail = ui.available_width();
    let table_w = MATRIX_ROW_HEADER_W + count as f32 * MATRIX_CELL_W;
    let max_x = (table_w - avail).max(0.0);
    let body_content_h = count as f32 * MATRIX_ROW_H;
    let body_h = body_content_h.min(MATRIX_MAX_BODY_H);
    let max_y = (body_content_h - body_h).max(0.0);
    scroll.x = scroll.x.clamp(0.0, max_x);
    scroll.y = scroll.y.clamp(0.0, max_y);
    let total_h = MATRIX_HEADER_H + body_h;
    let (rect, response) = ui.allocate_exact_size(vec2(avail, total_h), Sense::hover());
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

    let data_clip = Rect::from_min_max(pos2(data_left, body_top), pos2(rect.right(), body_bottom));
    let data_painter = painter.with_clip_rect(data_clip);
    for row in first_row..last_row {
        let y = body_top + row as f32 * MATRIX_ROW_H - scroll.y;
        if row & 1 == 1 {
            let row_rect = Rect::from_min_max(
                pos2(data_left, y),
                pos2(rect.right(), (y + MATRIX_ROW_H).min(body_bottom)),
            );
            data_painter.rect_filled(row_rect, CornerRadius::ZERO, p.bg_2);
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
                None => p.faint,
                Some(_) if row == col => p.muted,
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
        let title = titles.get(row).map(String::as_str).unwrap_or("?");
        let font = FontId::new(10.5, FontRole::SansBold.family());
        let text = truncate_text(
            &row_painter,
            title,
            font.clone(),
            MATRIX_ROW_HEADER_W - 16.0,
        );
        let color = p.text;
        let galley = row_painter.layout_no_wrap(text, font, color);
        row_painter.galley(
            pos2(left + 8.0, y + (MATRIX_ROW_H - galley.size().y) * 0.5),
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
        let font = FontId::new(10.0, FontRole::SansBold.family());
        let text = truncate_text(&col_painter, title, font.clone(), MATRIX_CELL_W - 12.0);
        let color = p.accent_bright;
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
    let corner_font = FontId::new(9.0, FontRole::SansBold.family());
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
        CornerRadius::same(6),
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
