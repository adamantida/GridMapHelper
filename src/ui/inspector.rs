//! Компактный правый инспектор: обзор с ledger-статистикой, свойства локации,
//! точки, пути, заметки, группы и множественного выделения.
//!
//! Инспектор только отображает проект и вызывает команды `app::actions`; вся
//! бизнес-логика (слои, привязка, группы, формы путей, история) остаётся в `app`.
//! Состояние свёрнутых секций и незавершённых черновиков полей хранится в
//! [`InspectorState`] по `TabId`; `App` хранит одно значение и передаёт его в
//! [`show_inspector`] / [`show_inspector_panel`].
//!
//! Текстовые поля инспектора используют локальный черновик: пока поле в фокусе,
//! проект не меняется; по `Enter`/потере фокуса вызывается одна команда `app`
//! (одна запись истории на сессию редактирования), по `Esc` черновик отбрасывается.
//! При переходе на другое поле (клик/Tab) предыдущий черновик коммитится до начала
//! нового редактирования; при сворачивании секции — тоже коммитится. При смене
//! активной вкладки без явного [`InspectorState::commit_pending`] черновик прежней
//! вкладки отменяется; перед скрытием инспектора `App` вызывает
//! [`InspectorState::commit_pending`], чтобы сохранить введённый текст.
//! `AtlasTab::inline_edit` не используется, чтобы не конфликтовать с inline-
//! редактором полотна.

use std::collections::{HashMap, HashSet};

use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Frame, Label, Margin, Pos2, Rect, Response,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::app::{
    AtlasTab, BlockRef, LayerRef, NoteTarget, SelectModifiers, Selection, TabId, Tool,
    ZOrderCommand, add_waypoint, anchor_has_locked_attached_note, apply_z_order, attach_note_to,
    detach_note, group_blocks, layer_order, remove_from_group, remove_last_waypoint, rename_group,
    reset_waypoints, resize_location, set_anchor_name, set_anchor_size, set_group_color,
    set_location_description, set_location_position, set_location_title, set_note_text,
    set_note_title, set_note_tone, set_path_bend, set_path_bidirectional, set_path_description,
    set_path_kind, set_path_name, set_path_routing, set_path_shape, set_path_time,
    swap_path_direction, ungroup,
};
use crate::app::{
    path_hidden_endpoint, set_group_hidden_effective, set_group_locked_effective, set_group_parent,
    set_location_hidden_effective, set_location_locked_effective, set_note_hidden_effective,
    set_note_locked_effective, set_path_hidden_effective, set_path_locked_effective,
};
use crate::assets::DecodedImage;
use crate::geometry::{MAX_BEND, MIN_BEND, anchor_world_pos_by_id};
use crate::model::{
    Anchor, AnchorId, AssetId, GroupColor, GroupId, Location, LocationId, MAX_ANCHOR_SIZE,
    MAX_GROUP_NAME_CHARS, MAX_TEXT_CHARS, MAX_TITLE_CHARS, MAX_WAYPOINTS, MIN_ANCHOR_SIZE, Note,
    NoteAttachment, NoteId, NoteTone, Path, PathId, PathKind, PathRouting, PathShape, Project,
    TimeUnit, effective_group_hidden, effective_group_locked, effective_location_hidden,
    effective_location_locked, effective_note_hidden, effective_note_locked, effective_path_hidden,
    effective_path_locked, group_ancestor_ids, group_descendant_ids, note_attachment_label,
    parse_duration_to_unit,
};
use crate::theme::{
    ANCHOR_RADIUS, BODY_SIZE_MAX, BODY_SIZE_MIN, BUTTON_HEIGHT, CONTROL_RADIUS, DENSE_ROW_HEIGHT,
    FIELD_HEIGHT, FontRole, GROUP_COLORS, InspectorDensity, LEDGER_HEIGHT, PANEL_RADIUS,
    group_base, group_bright, note_colors, note_meta, palette, path_colors,
};

use super::plural_ru;
use super::widgets::{
    anchor_full_label, display_title, field_label, flat_combo_scope, truncate_text,
};

/// Высота собственной шапки правой панели инспектора (px).
const INSPECTOR_HEADER_HEIGHT: f32 = 40.0;

/// Число пар «число + подпись» в ledger-строке обзора.
pub const LEDGER_PAIRS: usize = 4;

/// Пара «число + подпись» ledger-строки инспектора.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LedgerStat {
    /// Число объектов.
    pub value: usize,
    /// Подпись в нужной форме множественного числа.
    pub label: &'static str,
}

/// Статистика обзора в порядке макета: локации, точки, пути, заметки.
pub fn ledger_stats(project: &Project) -> [LedgerStat; LEDGER_PAIRS] {
    let anchors: usize = project.locations.iter().map(|l| l.anchors.len()).sum();
    let make =
        |value: usize, one: &'static str, few: &'static str, many: &'static str| LedgerStat {
            value,
            label: plural_ru(value as u64, one, few, many),
        };
    [
        make(project.locations.len(), "локация", "локации", "локаций"),
        make(anchors, "точка", "точки", "точек"),
        make(project.paths.len(), "путь", "пути", "путей"),
        make(project.notes.len(), "заметка", "заметки", "заметок"),
    ]
}

/// Запрос на удаление объекта, инициированный кнопкой инспектора.
///
/// Инспектор не удаляет объекты сам: `App` показывает подтверждение (каскады
/// локации/точки) и затем вызывает соответствующую команду `app::actions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InspectorDeleteRequest {
    /// Удалить локацию (каскад: точки, пути; заметки открепляются).
    Location(LocationId),
    /// Удалить точку привязки (каскад: связанные пути).
    Anchor(AnchorId),
    /// Удалить путь.
    Path(PathId),
    /// Удалить заметку.
    Note(NoteId),
}

/// Итог кадра инспектора.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InspectorResponse {
    /// Нажата кнопка удаления; `App` должен обработать запрос с подтверждением.
    pub delete_request: Option<InspectorDeleteRequest>,
    /// Нажата кнопка сворачивания панели; `App` должен закоммитить черновики и скрыть инспектор.
    pub hide_requested: bool,
}

/// Состояние инспектора: свёрнутые секции и черновики полей по вкладкам.
#[derive(Debug, Default)]
pub struct InspectorState {
    tabs: HashMap<TabId, TabUiState>,
    active_tab: Option<TabId>,
}

impl InspectorState {
    /// Коммитит незавершённый черновик активного текстового поля вкладки `tab`.
    ///
    /// Возвращает `true`, если черновик был и обработан (успешно или с ошибкой
    /// валидации, показанной у поля). Вызывайте перед скрытием инспектора или
    /// переключением вкладки, чтобы введённый текст не потерялся.
    pub fn commit_pending(&mut self, tab: &mut AtlasTab) -> bool {
        let Some(state) = self.tabs.get_mut(&tab.tab_id) else {
            return false;
        };
        state.bend_draft = None;
        state.anchor_size_draft = None;
        state.commit_requested = false;
        commit_draft(tab, state)
    }

    /// Отменяет незавершённый черновик текстового поля вкладки `tab_id`.
    pub fn cancel_pending(&mut self, tab_id: TabId) {
        if let Some(state) = self.tabs.get_mut(&tab_id) {
            state.draft = None;
            state.error = None;
            state.bend_draft = None;
            state.time_unit = None;
            state.note_target_kind = None;
            state.anchor_size_draft = None;
            state.commit_requested = false;
        }
    }

    /// Удаляет состояние закрытой вкладки: черновики, свёрнутые секции и
    /// загруженные текстуры миниатюр (`TextureHandle` освобождаются).
    pub fn remove_tab(&mut self, tab_id: TabId) {
        self.tabs.remove(&tab_id);
        if self.active_tab == Some(tab_id) {
            self.active_tab = None;
        }
    }
}

#[derive(Default)]
struct TabUiState {
    collapsed: HashSet<&'static str>,
    draft: Option<FieldDraft>,
    error: Option<(FieldKey, &'static str)>,
    bend_draft: Option<(PathId, f32)>,
    time_unit: Option<(PathId, TimeUnit)>,
    note_target_kind: Option<(NoteId, NoteTargetKind)>,
    anchor_size_draft: Option<(AnchorId, f32)>,
    action_error: Option<&'static str>,
    last_selection: Option<Selection>,
    thumbnails: HashMap<AssetId, egui::TextureHandle>,
    commit_requested: bool,
}

impl std::fmt::Debug for TabUiState {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TabUiState")
            .field("collapsed", &self.collapsed)
            .field("draft", &self.draft)
            .field("error", &self.error)
            .field("bend_draft", &self.bend_draft)
            .field("time_unit", &self.time_unit)
            .field("note_target_kind", &self.note_target_kind)
            .field("anchor_size_draft", &self.anchor_size_draft)
            .field("action_error", &self.action_error)
            .field("last_selection", &self.last_selection)
            .field("thumbnails", &self.thumbnails.len())
            .field("commit_requested", &self.commit_requested)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FieldDraft {
    key: FieldKey,
    text: String,
    original: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum FieldKey {
    LocationTitle(LocationId),
    LocationDescription(LocationId),
    LocationX(LocationId),
    LocationY(LocationId),
    LocationWidth(LocationId),
    AnchorName(AnchorId),
    PathName(PathId),
    PathTime(PathId),
    PathDescription(PathId),
    NoteTitle(NoteId),
    NoteText(NoteId),
    GroupName(GroupId),
}

#[derive(Debug, Clone, Copy)]
enum FieldKind {
    Single { hint: &'static str },
    Multiline { hint: &'static str, rows: usize },
}

/// Тип цели заметки в инспекторе (локация, точка, путь или группа).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoteTargetKind {
    Location,
    Anchor,
    Path,
    Group,
}

impl NoteTargetKind {
    const ALL: [Self; 4] = [Self::Location, Self::Anchor, Self::Path, Self::Group];

    const fn label(self) -> &'static str {
        match self {
            Self::Location => "Локация",
            Self::Anchor => "Точка",
            Self::Path => "Путь",
            Self::Group => "Группа",
        }
    }

    const fn selection_hint(self) -> &'static str {
        match self {
            Self::Location => "Выберите локацию",
            Self::Anchor => "Выберите точку",
            Self::Path => "Выберите путь",
            Self::Group => "Выберите группу",
        }
    }

    fn from_attachment(attachment: &NoteAttachment) -> Self {
        match attachment {
            NoteAttachment::Location { .. } => Self::Location,
            NoteAttachment::Anchor { .. } => Self::Anchor,
            NoteAttachment::Path { .. } => Self::Path,
            NoteAttachment::Group { .. } => Self::Group,
        }
    }
}

/// Рисует содержимое инспектора в текущем `Ui` (обычно внутри `Panel::right`).
///
/// Возвращает [`InspectorResponse`] с запросом удаления, если пользователь нажал
/// кнопку удаления; `App` обязан обработать `delete_request`.
pub fn show_inspector(
    ui: &mut Ui,
    tab: &mut AtlasTab,
    state: &mut InspectorState,
) -> InspectorResponse {
    let density = InspectorDensity::for_window_width(ui.ctx().content_rect().width());
    if state.active_tab != Some(tab.tab_id) {
        if let Some(previous) = state.active_tab
            && let Some(previous_state) = state.tabs.get_mut(&previous)
        {
            previous_state.draft = None;
            previous_state.error = None;
            previous_state.bend_draft = None;
            previous_state.time_unit = None;
            previous_state.note_target_kind = None;
            previous_state.anchor_size_draft = None;
        }
        state.active_tab = Some(tab.tab_id);
    }
    let tab_state = state.tabs.entry(tab.tab_id).or_default();
    sync_selection(tab, tab_state);
    commit_if_hidden(tab, tab_state);
    let mut response = InspectorResponse::default();
    ScrollArea::vertical()
        .id_salt(("gridmap_inspector_scroll", tab.tab_id.get()))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            Frame::new()
                .inner_margin(Margin::symmetric(density.side_padding as i8, 0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add_space(density.top_padding);
                    render_current(ui, tab, tab_state, density, &mut response);
                    if tab_state.commit_requested {
                        tab_state.commit_requested = false;
                        let _ = commit_draft(tab, tab_state);
                    }
                    commit_if_hidden(tab, tab_state);
                    ui.add_space(density.bottom_padding);
                });
        });
    response
}

/// Рисует правую панель инспектора целиком (`Panel::right`) с токенами плотности.
///
/// Удобная обёртка для `App::ui`: ширина 360 px (320 px на узких окнах), фон
/// панели из палитры, шапка 40 px с кнопкой сворачивания и прокручиваемым
/// содержимым под ней. Если `App` размещает инспектор в собственном layout,
/// используйте [`show_inspector`] внутри своего `Ui`.
pub fn show_inspector_panel(
    ui: &mut Ui,
    tab: &mut AtlasTab,
    state: &mut InspectorState,
) -> InspectorResponse {
    let p = palette();
    let density = InspectorDensity::for_window_width(ui.ctx().content_rect().width());
    let mut response = InspectorResponse::default();
    egui::Panel::right("gridmap_inspector_panel")
        .resizable(false)
        .show_separator_line(false)
        .exact_size(density.width)
        .frame(Frame::new().fill(p.panel).inner_margin(Margin::same(0)))
        .show(ui, |ui| {
            let panel_rect = ui.max_rect();
            if inspector_header(ui, density) {
                response.hide_requested = true;
            }
            let content = show_inspector(ui, tab, state);
            response.delete_request = content.delete_request;
            response.hide_requested |= content.hide_requested;
            ui.painter().vline(
                panel_rect.left() + 0.5,
                panel_rect.y_range(),
                Stroke::new(1.0, p.line),
            );
        });
    response
}

/// Шапка панели инспектора: заголовок слева и кнопка сворачивания справа.
///
/// Возвращает `true`, если нажата кнопка «Скрыть инспектор».
fn inspector_header(ui: &mut Ui, density: InspectorDensity) -> bool {
    let p = palette();
    let width = ui.available_width();
    let (_, rect) = ui.allocate_space(vec2(width, INSPECTOR_HEADER_HEIGHT));
    let button_size = 32.0;
    let button_right = rect.right() - (density.side_padding - 8.0).max(4.0);
    let button_rect = Rect::from_center_size(
        pos2(button_right - button_size * 0.5, rect.center().y),
        vec2(button_size, button_size),
    );
    let response = ui
        .interact(
            button_rect,
            ui.scope_id().with("gridmap_inspector_hide"),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();
    let focused = response.has_focus();
    let clicked = response.clicked();
    let _ = response.on_hover_text("Скрыть инспектор");

    let painter = ui.painter().with_clip_rect(rect);
    let title_font = FontId::new(12.5, FontRole::SansBold.family());
    let title = truncate_text(
        &painter,
        "Инспектор",
        title_font.clone(),
        (button_rect.left() - (rect.left() + density.side_padding) - 8.0).max(20.0),
    );
    let title_galley = painter.layout_no_wrap(title, title_font, p.text);
    painter.galley(
        pos2(
            rect.left() + density.side_padding,
            rect.center().y - title_galley.size().y * 0.5,
        ),
        title_galley,
        p.text,
    );

    let radius = CornerRadius::same(CONTROL_RADIUS as u8);
    if pressed {
        painter.rect_filled(button_rect, radius, p.panel_3);
    } else if hovered {
        painter.rect_filled(button_rect, radius, p.surface_hover);
    }
    let icon_color = if hovered || focused { p.text } else { p.text_2 };
    let icon_rect = Rect::from_center_size(button_rect.center(), vec2(16.0, 16.0));
    let stroke = Stroke::new(1.5, icon_color);
    painter.line_segment(
        [
            pos2(icon_rect.left() + 4.0, icon_rect.top() + 2.0),
            pos2(icon_rect.left() + 4.0, icon_rect.bottom() - 2.0),
        ],
        stroke,
    );
    painter.add(egui::Shape::line(
        vec![
            pos2(icon_rect.left() + 7.5, icon_rect.top() + 4.0),
            pos2(icon_rect.right() - 3.0, icon_rect.center().y),
            pos2(icon_rect.left() + 7.5, icon_rect.bottom() - 4.0),
        ],
        stroke,
    ));
    if focused {
        painter.rect_stroke(
            button_rect.expand(2.0),
            CornerRadius::same((CONTROL_RADIUS + 2.0) as u8),
            Stroke::new(2.0, p.focus_ring),
            StrokeKind::Inside,
        );
    }
    painter.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, p.line),
    );
    clicked
}

fn sync_selection(tab: &mut AtlasTab, state: &mut TabUiState) {
    if state.last_selection.as_ref() == Some(&tab.selection) {
        return;
    }
    state.last_selection = Some(tab.selection.clone());
    state.action_error = None;
    state.bend_draft = None;
    state.time_unit = None;
    state.note_target_kind = None;
    state.anchor_size_draft = None;
    state.error = None;
    state.commit_requested = false;
    let _ = commit_draft(tab, state);
    state.error = None;
}

fn render_current(
    ui: &mut Ui,
    tab: &mut AtlasTab,
    state: &mut TabUiState,
    density: InspectorDensity,
    response: &mut InspectorResponse,
) {
    match tab.selection.clone() {
        Selection::Location(id) => {
            if tab.project.locations.iter().any(|l| l.id == id) {
                render_location(ui, tab, state, density, response, &id);
            } else {
                render_overview(ui, tab, state, density);
            }
        }
        Selection::Anchor(id) => {
            let exists = tab
                .project
                .locations
                .iter()
                .any(|l| l.anchors.iter().any(|a| a.id == id));
            if exists {
                render_anchor(ui, tab, state, density, response, &id);
            } else {
                render_overview(ui, tab, state, density);
            }
        }
        Selection::Path(id) => {
            if tab.project.paths.iter().any(|p| p.id == id) {
                render_path(ui, tab, state, density, response, &id);
            } else {
                render_overview(ui, tab, state, density);
            }
        }
        Selection::Note(id) => {
            if tab.project.notes.iter().any(|n| n.id == id) {
                render_note(ui, tab, state, density, response, &id);
            } else {
                render_overview(ui, tab, state, density);
            }
        }
        Selection::Group(id) => {
            if tab.project.groups.iter().any(|g| g.id == id) {
                render_group(ui, tab, state, density, &id);
            } else {
                render_overview(ui, tab, state, density);
            }
        }
        Selection::Multi(blocks) => {
            if blocks.len() >= 2 {
                render_multi(ui, tab, state, density);
            } else {
                render_overview(ui, tab, state, density);
            }
        }
        Selection::None => render_overview(ui, tab, state, density),
    }
}

