//! Контекстные меню полотна: чистая модель, клавиатурная навигация и отрисовка.
//!
//! Модель (`ContextMenuModel`/`ContextMenuState`/`ContextMenuItem`/`ContextCommand`)
//! не зависит от egui и пригодна для QA без окна. Правый клик выбирает объект
//! (участник группы выбирает группу, `Alt` — отдельный блок) и открывает меню у
//! курсора; по пустому полотну выделение не меняется. Команды вызывают те же
//! действия `app::actions`, что инспектор и горячие клавиши; файловые намерения
//! («Добавить изображение») возвращаются флагами `InputOutcome` для `App`.
//!
//! Левый ввод меню не обрабатывает: клики по пунктам и закрытие по клику вне,
//! колесу, потере фокуса и изменению размера окна выполняет [`show_context_menu`],
//! клавиши (`↑/↓`, `Home/End`, `Enter/Space`, `Esc`, `Tab`) — [`menu_key_action`],
//! вызываемый из `canvas::input::handle_canvas_input`.

use std::collections::HashMap;

use egui::{
    Align2, Color32, Context, CornerRadius, Event, Frame, Id, Key, Margin, Order, Pos2, Rect,
    Sense, Shadow, Stroke, Ui, Vec2, pos2, vec2,
};

use crate::app::actions::{self, ZOrderCommand};
use crate::app::state::{
    BlockRef, InlineTarget, SelectModifiers, Selection, Toast, Tool, group_of_block,
};
use crate::app::tab::AtlasTab;
use crate::geometry::hit_test::{HitTarget, hit_test_with_labels_note_heights_and_hidden};
use crate::geometry::labels::PathLabel;
use crate::geometry::{anchor_world_pos_by_id, default_waypoints};
use crate::model::{
    AnchorId, GroupId, LocationId, MAX_GROUPS, MAX_WAYPOINTS, NoteAttachment, NoteId, NoteTone,
    PathId, PathRouting, PathShape, Project, effective_group_hidden, effective_group_locked,
    effective_location_hidden, effective_location_locked, effective_note_hidden,
    effective_note_locked, effective_path_hidden, effective_path_locked,
};
use crate::theme::FontRole;
use crate::theme::palette::ATLAS_MASTER;

use super::input::{CanvasState, InputOutcome};
use super::render::DraftPath;

// ----------------------------------------------------------------------
// Метрики меню (макет: .context-menu / .context-item / .context-head)
// ----------------------------------------------------------------------

/// Ширина меню в экранных точках (макет: min-width 218, max-width 282).
pub const CONTEXT_MENU_WIDTH: f32 = 238.0;
/// Внутренний отступ меню (`padding: 5px`).
pub const CONTEXT_MENU_PADDING: f32 = 5.0;
/// Высота кликабельного пункта (28 px).
pub const CONTEXT_ITEM_HEIGHT: f32 = 28.0;
/// Высота заголовка секции (`.context-label`).
pub const CONTEXT_SECTION_HEIGHT: f32 = 21.0;
/// Высота разделителя с вертикальными отступами (`.context-sep`).
pub const CONTEXT_SEPARATOR_HEIGHT: f32 = 9.0;
/// Высота шапки меню (название объекта + разделительная линия).
pub const CONTEXT_HEADER_HEIGHT: f32 = 32.0;
/// Смещение меню от курсора (`left = clientX + 2`).
pub const CONTEXT_MENU_OFFSET: f32 = 2.0;
/// Минимальный отступ меню от края окна (`clamp(..., 8, ...)`).
pub const CONTEXT_MENU_EDGE_MARGIN: f32 = 8.0;
/// Радиус скругления меню (6 px).
pub const CONTEXT_MENU_RADIUS: u8 = 6;
/// Радиус скругления пункта (4 px).
pub const CONTEXT_ITEM_RADIUS: f32 = 4.0;
/// Высота строки-индикатора скрытых пунктов («Скрыто выше: N»).
pub const CONTEXT_SCROLL_INDICATOR_HEIGHT: f32 = 21.0;

// ----------------------------------------------------------------------
// Чистая модель
// ----------------------------------------------------------------------

/// Цель контекстного меню — что было под курсором при правом клике.
#[derive(Debug, Clone, PartialEq)]
pub enum ContextTarget {
    /// Локация (одиночный блок, в том числе `Alt`+клик по участнику группы).
    Location(LocationId),
    /// Точка привязки.
    Anchor(AnchorId),
    /// Путь (линия, подпись или маркер изгиба).
    Path(PathId),
    /// Заметка (одиночный блок).
    Note(NoteId),
    /// Группа целиком.
    Group(GroupId),
    /// Множественное выделение блоков (локации и заметки).
    Multi(Vec<BlockRef>),
    /// Пустое полотно; `world` — мировая точка правого клика.
    Canvas {
        /// Мировая точка, по которой кликнули правой кнопкой.
        world: [f32; 2],
    },
}

/// Команда пункта контекстного меню.
///
/// Все изменяющие команды выполняются общими действиями `app::actions` и
/// записывают историю так же, как инспектор и горячие клавиши.
#[derive(Debug, Clone, PartialEq)]
pub enum ContextCommand {
    /// «Открыть свойства» / «Свойства группы»: выделение уже выбрано, показать инспектор.
    OpenProperties,
    /// «Переименовать» локацию → inline-редактор заголовка.
    RenameLocation(LocationId),
    /// «Переименовать» группу → показать инспектор (имя группы правится там).
    RenameGroup(GroupId),
    /// «Добавить точку привязки» → инструмент `Tool::Point`.
    AddAnchorMode(LocationId),
    /// «Провести путь отсюда» → инструмент `Tool::Road` с черновиком из якоря.
    StartPathFrom(AnchorId),
    /// «Форма линии» → `set_path_shape`.
    SetPathShape(PathId, PathShape),
    /// «Прохождение» → `set_path_routing`.
    SetPathRouting(PathId, PathRouting),
    /// «Направление» → `set_path_bidirectional`.
    SetPathBidirectional(PathId, bool),
    /// «Развернуть направление» → `swap_path_direction`.
    SwapPathDirection(PathId),
    /// «Добавить изгиб» → `add_waypoint`.
    AddWaypoint(PathId),
    /// «Сбросить изгиб» → `reset_waypoints`.
    ResetWaypoints(PathId),
    /// «Редактировать заголовок» заметки → inline-редактор заголовка.
    EditNoteTitle(NoteId),
    /// «Тон» заметки → `set_note_tone`.
    SetNoteTone(NoteId, NoteTone),
    /// «Прикрепить к локации» → `attach_note` (обёртка `attach_note_to`).
    AttachNote {
        /// Заметка.
        note_id: NoteId,
        /// Локация-владелец.
        location_id: LocationId,
    },
    /// «Прикрепить к точке» → `attach_note_to(NoteTarget::Anchor)`.
    AttachNoteToAnchor {
        /// Заметка.
        note_id: NoteId,
        /// Точка привязки-цель.
        anchor_id: AnchorId,
    },
    /// «Прикрепить к пути» → `attach_note_to(NoteTarget::Path)`.
    AttachNoteToPath {
        /// Заметка.
        note_id: NoteId,
        /// Путь-цель.
        path_id: PathId,
    },
    /// «Прикрепить к группе» → `attach_note_to(NoteTarget::Group)`.
    AttachNoteToGroup {
        /// Заметка.
        note_id: NoteId,
        /// Группа-цель.
        group_id: GroupId,
    },
    /// «Отвязать» → `detach_note`.
    DetachNote(NoteId),
    /// «Слой» → `apply_z_order` для текущего выделения.
    ZOrder(ZOrderCommand),
    /// «Сгруппировать» текущее выделение (множество блоков).
    GroupSelection,
    /// «Разгруппировать» группу.
    Ungroup(GroupId),
    /// «Удалить локацию» — с подтверждением каскада.
    DeleteLocation(LocationId),
    /// «Удалить точку» — с подтверждением, если к ней привязаны пути.
    DeleteAnchor(AnchorId),
    /// «Удалить путь».
    DeletePath(PathId),
    /// «Удалить заметку».
    DeleteNote(NoteId),
    /// «Скрыть»/«Показать» локацию → `set_location_hidden`.
    SetLocationHidden(LocationId, bool),
    /// «Заблокировать»/«Разблокировать» локацию → `set_location_locked`.
    SetLocationLocked(LocationId, bool),
    /// «Скрыть»/«Показать» путь → `set_path_hidden`.
    SetPathHidden(PathId, bool),
    /// «Заблокировать»/«Разблокировать» путь → `set_path_locked`.
    SetPathLocked(PathId, bool),
    /// «Скрыть»/«Показать» заметку → `set_note_hidden`.
    SetNoteHidden(NoteId, bool),
    /// «Заблокировать»/«Разблокировать» заметку → `set_note_locked`.
    SetNoteLocked(NoteId, bool),
    /// «Скрыть»/«Показать» группу → `set_group_hidden`.
    SetGroupHidden(GroupId, bool),
    /// «Заблокировать»/«Разблокировать» группу → `set_group_locked`.
    SetGroupLocked(GroupId, bool),
    /// «Создать заметку здесь» — мировая точка правого клика.
    CreateNoteAt {
        /// Мировые координаты левого верхнего угла новой заметки.
        world: [f32; 2],
    },
    /// «Добавить изображение» — намерение для `App` (Task 11), не диалог здесь.
    AddImage,
    /// «Вписать весь атлас».
    FitAtlas,
    /// «Масштаб 100%».
    ZoomReset,
}

