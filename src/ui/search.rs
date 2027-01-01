//! Палитра быстрого поиска по атласу (Ctrl+F): немодальный overlay поверх полотна.
//!
//! Только отрисовка и ввод: результаты берутся из [`crate::app::search`], а переход
//! к цели (камера, выделение, инспектор, показ скрытых) применяет `App` по
//! возвращённому [`SearchAction`].

use egui::{
    Align, Align2, Color32, Context, CornerRadius, CursorIcon, FontId, Frame, Id, Key, Layout,
    Margin, Modifiers, Pos2, Rect, Response, Role, ScrollArea, Sense, Stroke, StrokeKind, TextEdit,
    Ui, UiBuilder, WidgetInfo, pos2, vec2,
};

use crate::model::Project;
use crate::theme::{CONTROL_RADIUS, FLOATING_RADIUS, FontRole, palette};

use super::modals::floating_shadow;
use super::widgets::{display_title, paint_focus_ring, truncate_text};

pub use crate::app::search::{MAX_SEARCH_RESULTS, SearchResult, SearchTarget, search_project};

/// Id слоя (`Area`) палитры поиска в памяти egui.
pub const SEARCH_PALETTE_ID: &str = "gridmap_search_palette";
/// Id поля ввода палитры поиска (используется для автофокуса).
pub const SEARCH_INPUT_ID: &str = "gridmap_search_input";
/// Id узла-подписи поля поиска для AccessKit (`labelled_by`).
pub const SEARCH_LABEL_ID: &str = "gridmap_search_label";
/// Ширина панели поиска (px).
pub const SEARCH_PALETTE_WIDTH: f32 = 600.0;
/// Отступ панели от верха окна: ниже шапки 32 px и панели документа 48 px (px).
pub const SEARCH_PALETTE_TOP_OFFSET: f32 = 96.0;
/// Горизонтальный отступ панели от края окна (px).
const SEARCH_PALETTE_EDGE_MARGIN: f32 = 32.0;
/// Высота поля ввода (px).
pub const SEARCH_INPUT_HEIGHT: f32 = 40.0;
/// Высота шапки панели с полем ввода (px).
pub const SEARCH_HEADER_HEIGHT: f32 = 60.0;
/// Высота строки результата (px).
pub const SEARCH_ROW_HEIGHT: f32 = 56.0;
/// Максимальная высота списка результатов (px): семь строк.
pub const SEARCH_LIST_MAX_HEIGHT: f32 = 392.0;
/// Сколько строк результатов помещается в списке без прокрутки.
pub const SEARCH_VISIBLE_ROWS: usize = 7;
/// Высота подсказки при пустом списке (px).
pub const SEARCH_EMPTY_HEIGHT: f32 = 104.0;
/// Высота нижней строки с подсказкой клавиш (px).
pub const SEARCH_FOOTER_HEIGHT: f32 = 32.0;

/// Подсказка в пустом поле ввода.
pub const SEARCH_PLACEHOLDER: &str = "Найти локации, заметки, пути и группы…";
/// Доступное имя поля поиска для скринридеров (узел `Role::Label`).
pub const SEARCH_ACCESSIBLE_LABEL: &str = "Поиск по атласу";
/// Заголовок подсказки, пока запрос пуст.
pub const SEARCH_EMPTY_QUERY_HINT: &str = "Введите запрос";
/// Пояснение к пустому запросу.
pub const SEARCH_EMPTY_QUERY_DETAIL: &str = "Поиск идёт по названиям и описаниям локаций, заголовкам и тексту заметок, названию, времени и описанию путей, названиям групп.";
/// Заголовок подсказки, когда по запросу ничего не найдено.
pub const SEARCH_NO_RESULTS_HINT: &str = "Ничего не найдено";
/// Пояснение к пустому результату.
pub const SEARCH_NO_RESULTS_DETAIL: &str =
    "Попробуйте изменить запрос — поиск идёт без учёта регистра.";