// ----------------------------------------------------------------------
// Обзор
// ----------------------------------------------------------------------

fn render_overview(
    ui: &mut Ui,
    tab: &mut AtlasTab,
    state: &mut TabUiState,
    density: InspectorDensity,
) {
    let p = palette();
    let project = &tab.project;
    let title = display_title(&project.title);
    let anchors_total: usize = project.locations.iter().map(|l| l.anchors.len()).sum();
    let sub = format!(
        "{} · {} · {}",
        count_label(project.locations.len(), "локация", "локации", "локаций"),
        count_label(anchors_total, "точка", "точки", "точек"),
        count_label(project.notes.len(), "заметка", "заметки", "заметок")
    );
    let stats = ledger_stats(project);

    let mut path_rows: Vec<(PathId, String, String, PathKind)> = Vec::new();
    for path in &project.paths {
        let from = anchor_owner(project, &path.from);
        let to = anchor_owner(project, &path.to);
        let route = match (from, to) {
            (Some((from_loc, _)), Some((to_loc, _))) => format!(
                "{} — {}",
                display_title(&from_loc.title),
                display_title(&to_loc.title)
            ),
            _ => "? — ?".to_owned(),
        };
        path_rows.push((path.id.clone(), path_label(path), route, path.kind));
    }
    let mut location_rows: Vec<(LocationId, String, String, String, AssetId)> = Vec::new();
    for location in &project.locations {
        let mut sub = count_label(location.anchors.len(), "точка", "точки", "точек");
        let description = location.description.trim();
        if !description.is_empty() {
            sub.push_str(" · ");
            sub.push_str(description);
        }
        location_rows.push((
            location.id.clone(),
            first_letter(&location.title),
            display_title(&location.title),
            sub,
            location.image.clone(),
        ));
    }

    ui.add(
        Label::new(
            RichText::new("Обзор")
                .font(FontId::new(
                    density.heading_size,
                    FontRole::SansBold.family(),
                ))
                .color(p.text),
        )
        .wrap(),
    );
    ui.add_space(4.0);
    ui.add(
        Label::new(
            RichText::new(&title)
                .font(FontId::new(
                    density.small_size,
                    FontRole::SansMedium.family(),
                ))
                .color(p.muted),
        )
        .wrap(),
    );
    ui.add_space(2.0);
    ui.add(
        Label::new(
            RichText::new(&sub)
                .font(FontId::new(density.small_size, FontRole::Sans.family()))
                .color(p.muted),
        )
        .wrap(),
    );
    ledger_widget(ui, &stats);

    if section_header(
        ui,
        state,
        density,
        "overview.paths",
        "Пути",
        Some(path_rows.len()),
    ) {
        ui.push_id("overview.paths", |ui| {
            if path_rows.is_empty() {
                empty_list(
                    ui,
                    "Путей пока нет. Выберите инструмент «Путь со стрелкой», затем кликните по точке отправления и точке назначения.",
                );
            } else {
                let mut clicked = None;
                ScrollArea::vertical()
                    .id_salt("gridmap_inspector_paths")
                    .max_height(260.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let width = ui.available_width();
                        for (id, title, sub, kind) in &path_rows {
                            let selected = matches!(&tab.selection, Selection::Path(selected) if selected == id);
                            let row = entity_row(
                                ui,
                                width,
                                &RowIcon::Path(*kind),
                                title,
                                sub,
                                None,
                                selected,
                            );
                            if row.clicked() {
                                clicked = Some(id.clone());
                            }
                        }
                    });
                if let Some(id) = clicked {
                    tab.click_path(id);
                }
            }
        });
    }

    if section_header(
        ui,
        state,
        density,
        "overview.locations",
        "Локации",
        Some(location_rows.len()),
    ) {
        ui.push_id("overview.locations", |ui| {
            if location_rows.is_empty() {
                empty_list(
                    ui,
                    "Локаций пока нет. Добавьте картинку — она появится в рамке с табличкой для названия.",
                );
            } else {
                let textures: Vec<Option<ThumbnailPaint>> = location_rows
                    .iter()
                    .map(|(_, _, _, _, asset_id)| {
                        tab.assets
                            .get(asset_id)
                            .and_then(|asset| asset.thumbnail.clone())
                            .and_then(|thumb| {
                                thumbnail_texture(ui.ctx(), state, asset_id, thumb.as_ref())
                            })
                    })
                    .collect();
                let mut clicked = None;
                ScrollArea::vertical()
                    .id_salt("gridmap_inspector_locations")
                    .max_height(280.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let width = ui.available_width();
                        for ((id, letter, title, sub, _), texture) in
                            location_rows.iter().zip(textures.iter())
                        {
                            let selected = matches!(&tab.selection, Selection::Location(selected) if selected == id);
                            let row = entity_row(
                                ui,
                                width,
                                &RowIcon::Location {
                                    letter: letter.clone(),
                                    thumbnail: *texture,
                                },
                                title,
                                sub,
                                None,
                                selected,
                            );
                            if row.clicked() {
                                clicked = Some(id.clone());
                            }
                        }
                    });
                if let Some(id) = clicked {
                    tab.click_block(BlockRef::Location(id), SelectModifiers::ALT);
                }
            }
        });
    }

    if section_header(ui, state, density, "overview.hints", "Подсказки", None) {
        ui.push_id("overview.hints", |ui| {
            info_card(
                ui,
                "Точки привязаны к картинке",
                "Точка хранит координаты внутри изображения. Двигайте рамку или меняйте её размер — точки и стрелки останутся на своих местах.",
            );
            ui.add_space(10.0);
            shortcut_grid(ui);
        });
    }
}

fn ledger_widget(ui: &mut Ui, stats: &[LedgerStat; LEDGER_PAIRS]) {
    let p = palette();
    let width = ui.available_width();
    ui.add_space(11.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, LEDGER_HEIGHT), Sense::hover());
    let painter = ui.painter().with_clip_rect(rect);
    painter.hline(
        rect.x_range(),
        rect.top() + 0.5,
        Stroke::new(1.0, p.ledger_divider),
    );
    painter.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, p.ledger_divider),
    );
    let column_width = rect.width() / LEDGER_PAIRS as f32;
    let num_font = FontId::new(15.0, FontRole::MonoBold.family());
    let label_font = FontId::new(11.0, FontRole::Sans.family());
    for (index, stat) in stats.iter().enumerate() {
        let column_left = rect.left() + column_width * index as f32;
        let column_right = column_left + column_width;
        if index > 0 {
            painter.vline(
                column_left,
                rect.y_range(),
                Stroke::new(1.0, p.ledger_divider),
            );
        }
        let text_left = if index == 0 {
            column_left
        } else {
            column_left + 8.0
        };
        let text_right = if index == LEDGER_PAIRS - 1 {
            column_right
        } else {
            column_right - 4.0
        };
        let num_color = p.ledger_numbers[index];
        let number = painter.layout_no_wrap(stat.value.to_string(), num_font.clone(), num_color);
        let number_width = number.size().x;
        let number_pos = pos2(text_left, rect.center().y - number.size().y * 0.5);
        painter.galley(number_pos, number, num_color);
        let label_x = text_left + number_width + 5.0;
        let label_max = (text_right - label_x).max(8.0);
        let label = truncate_text(&painter, stat.label, label_font.clone(), label_max);
        let galley = painter.layout_no_wrap(label, label_font.clone(), p.ledger_label);
        let label_pos = pos2(label_x, rect.center().y - galley.size().y * 0.5);
        painter.galley(label_pos, galley, p.ledger_label);
    }
}

fn shortcut_grid(ui: &mut Ui) {
    const ITEMS: [(&str, &str); 6] = [
        ("V", "Выбор"),
        ("P", "Точка привязки"),
        ("R", "Путь со стрелкой"),
        ("T", "Заметка"),
        ("Space", "Панорама"),
        ("Ctrl S", "Сохранить"),
    ];
    ui.columns(2, |columns| {
        for (index, (key, label)) in ITEMS.iter().enumerate() {
            let column = &mut columns[index % 2];
            shortcut_item(column, key, label);
            column.add_space(4.0);
        }
    });
}

fn shortcut_item(ui: &mut Ui, keys: &str, label: &str) {
    let p = palette();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let font = FontId::new(11.0, FontRole::Mono.family());
        let galley = ui.painter().layout_no_wrap(keys.to_owned(), font, p.text_2);
        let width = (galley.size().x + 10.0).max(22.0);
        let (rect, _) = ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
        let radius = CornerRadius::same(CONTROL_RADIUS as u8);
        ui.painter().rect_filled(rect, radius, p.input_bg);
        ui.painter()
            .rect_stroke(rect, radius, Stroke::new(1.0, p.line), StrokeKind::Inside);
        ui.painter()
            .galley(rect.center() - galley.size() * 0.5, galley, p.text_2);
        ui.add(Label::new(
            RichText::new(label)
                .font(FontId::new(BODY_SIZE_MIN, FontRole::Sans.family()))
                .color(p.muted),
        ));
    });
}

// ----------------------------------------------------------------------
// Локация
// ----------------------------------------------------------------------

fn render_location(
    ui: &mut Ui,
    tab: &mut AtlasTab,
    state: &mut TabUiState,
    density: InspectorDensity,
    response: &mut InspectorResponse,
    id: &LocationId,
) {
    let Some(location) = tab.project.locations.iter().find(|l| &l.id == id).cloned() else {
        return;
    };
    let hidden = effective_location_hidden(&tab.project, &location);
    let locked = effective_location_locked(&tab.project, &location);
    let inherited_hidden = if !location.hidden {
        inherited_hidden_group(&tab.project, location.group_id.as_ref())
            .map(|name| format!("Скрыто группой «{}».", name))
    } else {
        None
    };
    let inherited_locked = if !location.locked {
        inherited_locked_group(&tab.project, location.group_id.as_ref())
            .map(|name| format!("Замок унаследован от группы «{}».", name))
    } else {
        None
    };
    let path_count = tab
        .project
        .paths
        .iter()
        .filter(|path| {
            location
                .anchors
                .iter()
                .any(|a| a.id == path.from || a.id == path.to)
        })
        .count();
    let sub = format!(
        "{} привязки · {}",
        count_label(location.anchors.len(), "точка", "точки", "точек"),
        count_label(path_count, "путь", "пути", "путей")
    );
    entity_header(
        ui,
        density,
        "Локация",
        &display_title(&location.title),
        &sub,
        locked,
        hidden,
    );
    flags_section(
        ui,
        tab,
        state,
        density,
        FlagTarget::Location(id),
        FlagInfo {
            own_hidden: location.hidden,
            own_locked: location.locked,
            effective_hidden: hidden,
            effective_locked: locked,
            inherited_hidden: inherited_hidden.as_deref(),
            inherited_locked: inherited_locked.as_deref(),
            hidden_endpoint: None,
        },
    );

    if section_header(
        ui,
        state,
        density,
        "location.main",
        "Название и описание",
        None,
    ) {
        ui.push_id("location.main", |ui| {
            field_label(ui, "Название на табличке");
            ui.add_space(4.0);
            let key = FieldKey::LocationTitle(id.clone());
            text_field(
                ui,
                tab,
                state,
                key.clone(),
                location.title.clone(),
                FieldKind::Single {
                    hint: "Например, Старый перевал",
                },
                locked,
            );
            field_error(ui, state, &key);
            ui.add_space(8.0);
            field_label(ui, "Описание локации");
            ui.add_space(4.0);
            let key = FieldKey::LocationDescription(id.clone());
            text_field(
                ui,
                tab,
                state,
                key.clone(),
                location.description.clone(),
                FieldKind::Multiline {
                    hint: "Что здесь происходит? Кто живёт и чем полезно героям?",
                    rows: 3,
                },
                locked,
            );
            field_error(ui, state, &key);
            ui.add_space(6.0);
            field_note(
                ui,
                "Название можно править и прямо на табличке под картинкой.",
            );
        });
    }

    if section_header(
        ui,
        state,
        density,
        "location.frame",
        "Рамка на полотне",
        None,
    ) {
        ui.push_id("location.frame", |ui| {
            let width = ui.available_width();
            let col = ((width - 8.0) / 2.0).max(60.0);
            let x_key = FieldKey::LocationX(id.clone());
            let y_key = FieldKey::LocationY(id.clone());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.vertical(|ui| {
                    ui.set_width(col);
                    field_label(ui, "X");
                    ui.add_space(4.0);
                    text_field(
                        ui,
                        tab,
                        state,
                        x_key.clone(),
                        format_number(location.x),
                        FieldKind::Single { hint: "0" },
                        locked,
                    );
                    field_error(ui, state, &x_key);
                });
                ui.vertical(|ui| {
                    ui.set_width(col);
                    field_label(ui, "Y");
                    ui.add_space(4.0);
                    text_field(
                        ui,
                        tab,
                        state,
                        y_key.clone(),
                        format_number(location.y),
                        FieldKind::Single { hint: "0" },
                        locked,
                    );
                    field_error(ui, state, &y_key);
                });
            });
            ui.add_space(8.0);
            let width_key = FieldKey::LocationWidth(id.clone());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.vertical(|ui| {
                    ui.set_width(col);
                    field_label(ui, "Ширина");
                    ui.add_space(4.0);
                    text_field(
                        ui,
                        tab,
                        state,
                        width_key.clone(),
                        format_number(location.width),
                        FieldKind::Single { hint: "372" },
                        locked,
                    );
                    field_error(ui, state, &width_key);
                });
                ui.vertical(|ui| {
                    ui.set_width(col);
                    field_label(ui, "Высота");
                    ui.add_space(4.0);
                    let height = if location.aspect > 0.0 {
                        location.width / location.aspect
                    } else {
                        0.0
                    };
                    readonly_value(ui, &format_number(height));
                });
            });
            ui.add_space(6.0);
            field_note(
                ui,
                "Пропорции картинки сохраняются. Рамку можно потянуть за угол на полотне.",
            );
        });
    }

    if section_header(
        ui,
        state,
        density,
        "location.anchors",
        "Точки привязки",
        Some(location.anchors.len()),
    ) {
        ui.push_id("location.anchors", |ui| {
            if location.anchors.is_empty() {
                empty_list(
                    ui,
                    "У локации пока нет точек. Поставьте первую — например, на вход или причал, — чтобы к ней можно было провести стрелку.",
                );
            } else {
                let mut clicked = None;
                ScrollArea::vertical()
                    .id_salt("gridmap_inspector_anchors")
                    .max_height(240.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let width = ui.available_width();
                        for anchor in &location.anchors {
                            let degree = tab
                                .project
                                .paths
                                .iter()
                                .filter(|path| path.from == anchor.id || path.to == anchor.id)
                                .count();
                            let sub = format!(
                                "{}% по X · {}% по Y",
                                (anchor.u * 100.0).round() as i32,
                                (anchor.v * 100.0).round() as i32
                            );
                            let row = entity_row(
                                ui,
                                width,
                                &RowIcon::Anchor,
                                &display_title(&anchor.name),
                                &sub,
                                (degree > 0).then_some(degree),
                                false,
                            );
                            if row.clicked() {
                                clicked = Some(anchor.id.clone());
                            }
                        }
                    });
                if let Some(anchor_id) = clicked {
                    tab.click_anchor(anchor_id);
                }
            }
            if tab.tool == Tool::Point {
                ui.add_space(8.0);
                info_card(
                    ui,
                    "Режим точки привязки",
                    "Кликните по картинке на полотне в нужном месте — точка сразу привяжется к локации.",
                );
            }
            ui.add_space(8.0);
            if full_button(
                ui,
                density,
                "Добавить точку",
                InspButton::Secondary,
                !locked,
            )
            .clicked()
            {
                tab.tool = Tool::Point;
            }
        });
    }

    group_section(ui, tab, state, density, &BlockRef::Location(id.clone()));

    if section_header(ui, state, density, "block.layer", "Слой", None) {
        ui.push_id("block.layer", |ui| {
            layer_controls(ui, tab, !locked);
        });
    }

    actions_separator(ui, density);
    if full_button(ui, density, "Удалить локацию", InspButton::Danger, !locked).clicked()
    {
        response.delete_request = Some(InspectorDeleteRequest::Location(id.clone()));
    }
}

// ----------------------------------------------------------------------
// Точка привязки
// ----------------------------------------------------------------------