/// Вид пункта меню.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContextMenuItemKind {
    /// Кликабельный пункт-команда.
    Action,
    /// Пункт-переключатель (radio/check): `active` отмечает текущее значение.
    Choice,
    /// Некликабельный заголовок секции.
    Section,
    /// Разделитель.
    Separator,
}

/// Пункт контекстного меню.
#[derive(Debug, Clone, PartialEq)]
pub struct ContextMenuItem {
    /// Вид пункта.
    pub kind: ContextMenuItemKind,
    /// Подпись пункта или заголовок секции (отображается как есть, без смены регистра).
    pub label: String,
    /// Команда; `None` у секций и разделителей.
    pub command: Option<ContextCommand>,
    /// Доступен ли пункт.
    pub enabled: bool,
    /// Текущее значение для `Choice`.
    pub active: bool,
    /// Опасное действие (удаление) — красная подпись.
    pub danger: bool,
    /// Подсказка справа (горячая клавиша или пояснение).
    pub hint: Option<String>,
}

impl ContextMenuItem {
    /// Кликабельный пункт-команда.
    #[must_use]
    pub fn action(label: impl Into<String>, command: ContextCommand) -> Self {
        Self {
            kind: ContextMenuItemKind::Action,
            label: label.into(),
            command: Some(command),
            enabled: true,
            active: false,
            danger: false,
            hint: None,
        }
    }

    /// Пункт-переключатель с отметкой текущего значения.
    #[must_use]
    pub fn choice(label: impl Into<String>, command: ContextCommand, active: bool) -> Self {
        Self {
            kind: ContextMenuItemKind::Choice,
            label: label.into(),
            command: Some(command),
            enabled: true,
            active,
            danger: false,
            hint: None,
        }
    }

    /// Некликабельный заголовок секции.
    #[must_use]
    pub fn section(label: impl Into<String>) -> Self {
        Self {
            kind: ContextMenuItemKind::Section,
            label: label.into(),
            command: None,
            enabled: false,
            active: false,
            danger: false,
            hint: None,
        }
    }

    /// Разделитель.
    #[must_use]
    pub fn separator() -> Self {
        Self {
            kind: ContextMenuItemKind::Separator,
            label: String::new(),
            command: None,
            enabled: false,
            active: false,
            danger: false,
            hint: None,
        }
    }

    /// Задаёт доступность пункта.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Помечает пункт как опасный (удаление).
    #[must_use]
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    /// Добавляет подсказку справа от подписи.
    #[must_use]
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Можно ли выбрать пункт клавиатурой и активировать.
    #[must_use]
    pub fn is_actionable(&self) -> bool {
        matches!(
            self.kind,
            ContextMenuItemKind::Action | ContextMenuItemKind::Choice
        ) && self.enabled
            && self.command.is_some()
    }
}

/// Чистая модель меню для конкретного контекста.
#[derive(Debug, Clone, PartialEq)]
pub struct ContextMenuModel {
    /// Цель меню.
    pub target: ContextTarget,
    /// Имя объекта в шапке (уже с подстановкой «Без названия»).
    pub name: String,
    /// Пункты меню в порядке отображения.
    pub items: Vec<ContextMenuItem>,
}

impl ContextMenuModel {
    /// Индексы доступных для выбора пунктов (в порядке меню).
    #[must_use]
    pub fn actionable_indices(&self) -> Vec<usize> {
        self.items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.is_actionable())
            .map(|(index, _)| index)
            .collect()
    }

    /// Первый доступный пункт.
    #[must_use]
    pub fn first_actionable(&self) -> Option<usize> {
        self.actionable_indices().into_iter().next()
    }

    /// Последний доступный пункт.
    #[must_use]
    pub fn last_actionable(&self) -> Option<usize> {
        self.actionable_indices().into_iter().next_back()
    }
}

/// Видимое окно пунктов меню при ограничении высоты размерами окна приложения.
///
/// Если полная высота меню не помещается в `max_height`, показывается окно
/// пунктов `start..end`; скрытые пункты доступны клавиатурой (подсветка
/// автоматически прокручивает окно) и мышью через строки-индикаторы
/// «Скрыто выше» / «Скрыто ниже».
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MenuWindow {
    /// Индекс первого видимого пункта в `items`.
    pub start: usize,
    /// Индекс за последним видимым пунктом.
    pub end: usize,
    /// Сколько пунктов скрыто выше окна.
    pub hidden_above: usize,
    /// Сколько пунктов скрыто ниже окна.
    pub hidden_below: usize,
    /// Суммарная высота видимых пунктов.
    pub items_height: f32,
    /// Суммарная высота строк-индикаторов (0, 21 или 42).
    pub indicators_height: f32,
}

impl MenuWindow {
    /// Полная высота меню с учётом шапки, отступов и индикаторов прокрутки.
    #[must_use]
    pub fn height(&self) -> f32 {
        CONTEXT_MENU_PADDING * 2.0
            + CONTEXT_HEADER_HEIGHT
            + self.items_height
            + self.indicators_height
    }
}

fn window_end(items: &[ContextMenuItem], start: usize, budget: f32) -> usize {
    let mut used = 0.0;
    let mut end = start;
    while end < items.len() {
        let height = item_height(items[end].kind);
        if end > start && used + height > budget {
            break;
        }
        used += height;
        end += 1;
    }
    end.max((start + 1).min(items.len()))
}

/// Вычисляет видимое окно пунктов меню для ограничения высоты `max_height`.
///
/// Если все пункты помещаются, возвращает полное окно `0..items.len()` без
/// индикаторов. Иначе окно следует за `highlighted` (подсветка всегда видима) и
/// `scroll_top`; при отсутствии подсветки начинается с `scroll_top`.
#[must_use]
pub fn menu_window(
    items: &[ContextMenuItem],
    highlighted: Option<usize>,
    scroll_top: usize,
    max_height: f32,
) -> MenuWindow {
    let len = items.len();
    let total: f32 = items.iter().map(|item| item_height(item.kind)).sum();
    let base_budget = (max_height - CONTEXT_MENU_PADDING * 2.0 - CONTEXT_HEADER_HEIGHT).max(0.0);
    if len == 0 || total <= base_budget {
        return MenuWindow {
            start: 0,
            end: len,
            hidden_above: 0,
            hidden_below: 0,
            items_height: total,
            indicators_height: 0.0,
        };
    }
    let budget = (base_budget - 2.0 * CONTEXT_SCROLL_INDICATOR_HEIGHT).max(CONTEXT_ITEM_HEIGHT);
    let mut start = scroll_top.min(len - 1);
    if let Some(highlight) = highlighted {
        let highlight = highlight.min(len - 1);
        if highlight < start {
            start = highlight;
        }
        loop {
            let end = window_end(items, start, budget);
            if highlight < end || start >= highlight {
                break;
            }
            start += 1;
        }
    }
    let end = window_end(items, start, budget);
    let items_height: f32 = items[start..end]
        .iter()
        .map(|item| item_height(item.kind))
        .sum();
    let hidden_above = start;
    let hidden_below = len.saturating_sub(end);
    let mut indicators_height = 0.0;
    if hidden_above > 0 {
        indicators_height += CONTEXT_SCROLL_INDICATOR_HEIGHT;
    }
    if hidden_below > 0 {
        indicators_height += CONTEXT_SCROLL_INDICATOR_HEIGHT;
    }
    MenuWindow {
        start,
        end,
        hidden_above,
        hidden_below,
        items_height,
        indicators_height,
    }
}

/// Первый доступный для активации пункт в диапазоне `start..end`.
#[must_use]
pub fn first_actionable_in_range(
    items: &[ContextMenuItem],
    start: usize,
    end: usize,
) -> Option<usize> {
    let end = end.min(items.len());
    (start.min(end)..end).find(|&index| items[index].is_actionable())
}

/// Открытое контекстное меню: модель, позиция открытия и подсветка.
#[derive(Debug, Clone, PartialEq)]
pub struct ContextMenuState {
    /// Цель меню.
    pub target: ContextTarget,
    /// Имя объекта в шапке.
    pub name: String,
    /// Пункты меню.
    pub items: Vec<ContextMenuItem>,
    /// Экранная точка открытия (курсор при правом клике, абсолютные координаты egui).
    pub screen_pos: Pos2,
    /// Индекс подсвеченного пункта в `items` (всегда указывает на доступный пункт).
    pub highlighted: Option<usize>,
    /// Индекс первого видимого пункта при прокрутке длинного меню.
    pub scroll_top: usize,
    /// Экранный прямоугольник меню после отрисовки.
    pub rect: Option<Rect>,
    /// Границы окна, в которых ограничивается меню.
    pub bounds: Option<Rect>,
    /// Меню только что открыто в этом кадре (не закрывать отпусканием той же кнопки).
    pub fresh: bool,
}