/// Подсказка по клавишам в нижней строке панели.
pub const SEARCH_FOOTER_HINT: &str = "Стрелки — выбрать · Enter — перейти · Esc — закрыть";
/// Пометка скрытого объекта в строке результата.
pub const SEARCH_HIDDEN_MARK: &str = "скрыт";
/// Пометка заблокированного объекта в строке результата.
pub const SEARCH_LOCKED_MARK: &str = "заблокирован";

/// Состояние палитры поиска (хранится в `App`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchUiState {
    /// Текст запроса в поле ввода.
    pub query: String,
    /// Индекс выделенного результата (0-based; 0 при пустом списке).
    pub selected: usize,
}

impl SearchUiState {
    /// Сбрасывает запрос и выбранный результат.
    pub fn reset(&mut self) {
        self.query.clear();
        self.selected = 0;
    }
}

/// Результат кадра палитры поиска.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SearchAction {
    /// Пользователь ещё не выбрал действие (палитра остаётся открытой).
    #[default]
    None,
    /// Закрыть палитру (`Esc` или клик вне панели).
    Close,
    /// Перейти к выбранному результату (палитра уже закрыта: `open = false`).
    Jump(SearchTarget),
}

/// Показывает палитру поиска поверх окна, пока `*open`.
///
/// Пока `*open == false`, ничего не рисует и возвращает [`SearchAction::None`].
/// При открытии поле ввода получает фокус. Клавиши: `Стрелки вверх/вниз` —
/// перемещение по результатам (по кругу), `Enter` — переход к выбранному,
/// `Esc` — закрытие; клик по строке — переход, клик вне панели — закрытие.
/// При `Close`/`Jump` (и при выборе) `*open` становится `false`, а состояние
/// сбрасывается, чтобы следующее открытие начиналось с чистого запроса.
pub fn show_search_palette(
    ctx: &Context,
    project: &Project,
    state: &mut SearchUiState,
    open: &mut bool,
) -> SearchAction {
    if !*open {
        return SearchAction::None;
    }

    let input_id = Id::unique(SEARCH_INPUT_ID);
    // Первый кадр после открытия не считаем кликом вне панели: иначе клик по
    // пункту меню «Вид → Найти…», открывший палитру в этом же кадре, сразу бы её закрыл.
    let frame_nr = ctx.cumulative_frame_nr();
    let last_shown_key = Id::unique(SEARCH_PALETTE_ID).with("last_shown_frame");
    let last_shown_frame = ctx.data(|data| data.get_temp::<u64>(last_shown_key));
    let just_opened = last_shown_frame.is_none_or(|last| frame_nr.saturating_sub(last) > 1);
    // Прошлый запрос нужен, чтобы отличить правку в поле от внешнего изменения
    // `state.query` (например, из теста или `App`) и сбросить выбор на первой строке.
    let last_query_key = Id::unique(SEARCH_PALETTE_ID).with("last_query");
    let last_query = ctx.data(|data| data.get_temp::<String>(last_query_key));
    // Навигационные клавиши забираем у поля ввода до отрисовки: стрелки листают
    // результаты и не двигают каретку. Enter/Esc обрабатываются после списка.
    let nav_down = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowDown));
    let nav_up = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowUp));

    // Автофокус: пока палитра открыта, поле ввода удерживает клавиатурный фокус.
    if !ctx.memory(|memory| memory.has_focus(input_id)) {
        ctx.memory_mut(|memory| memory.request_focus(input_id));
    }

    let p = palette();
    let content_width = ctx.content_rect().width();
    let width = (content_width - SEARCH_PALETTE_EDGE_MARGIN * 2.0)
        .clamp(260.0, SEARCH_PALETTE_WIDTH)
        .min(content_width.max(160.0));

    let mut results: Vec<SearchResult> = Vec::new();
    let mut clicked_target: Option<SearchTarget> = None;
    let mut scroll_row: Option<usize> = None;

    let area = egui::Area::new(Id::unique(SEARCH_PALETTE_ID))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_TOP, vec2(0.0, SEARCH_PALETTE_TOP_OFFSET))
        .default_size(vec2(
            width,
            SEARCH_HEADER_HEIGHT + SEARCH_LIST_MAX_HEIGHT + SEARCH_FOOTER_HEIGHT + 2.0,
        ))
        .movable(false)
        .fade_in(false)
        .show(ctx, |ui| {
            Frame::new()
                .fill(p.panel_2)
                .stroke(Stroke::new(1.0, p.line))
                .corner_radius(CornerRadius::same(FLOATING_RADIUS as u8))
                .shadow(floating_shadow())
                .inner_margin(Margin::same(0))
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    let text_changed = search_input(ui, state, width, input_id);
                    let query_changed = text_changed
                        || last_query
                            .as_deref()
                            .is_some_and(|previous| previous != state.query.as_str());
                    results = search_project(project, &state.query);
                    let selected_before = state.selected;
                    if query_changed {
                        state.selected = 0;
                    }
                    if results.is_empty() {
                        state.selected = 0;
                    } else {
                        if state.selected >= results.len() {
                            state.selected = results.len() - 1;
                        }
                        if nav_down {
                            state.selected = (state.selected + 1) % results.len();
                        }
                        if nav_up {
                            state.selected = (state.selected + results.len() - 1) % results.len();
                        }
                    }
                    let selection_moved =
                        query_changed || nav_down || nav_up || state.selected != selected_before;
                    // Прокрутку списка ведём сами: `Response::scroll_to_me` в сочетании с
                    // меняющей размер `Area` уводил содержимое за пределы панели. Смещение
                    // задаётся только при перемещении выбора, поэтому колесо мыши продолжает
                    // работать, а следующая клавиатурная навигация стартует от видимой строки.
                    let fits_without_scroll = results.len() <= SEARCH_VISIBLE_ROWS;
                    if fits_without_scroll || just_opened {
                        // Короткий список всегда прижат к верху, а при открытии и длинный
                        // начинается с первой строки: сбрасываем сохранённое смещение
                        // ScrollArea от прошлого длинного списка или прошлого открытия.
                        let first = if fits_without_scroll {
                            0
                        } else {
                            state
                                .selected
                                .saturating_sub(SEARCH_VISIBLE_ROWS - 1)
                                .min(results.len() - SEARCH_VISIBLE_ROWS)
                        };
                        scroll_row = Some(first);
                        ctx.data_mut(|data| data.insert_temp(first_visible_key(), first));
                    } else if selection_moved {
                        let max_first = results.len() - SEARCH_VISIBLE_ROWS;
                        let previous = ctx
                            .data(|data| data.get_temp::<usize>(first_visible_key()))
                            .unwrap_or(0)
                            .min(max_first);
                        let mut first = previous;
                        if state.selected < first {
                            first = state.selected;
                        } else if state.selected >= first + SEARCH_VISIBLE_ROWS {
                            first = state.selected + 1 - SEARCH_VISIBLE_ROWS;
                        }
                        let first = first.min(max_first);
                        scroll_row = Some(first);
                        ctx.data_mut(|data| data.insert_temp(first_visible_key(), first));
                    }

                    if results.is_empty() {
                        empty_results_hint(ui, width, &state.query);
                    } else {
                        results_list(ui, width, &results, state, &mut clicked_target, scroll_row);
                    }
                    footer(ui, width, results.len());
                });
        });

    let panel_rect = area.response.rect;
    let clicked_outside = !just_opened
        && ctx.input(|input| {
            input.pointer.any_click()
                && input
                    .pointer
                    .interact_pos()
                    .is_some_and(|position| !panel_rect.contains(position))
        });
    let escape = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
    let enter = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter));

    let action = if escape || clicked_outside {
        Some(SearchAction::Close)
    } else if let Some(target) = clicked_target {
        Some(SearchAction::Jump(target))
    } else if enter {
        results
            .get(state.selected.min(results.len().saturating_sub(1)))
            .map(|result| SearchAction::Jump(result.target.clone()))
    } else {
        None
    };

    match action {
        Some(action) => {
            close_palette(ctx, state, open, input_id);
            action
        }
        None => {
            ctx.data_mut(|data| data.insert_temp(last_shown_key, frame_nr));
            ctx.data_mut(|data| data.insert_temp(last_query_key, state.query.clone()));
            SearchAction::None
        }
    }
}