fn render_anchor(
    ui: &mut Ui,
    tab: &mut AtlasTab,
    state: &mut TabUiState,
    density: InspectorDensity,
    response: &mut InspectorResponse,
    id: &AnchorId,
) {
    let mut found = None;
    for location in &tab.project.locations {
        if let Some(anchor) = location.anchors.iter().find(|a| &a.id == id) {
            found = Some((location.clone(), anchor.clone()));
            break;
        }
    }
    let Some((location, anchor)) = found else {
        return;
    };
    let hidden = effective_location_hidden(&tab.project, &location);
    let locked = effective_location_locked(&tab.project, &location);
    let world = anchor_world_pos_by_id(&tab.project, id).unwrap_or([0.0, 0.0]);
    entity_header(
        ui,
        density,
        "Точка привязки",
        &display_title(&anchor.name),
        &format!("На локации «{}»", display_title(&location.title)),
        locked,
        hidden,
    );
    if locked || hidden {
        ui.add_space(6.0);
        let text = if locked {
            format!(
                "Точка наследует замок локации «{}»: поля только для чтения, удаление и добавление точек недоступны.",
                display_title(&location.title)
            )
        } else {
            format!(
                "Точка скрыта вместе с локацией «{}». Покажите локацию, чтобы вернуть её на полотно.",
                display_title(&location.title)
            )
        };
        info_card(
            ui,
            if locked {
                "Точка заблокирована"
            } else {
                "Точка скрыта"
            },
            &text,
        );
    }

    if section_header(ui, state, density, "anchor.main", "Название точки", None) {
        ui.push_id("anchor.main", |ui| {
            field_label(ui, "Как называется место");
            ui.add_space(4.0);
            let key = FieldKey::AnchorName(id.clone());
            text_field(
                ui,
                tab,
                state,
                key.clone(),
                anchor.name.clone(),
                FieldKind::Single {
                    hint: "Например, Северные ворота",
                },
                locked,
            );
            field_error(ui, state, &key);
        });
    }

    if section_header(ui, state, density, "anchor.size", "Размер точки", None) {
        ui.push_id("anchor.size", |ui| {
            let locked_attached_note = anchor_has_locked_attached_note(&tab.project, id);
            let enabled = !(locked || hidden || locked_attached_note);
            let current_size = anchor.size.unwrap_or(ANCHOR_RADIUS);
            field_label(ui, "Радиус маркера");
            ui.add_space(4.0);
            if enabled {
                let value = state
                    .anchor_size_draft
                    .as_ref()
                    .filter(|(anchor_id, _)| anchor_id == id)
                    .map(|(_, value)| *value)
                    .unwrap_or(current_size);
                let (new_value, released, changed) = anchor_size_slider(ui, value);
                if changed {
                    state.anchor_size_draft = Some((id.clone(), new_value));
                }
                if released {
                    let committed = state
                        .anchor_size_draft
                        .take()
                        .map_or(new_value, |(_, value)| value);
                    let _ = set_anchor_size(tab, id, Some(committed));
                }
            } else {
                state.anchor_size_draft = None;
                readonly_value(ui, &format!("{} px", format_number(current_size)));
            }
            ui.add_space(6.0);
            let size_text = match anchor.size {
                Some(size) => format!(
                    "Текущий размер: {} px",
                    format_number(size)
                ),
                None => format!(
                    "Текущий размер: стандартный ({} px)",
                    format_number(ANCHOR_RADIUS)
                ),
            };
            ui.add(
                Label::new(
                    RichText::new(size_text)
                        .font(FontId::new(10.5, FontRole::Mono.family()))
                        .color(palette().muted),
                )
                .wrap(),
            );
            if !enabled {
                ui.add_space(6.0);
                field_note(
                    ui,
                    if locked {
                        "Точка заблокирована — размер нельзя менять до снятия замка."
                    } else if hidden {
                        "Точка скрыта — размер нельзя менять, пока она скрыта."
                    } else {
                        "К точке привязана заблокированная заметка — разблокируйте её в заметке."
                    },
                );
            }
            ui.add_space(8.0);
            let can_reset = enabled && anchor.size.is_some();
            if full_button(ui, density, "Сбросить", InspButton::Secondary, can_reset).clicked() {
                state.anchor_size_draft = None;
                let _ = set_anchor_size(tab, id, None);
            }
            ui.add_space(6.0);
            field_note(
                ui,
                &format!(
                    "Радиус маркера в мировых пикселях: от {} до {} px. Стандартный размер — {} px; «Сбросить» возвращает его.",
                    format_number(MIN_ANCHOR_SIZE),
                    format_number(MAX_ANCHOR_SIZE),
                    format_number(ANCHOR_RADIUS)
                ),
            );
        });
    }

    if section_header(
        ui,
        state,
        density,
        "anchor.binding",
        "Привязка к картинке",
        None,
    ) {
        ui.push_id("anchor.binding", |ui| {
            let width = ui.available_width();
            let col = ((width - 6.0) / 2.0).max(60.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                metric_box(
                    ui,
                    col,
                    "X внутри картинки",
                    &format!("{}%", (anchor.u * 100.0).round() as i32),
                );
                metric_box(
                    ui,
                    col,
                    "Y внутри картинки",
                    &format!("{}%", (anchor.v * 100.0).round() as i32),
                );
            });
            ui.add_space(7.0);
            ui.add(
                Label::new(
                    RichText::new(format!(
                        "На полотне: X {} · Y {} px",
                        world[0].round() as i32,
                        world[1].round() as i32
                    ))
                    .font(FontId::new(10.5, FontRole::Mono.family()))
                    .color(palette().muted),
                )
                .wrap(),
            );
            ui.add_space(10.0);
            info_card(
                ui,
                "Место на картинке фиксировано",
                "При перемещении рамки или изменении ширины точка остаётся в той же части изображения. Стрелки перестраиваются автоматически.",
            );
        });
    }

    let attached: Vec<Path> = tab
        .project
        .paths
        .iter()
        .filter(|path| path.from == anchor.id || path.to == anchor.id)
        .cloned()
        .collect();
    if section_header(
        ui,
        state,
        density,
        "anchor.paths",
        "Пути через эту точку",
        Some(attached.len()),
    ) {
        ui.push_id("anchor.paths", |ui| {
            if attached.is_empty() {
                empty_list(
                    ui,
                    "Стрелок пока нет. Проведите путь от этой точки к другой локации.",
                );
            } else {
                let mut clicked = None;
                ScrollArea::vertical()
                    .id_salt("gridmap_inspector_anchor_paths")
                    .max_height(240.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let width = ui.available_width();
                        for path in &attached {
                            let from_here = path.from == anchor.id;
                            let other = if from_here { &path.to } else { &path.from };
                            let other_loc = anchor_owner(&tab.project, other)
                                .map(|(loc, _)| display_title(&loc.title))
                                .unwrap_or_else(|| "?".to_owned());
                            let sub = if from_here {
                                format!("отсюда — {other_loc}")
                            } else {
                                format!("сюда — {other_loc}")
                            };
                            let row = entity_row(
                                ui,
                                width,
                                &RowIcon::Path(path.kind),
                                &path_label(path),
                                &sub,
                                None,
                                false,
                            );
                            if row.clicked() {
                                clicked = Some(path.id.clone());
                            }
                        }
                    });
                if let Some(path_id) = clicked {
                    tab.click_path(path_id);
                }
            }
            ui.add_space(10.0);
            if full_button(
                ui,
                density,
                "Провести путь отсюда",
                InspButton::Secondary,
                !locked,
            )
            .clicked()
            {
                tab.tool = Tool::Road;
            }
        });
    }

    actions_separator(ui, density);
    if full_button(ui, density, "Удалить точку", InspButton::Danger, !locked).clicked()
    {
        response.delete_request = Some(InspectorDeleteRequest::Anchor(id.clone()));
    }
}

// ----------------------------------------------------------------------
// Путь
// ----------------------------------------------------------------------

fn render_path(
    ui: &mut Ui,
    tab: &mut AtlasTab,
    state: &mut TabUiState,
    density: InspectorDensity,
    response: &mut InspectorResponse,
    id: &PathId,
) {
    let Some(path) = tab.project.paths.iter().find(|p| &p.id == id).cloned() else {
        return;
    };
    let Some((from_loc, from_anchor)) = anchor_owner(&tab.project, &path.from)
        .map(|(location, anchor)| (location.clone(), anchor.clone()))
    else {
        render_overview(ui, tab, state, density);
        return;
    };
    let Some((to_loc, to_anchor)) = anchor_owner(&tab.project, &path.to)
        .map(|(location, anchor)| (location.clone(), anchor.clone()))
    else {
        render_overview(ui, tab, state, density);
        return;
    };
    let hidden = effective_path_hidden(&tab.project, &path);
    let locked = effective_path_locked(&tab.project, &path);
    let hidden_endpoint = path_hidden_endpoint(&tab.project, &path);
    let sub = format!(
        "{} · {} — {}",
        kind_label(path.kind),
        display_title(&from_loc.title),
        display_title(&to_loc.title)
    );
    entity_header(
        ui,
        density,
        "Путь",
        &display_title(&path.name),
        &sub,
        locked,
        hidden,
    );
    flags_section(
        ui,
        tab,
        state,
        density,
        FlagTarget::Path(id),
        FlagInfo {
            own_hidden: path.hidden,
            own_locked: path.locked,
            effective_hidden: hidden,
            effective_locked: locked,
            inherited_hidden: None,
            inherited_locked: None,
            hidden_endpoint: hidden_endpoint.as_ref(),
        },
    );

    if section_header(ui, state, density, "path.label", "Подпись на стрелке", None)
    {
        ui.push_id("path.label", |ui| {
            field_label(ui, "Название пути");
            ui.add_space(4.0);
            let name_key = FieldKey::PathName(id.clone());
            text_field(
                ui,
                tab,
                state,
                name_key.clone(),
                path.name.clone(),
                FieldKind::Single {
                    hint: "Например, Соляной тракт",
                },
                locked,
            );
            field_error(ui, state, &name_key);
            ui.add_space(8.0);
            field_label(ui, "Время в пути");
            ui.add_space(4.0);
            let time_key = FieldKey::PathTime(id.clone());
            path_time_editor(ui, tab, state, id, &path, locked);
            field_error(ui, state, &time_key);
            ui.add_space(8.0);
            field_label(ui, "Описание пути");
            ui.add_space(4.0);
            let description_key = FieldKey::PathDescription(id.clone());
            text_field(
                ui,
                tab,
                state,
                description_key.clone(),
                path.description.clone(),
                FieldKind::Multiline {
                    hint: "Сколько идти, где опасность, что нужно знать героям…",
                    rows: 3,
                },
                locked,
            );
            field_error(ui, state, &description_key);
            ui.add_space(6.0);
            field_note(
                ui,
                "Название и время видны на стрелке. Время вводится числом с единицей: подпись и часы для расчёта обновляются автоматически.",
            );
        });
    }

    if section_header(ui, state, density, "path.kind", "Вид пути", None) {
        ui.push_id("path.kind", |ui| {
            let items = [
                SegItem {
                    label: "Дорога",
                    color: Some(path_colors(PathKind::Road).base),
                    diamond: false,
                },
                SegItem {
                    label: "Тропа",
                    color: Some(path_colors(PathKind::Trail).base),
                    diamond: false,
                },
                SegItem {
                    label: "Тайная тропа",
                    color: Some(path_colors(PathKind::Secret).base),
                    diamond: true,
                },
            ];
            let selected = match path.kind {
                PathKind::Road => 0,
                PathKind::Trail => 1,
                PathKind::Secret => 2,
            };
            if let Some(index) = segmented(ui, &items, selected, !locked) {
                let kind = match index {
                    0 => PathKind::Road,
                    1 => PathKind::Trail,
                    _ => PathKind::Secret,
                };
                set_path_kind(tab, id, kind);
            }
            ui.add_space(14.0);
            field_label(ui, "Изгиб стрелки");
            ui.add_space(6.0);
            let bend_active = path.shape == PathShape::Curved && path.routing == PathRouting::Over;
            let displayed = state
                .bend_draft
                .as_ref()
                .filter(|(draft_id, _)| draft_id == id)
                .map(|(_, value)| *value)
                .unwrap_or(path.bend);
            let (new_value, released, changed) = bend_slider(ui, displayed, bend_active && !locked);
            if bend_active && !locked && changed {
                state.bend_draft = Some((id.clone(), new_value));
            }
            if bend_active && !locked && released {
                state.bend_draft = None;
                set_path_bend(tab, id, new_value);
            }
            if !bend_active {
                ui.add_space(4.0);
                field_note(
                    ui,
                    "Ползунок доступен для изгибистой линии с прохождением «По картинке».",
                );
            }
        });
    }

    if section_header(
        ui,
        state,
        density,
        "path.direction",
        "Направление стрелки",
        None,
    ) {
        ui.push_id("path.direction", |ui| {
            let items = [
                SegItem {
                    label: "В одну сторону",
                    color: None,
                    diamond: false,
                },
                SegItem {
                    label: "В обе стороны",
                    color: None,
                    diamond: false,
                },
            ];
            let selected = usize::from(path.bidirectional);
            if let Some(index) = segmented(ui, &items, selected, !locked) {
                set_path_bidirectional(tab, id, index == 1);
            }
            ui.add_space(6.0);
            field_note(
                ui,
                "Двунаправленная стрелка рисует наконечники с обоих концов; путь учитывается в калькуляторе маршрутов и матрице в обе стороны.",
            );
        });
    }

    if section_header(ui, state, density, "path.shape", "Форма линии", None) {
        ui.push_id("path.shape", |ui| {
            let items = [
                SegItem {
                    label: "Изгибистая",
                    color: None,
                    diamond: false,
                },
                SegItem {
                    label: "Гибкая",
                    color: None,
                    diamond: false,
                },
                SegItem {
                    label: "Угловая",
                    color: None,
                    diamond: false,
                },
            ];
            let selected = match path.shape {
                PathShape::Curved => 0,
                PathShape::Flex => 1,
                PathShape::Angular => 2,
            };
            if let Some(index) = segmented(ui, &items, selected, !locked) {
                let shape = match index {
                    0 => PathShape::Curved,
                    1 => PathShape::Flex,
                    _ => PathShape::Angular,
                };
                set_path_shape(tab, id, shape);
            }
            ui.add_space(6.0);
            field_note(
                ui,
                "Изгибистая — одна дуга с ползунком; гибкая — плавная кривая через точки; угловая — ломаная с резкими углами.",
            );
        });
    }

    if section_header(ui, state, density, "path.routing", "Прохождение", None) {
        ui.push_id("path.routing", |ui| {
            let items = [
                SegItem {
                    label: "По картинке",
                    color: None,
                    diamond: false,
                },
                SegItem {
                    label: "В обход",
                    color: None,
                    diamond: false,
                },
            ];
            let selected = match path.routing {
                PathRouting::Over => 0,
                PathRouting::Around => 1,
            };
            if let Some(index) = segmented(ui, &items, selected, !locked) {
                let routing = if index == 0 {
                    PathRouting::Over
                } else {
                    PathRouting::Around
                };
                set_path_routing(tab, id, routing);
            }
            ui.add_space(6.0);
            field_note(
                ui,
                if path.routing == PathRouting::Around {
                    "Линия обходит чужие локации; форма задаёт сглаживание углов, изгибы строятся автоматически."
                } else {
                    "Линия идёт поверх изображений. Для гибкой и угловой формы изгибы можно перетаскивать на полотне."
                },
            );
        });
    }

    if section_header(
        ui,
        state,
        density,
        "path.waypoints",
        "Точки-изгибы",
        Some(path.waypoints.len()),
    ) {
        ui.push_id("path.waypoints", |ui| {
            let active = path.routing == PathRouting::Over && path.shape != PathShape::Curved;
            if active {
                let width = ui.available_width();
                let gap = 6.0;
                let half = ((width - gap) / 2.0).max(70.0);
                let can_add = !locked && path.waypoints.len() < MAX_WAYPOINTS;
                let can_remove = !locked && !path.waypoints.is_empty();
                let mut action = None;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    if compact_button(
                        ui,
                        "Добавить изгиб",
                        half,
                        BUTTON_HEIGHT,
                        InspButton::Secondary,
                        can_add,
                    )
                    .clicked()
                    {
                        action = Some(0);
                    }
                    if compact_button(
                        ui,
                        "Убрать последний",
                        half,
                        BUTTON_HEIGHT,
                        InspButton::Secondary,
                        can_remove,
                    )
                    .clicked()
                    {
                        action = Some(1);
                    }
                });
                ui.add_space(6.0);
                if compact_button(
                    ui,
                    "Сбросить",
                    width,
                    BUTTON_HEIGHT,
                    InspButton::Ghost,
                    !locked,
                )
                .clicked()
                {
                    action = Some(2);
                }
                match action {
                    Some(0) => {
                        add_waypoint(tab, id);
                    }
                    Some(1) => {
                        remove_last_waypoint(tab, id);
                    }
                    Some(2) => {
                        reset_waypoints(tab, id);
                    }
                    _ => {}
                }
                ui.add_space(6.0);
                field_note(
                    ui,
                    &format!(
                        "Изгибов: {} из {}. Перетаскивайте маркеры на полотне; при пустом списке используются точки формы по умолчанию.",
                        path.waypoints.len(),
                        MAX_WAYPOINTS
                    ),
                );
            } else if path.routing == PathRouting::Around {
                field_note(
                    ui,
                    "Для прохождения «В обход» линия строится автоматически; сохранённые изгибы вернутся при переключении на «По картинке».",
                );
            } else {
                field_note(
                    ui,
                    "Для изгибистой линии используется ползунок «Изгиб стрелки». Выберите «Гибкую» или «Угловую» форму, чтобы добавить точки-изгибы.",
                );
            }
        });
    }

    if section_header(ui, state, density, "path.layer", "Слой", None) {
        ui.push_id("path.layer", |ui| {
            layer_controls(ui, tab, !locked);
        });
    }

    if section_header(ui, state, density, "path.endpoints", "Соединяет", None) {
        ui.push_id("path.endpoints", |ui| {
            let width = ui.available_width();
            let from_sub = format!("Откуда · {}", display_title(&from_loc.title));
            let to_sub = format!("Куда · {}", display_title(&to_loc.title));
            let mut clicked = None;
            if entity_row(
                ui,
                width,
                &RowIcon::Anchor,
                &display_title(&from_anchor.name),
                &from_sub,
                None,
                false,
            )
            .clicked()
            {
                clicked = Some(from_anchor.id.clone());
            }
            ui.add_space(4.0);
            ui.add(
                Label::new(
                    RichText::new("ведёт к")
                        .font(FontId::new(BODY_SIZE_MIN, FontRole::Sans.family()))
                        .color(palette().muted),
                )
                .wrap(),
            );
            ui.add_space(4.0);
            if entity_row(
                ui,
                width,
                &RowIcon::Anchor,
                &display_title(&to_anchor.name),
                &to_sub,
                None,
                false,
            )
            .clicked()
            {
                clicked = Some(to_anchor.id.clone());
            }
            if let Some(anchor_id) = clicked {
                tab.click_anchor(anchor_id);
            }
            ui.add_space(8.0);
            if full_button(
                ui,
                density,
                "Развернуть направление",
                InspButton::Secondary,
                !locked,
            )
            .clicked()
            {
                swap_path_direction(tab, id);
            }
        });
    }

    actions_separator(ui, density);
    if full_button(ui, density, "Удалить путь", InspButton::Danger, !locked).clicked() {
        response.delete_request = Some(InspectorDeleteRequest::Path(id.clone()));
    }
}

// ----------------------------------------------------------------------
// Заметка
// ----------------------------------------------------------------------