impl ContextMenuState {
    /// Создаёт открытое меню из модели у экранной точки `screen_pos`.
    #[must_use]
    pub fn open(model: ContextMenuModel, screen_pos: Pos2) -> Self {
        let highlighted = model.first_actionable();
        Self {
            target: model.target,
            name: model.name,
            items: model.items,
            screen_pos,
            highlighted,
            scroll_top: 0,
            rect: None,
            bounds: None,
            fresh: true,
        }
    }

    /// Модель меню (для проверок и повторного построения).
    #[must_use]
    pub fn model(&self) -> ContextMenuModel {
        ContextMenuModel {
            target: self.target.clone(),
            name: self.name.clone(),
            items: self.items.clone(),
        }
    }

    /// Индексы доступных для выбора пунктов.
    #[must_use]
    pub fn actionable_indices(&self) -> Vec<usize> {
        self.items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.is_actionable())
            .map(|(index, _)| index)
            .collect()
    }

    /// Команда подсвеченного пункта (если он доступен).
    #[must_use]
    pub fn highlighted_command(&self) -> Option<&ContextCommand> {
        let index = self.highlighted?;
        let item = self.items.get(index)?;
        if item.is_actionable() {
            item.command.as_ref()
        } else {
            None
        }
    }

    /// Переводит подсветку на следующий доступный пункт (по кругу).
    pub fn highlight_next(&mut self) {
        let indices = self.actionable_indices();
        if indices.is_empty() {
            self.highlighted = None;
            return;
        }
        let next = match self
            .highlighted
            .and_then(|current| indices.iter().position(|&index| index == current))
        {
            Some(position) => indices[(position + 1) % indices.len()],
            None => indices[0],
        };
        self.highlighted = Some(next);
    }

    /// Переводит подсветку на предыдущий доступный пункт (по кругу).
    pub fn highlight_prev(&mut self) {
        let indices = self.actionable_indices();
        if indices.is_empty() {
            self.highlighted = None;
            return;
        }
        let previous = match self
            .highlighted
            .and_then(|current| indices.iter().position(|&index| index == current))
        {
            Some(position) => indices[(position + indices.len() - 1) % indices.len()],
            None => indices[indices.len() - 1],
        };
        self.highlighted = Some(previous);
    }

    /// Подсвечивает первый доступный пункт.
    pub fn highlight_first(&mut self) {
        self.highlighted = self.actionable_indices().into_iter().next();
    }

    /// Подсвечивает последний доступный пункт.
    pub fn highlight_last(&mut self) {
        self.highlighted = self.actionable_indices().into_iter().next_back();
    }
}

/// Результат обработки клавиши в открытом контекстном меню.
#[derive(Debug, Clone, PartialEq)]
pub enum MenuKeyAction {
    /// Клавиша не относится к навигации меню.
    Ignore,
    /// Подсветка перемещена (меню остаётся открытым).
    MoveHighlight,
    /// Выполнить команду и закрыть меню.
    Activate(ContextCommand),
    /// Закрыть меню без действия (`Esc`, `Tab` и прочие клавиши — как в макете).
    Close,
}

/// Обрабатывает клавишу открытого меню: `↑/↓` по кругу, `Home/End`, `Enter/Space` —
/// активация подсвеченного пункта, `Esc/Tab` и любая другая клавиша — закрытие.
///
/// Чистая функция для QA и `handle_canvas_input`; отрисовка меню клавиши не читает.
pub fn menu_key_action(state: &mut ContextMenuState, key: Key) -> MenuKeyAction {
    match key {
        Key::ArrowDown => {
            state.highlight_next();
            MenuKeyAction::MoveHighlight
        }
        Key::ArrowUp => {
            state.highlight_prev();
            MenuKeyAction::MoveHighlight
        }
        Key::Home => {
            state.highlight_first();
            MenuKeyAction::MoveHighlight
        }
        Key::End => {
            state.highlight_last();
            MenuKeyAction::MoveHighlight
        }
        Key::Enter | Key::Space => match state.highlighted_command() {
            Some(command) => MenuKeyAction::Activate(command.clone()),
            None => MenuKeyAction::Ignore,
        },
        Key::Escape | Key::Tab => MenuKeyAction::Close,
        _ => MenuKeyAction::Close,
    }
}

// ----------------------------------------------------------------------
// Состав меню по типам объектов (раздел 5.11 плана)
// ----------------------------------------------------------------------