fn close_palette(ctx: &Context, state: &mut SearchUiState, open: &mut bool, input_id: Id) {
    *open = false;
    state.reset();
    let last_shown_key = Id::unique(SEARCH_PALETTE_ID).with("last_shown_frame");
    let last_query_key = Id::unique(SEARCH_PALETTE_ID).with("last_query");
    ctx.data_mut(|data| {
        data.remove_temp::<u64>(last_shown_key);
        data.remove_temp::<String>(last_query_key);
        data.remove_temp::<usize>(first_visible_key());
    });
    ctx.memory_mut(|memory| {
        if memory.has_focus(input_id) {
            memory.surrender_focus(input_id);
        }
    });
}

/// Поле ввода в шапке панели: фон, иконка-лупа, рамка/фокус-кольцо и `TextEdit`.
/// Возвращает `true`, если текст запроса изменился в этом кадре.
fn search_input(ui: &mut Ui, state: &mut SearchUiState, width: f32, input_id: Id) -> bool {
    let p = palette();
    let (header_rect, _) =
        ui.allocate_exact_size(vec2(width, SEARCH_HEADER_HEIGHT), Sense::hover());
    let outer_pad = 12.0;
    let field_rect = Rect::from_min_size(
        pos2(header_rect.left() + outer_pad, header_rect.top() + 10.0),
        vec2((width - outer_pad * 2.0).max(1.0), SEARCH_INPUT_HEIGHT),
    );
    let radius = CornerRadius::same(CONTROL_RADIUS as u8);
    ui.painter().rect_filled(field_rect, radius, p.input_bg);
    let text_rect = Rect::from_min_max(
        pos2(field_rect.left() + 34.0, field_rect.top()),
        pos2(field_rect.right() - 6.0, field_rect.bottom()),
    );
    // AccessKit (F-UI-12): отдельный узел-подпись `Role::Label` без отрисовки;
    // поле ввода связывается с ним через `labelled_by`, чтобы скринридер называл
    // его «Поиск по атласу», а не только placeholder. `TextEdit` сам сообщает
    // `WidgetInfo::text_edit` (Role::TextInput, значение и placeholder).
    let label_rect = Rect::from_min_size(field_rect.min, vec2(1.0, 1.0));
    let label_response = ui.interact(label_rect, Id::unique(SEARCH_LABEL_ID), Sense::hover());
    label_response.widget_info(|| WidgetInfo::labeled(Role::Label, true, SEARCH_ACCESSIBLE_LABEL));
    let response = ui
        .put(
            text_rect,
            TextEdit::singleline(&mut state.query)
                .id(input_id)
                .frame(
                    Frame::new()
                        .fill(Color32::TRANSPARENT)
                        .inner_margin(Margin::symmetric(0, 9)),
                )
                .align(Align2::LEFT_CENTER)
                .desired_width(f32::INFINITY)
                .font(FontId::new(13.0, FontRole::Sans.family()))
                .text_color(p.text)
                .hint_text(SEARCH_PLACEHOLDER.to_owned()),
        )
        .labelled_by(label_response.id);
    let focused = response.has_focus();
    let border = if focused {
        p.accent
    } else if response.hovered() {
        p.line_strong
    } else {
        p.line
    };
    let painter = ui.painter().with_clip_rect(header_rect.expand(4.0));
    if focused {
        paint_focus_ring(&painter, field_rect, CONTROL_RADIUS);
    }
    painter.rect_stroke(
        field_rect,
        radius,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    paint_search_icon(
        &painter,
        pos2(field_rect.left() + 18.0, field_rect.center().y),
        14.0,
        if focused { p.accent } else { p.muted },
    );
    painter.line_segment(
        [
            pos2(header_rect.left(), header_rect.bottom() - 0.5),
            pos2(header_rect.right(), header_rect.bottom() - 0.5),
        ],
        Stroke::new(1.0, p.line),
    );
    // `ui.put` продвигает курсор по прямоугольнику поля, а он выше низа шапки на
    // 10 px; возвращаем курсор к низу шапки, чтобы список начинался под её линией.
    ui.advance_cursor_after_rect(header_rect);
    response.changed()
}

/// Ключ временного состояния первой видимой строки списка результатов.
fn first_visible_key() -> Id {
    Id::unique(SEARCH_PALETTE_ID).with("first_visible_row")
}

/// Список результатов в прокручиваемой области; `scroll_row` — первая видимая
/// строка при клавиатурной навигации (`None` — оставить прокрутку пользователя).
///
/// Высота области задаётся явно по числу видимых строк и раскладывается в
/// собственном `Ui` с фиксированным `max_rect`: иначе `Area` с предыдущего кадра
/// ограничивала бы список своей старой высотой, и палитра не росла бы при
/// появлении результатов.
fn results_list(
    ui: &mut Ui,
    width: f32,
    results: &[SearchResult],
    state: &mut SearchUiState,
    clicked_target: &mut Option<SearchTarget>,
    scroll_row: Option<usize>,
) {
    let visible_rows = results.len().min(SEARCH_VISIBLE_ROWS);
    let list_height = visible_rows as f32 * SEARCH_ROW_HEIGHT;
    let (list_rect, _) = ui.allocate_exact_size(vec2(width, list_height), Sense::hover());
    let mut scroll = ScrollArea::vertical()
        .id_salt("gridmap_search_results")
        .auto_shrink([false, true])
        .max_height(SEARCH_LIST_MAX_HEIGHT);
    if let Some(row) = scroll_row {
        scroll = scroll.vertical_scroll_offset(row as f32 * SEARCH_ROW_HEIGHT);
    }
    let output = ui
        .scope_builder(
            UiBuilder::new()
                .max_rect(list_rect)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                scroll.show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    ui.set_width(list_rect.width());
                    for (index, result) in results.iter().enumerate() {
                        let selected = index == state.selected;
                        let response = result_row(ui, result, selected);
                        if response.clicked() {
                            state.selected = index;
                            *clicked_target = Some(result.target.clone());
                        }
                    }
                })
            },
        )
        .inner;
    if scroll_row.is_none() {
        let max_first = results.len().saturating_sub(SEARCH_VISIBLE_ROWS);
        let first_visible = ((output.state.clamped_offset().y.max(0.0) / SEARCH_ROW_HEIGHT).round()
            as usize)
            .min(max_first);
        ui.ctx()
            .data_mut(|data| data.insert_temp(first_visible_key(), first_visible));
    }
}