fn render_note(
    ui: &mut Ui,
    tab: &mut AtlasTab,
    state: &mut TabUiState,
    density: InspectorDensity,
    response: &mut InspectorResponse,
    id: &NoteId,
) {
    let Some(note) = tab.project.notes.iter().find(|n| &n.id == id).cloned() else {
        return;
    };
    let hidden = effective_note_hidden(&tab.project, &note);
    let locked = effective_note_locked(&tab.project, &note);
    let inherited_hidden = if !note.hidden {
        inherited_hidden_group(&tab.project, note.group_id.as_ref())
            .map(|name| format!("Скрыто группой «{}».", name))
    } else {
        None
    };
    let inherited_locked = if !note.locked {
        inherited_locked_group(&tab.project, note.group_id.as_ref())
            .map(|name| format!("Замок унаследован от группы «{}».", name))
    } else {
        None
    };
    let meta = note_meta(note.tone);
    let sub = format!("{} · перетаскивается за метку слева", meta.label);
    entity_header(
        ui,
        density,
        "Заметка",
        &display_title(&note.title),
        &sub,
        locked,
        hidden,
    );
    flags_section(
        ui,
        tab,
        state,
        density,
        FlagTarget::Note(id),
        FlagInfo {
            own_hidden: note.hidden,
            own_locked: note.locked,
            effective_hidden: hidden,
            effective_locked: locked,
            inherited_hidden: inherited_hidden.as_deref(),
            inherited_locked: inherited_locked.as_deref(),
            hidden_endpoint: None,
        },
    );

    if section_header(ui, state, density, "note.text", "Текст заметки", None) {
        ui.push_id("note.text", |ui| {
            field_label(ui, "Заголовок");
            ui.add_space(4.0);
            let title_key = FieldKey::NoteTitle(id.clone());
            text_field(
                ui,
                tab,
                state,
                title_key.clone(),
                note.title.clone(),
                FieldKind::Single {
                    hint: "Например, Слух из таверны",
                },
                locked,
            );
            field_error(ui, state, &title_key);
            ui.add_space(8.0);
            field_label(ui, "Текст для игроков или Мастера");
            ui.add_space(4.0);
            let text_key = FieldKey::NoteText(id.clone());
            text_field(
                ui,
                tab,
                state,
                text_key.clone(),
                note.text.clone(),
                FieldKind::Multiline {
                    hint: "Добавьте слух, подсказку, тайну или заметку о сцене…",
                    rows: 5,
                },
                locked,
            );
            field_error(ui, state, &text_key);
            ui.add_space(6.0);
            field_note(
                ui,
                "Заметку можно править прямо на полотне. Тяните её за метку слева.",
            );
        });
    }

    if section_header(ui, state, density, "note.tone", "Тон заметки", None) {
        ui.push_id("note.tone", |ui| {
            if let Some(tone) = tone_buttons(ui, note.tone, !locked) {
                set_note_tone(tab, id, tone);
            }
        });
    }

    if section_header(ui, state, density, "note.attachment", "Цель заметки", None) {
        ui.push_id("note.attachment", |ui| {
            note_attachment_section(ui, tab, state, density, id, &note, locked);
        });
    }

    group_section(ui, tab, state, density, &BlockRef::Note(id.clone()));

    if section_header(ui, state, density, "block.layer", "Слой", None) {
        ui.push_id("block.layer", |ui| {
            layer_controls(ui, tab, !locked);
        });
    }

    actions_separator(ui, density);
    if full_button(ui, density, "Удалить заметку", InspButton::Danger, !locked).clicked()
    {
        response.delete_request = Some(InspectorDeleteRequest::Note(id.clone()));
    }
}

fn attachment_target(attachment: &NoteAttachment) -> NoteTarget {
    match attachment {
        NoteAttachment::Location { location_id, .. } => NoteTarget::Location(location_id.clone()),
        NoteAttachment::Anchor { anchor_id, .. } => NoteTarget::Anchor(anchor_id.clone()),
        NoteAttachment::Path { path_id } => NoteTarget::Path(path_id.clone()),
        NoteAttachment::Group { group_id } => NoteTarget::Group(group_id.clone()),
    }
}

fn target_kind(target: &NoteTarget) -> NoteTargetKind {
    match target {
        NoteTarget::Location(_) => NoteTargetKind::Location,
        NoteTarget::Anchor(_) => NoteTargetKind::Anchor,
        NoteTarget::Path(_) => NoteTargetKind::Path,
        NoteTarget::Group(_) => NoteTargetKind::Group,
    }
}

fn note_target_choices(project: &Project, kind: NoteTargetKind) -> Vec<(NoteTarget, String)> {
    let mut choices = Vec::new();
    match kind {
        NoteTargetKind::Location => {
            for location in &project.locations {
                choices.push((
                    NoteTarget::Location(location.id.clone()),
                    display_title(&location.title),
                ));
            }
        }
        NoteTargetKind::Anchor => {
            for location in &project.locations {
                for (index, anchor) in location.anchors.iter().enumerate() {
                    choices.push((
                        NoteTarget::Anchor(anchor.id.clone()),
                        anchor_full_label(location, index, anchor),
                    ));
                }
            }
        }
        NoteTargetKind::Path => {
            for path in &project.paths {
                choices.push((
                    NoteTarget::Path(path.id.clone()),
                    format!("Путь · {}", display_title(&path.name)),
                ));
            }
        }
        NoteTargetKind::Group => {
            for group in &project.groups {
                choices.push((
                    NoteTarget::Group(group.id.clone()),
                    format!("Группа · {}", display_title(&group.name)),
                ));
            }
        }
    }
    choices
}

fn note_attachment_section(
    ui: &mut Ui,
    tab: &mut AtlasTab,
    state: &mut TabUiState,
    density: InspectorDensity,
    id: &NoteId,
    note: &Note,
    locked: bool,
) {
    let p = palette();
    let attachment = note.attachment.as_ref();
    let current_target = attachment.map(attachment_target);
    let attachment_kind = attachment.map(NoteTargetKind::from_attachment);
    let stored_kind = state
        .note_target_kind
        .as_ref()
        .filter(|(note_id, _)| note_id == id)
        .map(|(_, kind)| *kind);
    if locked {
        state.note_target_kind = None;
    }
    let mut kind = if locked {
        attachment_kind.unwrap_or(NoteTargetKind::Location)
    } else {
        match (stored_kind, attachment_kind) {
            (Some(stored), _) => stored,
            (None, Some(attached)) => attached,
            (None, None) => NoteTargetKind::Location,
        }
    };

    field_label(ui, "Тип цели");
    ui.add_space(4.0);
    if locked {
        readonly_value(ui, kind.label());
    } else {
        let items: Vec<SegItem<'_>> = NoteTargetKind::ALL
            .iter()
            .map(|candidate| SegItem {
                label: candidate.label(),
                color: None,
                diamond: false,
            })
            .collect();
        let selected = NoteTargetKind::ALL
            .iter()
            .position(|candidate| *candidate == kind)
            .unwrap_or(0);
        if let Some(index) = segmented(ui, &items, selected, true) {
            let next_kind = NoteTargetKind::ALL[index];
            if next_kind != kind {
                kind = next_kind;
                state.note_target_kind = Some((id.clone(), kind));
            }
        }
    }
    ui.add_space(8.0);
    let choices = note_target_choices(&tab.project, kind);
    let current_for_kind = current_target
        .as_ref()
        .filter(|target| target_kind(target) == kind);
    let selected_text = current_for_kind
        .and_then(|target| {
            choices
                .iter()
                .find(|(candidate, _)| candidate == target)
                .map(|(_, label)| label.clone())
        })
        .unwrap_or_else(|| {
            if locked {
                "Не привязана".to_owned()
            } else {
                kind.selection_hint().to_owned()
            }
        });
    field_label(ui, "Объект");
    ui.add_space(4.0);
    let width = ui.available_width();
    if locked {
        readonly_value(ui, &selected_text);
    } else if choices.is_empty() {
        readonly_value(ui, "Нет объектов этого типа");
    } else {
        let mut chosen: Option<NoteTarget> = None;
        flat_combo_scope(ui, FIELD_HEIGHT, |ui| {
            egui::ComboBox::from_id_salt("gridmap_inspector_note_target")
                .selected_text(selected_text)
                .width(width)
                .show_ui(ui, |ui| {
                    for (target, label) in &choices {
                        let is_current = current_for_kind == Some(target);
                        if ui.selectable_label(is_current, label).clicked() && !is_current {
                            chosen = Some(target.clone());
                        }
                    }
                });
        });
        if let Some(target) = chosen {
            let _ = attach_note_to(tab, id, &target);
            state.note_target_kind = Some((id.clone(), kind));
        }
    }
    ui.add_space(8.0);
    if let Some(attachment) = attachment {
        ui.add(
            Label::new(
                RichText::new(format!(
                    "Текущая цель: {}",
                    note_attachment_label(&tab.project, attachment)
                ))
                .font(FontId::new(10.5, FontRole::MonoBold.family()))
                .color(p.muted),
            )
            .wrap(),
        );
        ui.add_space(4.0);
        let detail = match attachment {
            NoteAttachment::Location { u, v, .. } => format!(
                "Локальные координаты: {}% по X · {}% по Y",
                (*u * 100.0).round() as i32,
                (*v * 100.0).round() as i32
            ),
            NoteAttachment::Anchor {
                offset_x, offset_y, ..
            } => format!(
                "Смещение от точки: X {} · Y {} px",
                format_number(*offset_x),
                format_number(*offset_y)
            ),
            NoteAttachment::Path { .. } | NoteAttachment::Group { .. } => {
                "Заметка остаётся на месте; связь показана указателем на полотне.".to_owned()
            }
        };
        ui.add(
            Label::new(
                RichText::new(detail)
                    .font(FontId::new(10.5, FontRole::Mono.family()))
                    .color(p.muted),
            )
            .wrap(),
        );
        ui.add_space(8.0);
        if full_button(ui, density, "Отвязать", InspButton::Secondary, !locked).clicked() {
            detach_note(tab, id);
        }
        ui.add_space(6.0);
        let hint = match attachment {
            NoteAttachment::Location { .. } => {
                "Заметка следует за локацией при перемещении и ресайзе. «Отвязать» сохранит её текущую позицию на полотне."
            }
            NoteAttachment::Anchor { .. } => {
                "Заметка следует за точкой при её перемещении и движении локации. «Отвязать» сохранит её текущую позицию на полотне."
            }
            NoteAttachment::Path { .. } | NoteAttachment::Group { .. } => {
                "Заметка не перемещается вместе с целью; ссылка показана указателем на полотне. «Отвязать» уберёт связь."
            }
        };
        field_note(ui, hint);
        if locked {
            ui.add_space(6.0);
            field_note(
                ui,
                "Заметка заблокирована — цель нельзя изменить до снятия замка.",
            );
        }
    } else if locked {
        field_note(
            ui,
            "Свободная заметка. Заметка заблокирована — привязка недоступна до снятия замка.",
        );
    } else {
        field_note(
            ui,
            "Свободная заметка. Выберите тип и объект, чтобы привязать её к локации, точке, пути или группе.",
        );
    }
}

// ----------------------------------------------------------------------
// Группа и множественное выделение
// ----------------------------------------------------------------------

fn render_group(
    ui: &mut Ui,
    tab: &mut AtlasTab,
    state: &mut TabUiState,
    density: InspectorDensity,
    id: &GroupId,
) {
    let Some(group) = tab.project.groups.iter().find(|g| &g.id == id).cloned() else {
        return;
    };
    let hidden = effective_group_hidden(&tab.project, id);
    let locked = effective_group_locked(&tab.project, id);
    let inherited_hidden = if !group.hidden {
        group_hidden_ancestor(&tab.project, id).map(|name| format!("Скрыто группой «{}».", name))
    } else {
        None
    };
    let inherited_locked = if !group.locked {
        group_locked_ancestor(&tab.project, id)
            .map(|name| format!("Замок унаследован от группы «{}».", name))
    } else {
        None
    };
    let selection = Selection::Group(group.id.clone());
    let blocks = selection.blocks(&tab.project);
    let sub = count_label(blocks.len(), "участник", "участника", "участников");
    entity_header(
        ui,
        density,
        "Группа",
        &display_title(&group.name),
        &sub,
        locked,
        hidden,
    );
    flags_section(
        ui,
        tab,
        state,
        density,
        FlagTarget::Group(id),
        FlagInfo {
            own_hidden: group.hidden,
            own_locked: group.locked,
            effective_hidden: hidden,
            effective_locked: locked,
            inherited_hidden: inherited_hidden.as_deref(),
            inherited_locked: inherited_locked.as_deref(),
            hidden_endpoint: None,
        },
    );

    if section_header(ui, state, density, "group.main", "Название и цвет", None) {
        ui.push_id("group.main", |ui| {
            field_label(ui, "Название группы");
            ui.add_space(4.0);
            let key = FieldKey::GroupName(id.clone());
            text_field(
                ui,
                tab,
                state,
                key.clone(),
                group.name.clone(),
                FieldKind::Single {
                    hint: "Например, Северный путь",
                },
                locked,
            );
            field_error(ui, state, &key);
            ui.add_space(12.0);
            field_label(ui, "Цвет группы");
            ui.add_space(6.0);
            if let Some(color) = color_swatches(ui, group.color, !locked) {
                set_group_color(tab, id, color);
            }
        });
    }

    if section_header(
        ui,
        state,
        density,
        "group.hierarchy",
        "Иерархия групп",
        None,
    ) {
        ui.push_id("group.hierarchy", |ui| {
            let descendants: HashSet<GroupId> = group_descendant_ids(&tab.project, id)
                .into_iter()
                .collect();
            let candidates: Vec<(GroupId, String)> = tab
                .project
                .groups
                .iter()
                .filter(|candidate| !descendants.contains(&candidate.id))
                .map(|candidate| (candidate.id.clone(), display_title(&candidate.name)))
                .collect();
            let current_parent = group
                .parent_id
                .as_ref()
                .filter(|parent_id| tab.project.groups.iter().any(|g| &g.id == *parent_id))
                .cloned();
            let selected_text = current_parent
                .as_ref()
                .and_then(|parent_id| {
                    candidates
                        .iter()
                        .find(|(candidate_id, _)| candidate_id == parent_id)
                        .map(|(_, title)| title.clone())
                })
                .unwrap_or_else(|| "Без родителя".to_owned());
            let ancestors = group_ancestor_ids(&tab.project, id);

            field_label(ui, "Родительская группа");
            ui.add_space(4.0);
            let width = ui.available_width();
            let mut new_parent: Option<Option<GroupId>> = None;
            if locked {
                readonly_value(ui, &selected_text);
            } else {
                flat_combo_scope(ui, FIELD_HEIGHT, |ui| {
                    egui::ComboBox::from_id_salt("gridmap_inspector_group_parent")
                        .selected_text(selected_text)
                        .width(width)
                        .show_ui(ui, |ui| {
                            let no_parent_selected = current_parent.is_none();
                            if ui
                                .selectable_label(no_parent_selected, "Без родителя")
                                .clicked()
                                && !no_parent_selected
                            {
                                new_parent = Some(None);
                            }
                            for (candidate_id, title) in &candidates {
                                let is_current = current_parent.as_ref() == Some(candidate_id);
                                if ui.selectable_label(is_current, title).clicked() && !is_current {
                                    new_parent = Some(Some(candidate_id.clone()));
                                }
                            }
                        });
                });
            }
            let mut parent_failed = false;
            if let Some(parent) = new_parent {
                commit_draft(tab, state);
                if !set_group_parent(tab, id, parent.as_ref()) {
                    parent_failed = true;
                }
            }
            if parent_failed {
                ui.add_space(6.0);
                error_note(ui, "Не удалось сменить родительскую группу.");
            }
            if locked {
                ui.add_space(6.0);
                field_note(
                    ui,
                    "Группа заблокирована — снимите замок, чтобы менять родителя.",
                );
            }

            if ancestors.len() > 1 {
                ui.add_space(10.0);
                field_label(ui, "Цепочка родителей");
                ui.add_space(4.0);
                let mut chain: Vec<GroupId> = ancestors;
                chain.reverse();
                let last_index = chain.len() - 1;
                let mut open_group: Option<GroupId> = None;
                let width = ui.available_width();
                ui.push_id("group.ancestor_chain", |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (index, ancestor_id) in chain.iter().enumerate() {
                        let Some(ancestor) = tab
                            .project
                            .groups
                            .iter()
                            .find(|candidate| &candidate.id == ancestor_id)
                        else {
                            continue;
                        };
                        let is_current = index == last_index;
                        let sub = if is_current {
                            "Текущая группа"
                        } else {
                            "Нажмите, чтобы открыть"
                        };
                        let row = entity_row(
                            ui,
                            width,
                            &RowIcon::Group(ancestor.color),
                            &display_title(&ancestor.name),
                            sub,
                            None,
                            is_current,
                        );
                        if row.clicked() && !is_current {
                            open_group = Some(ancestor_id.clone());
                        }
                    }
                });
                if let Some(open_id) = open_group {
                    tab.selection = Selection::Group(open_id);
                }
                ui.add_space(6.0);
                field_note(
                    ui,
                    "Нажмите на родителя в цепочке, чтобы открыть его свойства.",
                );
            } else {
                ui.add_space(6.0);
                field_note(
                    ui,
                    "Группа верхнего уровня. Выберите родителя, чтобы вложить её в другую группу; сама группа и её потомки в списке исключены.",
                );
            }
        });
    }

    if section_header(
        ui,
        state,
        density,
        "group.members",
        "Состав",
        Some(blocks.len()),
    ) {
        ui.push_id("group.members", |ui| {
            if blocks.is_empty() {
                empty_list(ui, "В группе пока нет участников.");
                return;
            }
            let rows = block_rows(&tab.project, &blocks);
            let width = ui.available_width();
            let gap = 4.0;
            let remove_width = 32.0;
            let row_width = (width - remove_width - gap).max(80.0);
            let mut open_block: Option<BlockRef> = None;
            let mut remove_block: Option<BlockRef> = None;
            ScrollArea::vertical()
                .id_salt("gridmap_inspector_group_members")
                .max_height(240.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (block, icon, title, sub) in &rows {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            let row = entity_row(
                                ui,
                                row_width,
                                icon,
                                title,
                                sub,
                                None,
                                false,
                            );
                            if row.clicked() {
                                open_block = Some(block.clone());
                            }
                            if icon_button(ui, remove_width, DENSE_ROW_HEIGHT, true, !locked)
                                .clicked()
                            {
                                remove_block = Some(block.clone());
                            }
                        });
                    }
                });
            if let Some(block) = open_block {
                tab.click_block(block, SelectModifiers::ALT);
            }
            if let Some(block) = remove_block {
                remove_from_group(tab, id, &block);
            }
            ui.add_space(6.0);
            field_note(
                ui,
                "Нажмите на участника, чтобы открыть его свойства, или на «×», чтобы исключить из группы.",
            );
        });
    }

    if section_header(ui, state, density, "group.layer", "Слой", None) {
        ui.push_id("group.layer", |ui| {
            layer_controls(ui, tab, !locked);
        });
    }

    actions_separator(ui, density);
    if full_button(ui, density, "Разгруппировать", InspButton::Danger, !locked).clicked()
    {
        ungroup(tab, id);
    }
}