fn display_name(name: &str, fallback: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        fallback.to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn blocks_count_label(count: usize) -> String {
    let last_two = count % 100;
    let last = count % 10;
    let word = if (11..=14).contains(&last_two) {
        "блоков"
    } else if last == 1 {
        "блок"
    } else if (2..=4).contains(&last) {
        "блока"
    } else {
        "блоков"
    };
    format!("{count} {word}")
}

fn layer_items() -> Vec<ContextMenuItem> {
    vec![
        ContextMenuItem::section("Слой"),
        ContextMenuItem::action(
            "Наверх",
            ContextCommand::ZOrder(ZOrderCommand::BringToFront),
        )
        .hint("Ctrl+]"),
        ContextMenuItem::action("Выше", ContextCommand::ZOrder(ZOrderCommand::BringForward))
            .hint("]"),
        ContextMenuItem::action("Ниже", ContextCommand::ZOrder(ZOrderCommand::SendBackward))
            .hint("["),
        ContextMenuItem::action("Вниз", ContextCommand::ZOrder(ZOrderCommand::SendToBack))
            .hint("Ctrl+["),
    ]
}

/// Пункты «Скрыть/Показать» и «Заблокировать/Разблокировать» для одиночных целей
/// и групп по ЭФФЕКТИВНЫМ флагам (с учётом групп-предков). Если `hidden_hint`
/// задан, пункт скрытия отключается с этой подсказкой (путь скрыт локацией-концом).
fn visibility_lock_items(
    effective_hidden: bool,
    effective_locked: bool,
    hidden_command: ContextCommand,
    locked_command: ContextCommand,
    hidden_hint: Option<&str>,
) -> [ContextMenuItem; 2] {
    let mut hide = ContextMenuItem::action(
        if effective_hidden {
            "Показать"
        } else {
            "Скрыть"
        },
        hidden_command,
    );
    if let Some(hint) = hidden_hint {
        hide = hide.enabled(false).hint(hint);
    }
    let lock = ContextMenuItem::action(
        if effective_locked {
            "Разблокировать"
        } else {
            "Заблокировать"
        },
        locked_command,
    );
    [hide, lock]
}

/// Есть ли в наборе блоков эффективно заблокированный (для мультивыделения/меню полотна).
fn blocks_any_locked(project: &Project, blocks: &[BlockRef]) -> bool {
    blocks.iter().any(|block| match block {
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
    })
}

/// Отключает все пункты-действия/переключатели при эффективной блокировке объекта.
fn lock_items(items: &mut [ContextMenuItem], locked: bool) {
    if !locked {
        return;
    }
    for item in items {
        if matches!(
            item.kind,
            ContextMenuItemKind::Action | ContextMenuItemKind::Choice
        ) {
            item.enabled = false;
        }
    }
}

/// Общая группа всех перечисленных блоков (если она одна и существует).
fn common_group_of_blocks(project: &Project, blocks: &[BlockRef]) -> Option<GroupId> {
    let mut common: Option<GroupId> = None;
    for block in blocks {
        let group_id = group_of_block(project, block)?;
        match &common {
            Some(existing) if existing != &group_id => return None,
            Some(_) => {}
            None => common = Some(group_id),
        }
    }
    common
}

/// Группа текущего выделения: выбранная группа, общая группа множества или
/// группа одиночного блока.
pub fn selection_group_id(project: &Project, selection: &Selection) -> Option<GroupId> {
    match selection {
        Selection::Group(group_id) => {
            if project.groups.iter().any(|group| &group.id == group_id) {
                Some(group_id.clone())
            } else {
                None
            }
        }
        Selection::Location(id) => group_of_block(project, &BlockRef::Location(id.clone())),
        Selection::Note(id) => group_of_block(project, &BlockRef::Note(id.clone())),
        Selection::Multi(_) => common_group_of_blocks(project, &selection.blocks(project)),
        Selection::None | Selection::Anchor(_) | Selection::Path(_) => None,
    }
}

/// Пункты «Группа» для меню одиночного блока: «Разгруппировать» (если блок в
/// группе) и «Сгруппировать» (если текущее выделение содержит ≥2 блоков).
fn block_group_items(
    project: &Project,
    member_group: Option<GroupId>,
    selection: &Selection,
) -> Vec<ContextMenuItem> {
    let mut actions = Vec::new();
    if let Some(group_id) = member_group {
        actions.push(ContextMenuItem::action(
            "Разгруппировать",
            ContextCommand::Ungroup(group_id),
        ));
    }
    if selection.blocks(project).len() >= 2 {
        actions.push(
            ContextMenuItem::action("Сгруппировать", ContextCommand::GroupSelection)
                .enabled(project.groups.len() < MAX_GROUPS),
        );
    }
    if actions.is_empty() {
        Vec::new()
    } else {
        let mut items = vec![
            ContextMenuItem::separator(),
            ContextMenuItem::section("Группа"),
        ];
        items.extend(actions);
        items
    }
}

fn location_menu(project: &Project, id: &LocationId, selection: &Selection) -> ContextMenuModel {
    let Some(location) = project.locations.iter().find(|item| &item.id == id) else {
        return canvas_menu(project, [0.0, 0.0], selection);
    };
    let effective_hidden = effective_location_hidden(project, location);
    let locked = effective_location_locked(project, location);
    let mut items = vec![ContextMenuItem::action(
        "Открыть свойства",
        ContextCommand::OpenProperties,
    )];
    items.extend(visibility_lock_items(
        effective_hidden,
        locked,
        ContextCommand::SetLocationHidden(id.clone(), !effective_hidden),
        ContextCommand::SetLocationLocked(id.clone(), !locked),
        None,
    ));
    items.push(ContextMenuItem::separator());
    let mut rename =
        ContextMenuItem::action("Переименовать", ContextCommand::RenameLocation(id.clone()))
            .hint("табличка");
    let mut add_anchor = ContextMenuItem::action(
        "Добавить точку привязки",
        ContextCommand::AddAnchorMode(id.clone()),
    );
    if effective_hidden {
        rename = rename.enabled(false).hint("Сначала покажите объект");
        add_anchor = add_anchor.enabled(false).hint("Сначала покажите объект");
    }
    let mut editing = vec![rename, add_anchor, ContextMenuItem::separator()];
    editing.extend(layer_items());
    let member_group = group_of_block(project, &BlockRef::Location(id.clone()));
    editing.extend(block_group_items(project, member_group, selection));
    editing.push(ContextMenuItem::separator());
    editing.push(
        ContextMenuItem::action(
            "Удалить локацию",
            ContextCommand::DeleteLocation(id.clone()),
        )
        .danger(),
    );
    lock_items(&mut editing, locked);
    items.extend(editing);
    ContextMenuModel {
        target: ContextTarget::Location(id.clone()),
        name: display_name(&location.title, "Без названия"),
        items,
    }
}

fn anchor_menu(project: &Project, id: &AnchorId) -> ContextMenuModel {
    let Some((location, anchor)) = crate::geometry::find_anchor(project, id) else {
        return canvas_menu(project, [0.0, 0.0], &Selection::None);
    };
    let locked = effective_location_locked(project, location);
    let hidden = effective_location_hidden(project, location);
    let delete_enabled = !locked;
    let mut start_path = ContextMenuItem::action(
        "Провести путь отсюда",
        ContextCommand::StartPathFrom(id.clone()),
    );
    if hidden {
        start_path = start_path.enabled(false).hint("Сначала покажите объект");
    }
    let items = vec![
        ContextMenuItem::action("Открыть свойства", ContextCommand::OpenProperties),
        start_path,
        ContextMenuItem::separator(),
        ContextMenuItem::action("Удалить точку", ContextCommand::DeleteAnchor(id.clone()))
            .enabled(delete_enabled)
            .danger(),
    ];
    ContextMenuModel {
        target: ContextTarget::Anchor(id.clone()),
        name: display_name(&anchor.name, "Точка"),
        items,
    }
}

fn path_menu(project: &Project, id: &PathId) -> ContextMenuModel {
    let Some(path) = project.paths.iter().find(|item| &item.id == id) else {
        return canvas_menu(project, [0.0, 0.0], &Selection::None);
    };
    let effective_hidden = effective_path_hidden(project, path);
    let locked = effective_path_locked(project, path);
    let endpoint_hint = actions::path_hidden_endpoint(project, path).map(|location_id| {
        let title = project
            .locations
            .iter()
            .find(|location| location.id == location_id)
            .map(|location| {
                let trimmed = location.title.trim();
                if trimmed.is_empty() {
                    "Без названия"
                } else {
                    trimmed
                }
            })
            .unwrap_or("Без названия");
        format!("Скрыт вместе с локацией «{title}»")
    });
    let mut items = vec![ContextMenuItem::action(
        "Открыть свойства",
        ContextCommand::OpenProperties,
    )];
    items.extend(visibility_lock_items(
        effective_hidden,
        locked,
        ContextCommand::SetPathHidden(id.clone(), !effective_hidden),
        ContextCommand::SetPathLocked(id.clone(), !locked),
        endpoint_hint.as_deref(),
    ));
    items.push(ContextMenuItem::separator());
    let mut editing = vec![
        ContextMenuItem::section("Форма линии"),
        ContextMenuItem::choice(
            "Изгибистая",
            ContextCommand::SetPathShape(id.clone(), PathShape::Curved),
            path.shape == PathShape::Curved,
        ),
        ContextMenuItem::choice(
            "Гибкая",
            ContextCommand::SetPathShape(id.clone(), PathShape::Flex),
            path.shape == PathShape::Flex,
        ),
        ContextMenuItem::choice(
            "Угловая",
            ContextCommand::SetPathShape(id.clone(), PathShape::Angular),
            path.shape == PathShape::Angular,
        ),
        ContextMenuItem::section("Прохождение"),
        ContextMenuItem::choice(
            "По картинке",
            ContextCommand::SetPathRouting(id.clone(), PathRouting::Over),
            path.routing == PathRouting::Over,
        ),
        ContextMenuItem::choice(
            "В обход",
            ContextCommand::SetPathRouting(id.clone(), PathRouting::Around),
            path.routing == PathRouting::Around,
        ),
        ContextMenuItem::section("Направление"),
        ContextMenuItem::choice(
            "В одну сторону",
            ContextCommand::SetPathBidirectional(id.clone(), false),
            !path.bidirectional,
        ),
        ContextMenuItem::choice(
            "В обе стороны",
            ContextCommand::SetPathBidirectional(id.clone(), true),
            path.bidirectional,
        ),
        ContextMenuItem::separator(),
        ContextMenuItem::action(
            "Развернуть направление",
            ContextCommand::SwapPathDirection(id.clone()),
        ),
    ];
    if path.shape != PathShape::Curved && path.routing == PathRouting::Over {
        let effective_waypoints = if path.waypoints.is_empty() {
            match (
                anchor_world_pos_by_id(project, &path.from),
                anchor_world_pos_by_id(project, &path.to),
            ) {
                (Some(from), Some(to)) => default_waypoints(from, to, path.shape).len(),
                _ => 0,
            }
        } else {
            path.waypoints.len()
        };
        editing.push(
            ContextMenuItem::action("Добавить изгиб", ContextCommand::AddWaypoint(id.clone()))
                .enabled(effective_waypoints < MAX_WAYPOINTS),
        );
        editing.push(
            ContextMenuItem::action("Сбросить изгиб", ContextCommand::ResetWaypoints(id.clone()))
                .enabled(!path.waypoints.is_empty()),
        );
    }
    editing.push(ContextMenuItem::separator());
    editing.extend(layer_items());
    editing.push(ContextMenuItem::separator());
    editing.push(
        ContextMenuItem::action("Удалить путь", ContextCommand::DeletePath(id.clone())).danger(),
    );
    lock_items(&mut editing, locked);
    items.extend(editing);
    let name = display_name(&path.name, "Без названия");
    let label = if path.duration.trim().is_empty() {
        name
    } else {
        format!("{name} · {}", path.duration.trim())
    };
    ContextMenuModel {
        target: ContextTarget::Path(id.clone()),
        name: label,
        items,
    }
}

fn note_menu(project: &Project, id: &NoteId, selection: &Selection) -> ContextMenuModel {
    let Some(note) = project.notes.iter().find(|item| &item.id == id) else {
        return canvas_menu(project, [0.0, 0.0], selection);
    };
    let effective_hidden = effective_note_hidden(project, note);
    let locked = effective_note_locked(project, note);
    let mut items = vec![ContextMenuItem::action(
        "Открыть свойства",
        ContextCommand::OpenProperties,
    )];
    items.extend(visibility_lock_items(
        effective_hidden,
        locked,
        ContextCommand::SetNoteHidden(id.clone(), !effective_hidden),
        ContextCommand::SetNoteLocked(id.clone(), !locked),
        None,
    ));
    items.push(ContextMenuItem::separator());
    let mut edit_title = ContextMenuItem::action(
        "Редактировать заголовок",
        ContextCommand::EditNoteTitle(id.clone()),
    );
    if effective_hidden {
        edit_title = edit_title.enabled(false).hint("Сначала покажите объект");
    }
    let mut editing = vec![
        edit_title,
        ContextMenuItem::section("Тон заметки"),
        ContextMenuItem::choice(
            "Пергамент",
            ContextCommand::SetNoteTone(id.clone(), NoteTone::Parchment),
            note.tone == NoteTone::Parchment,
        ),
        ContextMenuItem::choice(
            "Ночная",
            ContextCommand::SetNoteTone(id.clone(), NoteTone::Ink),
            note.tone == NoteTone::Ink,
        ),
        ContextMenuItem::choice(
            "Печать",
            ContextCommand::SetNoteTone(id.clone(), NoteTone::Wine),
            note.tone == NoteTone::Wine,
        ),
        ContextMenuItem::separator(),
    ];
    let attachment = note.attachment.as_ref();
    if attachment.is_some() {
        editing.push(ContextMenuItem::action(
            "Отвязать",
            ContextCommand::DetachNote(id.clone()),
        ));
    }
    if !project.locations.is_empty() {
        editing.push(ContextMenuItem::section("Прикрепить к локации"));
        for location in &project.locations {
            let active = matches!(
                attachment,
                Some(NoteAttachment::Location { location_id, .. }) if location_id == &location.id
            );
            editing.push(
                ContextMenuItem::choice(
                    display_name(&location.title, "Без названия"),
                    ContextCommand::AttachNote {
                        note_id: id.clone(),
                        location_id: location.id.clone(),
                    },
                    active,
                )
                .enabled(!active),
            );
        }
    }
    let has_anchors = project
        .locations
        .iter()
        .any(|location| !location.anchors.is_empty());
    if has_anchors {
        editing.push(ContextMenuItem::section("Прикрепить к точке"));
        for location in &project.locations {
            for anchor in &location.anchors {
                let active = matches!(
                    attachment,
                    Some(NoteAttachment::Anchor { anchor_id, .. }) if anchor_id == &anchor.id
                );
                let label = format!(
                    "{} · {}",
                    display_name(&location.title, "Без названия"),
                    display_name(&anchor.name, "Точка"),
                );
                editing.push(
                    ContextMenuItem::choice(
                        label,
                        ContextCommand::AttachNoteToAnchor {
                            note_id: id.clone(),
                            anchor_id: anchor.id.clone(),
                        },
                        active,
                    )
                    .enabled(!active),
                );
            }
        }
    }
    if !project.paths.is_empty() {
        editing.push(ContextMenuItem::section("Прикрепить к пути"));
        for path in &project.paths {
            let active = matches!(
                attachment,
                Some(NoteAttachment::Path { path_id }) if path_id == &path.id
            );
            editing.push(
                ContextMenuItem::choice(
                    format!("Путь · {}", display_name(&path.name, "Без названия")),
                    ContextCommand::AttachNoteToPath {
                        note_id: id.clone(),
                        path_id: path.id.clone(),
                    },
                    active,
                )
                .enabled(!active),
            );
        }
    }
    if !project.groups.is_empty() {
        editing.push(ContextMenuItem::section("Прикрепить к группе"));
        for group in &project.groups {
            let active = matches!(
                attachment,
                Some(NoteAttachment::Group { group_id }) if group_id == &group.id
            );
            editing.push(
                ContextMenuItem::choice(
                    format!("Группа · {}", display_name(&group.name, "Без названия")),
                    ContextCommand::AttachNoteToGroup {
                        note_id: id.clone(),
                        group_id: group.id.clone(),
                    },
                    active,
                )
                .enabled(!active),
            );
        }
    }
    editing.push(ContextMenuItem::separator());
    editing.extend(layer_items());
    let member_group = group_of_block(project, &BlockRef::Note(id.clone()));
    editing.extend(block_group_items(project, member_group, selection));
    editing.push(ContextMenuItem::separator());
    editing.push(
        ContextMenuItem::action("Удалить заметку", ContextCommand::DeleteNote(id.clone())).danger(),
    );
    lock_items(&mut editing, locked);
    items.extend(editing);
    ContextMenuModel {
        target: ContextTarget::Note(id.clone()),
        name: display_name(&note.title, "Без названия"),
        items,
    }
}

fn group_menu(project: &Project, id: &GroupId) -> ContextMenuModel {
    let Some(group) = project.groups.iter().find(|item| &item.id == id) else {
        return canvas_menu(project, [0.0, 0.0], &Selection::None);
    };
    let effective_hidden = effective_group_hidden(project, id);
    let locked = effective_group_locked(project, id);
    let mut items = vec![ContextMenuItem::action(
        "Свойства группы",
        ContextCommand::OpenProperties,
    )];
    items.extend(visibility_lock_items(
        effective_hidden,
        locked,
        ContextCommand::SetGroupHidden(id.clone(), !effective_hidden),
        ContextCommand::SetGroupLocked(id.clone(), !locked),
        None,
    ));
    items.push(ContextMenuItem::separator());
    let mut editing = vec![
        ContextMenuItem::action("Переименовать", ContextCommand::RenameGroup(id.clone())),
        ContextMenuItem::separator(),
    ];
    editing.extend(layer_items());
    editing.push(ContextMenuItem::separator());
    editing.push(ContextMenuItem::action(
        "Разгруппировать",
        ContextCommand::Ungroup(id.clone()),
    ));
    lock_items(&mut editing, locked);
    items.extend(editing);
    ContextMenuModel {
        target: ContextTarget::Group(id.clone()),
        name: display_name(&group.name, "Группа"),
        items,
    }
}

fn multi_menu(project: &Project, blocks: &[BlockRef]) -> ContextMenuModel {
    let mut unique = blocks.to_vec();
    unique.sort();
    unique.dedup();
    let any_locked = blocks_any_locked(project, &unique);
    let mut items = vec![
        ContextMenuItem::action("Открыть свойства", ContextCommand::OpenProperties),
        ContextMenuItem::separator(),
    ];
    let mut editing = Vec::new();
    editing.extend(layer_items());
    editing.push(ContextMenuItem::separator());
    if let Some(group_id) = common_group_of_blocks(project, &unique) {
        editing.push(ContextMenuItem::action(
            "Разгруппировать",
            ContextCommand::Ungroup(group_id),
        ));
    }
    editing.push(
        ContextMenuItem::action("Сгруппировать", ContextCommand::GroupSelection)
            .enabled(project.groups.len() < MAX_GROUPS),
    );
    lock_items(&mut editing, any_locked);
    items.extend(editing);
    ContextMenuModel {
        target: ContextTarget::Multi(unique.clone()),
        name: blocks_count_label(unique.len()),
        items,
    }
}

fn canvas_menu(project: &Project, world: [f32; 2], selection: &Selection) -> ContextMenuModel {
    let mut items = vec![
        ContextMenuItem::action(
            "Создать заметку здесь",
            ContextCommand::CreateNoteAt { world },
        ),
        ContextMenuItem::action("Добавить изображение", ContextCommand::AddImage),
        ContextMenuItem::action("Вписать весь атлас", ContextCommand::FitAtlas).hint("F"),
        ContextMenuItem::action("Масштаб 100%", ContextCommand::ZoomReset),
    ];
    let has_layer_target = matches!(
        selection,
        Selection::Location(_)
            | Selection::Note(_)
            | Selection::Path(_)
            | Selection::Group(_)
            | Selection::Multi(_)
    );
    let selection_blocks = selection.blocks(project);
    let mut any_locked = blocks_any_locked(project, &selection_blocks);
    match selection {
        Selection::Path(id) => {
            any_locked |= project
                .paths
                .iter()
                .find(|path| &path.id == id)
                .is_some_and(|path| effective_path_locked(project, path));
        }
        Selection::Group(id) => {
            any_locked |= effective_group_locked(project, id);
        }
        _ => {}
    }
    if has_layer_target {
        items.push(ContextMenuItem::separator());
        let mut layer = layer_items();
        lock_items(&mut layer, any_locked);
        items.extend(layer);
    }
    let mut group_actions = Vec::new();
    if let Some(group_id) = selection_group_id(project, selection) {
        group_actions.push(ContextMenuItem::action(
            "Разгруппировать",
            ContextCommand::Ungroup(group_id),
        ));
    }
    if matches!(selection, Selection::Multi(_)) && selection_blocks.len() >= 2 {
        group_actions.push(
            ContextMenuItem::action("Сгруппировать", ContextCommand::GroupSelection)
                .enabled(project.groups.len() < MAX_GROUPS),
        );
    }
    if !group_actions.is_empty() {
        lock_items(&mut group_actions, any_locked);
        items.push(ContextMenuItem::separator());
        items.push(ContextMenuItem::section("Группа"));
        items.extend(group_actions);
    }
    ContextMenuModel {
        target: ContextTarget::Canvas { world },
        name: display_name(&project.title, "Без названия"),
        items,
    }
}

/// Строит чистое меню для контекста `target` с учётом текущего `selection`.
///
/// Состав соответствует разделу 5.11 плана: для локации, точки, пути, заметки,
/// группы, множества блоков и пустого полотна; при правом клике по пустому
/// полотну с непустым выделением в меню полотна добавляются команды слоя и группы.
#[must_use]
pub fn context_menu_for(
    project: &Project,
    target: &ContextTarget,
    selection: &Selection,
) -> ContextMenuModel {
    match target {
        ContextTarget::Location(id) => location_menu(project, id, selection),
        ContextTarget::Anchor(id) => anchor_menu(project, id),
        ContextTarget::Path(id) => path_menu(project, id),
        ContextTarget::Note(id) => note_menu(project, id, selection),
        ContextTarget::Group(id) => group_menu(project, id),
        ContextTarget::Multi(blocks) => multi_menu(project, blocks),
        ContextTarget::Canvas { world } => canvas_menu(project, *world, selection),
    }
}

/// Цель меню по текущему выделению (после применения правого клика к `AtlasTab`).
fn target_from_selection(
    project: &Project,
    selection: &Selection,
    world: [f32; 2],
) -> ContextTarget {
    match selection {
        Selection::Location(id) => ContextTarget::Location(id.clone()),
        Selection::Anchor(id) => ContextTarget::Anchor(id.clone()),
        Selection::Path(id) => ContextTarget::Path(id.clone()),
        Selection::Note(id) => ContextTarget::Note(id.clone()),
        Selection::Group(id) => ContextTarget::Group(id.clone()),
        Selection::Multi(_) => {
            let blocks = selection.blocks(project);
            match blocks.len() {
                0 => ContextTarget::Canvas { world },
                1 => match &blocks[0] {
                    BlockRef::Location(id) => ContextTarget::Location(id.clone()),
                    BlockRef::Note(id) => ContextTarget::Note(id.clone()),
                },
                _ => ContextTarget::Multi(blocks),
            }
        }
        Selection::None => ContextTarget::Canvas { world },
    }
}

/// Применяет правый клик по мировой точке к выделению и возвращает цель меню.
///
/// - по объекту выбирается объект (участник группы выбирает группу; `Alt` —
///   отдельный блок; `Shift`/`Ctrl` — добавление/удаление блока в множестве);
/// - правый клик по участнику уже выбранного множества сохраняет множество;
/// - по пустому полотну выделение не меняется, цель — `Canvas`.
#[must_use]
pub fn context_target_for_click(
    tab: &mut AtlasTab,
    world: [f32; 2],
    modifiers: SelectModifiers,
    labels: &[PathLabel],
) -> ContextTarget {
    context_target_for_click_with_note_heights(tab, world, modifiers, labels, None)
}

/// То же, что [`context_target_for_click`], но с измеренными высотами заметок
/// (`NoteId -> эффективная высота в мировых px`): правый клик по нижней части
/// нарисованной карточки выбирает заметку, а не пустое полотно.
#[must_use]
pub fn context_target_for_click_with_note_heights(
    tab: &mut AtlasTab,
    world: [f32; 2],
    modifiers: SelectModifiers,
    labels: &[PathLabel],
    note_heights: Option<&HashMap<NoteId, f32>>,
) -> ContextTarget {
    context_target_for_click_with_metrics(tab, world, modifiers, labels, note_heights, false)
}

/// То же, что [`context_target_for_click_with_note_heights`], с учётом режима
/// показа скрытых объектов `show_hidden`.
#[must_use]
pub fn context_target_for_click_with_metrics(
    tab: &mut AtlasTab,
    world: [f32; 2],
    modifiers: SelectModifiers,
    labels: &[PathLabel],
    note_heights: Option<&HashMap<NoteId, f32>>,
    show_hidden: bool,
) -> ContextTarget {
    let selected_location = match &tab.selection {
        Selection::Location(id) => Some(id.clone()),
        _ => None,
    };
    let selected_path = match &tab.selection {
        Selection::Path(id) => Some(id.clone()),
        _ => None,
    };
    let hit = hit_test_with_labels_note_heights_and_hidden(
        &tab.project,
        world,
        selected_location.as_ref(),
        selected_path.as_ref(),
        labels,
        note_heights,
        show_hidden,
    );
    let block = match hit {
        Some(HitTarget::ResizeHandle { location_id }) => Some(BlockRef::Location(location_id)),
        Some(HitTarget::Waypoint { path_id, .. }) => {
            tab.click_path(path_id);
            return target_from_selection(&tab.project, &tab.selection, world);
        }
        Some(HitTarget::PathLabel { path_id }) | Some(HitTarget::Path { path_id }) => {
            tab.click_path(path_id);
            return target_from_selection(&tab.project, &tab.selection, world);
        }
        Some(HitTarget::Anchor { anchor_id, .. }) => {
            tab.click_anchor(anchor_id);
            return target_from_selection(&tab.project, &tab.selection, world);
        }
        Some(HitTarget::Note { note_id }) => Some(BlockRef::Note(note_id)),
        Some(HitTarget::Location { location_id }) => Some(BlockRef::Location(location_id)),
        None => None,
    };
    let Some(block) = block else {
        return ContextTarget::Canvas { world };
    };
    let keep_multi = matches!(&tab.selection, Selection::Multi(set) if set.contains(&block));
    if !modifiers.alt && !modifiers.additive() && keep_multi {
        return target_from_selection(&tab.project, &tab.selection, world);
    }
    let keep_group = match &tab.selection {
        Selection::Group(group_id) => {
            group_of_block(&tab.project, &block).as_ref() == Some(group_id)
        }
        _ => false,
    };
    if !modifiers.alt && !modifiers.additive() && keep_group {
        return target_from_selection(&tab.project, &tab.selection, world);
    }
    tab.click_block(block, modifiers);
    target_from_selection(&tab.project, &tab.selection, world)
}

// ----------------------------------------------------------------------
// Применение команд
// ----------------------------------------------------------------------

/// Выполняет команду контекстного меню через общие действия `app::actions`.
///
/// Возвращает флаги намерений (`reveal_inspector`, `add_image_requested`,
/// `toast`, `repaint`) для `App`; файловых диалогов здесь нет.
pub fn apply_context_command(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    viewport: Rect,
    command: ContextCommand,
) -> InputOutcome {
    let mut outcome = InputOutcome::default();
    match command {
        ContextCommand::OpenProperties => {
            outcome.reveal_inspector = true;
            outcome.repaint = true;
        }
        ContextCommand::RenameLocation(location_id) => {
            tab.tool = Tool::Select;
            state.clear_tool_transients();
            outcome.repaint =
                actions::begin_inline_edit(tab, InlineTarget::LocationTitle(location_id));
        }
        ContextCommand::RenameGroup(_) => {
            outcome.reveal_inspector = true;
            outcome.repaint = true;
        }
        ContextCommand::AddAnchorMode(location_id) => {
            if tab
                .project
                .locations
                .iter()
                .any(|item| item.id == location_id)
            {
                tab.selection = Selection::Location(location_id);
                tab.tool = Tool::Point;
                state.clear_tool_transients();
                outcome.repaint = true;
                outcome.toast = Some(Toast::info("Кликните по картинке, чтобы поставить точку"));
            }
        }
        ContextCommand::StartPathFrom(anchor_id) => {
            let location = tab
                .project
                .locations
                .iter()
                .find(|location| location.anchors.iter().any(|anchor| anchor.id == anchor_id));
            let Some(location) = location else {
                return outcome;
            };
            if effective_location_hidden(&tab.project, location) {
                outcome.toast = Some(Toast::alert("Сначала покажите объект"));
                outcome.repaint = true;
                return outcome;
            }
            tab.click_anchor(anchor_id.clone());
            tab.tool = Tool::Road;
            state.clear_tool_transients();
            state.draft = Some(DraftPath {
                from: anchor_id,
                to_anchor: None,
                cursor_world: None,
            });
            outcome.repaint = true;
        }
        ContextCommand::SetPathShape(path_id, shape) => {
            outcome.repaint = actions::set_path_shape(tab, &path_id, shape);
        }
        ContextCommand::SetPathRouting(path_id, routing) => {
            outcome.repaint = actions::set_path_routing(tab, &path_id, routing);
        }
        ContextCommand::SetPathBidirectional(path_id, bidirectional) => {
            outcome.repaint = actions::set_path_bidirectional(tab, &path_id, bidirectional);
        }
        ContextCommand::SwapPathDirection(path_id) => {
            if actions::swap_path_direction(tab, &path_id) {
                outcome.repaint = true;
                outcome.toast = Some(Toast::success("Направление стрелки изменено"));
            }
        }
        ContextCommand::AddWaypoint(path_id) => {
            outcome.repaint = actions::add_waypoint(tab, &path_id);
        }
        ContextCommand::ResetWaypoints(path_id) => {
            outcome.repaint = actions::reset_waypoints(tab, &path_id);
        }
        ContextCommand::EditNoteTitle(note_id) => {
            tab.tool = Tool::Select;
            state.clear_tool_transients();
            outcome.repaint = actions::begin_inline_edit(tab, InlineTarget::NoteTitle(note_id));
        }
        ContextCommand::SetNoteTone(note_id, tone) => {
            outcome.repaint = actions::set_note_tone(tab, &note_id, tone);
        }
        ContextCommand::AttachNote {
            note_id,
            location_id,
        } => {
            outcome.repaint =
                actions::attach_note_to(tab, &note_id, &actions::NoteTarget::Location(location_id));
        }
        ContextCommand::AttachNoteToAnchor { note_id, anchor_id } => {
            outcome.repaint =
                actions::attach_note_to(tab, &note_id, &actions::NoteTarget::Anchor(anchor_id));
        }
        ContextCommand::AttachNoteToPath { note_id, path_id } => {
            outcome.repaint =
                actions::attach_note_to(tab, &note_id, &actions::NoteTarget::Path(path_id));
        }
        ContextCommand::AttachNoteToGroup { note_id, group_id } => {
            outcome.repaint =
                actions::attach_note_to(tab, &note_id, &actions::NoteTarget::Group(group_id));
        }
        ContextCommand::DetachNote(note_id) => {
            outcome.repaint = actions::detach_note(tab, &note_id);
        }
        ContextCommand::ZOrder(z_order) => {
            outcome.repaint = actions::apply_z_order(tab, z_order);
        }
        ContextCommand::GroupSelection => {
            let blocks = tab.selection.blocks(&tab.project);
            match actions::group_blocks(tab, &blocks) {
                Ok(_) => {
                    outcome.repaint = true;
                    outcome.toast = Some(Toast::success("Блоки сгруппированы"));
                }
                Err(error) => {
                    outcome.toast = Some(Toast::alert(error.to_string()));
                }
            }
        }
        ContextCommand::Ungroup(group_id) => {
            if actions::ungroup(tab, &group_id) {
                outcome.repaint = true;
                outcome.toast = Some(Toast::success("Группа разгруппирована"));
            }
        }
        ContextCommand::DeleteLocation(location_id) => {
            outcome.merge(super::input::request_delete_location(
                tab,
                state,
                &location_id,
            ));
        }
        ContextCommand::DeleteAnchor(anchor_id) => {
            outcome.merge(super::input::request_delete_anchor(tab, state, &anchor_id));
        }
        ContextCommand::DeletePath(path_id) => {
            if actions::delete_path(tab, &path_id) {
                outcome.repaint = true;
                outcome.toast = Some(Toast::success("Путь удалён"));
            }
        }
        ContextCommand::DeleteNote(note_id) => {
            if actions::delete_note(tab, &note_id) {
                outcome.repaint = true;
                outcome.toast = Some(Toast::success("Заметка удалена"));
            }
        }
        ContextCommand::SetLocationHidden(location_id, hidden) => {
            outcome.repaint = actions::set_location_hidden_effective(tab, &location_id, hidden);
        }
        ContextCommand::SetLocationLocked(location_id, locked) => {
            outcome.repaint = actions::set_location_locked_effective(tab, &location_id, locked);
        }
        ContextCommand::SetPathHidden(path_id, hidden) => {
            outcome.repaint = actions::set_path_hidden_effective(tab, &path_id, hidden);
        }
        ContextCommand::SetPathLocked(path_id, locked) => {
            outcome.repaint = actions::set_path_locked_effective(tab, &path_id, locked);
        }
        ContextCommand::SetNoteHidden(note_id, hidden) => {
            outcome.repaint = actions::set_note_hidden_effective(tab, &note_id, hidden);
        }
        ContextCommand::SetNoteLocked(note_id, locked) => {
            outcome.repaint = actions::set_note_locked_effective(tab, &note_id, locked);
        }
        ContextCommand::SetGroupHidden(group_id, hidden) => {
            outcome.repaint = actions::set_group_hidden_effective(tab, &group_id, hidden);
        }
        ContextCommand::SetGroupLocked(group_id, locked) => {
            outcome.repaint = actions::set_group_locked_effective(tab, &group_id, locked);
        }
        ContextCommand::CreateNoteAt { world } => {
            if let Some(note_id) = actions::add_note(tab, world[0], world[1]) {
                state.clear_tool_transients();
                let _ = actions::begin_inline_edit(tab, InlineTarget::NoteTitle(note_id));
                outcome.repaint = true;
                outcome.toast = Some(Toast::success(
                    "Заметка добавлена — напишите заголовок и текст",
                ));
            } else {
                outcome.toast = Some(Toast::alert("Достигнут лимит числа заметок в атласе"));
            }
        }
        ContextCommand::AddImage => {
            outcome.add_image_requested = true;
            outcome.repaint = true;
        }
        ContextCommand::FitAtlas => {
            if super::input::fit_atlas(tab, viewport) {
                outcome.repaint = true;
            }
        }
        ContextCommand::ZoomReset => {
            if super::input::reset_zoom_100(tab, viewport) {
                outcome.repaint = true;
            }
        }
    }
    outcome
}

// ----------------------------------------------------------------------
// Отрисовка
// ----------------------------------------------------------------------

fn item_height(kind: ContextMenuItemKind) -> f32 {
    match kind {
        ContextMenuItemKind::Action | ContextMenuItemKind::Choice => CONTEXT_ITEM_HEIGHT,
        ContextMenuItemKind::Section => CONTEXT_SECTION_HEIGHT,
        ContextMenuItemKind::Separator => CONTEXT_SEPARATOR_HEIGHT,
    }
}

/// Полная высота меню в экранных точках по его пунктам (шапка + отступы + пункты).
#[must_use]
pub fn context_menu_height(items: &[ContextMenuItem]) -> f32 {
    let inner: f32 = items.iter().map(|item| item_height(item.kind)).sum();
    CONTEXT_MENU_PADDING * 2.0 + CONTEXT_HEADER_HEIGHT + inner
}

/// Ограничивает позицию меню (`anchor + 2px`) границами окна `bounds` с отступом 8 px.
#[must_use]
pub fn clamp_menu_pos(anchor: Pos2, size: Vec2, bounds: Rect) -> Pos2 {
    let min_x = bounds.left() + CONTEXT_MENU_EDGE_MARGIN;
    let min_y = bounds.top() + CONTEXT_MENU_EDGE_MARGIN;
    let max_x = (bounds.right() - size.x - CONTEXT_MENU_EDGE_MARGIN).max(min_x);
    let max_y = (bounds.bottom() - size.y - CONTEXT_MENU_EDGE_MARGIN).max(min_y);
    let raw_x = if anchor.x.is_finite() {
        anchor.x + CONTEXT_MENU_OFFSET
    } else {
        min_x
    };
    let raw_y = if anchor.y.is_finite() {
        anchor.y + CONTEXT_MENU_OFFSET
    } else {
        min_y
    };
    pos2(raw_x.clamp(min_x, max_x), raw_y.clamp(min_y, max_y))
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut truncated: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    truncated.push('…');
    truncated
}

fn draw_section(ui: &mut Ui, width: f32, label: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, CONTEXT_SECTION_HEIGHT), Sense::hover());
    let painter = ui.painter();
    painter.text(
        pos2(rect.left() + 9.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontRole::SansMedium.font_id(10.5),
        ATLAS_MASTER.muted,
    );
}