/// Строка результата: тип, название, сниппет и пометки «скрыт»/«заблокирован».
fn result_row(ui: &mut Ui, result: &SearchResult, selected: bool) -> Response {
    let p = palette();
    let width = ui.available_width().max(1.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, SEARCH_ROW_HEIGHT), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    // AccessKit: строка результата — кнопка с состоянием выбранности (клавиатурный
    // выбор), доступное имя включает тип, название, сниппет и пометки.
    let accessible_label = result_accessible_label(result);
    response.widget_info(|| {
        WidgetInfo::selected(Role::Button, true, selected, accessible_label.as_str())
    });
    let hovered = response.hovered();
    let painter = ui.painter().with_clip_rect(rect);
    if selected {
        painter.rect_filled(rect, CornerRadius::ZERO, p.surface_selected);
        painter.rect_filled(
            Rect::from_min_size(rect.min, vec2(2.0, rect.height())),
            CornerRadius::ZERO,
            p.accent,
        );
    } else if hovered {
        painter.rect_filled(rect, CornerRadius::ZERO, p.surface_hover);
    }
    painter.line_segment(
        [
            pos2(rect.left(), rect.bottom() - 0.5),
            pos2(rect.right(), rect.bottom() - 0.5),
        ],
        Stroke::new(1.0, p.line_soft),
    );

    let left = rect.left() + 14.0;
    let right = rect.right() - 14.0;
    let badge_height = 18.0;
    let badge_y = rect.top() + 9.0;
    let badge_radius = CornerRadius::same(CONTROL_RADIUS as u8);

    // Тип объекта слева.
    let type_font = FontId::new(10.0, FontRole::SansMedium.family());
    let type_galley = painter.layout_no_wrap(
        target_type_label(&result.target).to_owned(),
        type_font,
        p.text_2,
    );
    let type_width = type_galley.size().x + 14.0;
    let type_rect = Rect::from_min_size(pos2(left, badge_y), vec2(type_width, badge_height));
    painter.rect_filled(type_rect, badge_radius, p.panel_3);
    painter.rect_stroke(
        type_rect,
        badge_radius,
        Stroke::new(1.0, p.line),
        StrokeKind::Inside,
    );
    painter.galley(
        pos2(
            type_rect.center().x - type_galley.size().x * 0.5,
            type_rect.center().y - type_galley.size().y * 0.5,
        ),
        type_galley,
        p.text_2,
    );

    // Пометки справа: «скрыт» (латунь) и «заблокирован» (опасность).
    let mark_font = FontId::new(10.0, FontRole::SansMedium.family());
    let mut marks: Vec<(&'static str, Color32, Color32)> = Vec::new();
    if result.hidden {
        marks.push((SEARCH_HIDDEN_MARK, p.accent_bright, p.accent_soft));
    }
    if result.locked {
        marks.push((SEARCH_LOCKED_MARK, p.danger_text, p.danger_soft));
    }
    let mut mark_galleys = Vec::with_capacity(marks.len());
    let mut marks_total = 0.0;
    for (label, color, _) in &marks {
        let galley = painter.layout_no_wrap((*label).to_owned(), mark_font.clone(), *color);
        let mark_width = galley.size().x + 12.0;
        marks_total += mark_width;
        mark_galleys.push((galley, mark_width));
    }
    if mark_galleys.len() > 1 {
        marks_total += 6.0 * (mark_galleys.len() as f32 - 1.0);
    }
    let mut mark_x = if marks.is_empty() {
        right
    } else {
        (right - marks_total).max(left + type_width + 8.0)
    };
    let marks_start = mark_x;
    for ((galley, mark_width), (_, color, background)) in mark_galleys.iter().zip(marks.iter()) {
        let mark_rect = Rect::from_min_size(pos2(mark_x, badge_y), vec2(*mark_width, badge_height));
        painter.rect_filled(mark_rect, badge_radius, *background);
        painter.galley(
            pos2(
                mark_rect.center().x - galley.size().x * 0.5,
                mark_rect.center().y - galley.size().y * 0.5,
            ),
            galley.clone(),
            *color,
        );
        mark_x += mark_width + 6.0;
    }

    // Название между типом и пометками.
    let title_left = left + type_width + 8.0;
    let title_right = if marks.is_empty() {
        right
    } else {
        marks_start - 8.0
    };
    let title_width = (title_right - title_left).max(12.0);
    let title_font = FontId::new(12.5, FontRole::SansMedium.family());
    let title_text = display_title(&result.title);
    let title_text = truncate_text(&painter, &title_text, title_font.clone(), title_width);
    let title_galley = painter.layout_no_wrap(title_text, title_font, p.text);
    painter.galley(
        pos2(
            title_left,
            badge_y + (badge_height - title_galley.size().y) * 0.5,
        ),
        title_galley,
        p.text,
    );

    // Сниппет во второй строке (если есть).
    if !result.snippet.is_empty() {
        let snippet_font = FontId::new(11.5, FontRole::Sans.family());
        let snippet_color = if selected { p.text_2 } else { p.muted };
        let snippet_width = (right - left).max(12.0);
        let snippet = truncate_text(
            &painter,
            &result.snippet,
            snippet_font.clone(),
            snippet_width,
        );
        let snippet_galley = painter.layout_no_wrap(snippet, snippet_font, snippet_color);
        painter.galley(pos2(left, rect.top() + 33.0), snippet_galley, snippet_color);
    }

    response
}

/// Доступное имя строки результата: тип, название, сниппет и пометки.
fn result_accessible_label(result: &SearchResult) -> String {
    let mut label = format!(
        "{}: {}",
        target_type_label(&result.target),
        display_title(&result.title)
    );
    if !result.snippet.is_empty() {
        label.push_str(". ");
        label.push_str(&result.snippet);
    }
    if result.hidden {
        label.push_str(", ");
        label.push_str(SEARCH_HIDDEN_MARK);
    }
    if result.locked {
        label.push_str(", ");
        label.push_str(SEARCH_LOCKED_MARK);
    }
    label
}

fn target_type_label(target: &SearchTarget) -> &'static str {
    match target {
        SearchTarget::Location(_) => "Локация",
        SearchTarget::Note(_) => "Заметка",
        SearchTarget::Path(_) => "Путь",
        SearchTarget::Group(_) => "Группа",
    }
}