fn render_multi(
    ui: &mut Ui,
    tab: &mut AtlasTab,
    state: &mut TabUiState,
    density: InspectorDensity,
) {
    let blocks = tab.selection.blocks(&tab.project);
    if blocks.len() < 2 {
        render_overview(ui, tab, state, density);
        return;
    }
    let any_locked = blocks
        .iter()
        .any(|block| block_effective_locked(&tab.project, block));
    let locations = blocks
        .iter()
        .filter(|block| matches!(block, BlockRef::Location(_)))
        .count();
    let notes = blocks.len() - locations;
    let sub = format!(
        "{} · {}",
        count_label(locations, "локация", "локации", "локаций"),
        count_label(notes, "заметка", "заметки", "заметок")
    );
    entity_header(
        ui,
        density,
        "Несколько объектов",
        &format!("Выбрано блоков: {}", blocks.len()),
        &sub,
        any_locked,
        false,
    );

    if section_header(ui, state, density, "multi.group", "Группа", None) {
        ui.push_id("multi.group", |ui| {
            if full_button(
                ui,
                density,
                "Сгруппировать",
                InspButton::Primary,
                blocks.len() >= 2 && !any_locked,
            )
            .clicked()
            {
                match group_blocks(tab, &blocks) {
                    Ok(_) => {
                        state.action_error = None;
                    }
                    Err(error) => {
                        state.action_error = Some(match error {
                            crate::app::GroupError::TooFewBlocks => {
                                "Для группы нужно не менее двух блоков."
                            }
                            crate::app::GroupError::BlockNotFound(_) => "Блок не найден в атласе.",
                            crate::app::GroupError::TooManyGroups => {
                                "Достигнут лимит числа групп в атласе."
                            }
                            crate::app::GroupError::Locked => {
                                "Один из выбранных блоков заблокирован — снимите замок, чтобы создать группу."
                            }
                        });
                    }
                }
            }
            if let Some(message) = state.action_error {
                ui.add_space(6.0);
                error_note(ui, message);
            }
            ui.add_space(6.0);
            field_note(
                ui,
                "В группу войдут выбранные локации и заметки. Ctrl+G — сгруппировать, Ctrl+Shift+G — разгруппировать.",
            );
            if any_locked {
                ui.add_space(6.0);
                field_note(
                    ui,
                    "Среди выбранных есть заблокированный объект: группировка и изменение слоя недоступны до снятия замка.",
                );
            }
        });
    }

    if section_header(
        ui,
        state,
        density,
        "multi.members",
        "Состав",
        Some(blocks.len()),
    ) {
        ui.push_id("multi.members", |ui| {
            let rows = block_rows(&tab.project, &blocks);
            let width = ui.available_width();
            let mut open_block: Option<BlockRef> = None;
            ScrollArea::vertical()
                .id_salt("gridmap_inspector_multi_members")
                .max_height(260.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (block, icon, title, sub) in &rows {
                        let row = entity_row(ui, width, icon, title, sub, None, false);
                        if row.clicked() {
                            open_block = Some(block.clone());
                        }
                    }
                });
            if let Some(block) = open_block {
                tab.click_block(block, SelectModifiers::ALT);
            }
        });
    }

    if section_header(ui, state, density, "multi.layer", "Слой", None) {
        ui.push_id("multi.layer", |ui| {
            layer_controls(ui, tab, !any_locked);
        });
    }
}

fn block_rows(project: &Project, blocks: &[BlockRef]) -> Vec<(BlockRef, RowIcon, String, String)> {
    let mut rows = Vec::with_capacity(blocks.len());
    for block in blocks {
        match block {
            BlockRef::Location(id) => {
                if let Some(location) = project.locations.iter().find(|l| &l.id == id) {
                    rows.push((
                        block.clone(),
                        RowIcon::Location {
                            letter: first_letter(&location.title),
                            thumbnail: None,
                        },
                        display_title(&location.title),
                        format!(
                            "Локация · {}",
                            count_label(location.anchors.len(), "точка", "точки", "точек")
                        ),
                    ));
                }
            }
            BlockRef::Note(id) => {
                if let Some(note) = project.notes.iter().find(|n| &n.id == id) {
                    rows.push((
                        block.clone(),
                        RowIcon::Note(note.tone),
                        display_title(&note.title),
                        format!("Заметка · {}", note_meta(note.tone).label),
                    ));
                }
            }
        }
    }
    rows
}

fn group_section(
    ui: &mut Ui,
    tab: &mut AtlasTab,
    state: &mut TabUiState,
    density: InspectorDensity,
    block: &BlockRef,
) {
    if !section_header(ui, state, density, "block.group", "Группа", None) {
        return;
    }
    ui.push_id("block.group", |ui| {
        let group_id = match block {
            BlockRef::Location(id) => tab
                .project
                .locations
                .iter()
                .find(|l| &l.id == id)
                .and_then(|l| l.group_id.clone()),
            BlockRef::Note(id) => tab
                .project
                .notes
                .iter()
                .find(|n| &n.id == id)
                .and_then(|n| n.group_id.clone()),
        };
        let group = group_id
            .as_ref()
            .and_then(|gid| tab.project.groups.iter().find(|g| &g.id == gid).cloned());
        if let Some(group) = group {
            let p = palette();
            let block_locked = block_effective_locked(&tab.project, block);
            let group_locked = effective_group_locked(&tab.project, &group.id);
            let can_exclude = !block_locked && !group_locked;
            let width = ui.available_width();
            let (row_rect, _) =
                ui.allocate_exact_size(vec2(width, DENSE_ROW_HEIGHT), Sense::hover());
            let painter = ui.painter().with_clip_rect(row_rect);
            painter.circle_filled(
                pos2(row_rect.left() + 8.0, row_rect.center().y),
                4.5,
                group_base(group.color),
            );
            let title_font = FontId::new(12.5, FontRole::SansMedium.family());
            let title = truncate_text(
                &painter,
                &display_title(&group.name),
                title_font.clone(),
                width - 24.0,
            );
            let galley = painter.layout_no_wrap(title, title_font, p.text);
            painter.galley(
                pos2(row_rect.left() + 20.0, row_rect.center().y - galley.size().y * 0.5),
                galley,
                p.text,
            );
            ui.add_space(6.0);
            let gap = 6.0;
            let half = ((width - gap) / 2.0).max(70.0);
            let mut open = false;
            let mut exclude = false;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                if compact_button(
                    ui,
                    "Открыть группу",
                    half,
                    BUTTON_HEIGHT,
                    InspButton::Secondary,
                    true,
                )
                .clicked()
                {
                    open = true;
                }
                if compact_button(
                    ui,
                    "Исключить",
                    half,
                    BUTTON_HEIGHT,
                    InspButton::Secondary,
                    can_exclude,
                )
                .clicked()
                {
                    exclude = true;
                }
            });
            if open {
                tab.selection = Selection::Group(group.id.clone());
            }
            if exclude {
                remove_from_group(tab, &group.id, block);
            }
            if !can_exclude {
                ui.add_space(6.0);
                field_note(
                    ui,
                    "Группа или блок заблокированы — исключение из группы недоступно до снятия замка.",
                );
            }
        } else {
            field_note(
                ui,
                "Блок не входит в группу. Выделите несколько блоков (Shift/Ctrl) и нажмите «Сгруппировать».",
            );
        }
    });
}

// ----------------------------------------------------------------------
// Слой
// ----------------------------------------------------------------------

fn layer_controls(ui: &mut Ui, tab: &mut AtlasTab, enabled: bool) {
    let width = ui.available_width();
    let gap = 6.0;
    let button_width = ((width - gap * 3.0) / 4.0).max(40.0);
    let mut command = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (label, z_command) in [
            ("Наверх", ZOrderCommand::BringToFront),
            ("Выше", ZOrderCommand::BringForward),
            ("Ниже", ZOrderCommand::SendBackward),
            ("Вниз", ZOrderCommand::SendToBack),
        ] {
            if compact_button(
                ui,
                label,
                button_width,
                BUTTON_HEIGHT,
                InspButton::Secondary,
                enabled,
            )
            .clicked()
            {
                command = Some(z_command);
            }
        }
    });
    if let Some(z_command) = command {
        apply_z_order(tab, z_command);
    }
    ui.add_space(6.0);
    if !enabled {
        field_note(
            ui,
            "Объект заблокирован — изменение порядка слоёв недоступно.",
        );
        ui.add_space(4.0);
    }
    field_note(ui, &layer_position_text(tab));
}

fn layer_position_text(tab: &AtlasTab) -> String {
    let order = layer_order(&tab.project);
    let selected: HashSet<LayerRef> = match &tab.selection {
        Selection::Location(id) => [LayerRef::Location(id.clone())].into_iter().collect(),
        Selection::Note(id) => [LayerRef::Note(id.clone())].into_iter().collect(),
        Selection::Path(id) => [LayerRef::Path(id.clone())].into_iter().collect(),
        Selection::Group(_) | Selection::Multi(_) => tab
            .selection
            .blocks(&tab.project)
            .into_iter()
            .map(|block| match block {
                BlockRef::Location(id) => LayerRef::Location(id),
                BlockRef::Note(id) => LayerRef::Note(id),
            })
            .collect(),
        Selection::None | Selection::Anchor(_) => HashSet::new(),
    };
    let total = order.len();
    let mut positions: Vec<usize> = order
        .iter()
        .enumerate()
        .filter(|(_, layer)| selected.contains(*layer))
        .map(|(index, _)| index + 1)
        .collect();
    positions.sort_unstable();
    if positions.is_empty() || total == 0 {
        return "Позиция в слоях: —".to_owned();
    }
    let first = positions[0];
    let last = positions[positions.len() - 1];
    if first == last {
        format!("Позиция в слоях: {first} из {total}")
    } else {
        format!("Позиция в слоях: {first}–{last} из {total}")
    }
}

// ----------------------------------------------------------------------
// Поля и применение черновиков
// ----------------------------------------------------------------------

fn parse_number(text: &str) -> Option<f32> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    trimmed.replace(',', ".").parse::<f32>().ok()
}

fn apply_field(tab: &mut AtlasTab, key: &FieldKey, text: &str) -> Result<(), &'static str> {
    match key {
        FieldKey::LocationTitle(id) => {
            set_location_title(tab, id, text);
        }
        FieldKey::LocationDescription(id) => {
            set_location_description(tab, id, text);
        }
        FieldKey::LocationX(id) => {
            let value = parse_number(text)
                .ok_or("Введите число — координату X в пикселях, например -600.")?;
            if !value.is_finite() {
                return Err("Координата X должна быть конечным числом.");
            }
            let Some(current_y) = tab
                .project
                .locations
                .iter()
                .find(|l| &l.id == id)
                .map(|l| l.y)
            else {
                return Ok(());
            };
            set_location_position(tab, id, value, current_y);
        }
        FieldKey::LocationY(id) => {
            let value = parse_number(text)
                .ok_or("Введите число — координату Y в пикселях, например -250.")?;
            if !value.is_finite() {
                return Err("Координата Y должна быть конечным числом.");
            }
            let Some(current_x) = tab
                .project
                .locations
                .iter()
                .find(|l| &l.id == id)
                .map(|l| l.x)
            else {
                return Ok(());
            };
            set_location_position(tab, id, current_x, value);
        }
        FieldKey::LocationWidth(id) => {
            let value = parse_number(text).ok_or("Введите ширину в пикселях, например 360.")?;
            if !value.is_finite() || value <= 0.0 {
                return Err("Ширина должна быть положительным числом.");
            }
            resize_location(tab, id, value);
        }
        FieldKey::AnchorName(id) => {
            set_anchor_name(tab, id, text);
        }
        FieldKey::PathName(id) => {
            set_path_name(tab, id, text);
        }
        FieldKey::PathTime(_) => {}
        FieldKey::PathDescription(id) => {
            set_path_description(tab, id, text);
        }
        FieldKey::NoteTitle(id) => {
            set_note_title(tab, id, text);
        }
        FieldKey::NoteText(id) => {
            set_note_text(tab, id, text);
        }
        FieldKey::GroupName(id) => {
            if text.trim().is_empty() {
                return Err("Имя группы не может быть пустым.");
            }
            rename_group(tab, id, text);
        }
    }
    Ok(())
}

fn field_section(key: &FieldKey) -> &'static str {
    match key {
        FieldKey::LocationTitle(_) | FieldKey::LocationDescription(_) => "location.main",
        FieldKey::LocationX(_) | FieldKey::LocationY(_) | FieldKey::LocationWidth(_) => {
            "location.frame"
        }
        FieldKey::AnchorName(_) => "anchor.main",
        FieldKey::PathName(_) | FieldKey::PathDescription(_) | FieldKey::PathTime(_) => {
            "path.label"
        }
        FieldKey::NoteTitle(_) | FieldKey::NoteText(_) => "note.text",
        FieldKey::GroupName(_) => "group.main",
    }
}

fn field_char_limit(key: &FieldKey) -> usize {
    match key {
        FieldKey::LocationDescription(_) | FieldKey::PathDescription(_) | FieldKey::NoteText(_) => {
            MAX_TEXT_CHARS
        }
        FieldKey::GroupName(_) => MAX_GROUP_NAME_CHARS,
        _ => MAX_TITLE_CHARS,
    }
}

fn field_current_text(tab: &AtlasTab, key: &FieldKey) -> Option<String> {
    let project = &tab.project;
    match key {
        FieldKey::LocationTitle(id) => project
            .locations
            .iter()
            .find(|location| &location.id == id)
            .map(|location| location.title.clone()),
        FieldKey::LocationDescription(id) => project
            .locations
            .iter()
            .find(|location| &location.id == id)
            .map(|location| location.description.clone()),
        FieldKey::LocationX(id) => project
            .locations
            .iter()
            .find(|location| &location.id == id)
            .map(|location| format_number(location.x)),
        FieldKey::LocationY(id) => project
            .locations
            .iter()
            .find(|location| &location.id == id)
            .map(|location| format_number(location.y)),
        FieldKey::LocationWidth(id) => project
            .locations
            .iter()
            .find(|location| &location.id == id)
            .map(|location| format_number(location.width)),
        FieldKey::AnchorName(id) => {
            anchor_owner(project, id).map(|(_, anchor)| anchor.name.clone())
        }
        FieldKey::PathName(id) => project
            .paths
            .iter()
            .find(|path| &path.id == id)
            .map(|path| path.name.clone()),
        FieldKey::PathTime(id) => project
            .paths
            .iter()
            .find(|path| &path.id == id)
            .map(|path| {
                let unit = parse_duration_to_unit(&path.duration)
                    .map(|(_, unit)| unit)
                    .unwrap_or(TimeUnit::Hour);
                let value = parse_duration_to_unit(&path.duration)
                    .map(|(value, _)| value)
                    .unwrap_or_else(|| path.travel_hours / unit.hours_per_unit());
                format_number(value)
            }),
        FieldKey::PathDescription(id) => project
            .paths
            .iter()
            .find(|path| &path.id == id)
            .map(|path| path.description.clone()),
        FieldKey::NoteTitle(id) => project
            .notes
            .iter()
            .find(|note| &note.id == id)
            .map(|note| note.title.clone()),
        FieldKey::NoteText(id) => project
            .notes
            .iter()
            .find(|note| &note.id == id)
            .map(|note| note.text.clone()),
        FieldKey::GroupName(id) => project
            .groups
            .iter()
            .find(|group| &group.id == id)
            .map(|group| group.name.clone()),
    }
}

fn commit_field_text(
    tab: &mut AtlasTab,
    state: &mut TabUiState,
    key: &FieldKey,
    text: &str,
    original: &str,
) {
    // Устаревший черновик не применяем: если значение поля в проекте уже
    // изменилось относительно исходного (например, черновик уже закоммичен),
    // повторный коммит старого текста откатил бы правку и создал лишнюю запись.
    if field_current_text(tab, key).as_deref() != Some(original) {
        return;
    }
    if let FieldKey::PathTime(id) = key {
        let Some(value) = parse_number(text).filter(|value| value.is_finite() && *value > 0.0)
        else {
            state.error = Some((key.clone(), "Введите положительное число времени."));
            return;
        };
        let unit = state
            .time_unit
            .as_ref()
            .filter(|(unit_path, _)| unit_path == id)
            .map(|(_, unit)| *unit)
            .or_else(|| {
                tab.project
                    .paths
                    .iter()
                    .find(|path| &path.id == id)
                    .and_then(|path| parse_duration_to_unit(&path.duration).map(|(_, unit)| unit))
            })
            .unwrap_or(TimeUnit::Hour);
        let _ = set_path_time(tab, id, value, unit);
        state.time_unit = Some((id.clone(), unit));
        if state
            .error
            .as_ref()
            .is_some_and(|(error_key, _)| error_key == key)
        {
            state.error = None;
        }
        return;
    }
    match apply_field(tab, key, text) {
        Ok(()) => {
            if state
                .error
                .as_ref()
                .is_some_and(|(error_key, _)| error_key == key)
            {
                state.error = None;
            }
        }
        Err(message) => {
            state.error = Some((key.clone(), message));
        }
    }
}

fn commit_draft(tab: &mut AtlasTab, state: &mut TabUiState) -> bool {
    let Some(draft) = state.draft.take() else {
        return false;
    };
    commit_field_text(tab, state, &draft.key, &draft.text, &draft.original);
    true
}

fn commit_if_hidden(tab: &mut AtlasTab, state: &mut TabUiState) {
    let section = state.draft.as_ref().map(|draft| field_section(&draft.key));
    let hidden = section.is_some_and(|section| state.collapsed.contains(section));
    if hidden {
        let _ = commit_draft(tab, state);
    }
}