fn draw_separator(ui: &mut Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, CONTEXT_SEPARATOR_HEIGHT), Sense::hover());
    let painter = ui.painter();
    let y = rect.center().y;
    painter.line_segment(
        [pos2(rect.left() + 6.0, y), pos2(rect.right() - 6.0, y)],
        Stroke::new(1.0, ATLAS_MASTER.line_soft),
    );
}

fn draw_check(painter: &egui::Painter, right: f32, center_y: f32, color: Color32) {
    let stroke = Stroke::new(1.6, color);
    painter.line_segment(
        [
            pos2(right - 17.0, center_y),
            pos2(right - 14.0, center_y + 3.0),
        ],
        stroke,
    );
    painter.line_segment(
        [
            pos2(right - 14.0, center_y + 3.0),
            pos2(right - 8.0, center_y - 4.0),
        ],
        stroke,
    );
}

fn draw_item(ui: &mut Ui, width: f32, item: &ContextMenuItem, highlighted: bool) -> (bool, bool) {
    let p = &ATLAS_MASTER;
    let sense = if item.enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, CONTEXT_ITEM_HEIGHT), sense);
    let hovered = item.enabled && response.hovered();
    let hot = item.enabled && (highlighted || hovered);
    let painter = ui.painter();
    let is_choice = item.kind == ContextMenuItemKind::Choice;
    let active_choice = is_choice && item.active;
    if hot || active_choice {
        let background = if active_choice {
            p.accent_soft
        } else if item.danger {
            p.danger_soft
        } else {
            p.surface_hover
        };
        painter.rect_filled(rect, CONTEXT_ITEM_RADIUS, background);
    }
    let text_color = if !item.enabled {
        p.faint
    } else if item.danger {
        p.danger_text
    } else if active_choice {
        p.accent
    } else {
        p.text
    };
    let label_left = if is_choice {
        let dot_center = pos2(rect.left() + 14.0, rect.center().y);
        if item.active {
            painter.circle_filled(dot_center, 3.35, p.accent);
        } else {
            painter.circle_stroke(
                dot_center,
                3.4,
                Stroke::new(1.2, if item.enabled { p.muted } else { p.faint }),
            );
        }
        rect.left() + 26.0
    } else {
        rect.left() + 9.0
    };
    let hint_width = if let Some(hint) = &item.hint {
        let font = FontRole::Mono.font_id(10.5);
        let galley = painter.layout_no_wrap(hint.clone(), font, p.muted);
        let hint_size = galley.size();
        let hint_left = rect.right() - 9.0 - hint_size.x;
        painter.galley(
            pos2(hint_left, rect.center().y - hint_size.y * 0.5),
            galley,
            p.muted,
        );
        hint_left - 8.0 - label_left
    } else {
        rect.right() - 9.0 - label_left
    };
    let check_width = if is_choice && item.active { 22.0 } else { 0.0 };
    let available = (hint_width - check_width).max(24.0);
    let max_chars = ((available / 6.6).floor() as usize).max(4);
    let label = truncate_chars(&item.label, max_chars);
    painter.text(
        pos2(label_left, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontRole::Sans.font_id(12.5),
        text_color,
    );
    if is_choice && item.active {
        draw_check(painter, rect.right() - 8.0, rect.center().y, p.accent);
    }
    // Только указатель: клавиатурную активацию (Enter/Space по сфокусированному
    // пункту) обрабатывает handle_canvas_input, а не отрисовка меню.
    (
        response.clicked_by(egui::PointerButton::Primary) && item.enabled,
        hovered,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScrollDirection {
    Up,
    Down,
}

fn draw_scroll_indicator(ui: &mut Ui, width: f32, label: &str) -> bool {
    let p = &ATLAS_MASTER;
    let (rect, response) =
        ui.allocate_exact_size(vec2(width, CONTEXT_SCROLL_INDICATOR_HEIGHT), Sense::click());
    let hovered = response.hovered();
    let clicked = response.clicked_by(egui::PointerButton::Primary);
    let painter = ui.painter();
    if hovered {
        painter.rect_filled(rect, CONTEXT_ITEM_RADIUS, p.surface_hover);
    }
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontRole::SansMedium.font_id(10.5),
        if hovered { p.text } else { p.muted },
    );
    clicked
}

/// Показывает открытое контекстное меню (`state.context_menu`) поверх полотна.
///
/// Обрабатывает только указатель: клик по пункту выполняет команду и закрывает
/// меню; клик вне, колесо мыши, потеря фокуса окна и изменение его размеров
/// закрывают меню. Клавиши обрабатывает [`super::input::handle_canvas_input`]
/// через [`menu_key_action`]. Позиция меню ограничивается окном.
pub fn show_context_menu(
    ctx: &Context,
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    viewport: Rect,
) -> InputOutcome {
    let mut outcome = InputOutcome::default();
    let Some(menu) = state.context_menu.clone() else {
        return outcome;
    };
    let p = &ATLAS_MASTER;
    let bounds = ctx.content_rect();
    // Закрываем меню только по факту события колеса, а не по остаточному
    // `smooth_scroll_delta`: egui сглаживает прокрутку ещё несколько кадров, и
    // меню, открытое сразу после прокрутки, иначе закрывалось бы без нового колеса.
    let wheel = ctx.input(|input| {
        input
            .events
            .iter()
            .any(|event| matches!(event, Event::MouseWheel { .. }))
    });
    let focus_lost = ctx.input(|input| {
        input
            .events
            .iter()
            .any(|event| matches!(event, Event::WindowFocused(false)))
    });
    let bounds_changed = menu.bounds.is_some_and(|stored| stored != bounds);
    if wheel || focus_lost || bounds_changed {
        state.context_menu = None;
        outcome.repaint = true;
        return outcome;
    }
    let fresh = menu.fresh;
    let secondary_down = ctx.input(|input| input.pointer.secondary_down());
    if let Some(open) = &mut state.context_menu {
        // «Свежесть» держится, пока удерживается правая кнопка, открывшая меню:
        // её отпускание не должно закрывать меню, даже если оно сдвинуто от курсора.
        open.fresh = open.fresh && secondary_down;
        open.bounds = Some(bounds);
    }
    let pointer_moved =
        ctx.input(|input| input.pointer.delta() != Vec2::ZERO || input.pointer.any_pressed());
    let max_height = (bounds.height() - 2.0 * CONTEXT_MENU_EDGE_MARGIN)
        .max(CONTEXT_MENU_PADDING * 2.0 + CONTEXT_HEADER_HEIGHT + CONTEXT_ITEM_HEIGHT);
    let window = menu_window(&menu.items, menu.highlighted, menu.scroll_top, max_height);
    let height = window.height();
    let pos = clamp_menu_pos(menu.screen_pos, vec2(CONTEXT_MENU_WIDTH, height), bounds);
    let content_width = CONTEXT_MENU_WIDTH - CONTEXT_MENU_PADDING * 2.0;
    let mut clicked: Option<ContextCommand> = None;
    let mut hovered_actionable: Option<usize> = None;
    let mut scroll_click: Option<ScrollDirection> = None;
    let area = egui::Area::new(Id::unique("gridmap_context_menu"))
        .order(Order::Foreground)
        .fixed_pos(pos)
        .movable(false)
        .interactable(true)
        .constrain(false);
    let inner = area.show(ctx, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let frame = Frame::new()
            .fill(p.panel_2)
            .stroke(Stroke::new(1.0, p.line))
            .corner_radius(CornerRadius::same(CONTEXT_MENU_RADIUS))
            .inner_margin(Margin::same(CONTEXT_MENU_PADDING as i8))
            .shadow(Shadow {
                offset: [0, 6],
                blur: 16,
                spread: 0,
                color: p.floating_shadow,
            });
        frame.show(ui, |ui| {
            ui.set_min_width(content_width);
            ui.set_max_width(content_width);
            let (head_rect, _) =
                ui.allocate_exact_size(vec2(content_width, CONTEXT_HEADER_HEIGHT), Sense::hover());
            let painter = ui.painter();
            painter.text(
                pos2(head_rect.left() + 9.0, head_rect.center().y),
                Align2::LEFT_CENTER,
                truncate_chars(&menu.name, 30),
                FontRole::SansBold.font_id(12.5),
                p.text,
            );
            let line_y = head_rect.bottom() - 1.0;
            painter.line_segment(
                [
                    pos2(head_rect.left() + 4.0, line_y),
                    pos2(head_rect.right() - 4.0, line_y),
                ],
                Stroke::new(1.0, p.line_soft),
            );
            if window.hidden_above > 0 {
                let label = format!("Скрыто выше: {}", window.hidden_above);
                if draw_scroll_indicator(ui, content_width, &label) {
                    scroll_click = Some(ScrollDirection::Up);
                }
            }
            for index in window.start..window.end {
                let item = &menu.items[index];
                match item.kind {
                    ContextMenuItemKind::Section => draw_section(ui, content_width, &item.label),
                    ContextMenuItemKind::Separator => draw_separator(ui, content_width),
                    ContextMenuItemKind::Action | ContextMenuItemKind::Choice => {
                        let highlighted = menu.highlighted == Some(index);
                        let (was_clicked, hovered) =
                            draw_item(ui, content_width, item, highlighted);
                        if hovered && pointer_moved {
                            hovered_actionable = Some(index);
                        }
                        if was_clicked && let Some(command) = &item.command {
                            clicked = Some(command.clone());
                        }
                    }
                }
            }
            if window.hidden_below > 0 {
                let label = format!("Скрыто ниже: {}", window.hidden_below);
                if draw_scroll_indicator(ui, content_width, &label) {
                    scroll_click = Some(ScrollDirection::Down);
                }
            }
        });
    });
    let rect = inner.response.rect;
    if let Some(open) = &mut state.context_menu {
        open.rect = Some(rect);
        open.scroll_top = window.start;
    }
    if let Some(command) = clicked {
        state.context_menu = None;
        outcome.merge(apply_context_command(tab, state, viewport, command));
        outcome.repaint = true;
        return outcome;
    }
    if let Some(direction) = scroll_click {
        if let Some(open) = &mut state.context_menu {
            let page = window.end.saturating_sub(window.start).max(1);
            let last_index = menu.items.len().saturating_sub(1);
            let new_start = match direction {
                ScrollDirection::Up => window.start.saturating_sub(page),
                ScrollDirection::Down => (window.start + page).min(last_index),
            };
            let target_window = menu_window(&menu.items, None, new_start, max_height);
            open.scroll_top = target_window.start;
            open.highlighted =
                first_actionable_in_range(&menu.items, target_window.start, target_window.end);
        }
        outcome.repaint = true;
        return outcome;
    }
    if let Some(index) = hovered_actionable
        && let Some(open) = &mut state.context_menu
        && open.highlighted != Some(index)
    {
        open.highlighted = Some(index);
        outcome.repaint = true;
    }
    let pointer = ctx.input(|input| {
        (
            input.pointer.any_pressed(),
            input.pointer.interact_pos(),
            input.pointer.latest_pos(),
        )
    });
    let pointer_pos = pointer.1.or(pointer.2);
    let pressed_outside =
        pointer.0 && !fresh && pointer_pos.is_some_and(|position| !rect.contains(position));
    let clicked_elsewhere = !fresh && inner.response.clicked_elsewhere();
    let closed_by_key =
        ctx.input(|input| input.key_pressed(Key::Escape) || input.key_pressed(Key::Tab));
    if pressed_outside || clicked_elsewhere || closed_by_key {
        state.context_menu = None;
        outcome.repaint = true;
    }
    outcome
}