/// Подсказка при пустом запросе или отсутствии результатов.
fn empty_results_hint(ui: &mut Ui, width: f32, query: &str) {
    let p = palette();
    let (rect, _) = ui.allocate_exact_size(vec2(width, SEARCH_EMPTY_HEIGHT), Sense::hover());
    let painter = ui.painter().with_clip_rect(rect);
    let (title_text, detail_text) = if query.trim().is_empty() {
        (SEARCH_EMPTY_QUERY_HINT, SEARCH_EMPTY_QUERY_DETAIL)
    } else {
        (SEARCH_NO_RESULTS_HINT, SEARCH_NO_RESULTS_DETAIL)
    };
    let max_width = (width - 56.0).max(40.0);
    let title_font = FontId::new(12.5, FontRole::SansMedium.family());
    let detail_font = FontId::new(11.5, FontRole::Sans.family());
    let title = painter.layout_no_wrap(title_text.to_owned(), title_font, p.text_2);
    let detail = painter.layout(detail_text.to_owned(), detail_font, p.muted, max_width);
    let title_size = title.size();
    let detail_size = detail.size();
    let gap = 6.0;
    let total = title_size.y + gap + detail_size.y;
    let top = rect.center().y - total * 0.5;
    painter.galley(
        pos2(rect.center().x - title_size.x * 0.5, top),
        title,
        p.text_2,
    );
    painter.galley(
        pos2(
            rect.center().x - detail_size.x * 0.5,
            top + title_size.y + gap,
        ),
        detail,
        p.muted,
    );
}