fn path_time_editor(
    ui: &mut Ui,
    tab: &mut AtlasTab,
    state: &mut TabUiState,
    id: &PathId,
    path: &Path,
    read_only: bool,
) {
    let key = FieldKey::PathTime(id.clone());
    let parsed = parse_duration_to_unit(&path.duration);
    let stored_unit = state
        .time_unit
        .as_ref()
        .filter(|(unit_path, _)| unit_path == id)
        .map(|(_, unit)| *unit);
    let unit = stored_unit
        .or_else(|| parsed.map(|(_, unit)| unit))
        .unwrap_or(TimeUnit::Hour);
    let current_value = parsed
        .map(|(value, _)| value)
        .unwrap_or_else(|| path.travel_hours / unit.hours_per_unit());
    if !read_only {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let total = ui.available_width();
            let unit_width = 104.0;
            let value_width = (total - unit_width - 8.0).max(80.0);
            text_field_sized(
                ui,
                tab,
                state,
                key.clone(),
                format_number(current_value),
                FieldKind::Single {
                    hint: "Например, 1",
                },
                value_width,
                false,
            );
            let mut chosen = unit;
            flat_combo_scope(ui, FIELD_HEIGHT, |ui| {
                egui::ComboBox::from_id_salt("gridmap_inspector_path_time_unit")
                    .selected_text(unit.label())
                    .width(unit_width)
                    .show_ui(ui, |ui| {
                        for candidate in TimeUnit::ALL {
                            ui.selectable_value(&mut chosen, candidate, candidate.label());
                        }
                    });
            });
            if chosen != unit {
                let draft_value = state
                    .draft
                    .as_ref()
                    .filter(|draft| draft.key == key)
                    .and_then(|draft| parse_number(&draft.text))
                    .filter(|value| value.is_finite() && *value > 0.0);
                let current_hours = draft_value
                    .map(|value| value * unit.hours_per_unit())
                    .or_else(|| {
                        parsed.map(|(value, parsed_unit)| value * parsed_unit.hours_per_unit())
                    })
                    .unwrap_or(path.travel_hours);
                let new_value = current_hours / chosen.hours_per_unit();
                if current_hours.is_finite()
                    && current_hours > 0.0
                    && new_value.is_finite()
                    && new_value > 0.0
                {
                    let _ = set_path_time(tab, id, new_value, chosen);
                    state.time_unit = Some((id.clone(), chosen));
                    state.draft = None;
                    state.error = None;
                } else {
                    state.error = Some((key.clone(), "Введите положительное число времени."));
                }
            }
        });
    } else {
        readonly_value(
            ui,
            &format!("{} {}", format_number(current_value), unit.label()),
        );
    }
    let hours_now = tab
        .project
        .paths
        .iter()
        .find(|candidate| &candidate.id == id)
        .map_or(path.travel_hours, |candidate| candidate.travel_hours);
    ui.add_space(6.0);
    let derived = format!("Для расчёта: {} ч", format_number(hours_now));
    ui.add(
        Label::new(
            RichText::new(derived)
                .font(FontId::new(10.5, FontRole::Mono.family()))
                .color(palette().muted),
        )
        .wrap(),
    );
}

fn text_field(
    ui: &mut Ui,
    tab: &mut AtlasTab,
    state: &mut TabUiState,
    key: FieldKey,
    current: String,
    kind: FieldKind,
    read_only: bool,
) {
    let width = ui.available_width();
    text_field_sized(ui, tab, state, key, current, kind, width, read_only);
}

#[allow(clippy::too_many_arguments)]
fn text_field_sized(
    ui: &mut Ui,
    tab: &mut AtlasTab,
    state: &mut TabUiState,
    key: FieldKey,
    current: String,
    kind: FieldKind,
    width: f32,
    read_only: bool,
) {
    if read_only {
        if state.draft.as_ref().is_some_and(|draft| draft.key == key) {
            state.draft = None;
        }
        if state
            .error
            .as_ref()
            .is_some_and(|(error_key, _)| *error_key == key)
        {
            state.error = None;
        }
        readonly_field(ui, &current, kind, width);
        return;
    }
    let p = palette();
    let limit = field_char_limit(&key);
    let was_focused = state.draft.as_ref().is_some_and(|draft| draft.key == key);
    let (mut buffer, original) = if was_focused {
        state
            .draft
            .take()
            .map(|draft| (draft.text, draft.original))
            .unwrap_or_else(|| (current.clone(), current.clone()))
    } else {
        (current.clone(), current)
    };
    if buffer.chars().count() > limit {
        buffer = buffer.chars().take(limit).collect();
    }
    let (multiline, hint, rows) = match kind {
        FieldKind::Single { hint } => (false, hint, 1),
        FieldKind::Multiline { hint, rows } => (true, hint, rows),
    };
    let height = if multiline {
        (rows as f32 * 15.0 + 18.0).max(64.0)
    } else {
        FIELD_HEIGHT
    };
    let has_error = state
        .error
        .as_ref()
        .is_some_and(|(error_key, _)| *error_key == key);
    let radius = CornerRadius::same(CONTROL_RADIUS as u8);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    ui.painter().rect_filled(rect, radius, p.input_bg);
    let text_color = p.text;
    let font = FontId::new(BODY_SIZE_MAX, FontRole::Sans.family());
    let response = if multiline {
        ui.put(
            rect,
            egui::TextEdit::multiline(&mut buffer)
                .id_salt(&key)
                .frame(
                    Frame::new()
                        .fill(Color32::TRANSPARENT)
                        .inner_margin(Margin::symmetric(9, 7)),
                )
                .align(Align2::LEFT_TOP)
                .desired_width(f32::INFINITY)
                .desired_rows(rows)
                .char_limit(limit)
                .font(font)
                .text_color(text_color)
                .hint_text(RichText::new(hint).color(p.text_placeholder)),
        )
    } else {
        ui.put(
            rect,
            egui::TextEdit::singleline(&mut buffer)
                .id_salt(&key)
                .frame(
                    Frame::new()
                        .fill(Color32::TRANSPARENT)
                        .inner_margin(Margin::symmetric(9, 6)),
                )
                .align(Align2::LEFT_CENTER)
                .desired_width(f32::INFINITY)
                .char_limit(limit)
                .font(font)
                .text_color(text_color)
                .hint_text(RichText::new(hint).color(p.text_placeholder)),
        )
    };
    if buffer.chars().count() > limit {
        buffer = buffer.chars().take(limit).collect();
    }
    let focused_now = response.has_focus();
    let border = if has_error {
        p.danger
    } else if focused_now {
        p.accent
    } else if response.hovered() {
        p.line_strong
    } else {
        p.line
    };
    let painter = ui.painter().with_clip_rect(rect.expand(3.0));
    painter.rect_stroke(rect, radius, Stroke::new(1.0, border), StrokeKind::Inside);
    if focused_now {
        painter.rect_stroke(
            rect.expand(2.0),
            CornerRadius::same((CONTROL_RADIUS + 2.0) as u8),
            Stroke::new(2.0, p.input_focus_ring),
            StrokeKind::Inside,
        );
    }
    let escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
    // Коммитим только собственный черновик поля, которое было в фокусе в начале
    // кадра: `lost_focus` у поля, чей черновик уже закоммитил ранее отрисованный
    // элемент, не должен перезаписывать проект устаревшим `current`.
    let lost = was_focused && !focused_now;
    if lost {
        if !escape {
            commit_field_text(tab, state, &key, &buffer, &original);
        }
        return;
    }
    if focused_now {
        if let Some(previous) = state.draft.take() {
            commit_field_text(
                tab,
                state,
                &previous.key,
                &previous.text,
                &previous.original,
            );
        }
        if escape {
            response.surrender_focus();
            return;
        }
        if state
            .error
            .as_ref()
            .is_some_and(|(error_key, _)| *error_key == key)
        {
            state.error = None;
        }
        state.draft = Some(FieldDraft {
            key,
            text: buffer,
            original,
        });
    }
}

/// Поле только для чтения (объект заблокирован): тот же размер и рамка, без ввода.
fn readonly_field(ui: &mut Ui, text: &str, kind: FieldKind, width: f32) {
    let p = palette();
    let (multiline, hint, rows) = match kind {
        FieldKind::Single { hint } => (false, hint, 1),
        FieldKind::Multiline { hint, rows } => (true, hint, rows),
    };
    let radius = CornerRadius::same(CONTROL_RADIUS as u8);
    let font = FontId::new(BODY_SIZE_MAX, FontRole::Sans.family());
    let body = if text.is_empty() { hint } else { text };
    let color = if text.is_empty() {
        p.text_placeholder
    } else {
        p.text_2
    };
    if multiline {
        let galley = ui
            .painter()
            .layout(body.to_owned(), font, color, (width - 18.0).max(20.0));
        let min_height = (rows as f32 * 15.0 + 18.0).max(64.0);
        let height = (galley.size().y + 14.0).max(min_height);
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let _ = response.on_hover_text("Поля только для чтения: объект заблокирован.");
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, radius, p.input_bg_readonly);
        painter.rect_stroke(rect, radius, Stroke::new(1.0, p.line), StrokeKind::Inside);
        painter.galley(pos2(rect.left() + 9.0, rect.top() + 7.0), galley, color);
    } else {
        let (rect, response) = ui.allocate_exact_size(vec2(width, FIELD_HEIGHT), Sense::hover());
        let _ = response.on_hover_text("Поля только для чтения: объект заблокирован.");
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, radius, p.input_bg_readonly);
        painter.rect_stroke(rect, radius, Stroke::new(1.0, p.line), StrokeKind::Inside);
        let truncated = truncate_text(&painter, body, font.clone(), (width - 18.0).max(10.0));
        let galley = painter.layout_no_wrap(truncated, font, color);
        painter.galley(
            pos2(rect.left() + 9.0, rect.center().y - galley.size().y * 0.5),
            galley,
            color,
        );
    }
}

fn field_error(ui: &mut Ui, state: &TabUiState, key: &FieldKey) {
    if let Some((error_key, message)) = &state.error
        && error_key == key
    {
        ui.add_space(5.0);
        error_note(ui, message);
    }
}

// ----------------------------------------------------------------------
// Вспомогательные элементы отрисовки
// ----------------------------------------------------------------------

fn first_letter(title: &str) -> String {
    title
        .trim()
        .chars()
        .find(|ch| ch.is_alphabetic())
        .map(|ch| ch.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "•".to_owned())
}

fn count_label(n: usize, one: &'static str, few: &'static str, many: &'static str) -> String {
    format!("{n} {}", plural_ru(n as u64, one, few, many))
}

fn path_label(path: &Path) -> String {
    let name = display_title(&path.name);
    let duration = path.duration.trim();
    if duration.is_empty() {
        name
    } else {
        format!("{name} · {duration}")
    }
}

fn kind_label(kind: PathKind) -> &'static str {
    match kind {
        PathKind::Road => "Дорога",
        PathKind::Trail => "Тропа",
        PathKind::Secret => "Тайная тропа",
    }
}

fn format_number(value: f32) -> String {
    if !value.is_finite() {
        return "0".to_owned();
    }
    let rounded = (value * 100.0).round() / 100.0;
    if (rounded - rounded.round()).abs() < 0.005 {
        (rounded.round() as i64).to_string()
    } else {
        format!("{rounded:.2}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    }
}

fn anchor_owner<'a>(
    project: &'a Project,
    anchor_id: &AnchorId,
) -> Option<(&'a Location, &'a Anchor)> {
    for location in &project.locations {
        if let Some(anchor) = location.anchors.iter().find(|a| &a.id == anchor_id) {
            return Some((location, anchor));
        }
    }
    None
}

fn entity_header(
    ui: &mut Ui,
    density: InspectorDensity,
    kind: &str,
    title: &str,
    sub: &str,
    locked: bool,
    hidden: bool,
) {
    let p = palette();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.add(
            Label::new(
                RichText::new(kind)
                    .font(FontId::new(BODY_SIZE_MIN, FontRole::SansMedium.family()))
                    .color(p.muted),
            )
            .wrap(),
        );
        if locked {
            entity_status_pill(ui, "Замок", true);
        }
        if hidden {
            entity_status_pill(ui, "Скрыт", false);
        }
    });
    ui.add_space(3.0);
    ui.add(
        Label::new(
            RichText::new(title)
                .font(FontId::new(
                    density.heading_size,
                    FontRole::SansBold.family(),
                ))
                .color(p.text),
        )
        .wrap(),
    );
    ui.add_space(4.0);
    ui.add(
        Label::new(
            RichText::new(sub)
                .font(FontId::new(BODY_SIZE_MIN, FontRole::Sans.family()))
                .color(p.muted),
        )
        .wrap(),
    );
}

/// Пилюля статуса объекта в шапке инспектора: замок с линейной иконкой или «Скрыт».
fn entity_status_pill(ui: &mut Ui, label: &str, locked: bool) {
    let p = palette();
    let font = FontId::new(10.0, FontRole::SansMedium.family());
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), p.text)
        .size()
        .x;
    let width = text_w + if locked { 25.0 } else { 14.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(width, 18.0), Sense::hover());
    let radius = CornerRadius::same(CONTROL_RADIUS as u8);
    let painter = ui.painter().with_clip_rect(rect.expand(2.0));
    if locked {
        painter.rect_filled(rect, radius, p.accent_soft);
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0, p.accent_border),
            StrokeKind::Inside,
        );
        paint_lock_icon(
            &painter,
            pos2(rect.left() + 11.0, rect.center().y),
            11.0,
            p.accent_bright,
        );
        let galley = painter.layout_no_wrap(label.to_owned(), font, p.accent_bright);
        painter.galley(
            pos2(rect.left() + 19.0, rect.center().y - galley.size().y * 0.5),
            galley,
            p.accent_bright,
        );
    } else {
        painter.rect_filled(rect, radius, p.panel_3);
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0, p.line_strong),
            StrokeKind::Inside,
        );
        let galley = painter.layout_no_wrap(label.to_owned(), font, p.text_2);
        painter.galley(rect.center() - galley.size() * 0.5, galley, p.text_2);
    }
}

/// Линейная иконка замка: дужка и корпус с замочной скважиной.
fn paint_lock_icon(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    let stroke = Stroke::new(1.3, color);
    let body = Rect::from_center_size(
        pos2(center.x, center.y + size * 0.16),
        vec2(size * 0.62, size * 0.46),
    );
    painter.rect_stroke(body, CornerRadius::same(2), stroke, StrokeKind::Inside);
    let radius = size * 0.20;
    let arc_center_y = body.top();
    let mut points = Vec::with_capacity(9);
    for index in 0..=8 {
        let angle = std::f32::consts::PI - index as f32 * std::f32::consts::PI / 8.0;
        points.push(pos2(
            center.x + angle.cos() * radius,
            arc_center_y - angle.sin() * radius,
        ));
    }
    painter.add(egui::Shape::line(points, stroke));
    painter.circle_filled(
        pos2(center.x, body.center().y),
        (size * 0.09).max(1.0),
        color,
    );
}

/// Объект, для которого инспектор показывает кнопки скрытия и замка.
#[derive(Debug, Clone, Copy)]
enum FlagTarget<'a> {
    Location(&'a LocationId),
    Note(&'a NoteId),
    Path(&'a PathId),
    Group(&'a GroupId),
}

impl FlagTarget<'_> {
    fn set_hidden_effective(self, tab: &mut AtlasTab, hidden: bool) {
        match self {
            Self::Location(id) => {
                set_location_hidden_effective(tab, id, hidden);
            }
            Self::Note(id) => {
                set_note_hidden_effective(tab, id, hidden);
            }
            Self::Path(id) => {
                set_path_hidden_effective(tab, id, hidden);
            }
            Self::Group(id) => {
                set_group_hidden_effective(tab, id, hidden);
            }
        }
    }

    fn set_locked_effective(self, tab: &mut AtlasTab, locked: bool) {
        match self {
            Self::Location(id) => {
                set_location_locked_effective(tab, id, locked);
            }
            Self::Note(id) => {
                set_note_locked_effective(tab, id, locked);
            }
            Self::Path(id) => {
                set_path_locked_effective(tab, id, locked);
            }
            Self::Group(id) => {
                set_group_locked_effective(tab, id, locked);
            }
        }
    }
}

/// Имя ближайшей скрытой группы в цепочке блока (включая собственную группу блока).
fn inherited_hidden_group(project: &Project, group_id: Option<&GroupId>) -> Option<String> {
    let group_id = group_id?;
    for id in group_ancestor_ids(project, group_id) {
        if let Some(group) = project.groups.iter().find(|group| group.id == id)
            && group.hidden
        {
            return Some(display_title(&group.name));
        }
    }
    None
}

/// Имя ближайшей заблокированной группы в цепочке блока.
fn inherited_locked_group(project: &Project, group_id: Option<&GroupId>) -> Option<String> {
    let group_id = group_id?;
    for id in group_ancestor_ids(project, group_id) {
        if let Some(group) = project.groups.iter().find(|group| group.id == id)
            && group.locked
        {
            return Some(display_title(&group.name));
        }
    }
    None
}

/// Имя скрытого предка группы (сама группа исключается — её флаг известен отдельно).
fn group_hidden_ancestor(project: &Project, group_id: &GroupId) -> Option<String> {
    for id in group_ancestor_ids(project, group_id).into_iter().skip(1) {
        if let Some(group) = project.groups.iter().find(|group| group.id == id)
            && group.hidden
        {
            return Some(display_title(&group.name));
        }
    }
    None
}

/// Имя заблокированного предка группы (сама группа исключается).
fn group_locked_ancestor(project: &Project, group_id: &GroupId) -> Option<String> {
    for id in group_ancestor_ids(project, group_id).into_iter().skip(1) {
        if let Some(group) = project.groups.iter().find(|group| group.id == id)
            && group.locked
        {
            return Some(display_title(&group.name));
        }
    }
    None
}

fn block_effective_locked(project: &Project, block: &BlockRef) -> bool {
    match block {
        BlockRef::Location(id) => project
            .locations
            .iter()
            .find(|location| &location.id == id)
            .is_some_and(|location| effective_location_locked(project, location)),
        BlockRef::Note(id) => project
            .notes
            .iter()
            .find(|note| &note.id == id)
            .is_some_and(|note| effective_note_locked(project, note)),
    }
}

/// Собственные и эффективные флаги объекта для секции «Видимость и замок».
#[derive(Debug, Clone, Copy)]
struct FlagInfo<'a> {
    own_hidden: bool,
    own_locked: bool,
    effective_hidden: bool,
    effective_locked: bool,
    inherited_hidden: Option<&'a str>,
    inherited_locked: Option<&'a str>,
    hidden_endpoint: Option<&'a LocationId>,
}

/// Секция «Видимость и замок»: кнопки «Скрыть/Показать» и «Заблокировать/Разблокировать»,
/// уведомление о наследовании и подсказка о блокировке.
fn flags_section(
    ui: &mut Ui,
    tab: &mut AtlasTab,
    state: &mut TabUiState,
    density: InspectorDensity,
    target: FlagTarget<'_>,
    info: FlagInfo<'_>,
) {
    ui.add_space(density.section_gap);
    let mut open_location: Option<LocationId> = None;
    if info.effective_locked {
        let mut text = String::from(
            "Поля только для чтения; перемещение, изменение размера, правка и удаление недоступны. Нажмите «Разблокировать», чтобы снять замок.",
        );
        if !info.own_locked
            && let Some(sentence) = info.inherited_locked
        {
            text.push(' ');
            text.push_str(sentence);
        }
        info_card(ui, "Объект заблокирован", &text);
        ui.add_space(8.0);
    }
    if info.effective_hidden {
        let endpoint = info.hidden_endpoint.and_then(|location_id| {
            tab.project
                .locations
                .iter()
                .find(|location| &location.id == location_id)
        });
        let mut text = String::new();
        if let Some(location) = endpoint {
            text.push_str(&format!(
                "Скрыт вместе с локацией «{}» — откройте локацию.",
                display_title(&location.title)
            ));
            if info.own_hidden {
                text.push_str(" Собственное скрытие пути снимается кнопкой «Снять скрытие пути».");
            }
        } else {
            text.push_str("Объект скрыт на полотне. Нажмите «Показать», чтобы вернуть его.");
            if !info.own_hidden
                && let Some(sentence) = info.inherited_hidden
            {
                text.push(' ');
                text.push_str(sentence);
            }
        }
        info_card(ui, "Объект скрыт", &text);
        if let Some(location) = endpoint {
            ui.add_space(6.0);
            let label = format!("Открыть локацию «{}»", display_title(&location.title));
            if full_button(ui, density, &label, InspButton::Secondary, true).clicked() {
                open_location = Some(location.id.clone());
            }
        }
        ui.add_space(8.0);
    }

    let endpoint_hidden = info.hidden_endpoint.is_some();
    let hide_label = if matches!(target, FlagTarget::Path(_)) && info.own_hidden && endpoint_hidden
    {
        "Снять скрытие пути"
    } else if info.effective_hidden {
        "Показать"
    } else {
        "Скрыть"
    };
    let hide_enabled = !(endpoint_hidden && !info.own_hidden);
    let width = ui.available_width();
    let gap = 6.0;
    let half = ((width - gap) / 2.0).max(70.0);
    let lock_label = if info.effective_locked {
        "Разблокировать"
    } else {
        "Заблокировать"
    };
    let mut hide_clicked = false;
    let mut lock_clicked = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        if compact_button(
            ui,
            hide_label,
            half,
            BUTTON_HEIGHT,
            InspButton::Secondary,
            hide_enabled,
        )
        .clicked()
        {
            hide_clicked = true;
        }
        let lock_kind = if info.effective_locked {
            InspButton::Primary
        } else {
            InspButton::Secondary
        };
        if compact_button(ui, lock_label, half, BUTTON_HEIGHT, lock_kind, true).clicked() {
            lock_clicked = true;
        }
    });
    if let Some(location_id) = open_location {
        tab.selection = Selection::Location(location_id);
    }
    if hide_clicked {
        commit_draft(tab, state);
        state.bend_draft = None;
        state.time_unit = None;
        state.note_target_kind = None;
        state.anchor_size_draft = None;
        state.error = None;
        target.set_hidden_effective(tab, !info.effective_hidden);
    }
    if lock_clicked {
        commit_draft(tab, state);
        state.bend_draft = None;
        state.time_unit = None;
        state.note_target_kind = None;
        state.anchor_size_draft = None;
        let next_locked = !info.effective_locked;
        target.set_locked_effective(tab, next_locked);
        if next_locked {
            state.draft = None;
            state.error = None;
        }
    }
    if hide_clicked || lock_clicked {
        ui.add_space(4.0);
        field_note(
            ui,
            "Видимость и замок применяются сразу и записываются в историю (Ctrl+Z).",
        );
    }
}

fn section_header(
    ui: &mut Ui,
    state: &mut TabUiState,
    density: InspectorDensity,
    key: &'static str,
    title: &str,
    badge: Option<usize>,
) -> bool {
    let p = palette();
    let width = ui.available_width();
    ui.add_space(density.section_gap);
    let (head_rect, head_response) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    let head_response = head_response.on_hover_cursor(CursorIcon::PointingHand);
    let hovered = head_response.hovered();
    let focused = head_response.has_focus();
    let mut expanded = !state.collapsed.contains(key);
    if head_response.clicked() {
        if expanded {
            state.collapsed.insert(key);
            state.commit_requested = true;
            expanded = false;
        } else {
            state.collapsed.remove(key);
            expanded = true;
        }
    }
    let color = if hovered { p.text } else { p.muted };
    let painter = ui.painter().with_clip_rect(head_rect.expand(3.0));
    let cx = head_rect.left() + 5.0;
    let cy = head_rect.center().y;
    let chevron = if expanded {
        vec![
            pos2(cx - 4.0, cy - 2.0),
            pos2(cx, cy + 2.0),
            pos2(cx + 4.0, cy - 2.0),
        ]
    } else {
        vec![
            pos2(cx - 2.0, cy - 4.0),
            pos2(cx + 2.0, cy),
            pos2(cx - 2.0, cy + 4.0),
        ]
    };
    painter.add(egui::Shape::line(chevron, Stroke::new(1.5, color)));
    let mut right = head_rect.right();
    if let Some(count) = badge {
        let text = count.to_string();
        let font = FontId::new(10.5, FontRole::Mono.family());
        let galley = painter.layout_no_wrap(text, font, p.badge_text);
        let pill_width = (galley.size().x + 10.0).max(20.0);
        let pill = Rect::from_min_size(pos2(right - pill_width, cy - 9.0), vec2(pill_width, 18.0));
        let pill_radius = CornerRadius::same(CONTROL_RADIUS as u8);
        painter.rect_filled(pill, pill_radius, p.badge_bg);
        painter.rect_stroke(
            pill,
            pill_radius,
            Stroke::new(1.0, p.badge_border),
            StrokeKind::Inside,
        );
        painter.galley(pill.center() - galley.size() * 0.5, galley, p.badge_text);
        right -= pill_width + 6.0;
    }
    let label_font = FontId::new(12.0, FontRole::SansBold.family());
    let label_max = (right - (head_rect.left() + 16.0)).max(20.0);
    let label = truncate_text(&painter, title, label_font.clone(), label_max);
    let galley = painter.layout_no_wrap(label, label_font, color);
    painter.galley(
        pos2(head_rect.left() + 16.0, cy - galley.size().y * 0.5),
        galley,
        color,
    );
    if focused {
        painter.rect_stroke(
            head_rect.expand(2.0),
            CornerRadius::same((CONTROL_RADIUS + 2.0) as u8),
            Stroke::new(2.0, p.focus_ring),
            StrokeKind::Inside,
        );
    }
    if expanded {
        ui.add_space(density.section_head_gap);
    }
    expanded
}

fn actions_separator(ui: &mut Ui, density: InspectorDensity) {
    let p = palette();
    let width = ui.available_width();
    ui.add_space(density.section_gap);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter()
        .hline(rect.x_range(), rect.center().y, Stroke::new(1.0, p.line));
    ui.add_space((density.section_padding_top - 1.0).max(0.0));
}

fn field_note(ui: &mut Ui, text: &str) {
    let p = palette();
    ui.add(
        Label::new(
            RichText::new(text)
                .font(FontId::new(BODY_SIZE_MIN, FontRole::Sans.family()))
                .color(p.field_note),
        )
        .wrap(),
    );
}

fn error_note(ui: &mut Ui, text: &str) {
    let p = palette();
    ui.add(
        Label::new(
            RichText::new(text)
                .font(FontId::new(BODY_SIZE_MIN, FontRole::Sans.family()))
                .color(p.danger_text),
        )
        .wrap(),
    );
}

fn readonly_value(ui: &mut Ui, text: &str) {
    let p = palette();
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, FIELD_HEIGHT), Sense::hover());
    let painter = ui.painter().with_clip_rect(rect);
    let radius = CornerRadius::same(CONTROL_RADIUS as u8);
    painter.rect_filled(rect, radius, p.input_bg_readonly);
    painter.rect_stroke(rect, radius, Stroke::new(1.0, p.line), StrokeKind::Inside);
    let font = FontId::new(12.0, FontRole::Mono.family());
    let galley = painter.layout_no_wrap(text.to_owned(), font, p.muted);
    painter.galley(
        pos2(rect.left() + 9.0, rect.center().y - galley.size().y * 0.5),
        galley,
        p.muted,
    );
}

fn metric_box(ui: &mut Ui, width: f32, label: &str, value: &str) {
    let p = palette();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 54.0), Sense::hover());
    let painter = ui.painter().with_clip_rect(rect);
    let radius = CornerRadius::same(CONTROL_RADIUS as u8);
    painter.rect_filled(rect, radius, p.input_bg_readonly);
    painter.rect_stroke(rect, radius, Stroke::new(1.0, p.line), StrokeKind::Inside);
    let label_font = FontId::new(BODY_SIZE_MIN, FontRole::Sans.family());
    let label_galley = painter.layout_no_wrap(label.to_owned(), label_font, p.muted);
    painter.galley(
        pos2(rect.left() + 10.0, rect.top() + 8.0),
        label_galley,
        p.muted,
    );
    let value_font = FontId::new(15.0, FontRole::MonoBold.family());
    let value_galley = painter.layout_no_wrap(value.to_owned(), value_font, p.text);
    painter.galley(
        pos2(rect.left() + 10.0, rect.top() + 26.0),
        value_galley,
        p.text,
    );
}

fn info_card(ui: &mut Ui, title: &str, text: &str) {
    let p = palette();
    Frame::new()
        .fill(p.callout_bg)
        .stroke(Stroke::new(1.0, p.callout_border))
        .corner_radius(CornerRadius::same(PANEL_RADIUS as u8))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                Label::new(
                    RichText::new(title)
                        .font(FontId::new(BODY_SIZE_MIN, FontRole::SansBold.family()))
                        .color(p.text),
                )
                .wrap(),
            );
            ui.add_space(3.0);
            ui.add(
                Label::new(
                    RichText::new(text)
                        .font(FontId::new(BODY_SIZE_MIN, FontRole::Sans.family()))
                        .color(p.callout_text),
                )
                .wrap(),
            );
        });
}

fn empty_list(ui: &mut Ui, text: &str) {
    let p = palette();
    Frame::new()
        .fill(p.callout_bg)
        .stroke(Stroke::new(1.0, p.line))
        .corner_radius(CornerRadius::same(PANEL_RADIUS as u8))
        .inner_margin(Margin::symmetric(10, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                Label::new(
                    RichText::new(text)
                        .font(FontId::new(BODY_SIZE_MIN, FontRole::Sans.family()))
                        .color(p.muted),
                )
                .wrap(),
            );
        });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InspButton {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

fn compact_button(
    ui: &mut Ui,
    label: &str,
    width: f32,
    height: f32,
    kind: InspButton,
    enabled: bool,
) -> Response {
    insp_button(ui, label, width, height, kind, enabled, 11.0)
}

fn full_button(
    ui: &mut Ui,
    density: InspectorDensity,
    label: &str,
    kind: InspButton,
    enabled: bool,
) -> Response {
    let width = ui.available_width();
    insp_button(ui, label, width, density.button_height, kind, enabled, 12.0)
}

fn insp_button(
    ui: &mut Ui,
    label: &str,
    width: f32,
    height: f32,
    kind: InspButton,
    enabled: bool,
    font_size: f32,
) -> Response {
    let p = palette();
    let (rect, response) = ui.allocate_exact_size(
        vec2(width, height),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let response = if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    };
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let focused = enabled && response.has_focus();
    let (fill, stroke, text_color) = if !enabled {
        (Color32::TRANSPARENT, p.line_soft, p.faint)
    } else {
        match kind {
            InspButton::Primary => (
                if pressed {
                    p.accent_pressed
                } else if hovered {
                    p.accent_bright
                } else {
                    p.accent
                },
                Color32::TRANSPARENT,
                p.accent_ink,
            ),
            InspButton::Secondary => (
                if pressed {
                    p.panel_3
                } else if hovered {
                    p.surface_hover
                } else {
                    Color32::TRANSPARENT
                },
                p.line_strong,
                if hovered || pressed { p.text } else { p.text_2 },
            ),
            InspButton::Ghost => (
                if hovered || pressed {
                    p.surface_hover
                } else {
                    Color32::TRANSPARENT
                },
                Color32::TRANSPARENT,
                if hovered || pressed { p.text } else { p.text_2 },
            ),
            InspButton::Danger => (
                if hovered || pressed {
                    p.danger_soft
                } else {
                    Color32::TRANSPARENT
                },
                p.danger_border,
                if hovered || pressed {
                    p.danger_hover
                } else {
                    p.danger_text
                },
            ),
        }
    };
    let radius = CornerRadius::same(CONTROL_RADIUS as u8);
    let painter = ui.painter().with_clip_rect(rect.expand(3.0));
    if fill != Color32::TRANSPARENT {
        painter.rect_filled(rect, radius, fill);
    }
    if stroke != Color32::TRANSPARENT {
        painter.rect_stroke(rect, radius, Stroke::new(1.0, stroke), StrokeKind::Inside);
    }
    let font = FontId::new(font_size, FontRole::SansMedium.family());
    let label_text = truncate_text(
        &painter,
        label,
        font.clone(),
        (rect.width() - 10.0).max(4.0),
    );
    let galley = painter.layout_no_wrap(label_text, font, text_color);
    painter.galley(rect.center() - galley.size() * 0.5, galley, text_color);
    if focused {
        painter.rect_stroke(
            rect.expand(2.0),
            CornerRadius::same((CONTROL_RADIUS + 2.0) as u8),
            Stroke::new(2.0, p.focus_ring),
            StrokeKind::Inside,
        );
    }
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label.to_owned()));
    response
}

fn icon_button(ui: &mut Ui, width: f32, height: f32, danger: bool, enabled: bool) -> Response {
    let p = palette();
    let (rect, response) = ui.allocate_exact_size(
        vec2(width, height),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let response = if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    };
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let focused = enabled && response.has_focus();
    let painter = ui.painter().with_clip_rect(rect.expand(3.0));
    let radius = CornerRadius::same(CONTROL_RADIUS as u8);
    if hovered || pressed {
        painter.rect_filled(
            rect,
            radius,
            if danger {
                p.danger_soft
            } else {
                p.surface_hover
            },
        );
    }
    let color = if !enabled {
        p.faint
    } else if danger {
        if hovered || pressed {
            p.danger_hover
        } else {
            p.danger_text
        }
    } else if hovered || pressed || focused {
        p.text
    } else {
        p.muted
    };
    let center = rect.center();
    let arm = 5.0;
    let stroke = Stroke::new(1.5, color);
    painter.line_segment(
        [
            pos2(center.x - arm, center.y - arm),
            pos2(center.x + arm, center.y + arm),
        ],
        stroke,
    );
    painter.line_segment(
        [
            pos2(center.x + arm, center.y - arm),
            pos2(center.x - arm, center.y + arm),
        ],
        stroke,
    );
    if focused {
        painter.rect_stroke(
            rect.expand(2.0),
            CornerRadius::same((CONTROL_RADIUS + 2.0) as u8),
            Stroke::new(2.0, p.focus_ring),
            StrokeKind::Inside,
        );
    }
    if enabled {
        response.on_hover_text("Исключить из группы")
    } else {
        response.on_hover_text("Объект или группа заблокированы")
    }
}

struct SegItem<'a> {
    label: &'a str,
    color: Option<Color32>,
    diamond: bool,
}