/// Нижняя строка панели: подсказка по клавишам и счётчик найденных результатов.
fn footer(ui: &mut Ui, width: f32, result_count: usize) {
    let p = palette();
    let (rect, _) = ui.allocate_exact_size(vec2(width, SEARCH_FOOTER_HEIGHT), Sense::hover());
    let painter = ui.painter().with_clip_rect(rect);
    painter.line_segment(
        [
            pos2(rect.left(), rect.top() + 0.5),
            pos2(rect.right(), rect.top() + 0.5),
        ],
        Stroke::new(1.0, p.line),
    );
    let left = rect.left() + 14.0;
    let right = rect.right() - 14.0;
    let hint_font = FontId::new(11.0, FontRole::Sans.family());
    let mono_font = FontId::new(10.5, FontRole::Mono.family());
    let count_galley = (result_count > 0)
        .then(|| painter.layout_no_wrap(format!("Найдено: {result_count}"), mono_font, p.muted));
    let count_width = count_galley
        .as_ref()
        .map_or(0.0, |galley| galley.size().x + 14.0);
    let hint_max_width = (right - left - count_width).max(1.0);
    let hint_text = truncate_text(
        &painter,
        SEARCH_FOOTER_HINT,
        hint_font.clone(),
        hint_max_width,
    );
    let hint_galley = painter.layout_no_wrap(hint_text, hint_font, p.muted);
    painter.galley(
        pos2(left, rect.center().y - hint_galley.size().y * 0.5),
        hint_galley,
        p.muted,
    );
    if let Some(galley) = count_galley {
        painter.galley(
            pos2(
                right - galley.size().x,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            p.muted,
        );
    }
}

/// Линейная иконка поиска (лупа) в сетке 14 px, штрих 1.5 px.
fn paint_search_icon(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    let s = size.max(8.0);
    let stroke = Stroke::new(1.5, color);
    let lens = pos2(center.x - s * 0.08, center.y - s * 0.08);
    painter.circle_stroke(lens, s * 0.32, stroke);
    painter.line_segment(
        [
            pos2(lens.x + s * 0.23, lens.y + s * 0.23),
            pos2(center.x + s * 0.40, center.y + s * 0.40),
        ],
        stroke,
    );
}