fn segmented(ui: &mut Ui, items: &[SegItem<'_>], selected: usize, enabled: bool) -> Option<usize> {
    let p = palette();
    let width = ui.available_width();
    let outer_height = BUTTON_HEIGHT;
    let (rect, _) = ui.allocate_exact_size(vec2(width, outer_height), Sense::hover());
    let outer_radius = CornerRadius::same(CONTROL_RADIUS as u8);
    let painter = ui.painter();
    painter.rect_filled(rect, outer_radius, p.segmented_bg);
    painter.rect_stroke(
        rect,
        outer_radius,
        Stroke::new(1.0, p.line),
        StrokeKind::Inside,
    );
    if items.is_empty() {
        return None;
    }
    let padding = 2.0;
    let gap = 2.0;
    let count = items.len() as f32;
    let seg_width = ((width - padding * 2.0 - gap * (count - 1.0)) / count).max(10.0);
    let seg_radius = CornerRadius::same((CONTROL_RADIUS - 1.0).max(0.0) as u8);
    let mut clicked = None;
    for (index, item) in items.iter().enumerate() {
        let seg_rect = Rect::from_min_size(
            pos2(
                rect.left() + padding + index as f32 * (seg_width + gap),
                rect.top() + padding,
            ),
            vec2(seg_width, outer_height - padding * 2.0),
        );
        let response = ui.interact(
            seg_rect,
            ui.scope_id().with(("inspector_segment", index)),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let response = if enabled {
            response.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            response
        };
        let active = index == selected;
        let hovered = enabled && response.hovered();
        let pressed = enabled && response.is_pointer_button_down_on();
        let focused = enabled && response.has_focus();
        let fill = if active {
            p.segmented_active
        } else if pressed {
            p.panel_3
        } else if hovered {
            p.surface_hover
        } else {
            Color32::TRANSPARENT
        };
        let painter = ui.painter().with_clip_rect(seg_rect.expand(3.0));
        if fill != Color32::TRANSPARENT {
            painter.rect_filled(seg_rect, seg_radius, fill);
        }
        if focused {
            painter.rect_stroke(
                seg_rect.expand(2.0),
                CornerRadius::same((CONTROL_RADIUS + 2.0) as u8),
                Stroke::new(2.0, p.focus_ring),
                StrokeKind::Inside,
            );
        }
        let text_color = if !enabled {
            if active { p.text_2 } else { p.muted }
        } else if active {
            p.segmented_active_text
        } else if hovered || pressed {
            p.text
        } else {
            p.segmented_text
        };
        let font = FontId::new(11.5, FontRole::SansMedium.family());
        let label = truncate_text(&painter, item.label, font.clone(), seg_rect.width() - 6.0);
        let label_galley = painter.layout_no_wrap(label, font, text_color);
        let dot_space = if item.color.is_some() { 12.0 } else { 0.0 };
        let content_width = dot_space + label_galley.size().x;
        let start_x = seg_rect.center().x - content_width * 0.5;
        let center_y = seg_rect.center().y;
        if let Some(color) = item.color {
            let dot_center = pos2(start_x + 3.5, center_y);
            if item.diamond {
                let r = 3.8;
                let diamond = [
                    pos2(dot_center.x, dot_center.y - r),
                    pos2(dot_center.x + r, dot_center.y),
                    pos2(dot_center.x, dot_center.y + r),
                    pos2(dot_center.x - r, dot_center.y),
                ];
                painter.add(egui::Shape::convex_polygon(
                    diamond.to_vec(),
                    color,
                    Stroke::NONE,
                ));
            } else {
                painter.circle_filled(dot_center, 3.5, color);
            }
        }
        painter.galley(
            pos2(start_x + dot_space, center_y - label_galley.size().y * 0.5),
            label_galley,
            text_color,
        );
        if enabled && response.clicked() {
            clicked = Some(index);
        }
    }
    clicked
}

fn tone_buttons(ui: &mut Ui, current: NoteTone, enabled: bool) -> Option<NoteTone> {
    let tones = [NoteTone::Parchment, NoteTone::Ink, NoteTone::Wine];
    let selected = tones.iter().position(|tone| *tone == current).unwrap_or(0);
    let items: Vec<SegItem<'_>> = tones
        .iter()
        .map(|tone| SegItem {
            label: note_meta(*tone).label,
            color: Some(note_colors(*tone).stripe),
            diamond: false,
        })
        .collect();
    segmented(ui, &items, selected, enabled).map(|index| tones[index])
}

fn color_swatches(ui: &mut Ui, current: GroupColor, enabled: bool) -> Option<GroupColor> {
    let p = palette();
    let hit_size = 32.0;
    let swatch_size = 24.0;
    let gap = 8.0;
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for color in GROUP_COLORS {
            let (hit_rect, response) = ui.allocate_exact_size(
                vec2(hit_size, hit_size),
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            let response = if enabled {
                response.on_hover_cursor(CursorIcon::PointingHand)
            } else {
                response
            };
            let active = color == current;
            let hovered = enabled && response.hovered();
            let focused = enabled && response.has_focus();
            let rect = Rect::from_center_size(hit_rect.center(), vec2(swatch_size, swatch_size));
            let painter = ui.painter().with_clip_rect(hit_rect.expand(3.0));
            let radius = CornerRadius::same(CONTROL_RADIUS as u8);
            painter.rect_filled(rect, radius, group_base(color));
            let stroke_color = if active {
                p.text
            } else if hovered {
                group_bright(color)
            } else {
                p.line_strong
            };
            painter.rect_stroke(
                rect,
                radius,
                Stroke::new(if active { 2.0 } else { 1.0 }, stroke_color),
                StrokeKind::Inside,
            );
            if focused {
                painter.rect_stroke(
                    rect.expand(2.0),
                    CornerRadius::same((CONTROL_RADIUS + 2.0) as u8),
                    Stroke::new(2.0, p.focus_ring),
                    StrokeKind::Inside,
                );
            }
            if enabled && response.clicked() {
                clicked = Some(color);
            }
        }
    });
    clicked
}

fn anchor_size_slider(ui: &mut Ui, value: f32) -> (f32, bool, bool) {
    let p = palette();
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 24.0), Sense::click_and_drag());
    let response = response.on_hover_text("Размер точки: радиус маркера в мировых px (4–32)");
    let value_width = 54.0;
    let track_left = rect.left() + 4.0;
    let track_right = (rect.right() - value_width - 10.0).max(track_left + 40.0);
    let center_y = rect.center().y;
    let range = MAX_ANCHOR_SIZE - MIN_ANCHOR_SIZE;
    let mut new_value = value.clamp(MIN_ANCHOR_SIZE, MAX_ANCHOR_SIZE);
    let mut changed = false;
    let mut key_changed = false;
    if response.clicked() {
        response.request_focus();
    }
    if (response.dragged() || response.clicked())
        && let Some(pos) = response.interact_pointer_pos()
    {
        let t = ((pos.x - track_left) / (track_right - track_left).max(1.0)).clamp(0.0, 1.0);
        let raw = MIN_ANCHOR_SIZE + t * range;
        let snapped = ((raw * 2.0).round() / 2.0).clamp(MIN_ANCHOR_SIZE, MAX_ANCHOR_SIZE);
        if (snapped - new_value).abs() > f32::EPSILON {
            changed = true;
        }
        new_value = snapped;
    }
    if response.has_focus() {
        let (left, right) = ui.input(|input| {
            (
                input.key_pressed(egui::Key::ArrowLeft),
                input.key_pressed(egui::Key::ArrowRight),
            )
        });
        if left || right {
            let step = if right { 0.5 } else { -0.5 };
            let raw = (new_value + step).clamp(MIN_ANCHOR_SIZE, MAX_ANCHOR_SIZE);
            let snapped = ((raw * 2.0).round() / 2.0).clamp(MIN_ANCHOR_SIZE, MAX_ANCHOR_SIZE);
            if (snapped - new_value).abs() > f32::EPSILON {
                changed = true;
                key_changed = true;
            }
            new_value = snapped;
        }
    }
    let released = response.drag_stopped() || response.clicked() || key_changed;
    let painter = ui.painter().with_clip_rect(rect.expand(3.0));
    painter.line_segment(
        [pos2(track_left, center_y), pos2(track_right, center_y)],
        Stroke::new(4.0, p.line_strong),
    );
    let t = ((new_value - MIN_ANCHOR_SIZE) / range).clamp(0.0, 1.0);
    let thumb_x = track_left + (track_right - track_left) * t;
    painter.line_segment(
        [pos2(track_left, center_y), pos2(thumb_x, center_y)],
        Stroke::new(4.0, p.accent),
    );
    painter.circle_filled(pos2(thumb_x, center_y), 6.0, p.accent);
    painter.circle_stroke(pos2(thumb_x, center_y), 6.0, Stroke::new(1.5, p.bg));
    let text = format!("{} px", format_number(new_value));
    let font = FontId::new(10.5, FontRole::MonoBold.family());
    let galley = painter.layout_no_wrap(text, font, p.text_2);
    painter.galley(
        pos2(
            rect.right() - galley.size().x,
            center_y - galley.size().y * 0.5,
        ),
        galley,
        p.text_2,
    );
    if response.has_focus() {
        painter.circle_stroke(pos2(thumb_x, center_y), 9.0, Stroke::new(2.0, p.focus_ring));
    }
    response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(new_value), "Размер точки"));
    (new_value, released, changed)
}

fn bend_slider(ui: &mut Ui, value: f32, enabled: bool) -> (f32, bool, bool) {
    let p = palette();
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(
        vec2(width, 20.0),
        if enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    let value_width = 44.0;
    let track_left = rect.left() + 4.0;
    let track_right = (rect.right() - value_width - 8.0).max(track_left + 20.0);
    let center_y = rect.center().y;
    let bend_range = MAX_BEND - MIN_BEND;
    let mut new_value = value;
    let mut changed = false;
    if enabled
        && (response.dragged() || response.clicked())
        && let Some(pos) = response.interact_pointer_pos()
    {
        let t = ((pos.x - track_left) / (track_right - track_left).max(1.0)).clamp(0.0, 1.0);
        let raw = MIN_BEND + t * bend_range;
        new_value = ((raw * 100.0).round() / 100.0).clamp(MIN_BEND, MAX_BEND);
        changed = true;
    }
    let released = enabled && (response.drag_stopped() || response.clicked());
    let painter = ui.painter().with_clip_rect(rect.expand(3.0));
    painter.line_segment(
        [pos2(track_left, center_y), pos2(track_right, center_y)],
        Stroke::new(4.0, if enabled { p.line_strong } else { p.line_soft }),
    );
    let zero_t = if bend_range > 0.0 {
        ((0.0 - MIN_BEND) / bend_range).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let zero_x = track_left + (track_right - track_left) * zero_t;
    painter.line_segment(
        [pos2(zero_x, center_y - 5.0), pos2(zero_x, center_y + 5.0)],
        Stroke::new(1.0, p.muted),
    );
    let clamped = value.clamp(MIN_BEND, MAX_BEND);
    let t = if bend_range > 0.0 {
        ((clamped - MIN_BEND) / bend_range).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let thumb_x = track_left + (track_right - track_left) * t;
    painter.circle_filled(
        pos2(thumb_x, center_y),
        6.0,
        if enabled { p.accent } else { p.muted },
    );
    painter.circle_stroke(pos2(thumb_x, center_y), 6.0, Stroke::new(1.5, p.bg));
    let percent = (clamped * 100.0).round() as i32;
    let text = if percent > 0 {
        format!("+{percent}")
    } else {
        format!("{percent}")
    };
    let font = FontId::new(11.0, FontRole::MonoBold.family());
    let color = if enabled { p.text_2 } else { p.muted };
    let galley = painter.layout_no_wrap(text, font, color);
    painter.galley(
        pos2(
            rect.right() - galley.size().x,
            center_y - galley.size().y * 0.5,
        ),
        galley,
        color,
    );
    if enabled && response.has_focus() {
        painter.circle_stroke(pos2(thumb_x, center_y), 9.0, Stroke::new(2.0, p.focus_ring));
    }
    (new_value, released, changed)
}

#[derive(Debug, Clone, Copy)]
struct ThumbnailPaint {
    texture: egui::TextureId,
    uv: Rect,
}

#[derive(Debug, Clone)]
enum RowIcon {
    Location {
        letter: String,
        thumbnail: Option<ThumbnailPaint>,
    },
    Path(PathKind),
    Note(NoteTone),
    Anchor,
    Group(GroupColor),
}

fn thumbnail_texture(
    ctx: &egui::Context,
    state: &mut TabUiState,
    asset_id: &AssetId,
    thumbnail: &DecodedImage,
) -> Option<ThumbnailPaint> {
    if thumbnail.width == 0 || thumbnail.height == 0 {
        return None;
    }
    let expected = (thumbnail.width as usize)
        .checked_mul(thumbnail.height as usize)?
        .checked_mul(4)?;
    if thumbnail.rgba.len() != expected {
        return None;
    }
    let uv = cover_uv(thumbnail.width, thumbnail.height);
    if let Some(handle) = state.thumbnails.get(asset_id) {
        return Some(ThumbnailPaint {
            texture: handle.id(),
            uv,
        });
    }
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [thumbnail.width as usize, thumbnail.height as usize],
        &thumbnail.rgba,
    );
    let handle = ctx.load_texture(
        format!("inspector-thumbnail-{}", asset_id.as_str()),
        image,
        egui::TextureOptions::LINEAR,
    );
    let id = handle.id();
    state.thumbnails.insert(asset_id.clone(), handle);
    Some(ThumbnailPaint { texture: id, uv })
}

/// UV-прямоугольник для `object-fit: cover` квадратной миниатюры: сохраняет
/// пропорции изображения, обрезая лишнее по центру.
fn cover_uv(width: u32, height: u32) -> Rect {
    if width == 0 || height == 0 {
        return Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    }
    let w = width as f32;
    let h = height as f32;
    if w > h {
        let visible = h / w;
        let inset = (1.0 - visible) * 0.5;
        Rect::from_min_max(pos2(inset, 0.0), pos2(1.0 - inset, 1.0))
    } else if h > w {
        let visible = w / h;
        let inset = (1.0 - visible) * 0.5;
        Rect::from_min_max(pos2(0.0, inset), pos2(1.0, 1.0 - inset))
    } else {
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))
    }
}

fn paint_row_icon(painter: &egui::Painter, rect: Rect, icon: &RowIcon) {
    let p = palette();
    let radius = CornerRadius::same(CONTROL_RADIUS as u8);
    match icon {
        RowIcon::Location { letter, thumbnail } => {
            painter.rect_filled(rect, radius, p.panel_2);
            if let Some(texture) = thumbnail {
                painter.image(
                    texture.texture,
                    rect.shrink(1.0),
                    texture.uv,
                    Color32::WHITE,
                );
            } else {
                let font = FontId::new(12.0, FontRole::SansBold.family());
                let galley = painter.layout_no_wrap(letter.clone(), font, p.text_2);
                painter.galley(rect.center() - galley.size() * 0.5, galley, p.text_2);
            }
            painter.rect_stroke(rect, radius, Stroke::new(1.0, p.line), StrokeKind::Inside);
        }
        RowIcon::Path(kind) => {
            let colors = path_colors(*kind);
            painter.rect_filled(rect, radius, p.panel_2);
            painter.rect_stroke(rect, radius, Stroke::new(1.0, p.line), StrokeKind::Inside);
            let center_y = rect.center().y;
            let x0 = rect.left() + 5.0;
            let x1 = rect.right() - 5.0;
            let stroke = Stroke::new(2.0, colors.base);
            if *kind == PathKind::Secret {
                let mut x = x0;
                while x < x1 - 2.0 {
                    let end = (x + 3.0).min(x1 - 2.0);
                    painter.line_segment([pos2(x, center_y), pos2(end, center_y)], stroke);
                    x += 5.0;
                }
            } else {
                painter.line_segment([pos2(x0, center_y), pos2(x1, center_y)], stroke);
            }
            painter.add(egui::Shape::line(
                vec![
                    pos2(x1 - 4.0, center_y - 3.5),
                    pos2(x1, center_y),
                    pos2(x1 - 4.0, center_y + 3.5),
                ],
                Stroke::new(1.6, colors.base),
            ));
        }
        RowIcon::Note(tone) => {
            let colors = note_colors(*tone);
            painter.rect_filled(rect, radius, colors.bg);
            painter.rect_stroke(
                rect,
                radius,
                Stroke::new(1.0, colors.border),
                StrokeKind::Inside,
            );
            let stripe = Rect::from_min_size(
                pos2(rect.left() + 1.0, rect.top() + 1.0),
                vec2(2.0, rect.height() - 2.0),
            );
            painter.rect_filled(stripe, CornerRadius::same(1), colors.stripe);
            for (index, line_width) in [13.0_f32, 9.0_f32].iter().enumerate() {
                let y = rect.center().y - 2.5 + index as f32 * 5.0;
                painter.line_segment(
                    [
                        pos2(rect.left() + 6.0, y),
                        pos2(rect.left() + 6.0 + *line_width, y),
                    ],
                    Stroke::new(1.4, colors.muted),
                );
            }
        }
        RowIcon::Anchor => {
            painter.rect_filled(rect, radius, p.panel_2);
            painter.rect_stroke(rect, radius, Stroke::new(1.0, p.line), StrokeKind::Inside);
            let center = rect.center();
            let diamond = [
                pos2(center.x, center.y - 6.0),
                pos2(center.x + 6.0, center.y),
                pos2(center.x, center.y + 6.0),
                pos2(center.x - 6.0, center.y),
            ];
            painter.add(egui::Shape::closed_line(
                diamond.to_vec(),
                Stroke::new(1.4, p.text_2),
            ));
            painter.circle_filled(center, 2.0, p.text_2);
        }
        RowIcon::Group(color) => {
            painter.rect_filled(rect, radius, p.panel_2);
            painter.rect_stroke(rect, radius, Stroke::new(1.0, p.line), StrokeKind::Inside);
            let center = rect.center();
            painter.circle_filled(center, 6.0, group_base(*color));
            painter.circle_stroke(center, 6.0, Stroke::new(1.0, group_bright(*color)));
            painter.circle_filled(center, 2.0, p.panel_2);
        }
    }
}

fn entity_row(
    ui: &mut Ui,
    width: f32,
    icon: &RowIcon,
    title: &str,
    sub: &str,
    badge: Option<usize>,
    selected: bool,
) -> Response {
    let p = palette();
    let (rect, response) = ui.allocate_exact_size(vec2(width, DENSE_ROW_HEIGHT), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let hovered = response.hovered();
    let focused = response.has_focus();
    let fill = if selected {
        p.surface_selected
    } else if hovered {
        p.surface_hover
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter().with_clip_rect(rect.expand(3.0));
    if fill != Color32::TRANSPARENT {
        painter.rect_filled(rect, CornerRadius::ZERO, fill);
    }
    if selected {
        painter.rect_filled(
            Rect::from_min_size(rect.min, vec2(2.0, rect.height())),
            CornerRadius::ZERO,
            p.accent,
        );
    }
    if focused {
        painter.rect_stroke(
            rect.expand(2.0),
            CornerRadius::same((CONTROL_RADIUS + 2.0) as u8),
            Stroke::new(2.0, p.focus_ring),
            StrokeKind::Inside,
        );
    }
    let icon_rect = Rect::from_min_size(
        pos2(rect.left() + 8.0, rect.center().y - 12.0),
        vec2(24.0, 24.0),
    );
    paint_row_icon(&painter, icon_rect, icon);
    let mut right = rect.right() - 6.0;
    let chevron_x = right - 4.0;
    let chevron_y = rect.center().y;
    painter.add(egui::Shape::line(
        vec![
            pos2(chevron_x - 2.0, chevron_y - 4.0),
            pos2(chevron_x + 2.0, chevron_y),
            pos2(chevron_x - 2.0, chevron_y + 4.0),
        ],
        Stroke::new(1.5, p.faint),
    ));
    right -= 14.0;
    if let Some(count) = badge {
        let text = count.to_string();
        let font = FontId::new(10.5, FontRole::Mono.family());
        let galley = painter.layout_no_wrap(text, font, p.badge_text);
        let pill_width = (galley.size().x + 10.0).max(20.0);
        let pill = Rect::from_min_size(
            pos2(right - pill_width, rect.center().y - 9.0),
            vec2(pill_width, 18.0),
        );
        let pill_radius = CornerRadius::same(CONTROL_RADIUS as u8);
        painter.rect_filled(pill, pill_radius, p.badge_bg);
        painter.rect_stroke(
            pill,
            pill_radius,
            Stroke::new(1.0, p.badge_border),
            StrokeKind::Inside,
        );
        painter.galley(pill.center() - galley.size() * 0.5, galley, p.badge_text);
        right -= pill_width + 6.0;
    }
    let text_left = icon_rect.right() + 8.0;
    let text_width = (right - text_left).max(20.0);
    let title_font = FontId::new(12.5, FontRole::SansMedium.family());
    let title_text = truncate_text(&painter, title, title_font.clone(), text_width);
    let title_galley = painter.layout_no_wrap(title_text, title_font, p.text);
    painter.galley(
        pos2(text_left, rect.center().y - 14.5),
        title_galley,
        p.text,
    );
    let sub_font = FontId::new(10.5, FontRole::Mono.family());
    let sub_text = truncate_text(&painter, sub, sub_font.clone(), text_width);
    let sub_galley = painter.layout_no_wrap(sub_text, sub_font, p.muted);
    painter.galley(pos2(text_left, rect.center().y + 1.0), sub_galley, p.muted);
    response
}
